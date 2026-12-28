//! Request parsing. Ports `segments()`, `_tool()` and `planar_sweeps()` from scripts/cad_stock.py.
//! The request is deserialized straight into small typed structs (a million-move report would
//! need hundreds of MB as a generic JSON tree). All untrusted values are validated here before any
//! engine runs.
use millroom_geom::{BoxStock, Cutter, RoundStock, Segment, Tip, V3};
use serde::de::{Deserializer, IgnoredAny, MapAccess, SeqAccess, Visitor};
use serde::Deserialize;
use std::collections::HashMap;

pub const MAX_MOVES: usize = 20_000_000;

/// One JSON value reduced to what the port needs: absent, null, a number, or the truthiness of
/// anything else.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Slot {
    #[default]
    Missing,
    Null,
    Num(f64),
    Flag(bool),
}

impl Slot {
    pub fn finite(self) -> Option<f64> {
        match self {
            Slot::Num(v) if v.is_finite() => Some(v),
            _ => None,
        }
    }
    pub fn present(self) -> bool {
        self != Slot::Missing
    }
    pub fn truthy(self) -> bool {
        match self {
            Slot::Num(v) => v != 0.0,
            Slot::Flag(b) => b,
            _ => false,
        }
    }
    fn none_or_null(self) -> bool {
        matches!(self, Slot::Missing | Slot::Null)
    }
}

struct SlotVisitor;

impl<'de> Visitor<'de> for SlotVisitor {
    type Value = Slot;
    fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        f.write_str("any JSON value")
    }
    fn visit_bool<E>(self, v: bool) -> Result<Slot, E> {
        Ok(Slot::Flag(v))
    }
    fn visit_i64<E>(self, v: i64) -> Result<Slot, E> {
        Ok(Slot::Num(v as f64))
    }
    fn visit_u64<E>(self, v: u64) -> Result<Slot, E> {
        Ok(Slot::Num(v as f64))
    }
    fn visit_f64<E>(self, v: f64) -> Result<Slot, E> {
        Ok(Slot::Num(v))
    }
    fn visit_str<E>(self, v: &str) -> Result<Slot, E> {
        Ok(Slot::Flag(!v.is_empty()))
    }
    fn visit_unit<E>(self) -> Result<Slot, E> {
        Ok(Slot::Null)
    }
    fn visit_none<E>(self) -> Result<Slot, E> {
        Ok(Slot::Null)
    }
    fn visit_some<D: Deserializer<'de>>(self, d: D) -> Result<Slot, D::Error> {
        d.deserialize_any(SlotVisitor)
    }
    fn visit_seq<A: SeqAccess<'de>>(self, mut a: A) -> Result<Slot, A::Error> {
        let mut any = false;
        while a.next_element::<IgnoredAny>()?.is_some() {
            any = true;
        }
        Ok(Slot::Flag(any))
    }
    fn visit_map<A: MapAccess<'de>>(self, mut a: A) -> Result<Slot, A::Error> {
        let mut any = false;
        while a.next_entry::<IgnoredAny, IgnoredAny>()?.is_some() {
            any = true;
        }
        Ok(Slot::Flag(any))
    }
}

impl<'de> Deserialize<'de> for Slot {
    fn deserialize<D: Deserializer<'de>>(d: D) -> Result<Slot, D::Error> {
        d.deserialize_any(SlotVisitor)
    }
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub struct EndIn {
    #[serde(rename = "X")]
    pub x: Slot,
    #[serde(rename = "Y")]
    pub y: Slot,
    #[serde(rename = "Z")]
    pub z: Slot,
    #[serde(rename = "A")]
    pub a: Slot,
}

#[derive(Deserialize, Default, Clone, Copy)]
#[serde(default)]
pub struct PointIn {
    #[serde(rename = "X")]
    pub x: Slot,
    #[serde(rename = "Y")]
    pub y: Slot,
    #[serde(rename = "Z")]
    pub z: Slot,
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct ArcIn {
    pub plane: Option<String>,
    pub r: Slot,
    pub i: Slot,
    pub j: Slot,
    pub radius: Slot,
    pub sweep_deg: Slot,
}

impl ArcIn {
    fn nonempty(&self) -> bool {
        self.plane.is_some()
            || [self.r, self.i, self.j, self.radius, self.sweep_deg]
                .iter()
                .any(|s| s.present())
    }
}

#[derive(Deserialize, Default, Clone)]
#[serde(default)]
pub struct MoveIn {
    pub line: Slot,
    pub rapid: Slot,
    pub diameter: Slot,
    /// Cutter number from `job.tools`.
    pub tool: Slot,
    pub end: EndIn,
    pub path: Option<Vec<PointIn>>,
    pub arc: Option<ArcIn>,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct ToolIn {
    pub diameter: Slot,
    pub flute: Slot,
    pub stickout: Slot,
}

/// One entry of `job.tools`, see rust/CARVE.md.
#[derive(Deserialize, Default)]
#[serde(default)]
pub struct CutterIn {
    pub number: Slot,
    pub sku: Slot,
    pub tip: Option<String>,
    /// Outline [radius, height] from the tip up, for the tip "profile".
    pub profile: Option<Vec<[f64; 2]>>,
    pub diameter: Slot,
    pub tip_radius: Slot,
    pub corner_radius: Slot,
    pub angle_deg: Slot,
    pub flute: Slot,
    pub shank: Slot,
    pub length: Slot,
    pub stickout: Slot,
}

#[derive(Deserialize, Default)]
#[serde(default)]
pub struct JobIn {
    pub stock: Option<Vec<Slot>>,
    pub section: Option<serde_json::Value>,
    pub tool: Option<ToolIn>,
    pub tools: Option<Vec<CutterIn>>,
}

#[derive(Deserialize)]
pub struct Request {
    pub job: JobIn,
    pub moves: Vec<MoveIn>,
    #[serde(default)]
    pub rotary: Slot,
    #[serde(default, rename = "planarTolerance")]
    pub planar_tolerance: Slot,
    #[serde(default, rename = "gridMm")]
    pub grid_mm: Slot,
}

pub fn parse(text: &str) -> Result<Request, String> {
    let req: Request = serde_json::from_str(text).map_err(|e| format!("malformed request: {e}"))?;
    if req.moves.len() > MAX_MOVES {
        return Err("too many moves".into());
    }
    Ok(req)
}

#[derive(Clone, Copy, Debug)]
pub struct Tool {
    pub diameter: f64,
    pub radius: f64,
    pub flute: f64,
}

/// `_tool(job)`: unusable values fall back to 6 mm and 30 mm as in Python.
pub fn tool(job: &JobIn) -> Tool {
    let t = job.tool.as_ref();
    let d = t
        .and_then(|t| t.diameter.finite())
        .filter(|d| *d > 0.0)
        .unwrap_or(6.0);
    let flute = t
        .and_then(|t| t.flute.finite())
        .or_else(|| t.and_then(|t| t.stickout.finite()))
        .filter(|f| *f > 0.0)
        .unwrap_or(30.0);
    Tool {
        diameter: d,
        radius: d / 2.0,
        flute,
    }
}

pub fn stock_array(job: &JobIn) -> Result<[f64; 6], String> {
    let arr = job
        .stock
        .as_ref()
        .filter(|a| a.len() == 6)
        .ok_or("job.stock must be six numbers")?;
    let mut out = [0.0; 6];
    for (o, v) in out.iter_mut().zip(arr) {
        *o = v.finite().ok_or("job.stock must be six finite numbers")?;
    }
    Ok(out)
}

pub fn box_stock(s: &[f64; 6]) -> Result<BoxStock, String> {
    if !(s[3] > s[0] && s[4] > s[1] && s[5] > s[2]) {
        return Err("job.stock must have positive size".into());
    }
    Ok(BoxStock {
        min: [s[0], s[1], s[2]],
        max: [s[3], s[4], s[5]],
    })
}

pub fn round_stock(s: &[f64; 6], section: Option<&serde_json::Value>) -> Result<RoundStock, String> {
    if !(s[3] > s[0] && s[4] > 0.0) {
        return Err("rotary job.stock needs x1 > x0 and a positive radius".into());
    }
    Ok(RoundStock {
        x0: s[0],
        x1: s[3],
        radius: s[4],
        section: millroom_geom::Section::read(section, s[4])?,
    })
}

/// The cutters of a request, with the flat endmills that moves without a tool number need.
pub struct Table {
    pub cutters: Vec<Cutter>,
    /// Shank radius per cutter, 0 where the shank is not modelled.
    pub shank: Vec<f64>,
    by_number: HashMap<i64, u16>,
    flats: HashMap<u64, u16>,
    flat_flute: f64,
    pub notes: Vec<String>,
}

fn number(slot: Slot, tool: &str, field: &str) -> Result<Option<f64>, String> {
    match slot {
        Slot::Missing | Slot::Null => Ok(None),
        Slot::Num(v) if v.is_finite() && (0.0..=1e6).contains(&v) => Ok(Some(v)),
        _ => Err(format!(
            "{tool}: {field} must be null or a number between 0 and 1000000"
        )),
    }
}

/// Validate one catalog entry. Every field is checked, an unusable one is an error.
fn cutter(def: &CutterIn) -> Result<(i64, Cutter, f64, Vec<String>), String> {
    let n = match def.number {
        Slot::Num(v) if v.is_finite() && v.fract() == 0.0 && v.abs() <= 1e9 => v as i64,
        _ => return Err("job.tools: every tool needs an integer number".into()),
    };
    let t = format!("tool T{n}");
    let diameter = number(def.diameter, &t, "diameter")?
        .filter(|d| *d > 0.0)
        .ok_or(format!("{t}: diameter must be a positive number"))?;
    let flute = number(def.flute, &t, "flute")?
        .filter(|f| *f > 0.0)
        .ok_or(format!("{t}: flute must be a positive number"))?;
    let tip_radius = number(def.tip_radius, &t, "tip_radius")?;
    let corner = number(def.corner_radius, &t, "corner_radius")?;
    let angle = number(def.angle_deg, &t, "angle_deg")?;
    let shank = number(def.shank, &t, "shank")?;
    let length = number(def.length, &t, "length")?;
    let stick = number(def.stickout, &t, "stickout")?;
    if matches!(def.sku, Slot::Num(v) if !v.is_finite()) {
        return Err(format!("{t}: sku is not usable"));
    }
    let r = diameter / 2.0;
    let mut notes = Vec::new();
    let tip = match def.tip.as_deref() {
        Some("flat") => Tip::Flat,
        Some("ball") => {
            if tip_radius.is_some_and(|v| (v - r).abs() > 1e-6) {
                return Err(format!("{t}: a ball tip_radius must be half the diameter"));
            }
            Tip::Ball
        }
        Some("bull") => {
            let c = corner.filter(|c| *c > 0.0 && *c <= r).ok_or(format!(
                "{t}: a bull nose needs 0 < corner_radius <= diameter / 2"
            ))?;
            Tip::Bull(c)
        }
        Some("tapered_ball") => {
            let tr = tip_radius.filter(|v| *v > 0.0 && *v < r).ok_or(format!(
                "{t}: a tapered ball needs 0 < tip_radius < diameter / 2"
            ))?;
            let a = angle
                .filter(|a| *a > 0.0 && *a < 90.0)
                .ok_or(format!("{t}: a tapered ball needs 0 < angle_deg < 90"))?;
            Tip::TaperedBall {
                tip_radius: tr,
                angle: a,
            }
        }
        Some("vee") => {
            let a = angle
                .filter(|a| *a > 0.0 && *a < 90.0)
                .ok_or(format!("{t}: a vee needs 0 < angle_deg < 90"))?;
            let tr = tip_radius.unwrap_or(0.0);
            if tr >= r {
                return Err(format!("{t}: a vee tip_radius must be below diameter / 2"));
            }
            Tip::Vee {
                tip_radius: tr,
                angle: a,
            }
        }
        Some("profile") => {
            let points = def.profile.as_deref().ok_or(format!("{t}: a profile tip needs profile"))?;
            millroom_geom::outline(points, diameter, flute).map_err(|e| format!("{t}: {e}"))?
        }
        _ => {
            return Err(format!(
                "{t}: tip must be flat, ball, bull, tapered_ball, vee or profile"
            ))
        }
    };
    let c = Cutter {
        tip,
        diameter,
        flute,
    };
    let rise = c.height(r).unwrap_or(f64::INFINITY);
    if rise > flute + 1e-9 {
        return Err(format!(
            "{t}: the flute {flute} mm is shorter than the tip, which rises {rise:.3} mm to the full diameter"
        ));
    }
    if stick.is_some_and(|s| s < flute) {
        return Err(format!("{t}: stickout is shorter than the flute"));
    }
    if length.is_some_and(|l| l < flute) || length.zip(stick).is_some_and(|(l, s)| l < s) {
        return Err(format!("{t}: length is shorter than the flute or stickout"));
    }
    if matches!(tip, Tip::TaperedBall { .. } | Tip::Vee { .. }) {
        notes.push(format!(
            "T{n}: angle_deg is taken as the angle per side from the axis; the catalog does not say, and if it is the included angle the cone is half as wide."
        ));
    }
    let shank_r = match shank {
        Some(d) if d > 0.0 => d / 2.0,
        Some(_) => return Err(format!("{t}: shank must be a positive diameter or null")),
        None => {
            notes.push(format!(
                "T{n}: no shank diameter; the shank above the flute is taken as the cutting diameter."
            ));
            r
        }
    };
    Ok((n, c, shank_r, notes))
}

/// What a board seen from above looks like after a cutter with its own profile. The grid engine takes
/// convex cutters, so such a cutter becomes several: together they are the same solid. An undercut
/// cannot be seen from above; what opens the board there is the narrowest part of the cutter above it.
pub fn expand(segs: Vec<Segment>, ids: Vec<u16>, table: &mut Table, top: f64) -> Result<(Vec<Segment>, Vec<u16>), String> {
    if !table.cutters.iter().any(|c| matches!(c.tip, Tip::Profile(_))) {
        return Ok((segs, ids));
    }
    // per cutter: (height above the tip, cutter id), and the ids for straight down moves of an undercut one
    let mut parts: Vec<Vec<(f64, u16)>> = Vec::new();
    let mut heads: Vec<Option<u16>> = Vec::new();
    let mut under = false;
    for i in 0..table.cutters.len() {
        let c = table.cutters[i];
        if !matches!(c.tip, Tip::Profile(_)) {
            parts.push(vec![(0.0, i as u16)]);
            heads.push(None);
            continue;
        }
        let mut add = |c: Cutter, shank: f64| -> Result<u16, String> {
            if table.cutters.len() >= u16::MAX as usize {
                return Err("too many different cutters".into());
            }
            table.cutters.push(c);
            table.shank.push(shank);
            Ok(table.cutters.len() as u16 - 1)
        };
        if c.undercut() {
            under = true;
            let low = segs.iter().zip(&ids).filter(|(s, id)| **id == i as u16 && !s.rapid).map(|(s, _)| s.from[2].min(s.to[2])).fold(top, f64::min);
            let flat = |r: f64| Cutter { tip: Tip::Flat, diameter: 2.0 * r, flute: c.flute };
            let neck = add(flat(c.neck(0.0, top - low).max(1e-3)), 0.0)?;
            heads.push(Some(add(flat(c.radius()), 0.0)?));
            parts.push(vec![(0.0, neck)]);
        } else {
            let mut own = Vec::new();
            for (z, piece) in c.pieces() {
                own.push((z, add(piece, 0.0)?));
            }
            parts.push(own);
            heads.push(None);
        }
        // no move uses it any more; the engine still looks through its table
        table.cutters[i].tip = Tip::Flat;
    }
    if under {
        table.notes.push("The cutter is wider at the bottom than above. The picture shows the opening in the board, not the wider space under the surface.".into());
    }
    let count: usize = ids.iter().map(|i| parts[*i as usize].len()).sum();
    if count > 4 * MAX_MOVES {
        return Err("too many moves for a cutter with this profile".into());
    }
    let (mut out, mut to) = (Vec::with_capacity(count), Vec::with_capacity(count));
    for (s, id) in segs.iter().zip(&ids) {
        let i = *id as usize;
        let straight = s.from[0] == s.to[0] && s.from[1] == s.to[1];
        let own = match heads[i] {
            Some(h) if straight => vec![(0.0, h)],
            _ => parts[i].clone(),
        };
        for (z, k) in own {
            let mut s = *s;
            s.from[2] += z;
            s.to[2] += z;
            s.radius = table.cutters[k as usize].radius();
            out.push(s);
            to.push(k);
        }
    }
    Ok((out, to))
}

impl Table {
    pub fn new(job: &JobIn, tool: &Tool) -> Result<Table, String> {
        let mut t = Table {
            cutters: Vec::new(),
            shank: Vec::new(),
            by_number: HashMap::new(),
            flats: HashMap::new(),
            flat_flute: tool.flute,
            notes: Vec::new(),
        };
        for def in job.tools.as_deref().unwrap_or_default() {
            let (n, c, shank, notes) = cutter(def)?;
            if t.cutters.len() >= u16::MAX as usize - 1 {
                return Err("job.tools has too many tools".into());
            }
            if t.by_number.insert(n, t.cutters.len() as u16).is_some() {
                return Err(format!("job.tools: tool T{n} is listed twice"));
            }
            t.cutters.push(c);
            t.shank.push(shank);
            t.notes.extend(notes);
        }
        Ok(t)
    }

    fn flat(&mut self, diameter: f64) -> Result<u16, String> {
        if let Some(i) = self.flats.get(&diameter.to_bits()) {
            return Ok(*i);
        }
        if self.cutters.len() >= u16::MAX as usize {
            return Err("too many different cutters".into());
        }
        let i = self.cutters.len() as u16;
        self.cutters.push(Cutter {
            tip: Tip::Flat,
            diameter,
            flute: self.flat_flute,
        });
        self.shank.push(0.0);
        self.flats.insert(diameter.to_bits(), i);
        Ok(i)
    }

    /// Cutter for a move: its tool number, else today's flat endmill of the move's diameter.
    fn pick(&mut self, line: Slot, tool: Slot, diameter: f64, given: bool) -> Result<u16, String> {
        match tool {
            Slot::Missing | Slot::Null => self.flat(diameter),
            Slot::Num(v) if v.is_finite() && v.fract() == 0.0 && v.abs() <= 1e9 => {
                let n = v as i64;
                let at = match line {
                    Slot::Num(l) if l >= 0.0 => format!("line {}: ", l as u64),
                    _ => String::new(),
                };
                let i = *self
                    .by_number
                    .get(&n)
                    .ok_or(format!("{at}tool T{n} is not in job.tools"))?;
                let c = &self.cutters[i as usize];
                if given && (c.diameter - diameter).abs() > 1e-9 {
                    return Err(format!(
                        "{at}move diameter {diameter} disagrees with tool T{n} ({} mm)",
                        c.diameter
                    ));
                }
                Ok(i)
            }
            _ => Err("move tool must be a whole tool number".into()),
        }
    }
}

fn point(p: &PointIn) -> Option<V3> {
    Some([p.x.finite()?, p.y.finite()?, p.z.finite()?])
}

/// Port of `segments(report)`. Moves without finite XYZ restart the chain.
pub fn segments(moves: &[MoveIn], tool: &Tool) -> Result<Vec<Segment>, String> {
    Ok(segments_with(moves, tool, None)?.0)
}

/// `segments`, and with a cutter table the cutter index of every segment (a segment's radius is
/// then its cutter's radius).
pub fn segments_with(
    moves: &[MoveIn],
    tool: &Tool,
    mut table: Option<&mut Table>,
) -> Result<(Vec<Segment>, Vec<u16>), String> {
    let mut out = Vec::with_capacity(moves.len());
    let mut ids = Vec::new();
    let mut previous: Option<V3> = None;
    let mut angle = 0.0;
    for mv in moves {
        let end = &mv.end;
        let nxt = match (end.x.finite(), end.y.finite(), end.z.finite()) {
            (Some(x), Some(y), Some(z)) => [x, y, z],
            _ => {
                previous = None;
                continue;
            }
        };
        let single;
        let points: Vec<V3> = match mv.path.as_deref() {
            Some(path) if !path.is_empty() => {
                let pts: Option<Vec<V3>> = path.iter().map(point).collect();
                match pts {
                    Some(p) => p,
                    None => {
                        previous = None;
                        continue;
                    }
                }
            }
            _ => {
                single = [nxt];
                single.to_vec()
            }
        };
        let diameter = match mv.diameter {
            Slot::Missing | Slot::Null => tool.diameter,
            Slot::Num(0.0) => tool.diameter,
            Slot::Num(d) if d.is_finite() && d > 0.0 => d,
            _ => return Err("move diameter must be a positive number".into()),
        };
        let end_a = end.a.finite().unwrap_or(0.0);
        let (diameter, id) = match table.as_deref_mut() {
            Some(t) => {
                let given = !matches!(mv.diameter, Slot::Missing | Slot::Null | Slot::Num(0.0));
                let id = t.pick(mv.line, mv.tool, diameter, given)?;
                (t.cutters[id as usize].diameter, id)
            }
            None => (diameter, 0),
        };
        if let Some(mut start) = previous {
            let mut a0 = angle;
            let rapid = mv.rapid.truthy();
            let line = match mv.line {
                Slot::Num(n) if n >= 0.0 => n as u64,
                _ => 0,
            };
            for to in points {
                out.push(Segment {
                    line,
                    rapid,
                    from: start,
                    to,
                    a0,
                    a1: end_a,
                    radius: diameter / 2.0,
                });
                if table.is_some() {
                    ids.push(id);
                }
                start = to;
                a0 = end_a;
            }
        }
        angle = end_a;
        previous = Some(nxt);
    }
    Ok((out, ids))
}

/// An exact planar sweep: a capsule, annulus or annulus sector at a floor height.
#[derive(Clone, Copy, Debug)]
pub struct Sweep {
    pub x: f64,
    pub y: f64,
    pub floor: f64,
    pub dx: f64,
    pub dy: f64,
    pub ring: f64,
    /// Start degrees and span degrees of a partial arc.
    pub arc: Option<(f64, f64)>,
}

fn arc_sweeps(mv: &MoveIn, arc: &ArcIn, start: V3, floor: f64) -> Option<Vec<Sweep>> {
    let path = mv.path.as_deref().filter(|p| !p.is_empty())?;
    if arc.plane.as_deref() != Some("G17") || !arc.r.none_or_null() {
        return None;
    }
    let (x, y) = (start[0], start[1]);
    let num = |s: Slot| -> Option<f64> {
        match s {
            Slot::Missing | Slot::Null => Some(0.0),
            v => v.finite(),
        }
    };
    let (cx, cy) = (x + num(arc.i)?, y + num(arc.j)?);
    let radius = arc.radius.finite()?;
    let turn = arc.sweep_deg.finite()?;
    for p in path {
        let (px, py) = (p.x.finite()?, p.y.finite()?);
        if ((px - cx).hypot(py - cy) - radius).abs() > 0.05 {
            return None;
        }
    }
    let disc = |x, y| Sweep {
        x,
        y,
        floor,
        dx: 0.0,
        dy: 0.0,
        ring: 0.0,
        arc: None,
    };
    if (turn.abs() - 360.0).abs() < 1e-6 {
        return Some(vec![Sweep {
            x: cx,
            y: cy,
            floor,
            dx: 0.0,
            dy: 0.0,
            ring: radius,
            arc: None,
        }]);
    }
    let first = (f64::atan2(y - cy, x - cx).to_degrees() + turn.min(0.0)).rem_euclid(360.0);
    Some(vec![
        Sweep {
            x: cx,
            y: cy,
            floor,
            dx: 0.0,
            dy: 0.0,
            ring: radius,
            arc: Some((first, turn.abs())),
        },
        disc(x, y),
        disc(mv.end.x.finite()?, mv.end.y.finite()?),
    ])
}

/// Port of `planar_sweeps(job, report)`. None means the program is not planar.
/// There is no sweep count limit. The planar engine applies its own budget.
pub fn planar_sweeps(stock: &[f64; 6], tool: &Tool, moves: &[MoveIn]) -> Option<Vec<Sweep>> {
    let mut previous: Option<V3> = None;
    let mut sweeps: std::collections::HashMap<[i64; 7], Sweep> = Default::default();
    let mut order: Vec<[i64; 7]> = Vec::new();
    for mv in moves {
        let end = &mv.end;
        if end.a.present() || !mv.diameter.none_or_null() || !mv.tool.none_or_null() {
            return None;
        }
        if !(end.x.present() && end.y.present() && end.z.present()) {
            previous = None;
            continue;
        }
        let cur = [end.x.finite()?, end.y.finite()?, end.z.finite()?];
        let start = previous;
        previous = Some(cur);
        let Some(start) = start else { continue };
        if mv.rapid.truthy() {
            continue;
        }
        let (x, y, z) = (start[0], start[1], start[2]);
        let (u, v, w) = (cur[0], cur[1], cur[2]);
        let floor = z.min(w);
        if floor >= stock[5] {
            continue;
        }
        if floor.max(stock[2]) + tool.flute < stock[5] - 1e-6 {
            return None;
        }
        let arc = mv.arc.as_ref().filter(|a| a.nonempty());
        let found = if let Some(arc) = arc {
            if z != w {
                return None;
            }
            arc_sweeps(mv, arc, start, floor)?
        } else if mv.path.as_ref().is_some_and(|p| !p.is_empty()) || (z != w && (x != u || y != v))
        {
            return None;
        } else {
            vec![Sweep {
                x,
                y,
                floor,
                dx: u - x,
                dy: v - y,
                ring: 0.0,
                arc: None,
            }]
        };
        for s in found {
            let q = |n: f64| (n * 1e5).round() as i64;
            let (a, b) = s.arc.map_or((i64::MIN, i64::MIN), |(a, b)| (q(a), q(b)));
            let key = [q(s.x), q(s.y), q(s.dx), q(s.dy), q(s.ring), a, b];
            match sweeps.get_mut(&key) {
                Some(old) => {
                    if s.floor < old.floor {
                        *old = s;
                    }
                }
                None => {
                    sweeps.insert(key, s);
                    order.push(key);
                }
            }
        }
    }
    Some(order.iter().map(|k| sweeps[k]).collect())
}
