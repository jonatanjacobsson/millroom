//! Exact outlines of the wooden track pieces, as closed loops of lines and arcs with the material on the left.
//!
//! Straights and curves start with their socket end centred on the origin heading +X; a curve turns towards +Y.
//! Sizes come from research/tracks/dimensions.json, built into the program. Only the pieces `track` cuts are here.
use crate::nc::{dist, P2};
use millroom_py::{value, Res};
use serde_json::Value;
use std::f64::consts::PI;

const TAU: f64 = 2.0 * PI;
const DIMENSIONS: &str = include_str!("../../../../research/tracks/dimensions.json");

#[derive(Clone, Debug)]
pub struct Dims {
    pub width: f64,
    pub groove_depth: f64,
    /// Distance of a groove's middle from the centre line of the track.
    pub groove_centre: f64,
    peg_head: f64,
    peg_neck_length: f64,
    peg_neck_width: f64,
    pub socket_head: f64,
    pub socket_throat: f64,
    /// From the end of the track to the middle of the round hole.
    pub socket_centre: f64,
    long: f64,
    medium: f64,
    short: f64,
    curve_angle: f64,
    curve_large: f64,
    plate_x: f64,
    plate_y: f64,
    fillet: f64,
}

pub fn dims() -> Res<Dims> {
    let raw: Value = millroom_py::loads(DIMENSIONS.as_bytes())?;
    let get = |group: &str, key: &str| match raw[group][key]["value"].as_f64() {
        Some(v) => Ok(v),
        None => value(format!("research/tracks/dimensions.json has no number for {group}.{key}")),
    };
    Ok(Dims {
        width: get("profile", "width")?,
        groove_depth: get("groove", "depth")?,
        groove_centre: (get("groove", "gap")? + get("groove", "width")?) / 2.0,
        peg_head: get("peg", "head_diameter")?,
        peg_neck_length: get("peg", "neck_length")?,
        peg_neck_width: get("peg", "neck_width")?,
        socket_head: get("socket", "head_diameter")?,
        socket_throat: get("socket", "throat_width")?,
        socket_centre: get("socket", "center_depth")?,
        long: get("straights", "long")?,
        medium: get("straights", "medium")?,
        short: get("straights", "short")?,
        curve_angle: get("curves", "angle")?.to_radians(),
        curve_large: get("curves", "large_inner_radius")?,
        plate_x: get("calibration", "plate_x")?,
        plate_y: get("calibration", "plate_y")?,
        fillet: get("design_changes", "fillet_radius")?,
    })
}

/// Centre, radius, start angle and signed sweep in radians; a positive sweep is counter-clockwise.
#[derive(Clone, Copy, Debug)]
pub struct Arc {
    pub c: P2,
    pub r: f64,
    pub a0: f64,
    pub sw: f64,
}

#[derive(Clone, Copy, Debug)]
pub struct Edge {
    pub p0: P2,
    pub p1: P2,
    pub arc: Option<Arc>,
}

impl Edge {
    pub fn line(p0: P2, p1: P2) -> Edge {
        Edge { p0, p1, arc: None }
    }

    pub fn arc(c: P2, r: f64, a0: f64, sw: f64) -> Edge {
        let at = |a: f64| (c.0 + r * a.cos(), c.1 + r * a.sin());
        Edge { p0: at(a0), p1: at(a0 + sw), arc: Some(Arc { c, r, a0, sw }) }
    }

    fn tangent(&self, end: bool) -> P2 {
        match self.arc {
            None => {
                let (dx, dy) = (self.p1.0 - self.p0.0, self.p1.1 - self.p0.1);
                let n = dx.hypot(dy);
                (dx / n, dy / n)
            }
            Some(Arc { a0, sw, .. }) => {
                let a = a0 + if end { sw } else { 0.0 };
                let s = sign(sw);
                (-s * a.sin(), s * a.cos())
            }
        }
    }

    pub fn length(&self) -> f64 {
        match self.arc {
            None => dist(self.p0, self.p1),
            Some(Arc { r, sw, .. }) => sw.abs() * r,
        }
    }

    /// Point at path length s from the start.
    pub fn point(&self, s: f64) -> P2 {
        match self.arc {
            None => {
                let t = s / self.length();
                (self.p0.0 + t * (self.p1.0 - self.p0.0), self.p0.1 + t * (self.p1.1 - self.p0.1))
            }
            Some(Arc { c, r, a0, sw }) => {
                let a = a0 + (s / r).copysign(sw);
                (c.0 + r * a.cos(), c.1 + r * a.sin())
            }
        }
    }

    /// The part between path lengths s0 and s1.
    pub fn sub(&self, s0: f64, s1: f64) -> Edge {
        match self.arc {
            None => Edge::line(self.point(s0), self.point(s1)),
            Some(Arc { c, r, a0, sw }) => {
                let s = sign(sw);
                Edge::arc(c, r, a0 + s * s0 / r, s * (s1 - s0) / r)
            }
        }
    }

    pub fn reversed(&self) -> Edge {
        match self.arc {
            None => Edge::line(self.p1, self.p0),
            Some(Arc { c, r, a0, sw }) => Edge::arc(c, r, a0 + sw, -sw),
        }
    }
}

fn sign(sw: f64) -> f64 {
    if sw > 0.0 { 1.0 } else { -1.0 }
}

/// Turned by `rot` about the origin, then moved.
pub fn rigid(edges: &[Edge], rot: f64, (tx, ty): P2) -> Vec<Edge> {
    let (ca, sa) = (rot.cos(), rot.sin());
    let f = |p: P2| (ca * p.0 - sa * p.1 + tx, sa * p.0 + ca * p.1 + ty);
    let moved = |e: &Edge| match e.arc {
        None => Edge::line(f(e.p0), f(e.p1)),
        Some(Arc { c, r, a0, sw }) => Edge::arc(f(c), r, a0 + rot, sw),
    };
    edges.iter().map(moved).collect()
}

/// Angle delta brought into (0, 2 pi) in the direction of the sign.
fn wrap(delta: f64, positive: bool) -> f64 {
    if positive { delta.rem_euclid(TAU) } else { -(-delta).rem_euclid(TAU) }
}

/// Smallest and largest x and y: (x0, y0, x1, y1).
pub fn bbox(edges: &[Edge]) -> (f64, f64, f64, f64) {
    let mut b = (f64::MAX, f64::MAX, f64::MIN, f64::MIN);
    let mut add = |p: P2| b = (b.0.min(p.0), b.1.min(p.1), b.2.max(p.0), b.3.max(p.1));
    for e in edges {
        add(e.p0);
        add(e.p1);
        let Some(Arc { c, r, a0, sw }) = e.arc else { continue };
        // an arc reaches furthest where it passes a whole quarter turn
        for k in -4..9 {
            let a = k as f64 * PI / 2.0;
            if (0.0..=1.0).contains(&((a - a0) / sw)) {
                add((c.0 + r * a.cos(), c.1 + r * a.sin()));
            }
        }
    }
    b
}

#[derive(Clone, Copy)]
enum End {
    Peg,
    Socket,
}

/// One end of a piece, with the middle of its end face at `at` and pointing along `heading`.
/// h is half the width there. Runs counter-clockwise.
fn end(kind: End, d: &Dims, h: f64, at: P2, heading: f64) -> Vec<Edge> {
    // half the width of the neck or opening, the round head, and x where the two meet
    let (half, xc, r, xj, a, sweep) = match kind {
        End::Peg => {
            let (r, half) = (d.peg_head / 2.0, d.peg_neck_width / 2.0);
            let xc = d.peg_neck_length + r;
            let reach = (r * r - half * half).sqrt();
            let a = (-half).atan2(-reach);
            (half, xc, r, xc - reach, a, -2.0 * a)
        }
        End::Socket => {
            let (r, half) = (d.socket_head / 2.0, d.socket_throat / 2.0);
            let xc = -d.socket_centre;
            let xj = xc + (r * r - half * half).sqrt();
            let a = (-half).atan2(xj - xc);
            (half, xc, r, xj, a, -(TAU + 2.0 * a))
        }
    };
    let edges = [
        Edge::line((0.0, -h), (0.0, -half)),
        Edge::line((0.0, -half), (xj, -half)),
        Edge::arc((xc, 0.0), r, a, sweep),
        Edge::line((xj, half), (0.0, half)),
        Edge::line((0.0, half), (0.0, h)),
    ];
    rigid(&edges, heading, at)
}

fn straight(d: &Dims, length: f64, h: f64) -> Vec<Edge> {
    let mut e = vec![Edge::line((0.0, -h), (length, -h))];
    e.extend(end(End::Peg, d, h, (length, 0.0), 0.0));
    e.push(Edge::line((length, h), (0.0, h)));
    e.extend(end(End::Socket, d, h, (0.0, 0.0), PI));
    e
}

fn curve(d: &Dims, inner_radius: f64) -> Vec<Edge> {
    let (h, th) = (d.width / 2.0, d.curve_angle);
    let rc = inner_radius + h;
    let c = (0.0, rc);
    let a = -PI / 2.0 + th;
    let mut e = vec![Edge::arc(c, rc + h, -PI / 2.0, th)];
    e.extend(end(End::Peg, d, h, (c.0 + rc * a.cos(), c.1 + rc * a.sin()), th));
    e.push(Edge::arc(c, rc - h, a, -th));
    e.extend(end(End::Socket, d, h, (0.0, 0.0), PI));
    e
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Piece {
    /// Calibration plate: a square body with the peg on the +X face and the socket on the -X face.
    Calib,
    Long,
    Medium,
    Short,
    CurveLarge,
}

impl Piece {
    pub fn name(self) -> &'static str {
        match self {
            Piece::Calib => "calib",
            Piece::Long => "long",
            Piece::Medium => "medium",
            Piece::Short => "short",
            Piece::CurveLarge => "curve_large",
        }
    }

    pub fn edges(self, d: &Dims) -> Res<Vec<Edge>> {
        let h = d.width / 2.0;
        let e = match self {
            Piece::Calib => straight(d, d.plate_x, d.plate_y / 2.0),
            Piece::Long => straight(d, d.long, h),
            Piece::Medium => straight(d, d.medium, h),
            Piece::Short => straight(d, d.short, h),
            Piece::CurveLarge => curve(d, d.curve_large),
        };
        finish(&e, d.fillet)
    }

    /// The middle of its two grooves, moved by `off`. The second one runs backwards.
    pub fn grooves(self, d: &Dims, off: P2) -> [Edge; 2] {
        let gc = d.groove_centre;
        let length = match self {
            Piece::Calib => d.plate_x,
            Piece::Long => d.long,
            Piece::Medium => d.medium,
            Piece::Short => d.short,
            Piece::CurveLarge => {
                let rc = d.curve_large + d.width / 2.0;
                let c = (0.0 + off.0, rc + off.1);
                let arc = |r| Edge::arc(c, r, -PI / 2.0, d.curve_angle);
                return [arc(rc - gc), arc(rc + gc).reversed()];
            }
        };
        let (x0, x1, y) = (0.0 + off.0, length + off.0, 0.0 + off.1);
        [Edge::line((x0, y + gc), (x1, y + gc)), Edge::line((x1, y - gc), (x0, y - gc))]
    }
}

/// A line by point and direction, or a circle.
enum Curve {
    Line(P2, P2),
    Circle(P2, f64),
}

/// Curve parallel to e on its right side at distance r.
fn offset_curve(e: &Edge, r: f64) -> Curve {
    match e.arc {
        None => {
            let t = e.tangent(false);
            Curve::Line((e.p0.0 + r * t.1, e.p0.1 + r * -t.0), t)
        }
        Some(a) => Curve::Circle(a.c, a.r + sign(a.sw) * r),
    }
}

/// Two arcs never meet in a concave corner of a track piece, so that case is not worked out.
fn intersect(a: Curve, b: Curve) -> Vec<P2> {
    match (a, b) {
        (Curve::Line(p, t), Curve::Line(q, u)) => {
            let den = t.0 * u.1 - t.1 * u.0;
            if den.abs() < 1e-12 {
                return vec![];
            }
            let s = ((q.0 - p.0) * u.1 - (q.1 - p.1) * u.0) / den;
            vec![(p.0 + s * t.0, p.1 + s * t.1)]
        }
        (Curve::Line(p, t), Curve::Circle(c, r)) | (Curve::Circle(c, r), Curve::Line(p, t)) => {
            let (fx, fy) = (p.0 - c.0, p.1 - c.1);
            let along = fx * t.0 + fy * t.1;
            let disc = along * along - (fx * fx + fy * fy - r * r);
            if disc < 0.0 {
                return vec![];
            }
            let sq = disc.sqrt();
            [-along - sq, -along + sq].map(|s| (p.0 + s * t.0, p.1 + s * t.1)).to_vec()
        }
        (Curve::Circle(..), Curve::Circle(..)) => vec![],
    }
}

/// Signed turning angle at the vertex between two edges, left is positive.
fn turn(e1: &Edge, e2: &Edge) -> f64 {
    let (t, u) = (e1.tangent(true), e2.tangent(false));
    (t.0 * u.1 - t.1 * u.0).atan2(t.0 * u.0 + t.1 * u.1)
}

/// The point of e closest to c.
fn foot(e: &Edge, c: P2) -> P2 {
    match e.arc {
        None => {
            let t = e.tangent(false);
            let s = (c.0 - e.p0.0) * t.0 + (c.1 - e.p0.1) * t.1;
            (e.p0.0 + s * t.0, e.p0.1 + s * t.1)
        }
        Some(a) => {
            let (dx, dy) = (c.0 - a.c.0, c.1 - a.c.1);
            let n = dx.hypot(dy);
            (a.c.0 + a.r * dx / n, a.c.1 + a.r * dy / n)
        }
    }
}

fn angle(c: P2, p: P2) -> f64 {
    (p.1 - c.1).atan2(p.0 - c.0)
}

/// Round every concave corner with radius r: a round cutter cannot cut a sharper inside corner, so the outline
/// is changed to what the cutter leaves.
fn finish(edges: &[Edge], r: f64) -> Res<Vec<Edge>> {
    let n = edges.len();
    // by corner, after edge i: where edge i now stops, where the next one starts, and the fillet between
    let mut fillets: Vec<Option<(P2, P2, Edge)>> = vec![None; n];
    for i in 0..n {
        let (e1, e2) = (&edges[i], &edges[(i + 1) % n]);
        let v = e1.p1;
        if dist(v, e2.p0) > 1e-7 {
            return value(format!("outline is open at edge {i}: {v:?} {:?}", e2.p0));
        }
        if turn(e1, e2) > -1e-6 {
            continue; // smooth or convex
        }
        let near = |a: &P2, b: &P2| dist(*a, v).total_cmp(&dist(*b, v));
        let Some(c) = intersect(offset_curve(e1, r), offset_curve(e2, r)).into_iter().min_by(near) else {
            return value(format!("no fillet at {v:?}"));
        };
        let (t1, t2) = (foot(e1, c), foot(e2, c));
        let (a1, a2) = (angle(c, t1), angle(c, t2));
        fillets[i] = Some((t1, t2, Edge::arc(c, r, a1, wrap(a2 - a1, false))));
    }
    let mut out = vec![];
    for (i, e) in edges.iter().enumerate() {
        let start = fillets[(i + n - 1) % n].map_or(e.p0, |f| f.1);
        let stop = fillets[i].map_or(e.p1, |f| f.0);
        let cut = match e.arc {
            None => Edge::line(start, stop),
            Some(_) if start == e.p0 && stop == e.p1 => *e,
            Some(a) => {
                let a0 = if start == e.p0 { a.a0 } else { angle(a.c, start) };
                let a1 = if stop == e.p1 { a.a0 + a.sw } else { angle(a.c, stop) };
                Edge::arc(a.c, a.r, a0, wrap(a1 - a0, a.sw > 0.0))
            }
        };
        if cut.length() > 1e-9 {
            out.push(cut);
        }
        out.extend(fillets[i].map(|f| f.2));
    }
    Ok(out)
}

/// Cutter centre path at distance r on the air side (right) of a closed outline. Convex corners get an arc of
/// radius r, rounded concave corners of radius r collapse to a point.
pub fn offset_loop(edges: &[Edge], r: f64) -> Res<Vec<Edge>> {
    let mut paths = vec![]; // with the corner of the outline that ends each
    for e in edges {
        let o = match e.arc {
            None => {
                let t = e.tangent(false);
                let (nx, ny) = (t.1 * r, -t.0 * r);
                Edge::line((e.p0.0 + nx, e.p0.1 + ny), (e.p1.0 + nx, e.p1.1 + ny))
            }
            Some(a) => {
                let rr = a.r + sign(a.sw) * r;
                if rr < 1e-7 {
                    continue; // a fillet of exactly the cutter radius: the path passes through its centre
                }
                Edge::arc(a.c, rr, a.a0, a.sw)
            }
        };
        paths.push((o, e.p1));
    }
    let mut out = vec![];
    for (i, (p, v)) in paths.iter().enumerate() {
        out.push(*p);
        let q = paths[(i + 1) % paths.len()].0;
        let gap = dist(p.p1, q.p0);
        if gap > 1e-6 {
            let a0 = angle(*v, p.p1);
            let sw = wrap(angle(*v, q.p0) - a0, true);
            if (dist(p.p1, *v) - r).abs() > 1e-6 || sw > PI + 1e-6 {
                return value(format!("unexpected corner at {v:?}: gap {gap}"));
            }
            out.push(Edge::arc(*v, r, a0, sw));
        }
    }
    Ok(out)
}
