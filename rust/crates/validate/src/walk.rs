//! Planar walk: every move in order against the stock as it is at that moment.
//! Culling first (a coarse test per piece of a move against the stock as it is, which can only be a
//! superset of the later stock), exact test second (per pose, interleaved with the cuts).
use crate::field::Field;
use crate::groups::{Groups, Hit, Sev, Spec};
use crate::model::{Body, Job, Shape, Tool};
use crate::trace::{Seg, P};

pub(crate) const RAMP_SLOPE: f64 = 0.125;
/// Programs state 0.001 mm: on a move of a few hundredths that alone makes a ramp look steeper than it is.
const ROUNDING: f64 = 0.0015;
const PIECE_MM: f64 = 16.0;
pub(crate) const EPS: f64 = 1e-9;

#[derive(Clone, Copy)]
pub struct Opts {
    pub margin: f64,
    pub cell: f64,
}

pub struct Stats {
    pub poses: u64,
    pub exact_poses: u64,
    pub pieces: u64,
    pub pieces_flagged: u64,
}

pub struct Walker<'a> {
    pub job: &'a Job,
    pub field: Field,
    pub groups: Groups,
    pub opts: Opts,
    pub stats: Stats,
    pub undefined: std::collections::BTreeSet<u32>,
    pub plunge_unchecked: Vec<u32>,
    /// Deepest Z reached by a vertical feed move at an X Y (a bored hole): a rapid may go back down it.
    bored: std::collections::HashMap<(i64, i64), f64>,
}

struct Flags {
    stock: bool,
    fixtures: bool,
    plate_stock: bool,
    plate_fixtures: bool,
    table: bool,
    flute_stock: bool,
}

pub(crate) fn rect_gap(a: [f64; 4], b: [f64; 4]) -> f64 {
    let gx = (a[0] - b[2]).max(b[0] - a[2]);
    let gy = (a[1] - b[3]).max(b[1] - a[3]);
    if gx < 0.0 && gy < 0.0 {
        gx.max(gy)
    } else {
        gx.max(0.0).hypot(gy.max(0.0))
    }
}

pub(crate) fn combine(gxy: f64, gz: f64) -> f64 {
    if gxy < 0.0 && gz < 0.0 {
        gxy.max(gz)
    } else {
        gxy.max(0.0).hypot(gz.max(0.0))
    }
}

/// Signed distance from a point to an axis aligned rectangle, negative inside.
pub(crate) fn rect_sd(p: [f64; 2], r: [f64; 4]) -> f64 {
    let dx = (r[0] - p[0]).max(p[0] - r[2]);
    let dy = (r[1] - p[1]).max(p[1] - r[3]);
    if dx < 0.0 && dy < 0.0 {
        dx.max(dy)
    } else {
        dx.max(0.0).hypot(dy.max(0.0))
    }
}

impl<'a> Walker<'a> {
    pub fn new(job: &'a Job, opts: Opts) -> Walker<'a> {
        let s = job.stock;
        let field = Field::new([s[0], s[1], s[3], s[4]], s[5], opts.cell);
        Walker {
            job,
            field,
            groups: Groups::default(),
            opts,
            stats: Stats { poses: 0, exact_poses: 0, pieces: 0, pieces_flagged: 0 },
            undefined: Default::default(),
            plunge_unchecked: vec![],
            bored: Default::default(),
        }
    }

    /// Take out what earlier jobs cut, before this program starts. Nothing is checked on the way.
    pub fn cut_prior(&mut self) {
        let step = self.step();
        for p in &self.job.prior {
            for m in &p.moves {
                let d = (0..3).map(|k| (m[k + 4] - m[k]).powi(2)).sum::<f64>().sqrt();
                let n = (d / step).ceil().max(1.0) as usize;
                for i in 0..=n {
                    let t = i as f64 / n as f64;
                    let at = |k: usize| m[k] + t * (m[k + 4] - m[k]);
                    self.field.cut([at(0), at(1)], at(2), &p.cutter);
                }
            }
        }
    }

    pub fn step(&self) -> f64 {
        self.opts.cell * 0.5
    }

    /// Positional error of the sampled test: half a sample step, plus the cell (inside the queries).
    pub fn sampling_mm(&self) -> f64 {
        self.step() / 2.0
    }

    fn add(&mut self, spec: Spec, seg: &Seg, p: P, depth: f64) {
        self.groups.add(&spec, seg.mv as u64, Hit { line: seg.line, point: p, depth });
    }

    pub fn run(&mut self, segs: &[Seg], mut progress: impl FnMut(usize, usize)) {
        let n = segs.len();
        let mut last = 0usize;
        for (i, seg) in segs.iter().enumerate() {
            if i - last >= 20000 {
                last = i;
                progress(i, n);
            }
            self.segment(seg);
        }
        progress(n, n);
    }

    fn segment(&mut self, seg: &Seg) {
        let key = if seg.tool == 0 && self.job.tools.contains_key(&1) { 1 } else { seg.tool };
        let Some(Ok(tool)) = self.job.tools.get(&key) else {
            {
            self.undefined.insert(seg.tool);
                let spec = Spec { code: "tool_undefined", sev: Sev::Process, part: None, target: None, estimated: false, tool: seg.tool };
                self.groups.add(&spec, seg.mv as u64, Hit { line: seg.line, point: seg.to, depth: 0.0 });
            }
            return;
        };
        let tool = tool.clone();
        let (a, b) = (seg.from, seg.to);
        let len = ((b.x - a.x).powi(2) + (b.y - a.y).powi(2) + (b.z - a.z).powi(2)).sqrt();
        let step = self.step();
        let pieces = ((len / PIECE_MM).ceil() as usize).max(1);
        let lerp = |t: f64| P { x: a.x + (b.x - a.x) * t, y: a.y + (b.y - a.y) * t, z: a.z + (b.z - a.z) * t, a: a.a + (b.a - a.a) * t };
        let spot = ((a.x * 1e4).round() as i64, (a.y * 1e4).round() as i64);
        let vertical = a.x == b.x && a.y == b.y;
        // straight up out of the cut, or back down a hole that a vertical feed move already bored this deep
        let under = tool.cutter.undercut();
        let rising = under && b.z > a.z + 1e-6;
        let straight_up = seg.rapid && vertical && b.z >= a.z.min(self.bored.get(&spot).copied().unwrap_or(f64::INFINITY)) - 1e-6;
        // a vertical plunge with a shank no wider than the flute: the flute has removed the column above it
        let column = vertical && (b.z < a.z || straight_up) && tool.bodies.iter().all(|x| x.part != "shank" || matches!(x.shape, Shape::Cyl(rb) if rb <= tool.cutter.radius() + 1e-9));
        let mut first_pose = true;
        if !seg.rapid && b.z < a.z - 1e-9 {
            // the tip goes down into uncut material
            let run = (b.x - a.x).hypot(b.y - a.y);
            let drop = a.z - b.z;
            let h0 = self.field.max_disc([b.x, b.y], self.opts.cell, b.z + 1e-6);
            if h0 > b.z + 1e-6 {
                let sp = |code: &'static str| Spec { code, sev: Sev::Process, part: None, target: Some("stock"), estimated: false, tool: tool.number };
                let steep = drop > RAMP_SLOPE * run + ROUNDING;
                match (tool.center_cut, tool.max_plunge) {
                    // a tool that does not cut at its centre may only ramp in, not drop in
                    (Some(false), _) if !tool.cutter.pointed() => {
                        if steep {
                            self.groups.add(&sp("plunge_too_deep"), seg.mv as u64, Hit { line: seg.line, point: b, depth: h0 - b.z });
                        }
                    }
                    (_, Some(m)) if vertical && h0 - b.z > m => self.groups.add(&sp("plunge_too_deep"), seg.mv as u64, Hit { line: seg.line, point: b, depth: h0 - b.z - m }),
                    (_, Some(_)) => {}
                    (None, None) if steep && !tool.cutter.pointed() => self.plunge_unchecked.push(seg.line),
                    _ => {}
                }
            }
        }
        if !seg.rapid && vertical {
            let e = self.bored.entry(spot).or_insert(f64::INFINITY);
            *e = e.min(a.z).min(b.z);
        }
        for k in 0..pieces {
            let (t0, t1) = (k as f64 / pieces as f64, (k + 1) as f64 / pieces as f64);
            let (p0, p1) = (lerp(t0), lerp(t1));
            self.stats.pieces += 1;
            let flags = self.coarse(&tool, p0, p1, seg.rapid, straight_up);
            let any = flags.stock || flags.fixtures || flags.plate_stock || flags.plate_fixtures || flags.table || flags.flute_stock;
            if any {
                self.stats.pieces_flagged += 1;
            }
            if seg.rapid && !any && !rising {
                continue;
            }
            let plen = len / pieces as f64;
            let n = ((plen / step).ceil() as usize).max(1);
            for s in 0..=n {
                if s == 0 && !first_pose {
                    continue; // the piece start is the previous piece end
                }
                first_pose = false;
                let t = t0 + (t1 - t0) * s as f64 / n as f64;
                let p = lerp(t);
                self.stats.poses += 1;
                if any {
                    self.stats.exact_poses += 1;
                    self.pose(&tool, seg, p, &flags, straight_up, column);
                }
                if rising {
                    // a cutter that is wider at the bottom does not come up out of its own groove
                    let held = self.field.trapped([p.x, p.y], p.z, &tool.cutter);
                    if held > 0.0 {
                        self.add(Spec { code: "undercut_lift", sev: Sev::Collision, part: Some("flute"), target: Some("stock"), estimated: false, tool: tool.number }, seg, p, held);
                    }
                }
                if !seg.rapid {
                    // engagement deeper than the flute: stock above the flute top under the cutter
                    // (not in a column the flute has just cleared)
                    let lim = p.z + tool.cutter.flute;
                    let wide = if under { tool.cutter.top_radius() } else { tool.cutter.radius() };
                    let hm = self.field.max_disc([p.x, p.y], wide, lim + 1e-6);
                    if hm > lim + 1e-6 && !column {
                        self.add(Spec { code: "engagement_over_flute", sev: Sev::Process, part: Some("shank"), target: Some("stock"), estimated: false, tool: tool.number }, seg, p, hm - lim);
                    }
                    let touched = self.field.cut([p.x, p.y], p.z, &tool.cutter);
                    if touched && !seg.spindle {
                        self.add(Spec { code: "spindle_off_in_cut", sev: Sev::Process, part: None, target: Some("stock"), estimated: false, tool: tool.number }, seg, p, 0.0);
                    }
                }
            }
        }
    }

    fn coarse(&self, tool: &Tool, p0: P, p1: P, rapid: bool, straight_up: bool) -> Flags {
        let m = self.opts.margin;
        let inf = self.sampling_mm();
        let (x0, x1) = (p0.x.min(p1.x), p0.x.max(p1.x));
        let (y0, y1) = (p0.y.min(p1.y), p0.y.max(p1.y));
        let zmin = p0.z.min(p1.z);
        let zmax = p0.z.max(p1.z);
        let mut f = Flags { stock: false, fixtures: false, plate_stock: false, plate_fixtures: false, table: false, flute_stock: false };
        let gmax = self.field.global_max();
        let mut rmax = tool.cutter.radius();
        let mut ztop = tool.cutter.flute;
        for b in &tool.bodies {
            let (rx, ry0, ry1) = match b.shape {
                Shape::Cyl(r) => (r, -r, r),
                Shape::Rect { x0, x1, y0, y1 } => (x1.max(-x0), y0, y1),
            };
            rmax = rmax.max(rx).max(ry0.abs()).max(ry1.abs());
            ztop = ztop.max(b.z1);
            if gmax > zmin + b.z0 - m {
                let (bx0, bx1, by0, by1) = match b.shape {
                    Shape::Cyl(r) => (x0 - r, x1 + r, y0 - r, y1 + r),
                    Shape::Rect { x0: l, x1: r, y0: a, y1: c } => (x0 + l, x1 + r, y0 + a, y1 + c),
                };
                if self.field.max_rect([bx0 - inf, by0 - inf, bx1 + inf, by1 + inf], zmin + b.z0 - m) > zmin + b.z0 - m {
                    f.stock = true;
                }
            }
        }
        if rapid && !straight_up && gmax > zmin {
            let r = tool.cutter.radius() + inf;
            if self.field.max_rect([x0 - r, y0 - r, x1 + r, y1 + r], zmin) > zmin {
                f.flute_stock = true;
            }
        }
        if !self.job.fixtures.is_empty() {
            let area = [x0 - rmax - inf - m, y0 - rmax - inf - m, x1 + rmax + inf + m, y1 + rmax + inf + m];
            for fx in &self.job.fixtures {
                if fx[2] < zmax + ztop + m && fx[5] > zmin - m && rect_gap(area, [fx[0], fx[1], fx[3], fx[4]]) < 0.0 {
                    f.fixtures = true;
                    break;
                }
            }
        }
        if let Some(p) = &self.job.plate {
            let area = [x0 + p.x0 - inf, y0 + p.y0 - inf, x1 + p.x1 + inf, y1 + p.y1 + inf];
            if gmax > p.z0 - m && self.field.max_rect(area, p.z0 - m) > p.z0 - m {
                f.plate_stock = true;
            }
            for fx in &self.job.fixtures {
                if fx[5] > p.z0 - m && fx[2] < p.z1 + m && rect_gap(area, [fx[0], fx[1], fx[3], fx[4]]) < m {
                    f.plate_fixtures = true;
                    break;
                }
            }
        }
        // the flute is allowed down to the table inside the footprint; anything lower or a part of the
        // assembly below the table is exact-tested
        f.table = zmin < self.job.table_z + EPS;
        f
    }

    fn pose(&mut self, tool: &Tool, seg: &Seg, p: P, f: &Flags, straight_up: bool, column: bool) {
        let m = self.opts.margin;
        let inf = self.sampling_mm();
        let c = [p.x, p.y];
        let t = tool.number;
        let r = tool.cutter.radius();
        // flute vs remaining stock on a rapid
        if f.flute_stock {
            let d = self.field.flute_overlap(c, p.z, &tool.cutter, inf);
            if d > 0.0 {
                // an overlap inside the stated error (cell half diagonal + sampling) is not told apart from contact
                let sev = if d <= self.opts.cell * std::f64::consts::SQRT_2 / 2.0 + inf { Sev::Margin } else { Sev::Collision };
                self.add(Spec { code: "flute_stock_rapid", sev, part: Some("flute"), target: Some("stock"), estimated: false, tool: t }, seg, p, d);
            }
        }
        // parts above the flute against stock
        if f.stock {
            for b in &tool.bodies {
                if column && b.part == "shank" {
                    continue;
                }
                let zlow = p.z + b.z0;
                // the bearing rolls on the wood it follows, the neck may touch the slot it runs in
                let slack = if matches!(b.part, "bearing" | "neck") { 2.0 * (self.opts.cell + inf) } else { 0.0 };
                let m = if slack > 0.0 { 0.0 } else { m };
                let hmax = match b.shape {
                    Shape::Cyl(rb) if slack > 0.0 => self.field.max_disc(c, (rb - slack).max(0.0), zlow),
                    Shape::Cyl(rb) => self.field.max_disc(c, rb + inf, zlow - m),
                    Shape::Rect { x0, x1, y0, y1 } => self.field.max_rect([p.x + x0 - inf, p.y + y0 - inf, p.x + x1 + inf, p.y + y1 + inf], zlow - m),
                };
                if hmax > zlow {
                    let d = (hmax - zlow).min(b.z1 - b.z0);
                    self.add(Spec { code: &format!("{}_stock", b.part), sev: Sev::Collision, part: Some(b.part), target: Some("stock"), estimated: b.est, tool: t }, seg, p, d);
                } else if hmax > zlow - m {
                    self.add(Spec { code: &format!("{}_stock", b.part), sev: Sev::Margin, part: Some(b.part), target: Some("stock"), estimated: b.est, tool: t }, seg, p, hmax - (zlow - m));
                }
            }
        }
        // every part against fixtures
        if f.fixtures {
            for i in 0..self.job.fixtures.len() {
                let fx = self.job.fixtures[i];
                let name = format!("fixture {}", i + 1);
                let frect = [fx[0], fx[1], fx[3], fx[4]];
                let check = |me: &mut Self, part: &'static str, est: bool, gap: f64| {
                    let code = format!("{part}_fixture");
                    // `gap` carries the sampling inflation: a true overlap needs the gap to be negative without it
                    if gap + inf < -1e-6 {
                        me.add(Spec { code: &code, sev: Sev::Collision, part: Some(part), target: Some(&name), estimated: est, tool: t }, seg, p, -(gap + inf));
                    } else if gap < m {
                        me.add(Spec { code: &code, sev: Sev::Margin, part: Some(part), target: Some(&name), estimated: est, tool: t }, seg, p, m - gap);
                    }
                };
                let gz = |z0: f64, z1: f64| (p.z + z0 - fx[5]).max(fx[2] - (p.z + z1));
                let flute_gap = combine(rect_sd(c, frect) - r - inf, gz(0.0, tool.cutter.flute));
                check(self, "flute", false, flute_gap);
                for b in &tool.bodies {
                    let gxy = match b.shape {
                        Shape::Cyl(rb) => rect_sd(c, frect) - rb - inf,
                        Shape::Rect { x0, x1, y0, y1 } => rect_gap([p.x + x0 - inf, p.y + y0 - inf, p.x + x1 + inf, p.y + y1 + inf], frect),
                    };
                    let gap = combine(gxy, gz(b.z0, b.z1));
                    check(self, b.part, b.est, gap);
                }
            }
        }
        // Z plate: fixed height, follows X and Y
        if let Some(pl) = &self.job.plate {
            let rect = [p.x + pl.x0, p.y + pl.y0, p.x + pl.x1, p.y + pl.y1];
            if f.plate_stock {
                let hmax = self.field.max_rect([rect[0] - inf, rect[1] - inf, rect[2] + inf, rect[3] + inf], pl.z0 - m);
                if hmax > pl.z0 {
                    self.add(Spec { code: "z_plate_stock", sev: Sev::Collision, part: Some("z_plate"), target: Some("stock"), estimated: true, tool: t }, seg, p, (hmax - pl.z0).min(pl.z1 - pl.z0));
                } else if hmax > pl.z0 - m {
                    self.add(Spec { code: "z_plate_stock", sev: Sev::Margin, part: Some("z_plate"), target: Some("stock"), estimated: true, tool: t }, seg, p, hmax - (pl.z0 - m));
                }
            }
            if f.plate_fixtures {
                for i in 0..self.job.fixtures.len() {
                    let fx = self.job.fixtures[i];
                    let gz = (pl.z0 - fx[5]).max(fx[2] - pl.z1);
                    let gap = combine(rect_gap([rect[0] - inf, rect[1] - inf, rect[2] + inf, rect[3] + inf], [fx[0], fx[1], fx[3], fx[4]]), gz);
                    let name = format!("fixture {}", i + 1);
                    if gap < 0.0 {
                        self.add(Spec { code: "z_plate_fixture", sev: Sev::Collision, part: Some("z_plate"), target: Some(&name), estimated: true, tool: t }, seg, p, -gap);
                    } else if gap < m {
                        self.add(Spec { code: "z_plate_fixture", sev: Sev::Margin, part: Some("z_plate"), target: Some(&name), estimated: true, tool: t }, seg, p, m - gap);
                    }
                }
            }
        }
        // the table
        if f.table {
            let s = self.job.stock;
            let inside = p.x >= s[0] - r && p.x <= s[3] + r && p.y >= s[1] - r && p.y <= s[4] + r;
            let floor = if inside { self.job.table_z - self.job.allowance } else { self.job.table_z };
            // a through cut may enter the spoilboard under the stock down to the allowance
            let limit = if seg.rapid && !straight_up { self.job.table_z } else { floor };
            if p.z < limit - EPS {
                self.add(Spec { code: "flute_table", sev: Sev::Collision, part: Some("flute"), target: Some("table"), estimated: false, tool: t }, seg, p, limit - p.z);
            }
            for b in &tool.bodies {
                let low = p.z + b.z0;
                if low < self.job.table_z - EPS {
                    let code = format!("{}_table", b.part);
                    self.add(Spec { code: &code, sev: Sev::Collision, part: Some(b.part), target: Some("table"), estimated: b.est, tool: t }, seg, p, self.job.table_z - low);
                }
            }
        }
    }
}

#[allow(dead_code)]
fn _unused(_: &Body) {}
