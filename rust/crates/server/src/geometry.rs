//! Declared geometry that leaves the stock, or cuts that endanger a part. Port from `scripts/workshop.py`.
use crate::util::{list, num, six, text};
use crate::workshop::GEOMETRY;
use millroom_cam::tabs::Earlier;
use millroom_py::{format_g as g, get, get_true, item, round, str, Res};
use serde_json::Value;

type Core = ([f64; 4], f64);

fn or_zero(v: &Value, key: &str) -> Res<f64> {
    get_true(v, key).map_or(Ok(0.0), crate::util::float)
}

/// Signed distance to a finished part outline, negative inside. It is convex.
fn outline_distance(part: &Value) -> Res<impl Fn(f64, f64) -> f64> {
    let (x, y, w, h) = (num(part, "x")?, num(part, "y")?, num(part, "width")?, num(part, "height")?);
    let gable = part.get("profile").and_then(Value::as_str) == Some("gable");
    let corner = if gable { 0.0 } else { or_zero(part, "radius")?.min(w / 2.0).min(h / 2.0) };
    Ok(move |px: f64, py: f64| {
        if gable && py > y + h - w / 2.0 {
            return (px - x - w / 2.0).hypot(py - (y + h - w / 2.0)) - w / 2.0;
        }
        let qx = (px - x - w / 2.0).abs() - (w / 2.0 - corner);
        let qy = (py - y - h / 2.0).abs() - (h / 2.0 - corner);
        qx.max(0.0).hypot(qy.max(0.0)) + qx.max(qy).min(0.0) - corner
    })
}

/// Minimum of a convex function on [a, b].
fn lowest(f: impl Fn(f64) -> f64, mut a: f64, mut b: f64) -> f64 {
    for _ in 0..40 {
        let third = (b - a) / 3.0;
        if f(a + third) < f(b - third) {
            b -= third;
        } else {
            a += third;
        }
    }
    f((a + b) / 2.0)
}

/// A feature's cut as rectangles (or points and lines) grown by a radius.
fn cut_pieces(kind: &str, v: &Value, r: f64) -> Res<Vec<Core>> {
    let (x, y) = (num(v, "x")?, num(v, "y")?);
    if kind == "circle" {
        return Ok(vec![([x, y, x, y], num(v, "diameter")? / 2.0)]);
    }
    let (w, h) = (num(v, "width")?, num(v, "height")?);
    if kind == "pocket" {
        return Ok(vec![([x + r, y + r, x + w - r, y + h - r], r)]);
    }
    let sides = [[x, y, x + w, y], [x, y + h, x + w, y + h], [x, y, x, y + h], [x + w, y, x + w, y + h]];
    Ok(sides.map(|s| (s, r)).to_vec())
}

struct Outline<'a> {
    index: usize,
    owner: String,
    name: String,
    part: &'a Value,
}

struct Feature {
    index: usize,
    at: String,
    label: String,
    pieces: Vec<Core>,
}

/// Features that cut a contour or its tabs, or run after their part is freed.
fn profile_conflicts(features: &[Feature], outlines: &[Outline], d: f64) -> Res<Vec<String>> {
    let slack = 1e-4;
    let mut findings = Vec::new();
    for f in features {
        for o in outlines {
            let (x, y) = (num(o.part, "x")?, num(o.part, "y")?);
            let (right, top) = (x + num(o.part, "width")?, y + num(o.part, "height")?);
            let apart = f.pieces.iter().all(|(c, rho)| {
                c[2] + rho < x - d || c[0] - rho > right + d || c[3] + rho < y - d || c[1] - rho > top + d
            });
            if apart {
                continue;
            }
            let distance = outline_distance(o.part)?;
            let (mut crosses, mut inside) = (false, true);
            for ([x0, y0, x1, y1], rho) in &f.pieces {
                let corners = [(x0, y0), (x0, y1), (x1, y0), (x1, y1)];
                let high = corners.iter().map(|(a, b)| distance(**a, **b)).fold(f64::NEG_INFINITY, f64::max) + rho;
                let low = lowest(|a| lowest(|b| distance(a, b), *y0, *y1), *x0, *x1) - rho;
                // The contour and its tabs lie between the outline and one diameter out.
                crosses |= high > slack && low < d - slack;
                inside &= high <= slack;
            }
            let (at, label, owner, name) = (&f.at, &f.label, &o.owner, &o.name);
            if crosses {
                findings.push(format!("{at} {label} crosses the cut path and tabs of {owner} {name}"));
            } else if inside && f.index > o.index {
                findings.push(format!(
                    "{at} {label} comes after {owner} {name} but cuts inside that part, which would be held \
                     only by tabs · list {at} before operations[{}]",
                    o.index
                ));
            }
        }
    }
    Ok(findings)
}

fn label(kind: &str, v: &Value) -> String {
    match get_true(v, "name") {
        Some(name) => format!("{kind} \"{}\"", str(name)),
        None => kind.into(),
    }
}

struct Checker<'a> {
    stock: [f64; 6],
    d: f64,
    findings: Vec<String>,
    parts: Vec<(String, [f64; 4])>,
    outlines: Vec<Outline<'a>>,
}

impl<'a> Checker<'a> {
    fn inside(&mut self, at: &str, fields: [&str; 2], kind: &str, b: [f64; 4]) {
        let s = &self.stock;
        for (axis, name) in ["x", "y"].iter().enumerate() {
            let (low, high) = (b[axis], b[axis + 2]);
            if low < s[axis] - 1e-6 || high > s[axis + 3] + 1e-6 {
                self.findings.push(format!(
                    "{at}.{name}{} puts the {kind} outside stock · cut spans {} {}..{}, stock {}..{}",
                    fields[axis],
                    name.to_uppercase(),
                    g(round(low, 4)),
                    g(round(high, 4)),
                    g(s[axis]),
                    g(s[axis + 3])
                ));
            }
        }
    }

    fn part(&mut self, at: &str, v: &'a Value, kind: &str, index: usize, title: &str) -> Res<()> {
        self.outlines.push(Outline { index, owner: at.into(), name: label(title, v), part: v });
        let (x, y, w, h) = (num(v, "x")?, num(v, "y")?, num(v, "width")?, num(v, "height")?);
        let d = self.d;
        self.inside(at, ["/width", "/height"], kind, [x - d, y - d, x + w + d, y + h + d]);
        self.parts.push((at.into(), [x, y, x + w, y + h]));
        Ok(())
    }
}

/// What the earlier steps of the series cut on this board. A cutter that cannot be read is left out.
fn earlier(prior: &[Value]) -> Vec<Earlier> {
    let read = |p: &Value| {
        let moves = p["moves"].as_array()?.iter().map(|m| millroom_cam::box_of(Some(m))).collect::<Option<_>>()?;
        Some(Earlier { name: p["name"].as_str()?.into(), c: millroom_cutters::cutter(&p["tool"]).ok()?, moves })
    };
    prior.iter().filter_map(read).collect()
}

/// `prior` holds the cuts of the earlier steps, as `earlier` of the series gives them.
pub fn geometry_findings(j: &Value, prior: &[Value]) -> Res<Vec<String>> {
    if j.get("source").is_some() || !GEOMETRY.iter().any(|k| j.get(k).is_some()) {
        return Ok(Vec::new());
    }
    let d = num(item(j, "tool")?, "diameter")?;
    let stock = six(item(j, "stock")?)?;
    let entries: Vec<(String, &Value)> = match j.get("operations") {
        Some(ops) => {
            ops.as_array().into_iter().flatten().enumerate().map(|(i, v)| (format!("operations[{i}]"), v)).collect()
        }
        None => {
            let key = if j.get("shape").is_some() { "shape" } else { "rectangle" };
            vec![(key.into(), &j[key])]
        }
    };
    let flat = millroom_cam::check::findings(&entries, item(j, "tool")?, millroom_cam::box_of(j.get("stock")));
    let ops: Vec<Value> = entries.iter().map(|e| e.1.clone()).collect();
    let post = |i: usize| millroom_draft::with_tabs(&ops, i, &j["tool"], j.get("stock"));
    let tabs = millroom_cam::tabs::findings(&entries, item(j, "tool")?, &earlier(prior), &post);
    let mut c = Checker { stock, d, findings: Vec::new(), parts: Vec::new(), outlines: Vec::new() };
    let mut features = Vec::new();
    for (index, (at, v)) in entries.iter().enumerate() {
        let kind = if at == "rectangle" { "rectangle" } else { get_true(v, "kind").and_then(Value::as_str).unwrap_or("rectangle") };
        match kind {
            "sheet" => {
                let (thick, stock_z) = (num(v, "thickness")?, stock[5] - stock[2]);
                if (thick - stock_z).abs() > 1e-6 {
                    c.findings.push(format!(
                        "{at}.thickness {} mm differs from stock thickness {} mm · depth and tabs would be wrong",
                        g(thick),
                        g(stock_z)
                    ));
                }
                for (i, p) in list(v, "parts").iter().enumerate() {
                    let at = format!("{at}.parts[{i}]");
                    c.part(&at, p, "part and its contour", index, "sheet part")?;
                    let (x, y) = (num(p, "x")?, num(p, "y")?);
                    let (right, top) = (x + num(p, "width")?, y + num(p, "height")?);
                    for (n, hole) in list(p, "holes").iter().enumerate() {
                        let (hx, hy) = (num(hole, "x")?, num(hole, "y")?);
                        let ok = x + d / 2.0 - 1e-6 <= hx
                            && hx <= right - d / 2.0 + 1e-6
                            && y + d / 2.0 - 1e-6 <= hy
                            && hy <= top - d / 2.0 + 1e-6;
                        if !ok {
                            c.findings.push(format!("{at}.holes[{n}].x/y puts the hole outside its part"));
                        }
                    }
                }
            }
            "profile" => {
                c.part(at, v, "profile contour", index, "profile")?;
                continue;
            }
            // the core refuses a cut outside the board when it posts the operation
            _ if millroom_cam::KINDS.contains(&kind) => continue,
            _ => features.push(Feature {
                index,
                at: at.clone(),
                label: label(kind, v),
                pieces: cut_pieces(kind, v, d / 2.0)?,
            }),
        }
        if kind == "circle" {
            let (x, y, r) = (num(v, "x")?, num(v, "y")?, num(v, "diameter")? / 2.0);
            c.inside(at, ["/diameter"; 2], "circle", [x - r, y - r, x + r, y + r]);
        } else if matches!(kind, "pocket" | "rectangle") {
            let r = if kind == "rectangle" { d / 2.0 } else { 0.0 };
            let (x, y) = (num(v, "x")?, num(v, "y")?);
            c.inside(
                at,
                ["/width", "/height"],
                if kind == "rectangle" { "groove" } else { kind },
                [x - r, y - r, x + num(v, "width")? + r, y + num(v, "height")? + r],
            );
        }
    }
    let conflicts = profile_conflicts(&features, &c.outlines, d)?;
    c.findings.extend(conflicts);
    for (i, (name, a)) in c.parts.iter().enumerate() {
        for (other, b) in &c.parts[..i] {
            let gap_x = (a[0].max(b[0]) - a[2].min(b[2])).max(0.0);
            let gap_y = (a[1].max(b[1]) - a[3].min(b[3])).max(0.0);
            let gap = gap_x.hypot(gap_y);
            if gap < d - 1e-6 {
                c.findings.push(format!(
                    "{name} overlaps {other} · outlines need at least tool.diameter ({} mm) between them, gap is {} mm",
                    g(d),
                    g(round(gap, 4))
                ));
            }
        }
    }
    c.findings.extend(flat);
    c.findings.extend(tabs);
    Ok(c.findings)
}

/// `(entry, kind)` of the shapes a job posts, for the handoff.
pub fn shapes(job: &Value) -> Res<Vec<&Value>> {
    if let Some(ops) = job.get("operations") {
        return Ok(ops.as_array().map(|a| a.iter().collect()).unwrap_or_default());
    }
    Ok(vec![match get_true(job, "shape") {
        Some(s) => s,
        None => item(job, "rectangle")?,
    }])
}

pub fn kind_of(shape: &Value) -> Res<&str> {
    match get(shape, "kind") {
        None => Ok("rectangle"),
        Some(v) if !millroom_py::truthy(v) => Ok("rectangle"),
        Some(_) => text(shape, "kind"),
    }
}
