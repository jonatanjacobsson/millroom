//! `millroom-core validate`: one backend check of a posted program. Format: research/validate/FORMAT.md.
//! Reads the program once (the review crate), tags tools per line and walks the moves in order against the
//! stock as it is at that moment. A clean result is a calculation on stated geometry; it never authorizes
//! machining.
mod dexel;
mod field;
mod groups;
mod limits;
mod model;
mod rwalk;
mod trace;
mod unit;
mod walk;

pub use trace::fitted_cutters;

use serde_json::{json, Value};
use std::time::Instant;

fn peak_mb() -> Value {
    std::fs::read_to_string("/proc/self/status")
        .ok()
        .and_then(|s| {
            s.lines().find(|l| l.starts_with("VmHWM:")).and_then(|l| l.split_whitespace().nth(1)).and_then(|k| k.parse::<f64>().ok())
        })
        .map(|k| json!((k / 1024.0).round()))
        .unwrap_or(Value::Null)
}

fn progress(done: usize, total: usize, phase: &str) {
    eprintln!("progress {done} {total} {phase}");
}

/// The width that decides the detail a cutter leaves: the tip of a tapered ball, else the diameter.
fn tip_size(c: &millroom_geom::Cutter) -> f64 {
    match c.tip {
        millroom_geom::Tip::TaperedBall { tip_radius, .. } => (2.0 * tip_radius).min(c.diameter),
        // a stair of the outline is not smaller than this
        millroom_geom::Tip::Profile(p) => (2.0 * p[p.len() - 1][0]).min(2.0 * p[0][0]).max(c.diameter / 4.0),
        _ => c.diameter,
    }
}

pub fn validate(request: &Value) -> Result<Value, String> {
    let started = Instant::now();
    let nc = match request.get("nc") {
        Some(Value::String(s)) => s.clone(),
        _ => match request.get("nc_path") {
            Some(Value::String(p)) => std::fs::read_to_string(p).map_err(|e| e.to_string())?,
            _ => return Err("validate request needs nc or nc_path".into()),
        },
    };
    let job_v = request.get("job").ok_or("validate request needs job")?;
    let geo = request.get("geometry").filter(|g| g.is_object());
    let opts_v = request.get("options").cloned().unwrap_or(Value::Null);
    let margin = opts_v.get("margin_mm").and_then(Value::as_f64).unwrap_or(1.0).max(0.0);
    let max_groups = opts_v.get("max_groups").and_then(Value::as_u64).unwrap_or(200) as usize;
    let mut phases = serde_json::Map::new();

    let mut job = model::Job::parse(job_v, geo)?;
    progress(0, 1, "trace");
    let t = Instant::now();
    let reviewed = trace::review(&nc, request)?;
    let lines = trace::Lines::scan(&nc);
    let (segs, unplaced) = trace::segments(&reviewed, &lines, job.start);
    phases.insert("trace".into(), json!(t.elapsed().as_secs_f64()));
    progress(1, 1, "trace");

    // cell size: a fraction of the smallest tip (a tapered ball is much wider higher up), bounded by the memory of the height map
    let s = job.stock;
    let (w, d) = (s[3] - s[0], s[4] - s[1]);
    let min_d = job.tools.values().filter_map(|t| t.as_ref().ok()).map(|t| tip_size(&t.cutter)).chain(job.prior.iter().map(|p| tip_size(&p.cutter))).fold(f64::INFINITY, f64::min);
    let base = if min_d.is_finite() { (min_d / 8.0).clamp(0.1, 1.0) } else { 0.5 };
    let cell = opts_v.get("cell_mm").and_then(Value::as_f64).filter(|c| *c > 0.0).unwrap_or(base).max((w * d / 40.0e6).sqrt());

    let rotary_unit = match request.get("rotary") {
        Some(r) if r.is_object() => {
            let dims = r.get("unit").ok_or("rotary needs unit (research/rotary/dimensions.json)")?;
            let mut unit = unit::Unit::build(dims, job.stock, &job.section)?;
            if let Some(mount) = r.get("mount").filter(|m| m.is_object()) {
                unit.sink(mount)?;
                job.turn_head();
            }
            Some(unit)
        }
        _ => None,
    };
    if rotary_unit.is_some() && job.tools.values().flatten().any(|t| matches!(t.cutter.tip, millroom_geom::Tip::Profile(_))) {
        return Err("a cutter with its own profile is checked on flat boards only, not with the rotary axis".into());
    }
    let bodies_json = match (&rotary_unit, opts_v.get("return_bodies").and_then(Value::as_bool)) {
        (Some(u), Some(true)) => Some(u.to_json()),
        _ => None,
    };
    let t = Instant::now();
    progress(0, 1, "index");
    let is_rotary = rotary_unit.is_some();
    // A turns but no rotary unit was given: the stock is round and turns, a flat block would give false findings
    let a_without_rotary = !is_rotary && segs.iter().any(|g| (g.to.a - g.from.a).abs() > 1e-9);
    let rotary_table = rotary_unit.as_ref().map(|u| u.table.unwrap_or(-u.center_height));
    let (mut all_groups, stats, step, err_samp, cells, undefined, plunges, undercut, removed, exact) = if let Some(u) = rotary_unit {
        let mut w = rwalk::RWalker::new(&job, u, walk::Opts { margin, cell });
        // 0 or nothing: as many as there are processors, at most 8.
        let threads = request["options"]["threads"].as_u64().filter(|n| *n > 0).map_or(usize::MAX, |n| n as usize);
        w.dex.threads = w.dex.threads.min(threads);
        w.cut_prior();
        let gone = w.field.removed(w.radius, 0.0, true); // a square bar has less from the start
        phases.insert("index".into(), json!(t.elapsed().as_secs_f64()));
        let t = Instant::now();
        w.run(&segs, |done, total| progress(done, total, "walk"));
        phases.insert("walk".into(), json!(t.elapsed().as_secs_f64()));
        let st = (w.stats.poses, w.stats.exact_poses, w.stats.pieces, w.stats.pieces_flagged);
        let (step, samp, cells) = (w.step(), w.sampling_mm(), w.field.cells());
        (w.groups, st, step, samp, cells, w.undefined.iter().copied().collect::<Vec<u32>>(), Vec::<u32>::new(), Vec::<u32>::new(), w.field.removed(w.radius, 0.0, true) - gone, Some((w.dropped, w.dex.spacing())))
    } else {
        let mut w = walk::Walker::new(&job, walk::Opts { margin, cell });
        w.cut_prior();
        let gone = w.field.removed(job.stock[5], job.stock[2], false);
        phases.insert("index".into(), json!(t.elapsed().as_secs_f64()));
        let t = Instant::now();
        if !a_without_rotary {
            w.run(&segs, |done, total| progress(done, total, "walk"));
        }
        phases.insert("walk".into(), json!(t.elapsed().as_secs_f64()));
        let st = (w.stats.poses, w.stats.exact_poses, w.stats.pieces, w.stats.pieces_flagged);
        let (step, samp, cells) = (w.step(), w.sampling_mm(), w.field.cells());
        let und: Vec<u32> = w.undefined.iter().copied().collect();
        let pl = std::mem::take(&mut w.plunge_unchecked);
        let rm = w.field.removed(job.stock[5], job.stock[2], false) - gone;
        (w.groups, st, step, samp, cells, und, pl, Vec::<u32>::new(), rm, None)
    };
    let t = Instant::now();
    progress(0, 1, "report");
    // limit and process checks that need no stock
    let lim = limits::Limits::parse(request.get("limits"));
    let table_z = rotary_table.unwrap_or(job.table_z);
    let lo = limits::check(&job, &lim, &segs, table_z, is_rotary);
    all_groups.merge(lo.groups);
    // an undefined tool: the line to fix is the one that selects it
    for (line, t) in lines.selections() {
        if undefined.contains(&t) {
            let spec = groups::Spec { code: "tool_undefined", sev: groups::Sev::Process, part: None, target: None, estimated: false, tool: t };
            all_groups.prepend_line(&spec, groups::Hit { line, point: trace::P { x: 0.0, y: 0.0, z: 0.0, a: 0.0 }, depth: 0.0 });
        }
    }
    let all = all_groups.finish();
    let err_cell = cell * std::f64::consts::SQRT_2 / 2.0;
    let omitted = all.len().saturating_sub(max_groups);
    let groups: Vec<Value> = all.iter().take(max_groups).enumerate().map(|(i, g)| groups::to_json(g, i, &nc, &lines)).collect();

    let mut not_checked: Vec<Value> = vec![];
    let nc_item = |what: &str, why: &str| json!({"what": what, "why": why});
    // The trace stops at a line it cannot read: nothing from there on was checked, so it is never clean.
    if reviewed.trace.stopped {
        let at = reviewed.trace.stopped_at.unwrap_or(0);
        let why = reviewed.errors.iter().find(|e| e.starts_with(&format!("L{at} ")) && e.contains("trace stops"));
        not_checked.push(nc_item(
            &format!("every line from {at} to the end"),
            &format!("the program could not be read past line {at}: {}. Correct the line and check again", why.map_or("the trace stopped", |e| e.as_str())),
        ));
    }
    if a_without_rotary {
        not_checked.push(nc_item(
            "stock and tool-assembly collisions of the whole program",
            "the program turns the A axis but the request has no rotary unit (rotary: null): the stock is round and turns, so no planar stock check was run. Send rotary.unit (research/rotary/dimensions.json) and the round stock",
        ));
    }
    for (w, why) in &lo.not_checked {
        not_checked.push(nc_item(w, why));
    }
    if !plunges.is_empty() {
        let (a, b) = (plunges[0], plunges[plunges.len() - 1]);
        not_checked.push(nc_item(
            &format!("plunge depth of {} moves into uncut material (lines {a}-{b})", plunges.len()),
            "the tool has no max_plunge_mm and center_cut is not stated; give tool.max_plunge_mm or tool.center_cut false",
        ));
    }
    if is_rotary {
        not_checked.push(nc_item("plunge into uncut material", "not built for rotary jobs"));
    }
    if !undercut.is_empty() {
        let (a, b) = (undercut.iter().min().unwrap(), undercut.iter().max().unwrap());
        not_checked.push(nc_item(
            &format!("{} moves cut inside the remaining stock under material the cutter does not reach (lines {a}-{b})", undercut.len()),
            "the radial map of the round stock holds only its outside: that material is not removed in the map, so the stock left is too large there (never too small); collisions there may be reported that do not exist",
        ));
    }
    if geo.is_none() {
        not_checked.push(nc_item("collet nut, router body, clamp and Z plate", "geometry (web/setup-geometry.json) not given"));
    } else {
        if geo.is_some_and(|g| g.get("body").is_none()) {
            not_checked.push(nc_item("collet nut, router body and clamp", "the sizes of the router are not known"));
        }
        if let Some(n) = &job.plate_note {
            not_checked.push(nc_item("Z plate", n));
        }
    }
    if !unplaced.is_empty() {
        let (a, b) = (unplaced[0], unplaced[unplaced.len() - 1]);
        not_checked.push(nc_item(
            &format!("{} moves before X, Y and Z were all known (lines {a}-{b})", unplaced.len()),
            "the tool position is not known; give job.start [x, y, z] (the position the program starts from)",
        ));
    }
    for (n, t) in &job.tools {
        if let Err(e) = t {
            not_checked.push(nc_item(&format!("moves with tool T{n}"), e));
        }
    }
    for n in undefined {
        if !job.tools.contains_key(&n) {
            not_checked.push(nc_item(&format!("moves with tool T{n}"), "the tool has no definition in the job"));
        }
    }
    let result = if !not_checked.is_empty() {
        "INCOMPLETE"
    } else if groups.is_empty() {
        "CLEAN"
    } else {
        "FINDINGS"
    };
    let mut resp = json!({
        "result": result,
        "groups": groups,
        "checked": [
            {"what": "flute, shank, collet nut, router body, clamp and housing against the remaining stock", "moves": reviewed.moves.len()},
            {"what": "the same parts and the Z plate against fixtures", "moves": reviewed.moves.len()},
            {"what": "Z plate against remaining stock; parts against the table", "moves": reviewed.moves.len()},
            {"what": "spindle on in every cut; engagement deeper than the flute (planar; in rotary the shank against the stock covers it); tool defined", "moves": reviewed.moves.len()},
            {"what": lo.checked.join("; "), "moves": reviewed.moves.len()},
        ],
        "not_checked": not_checked,
        "error_mm": {"cell": err_cell, "sampling": err_samp, "arc_sag": 0.0, "total": err_cell + err_samp},
        "stats": {"moves": reviewed.moves.len(), "poses": stats.0, "exact_poses": stats.1, "pieces": stats.2, "pieces_flagged": stats.3,
                  "seconds": started.elapsed().as_secs_f64(), "peak_mb": peak_mb(), "cell_mm": cell, "step_mm": step,
                  "cells": cells, "removed_mm3": removed, "threads": 1, "phases": phases},
        "review": {"status": reviewed.status, "errors": reviewed.errors, "missing": reviewed.missing},
        "authorizes_machining": false,
        "core": {"name": "millroom-validate", "version": env!("CARGO_PKG_VERSION"), "stub": false},
    });
    let mut notes: Vec<Value> = lo.notes.iter().map(|t| json!({"text": t, "needs_owner": false})).collect();
    if job.plate.is_some() {
        notes.push(json!({"text": "The Z plate is modelled behind the cutter, on the +Y side (73.75 to 130.75 mm from the cutter centre), centred in X. The geometry file gives no sign for it: the owner must confirm which side it is on.", "needs_owner": true}));
    }
    resp["notes"] = json!(notes);
    if let Some(src) = request.get("limits").and_then(|l| l.get("source")).and_then(Value::as_str) {
        resp["limits_source"] = json!(src);
    }
    if let Some(b) = bodies_json {
        resp["bodies"] = b;
    }
    if is_rotary {
        resp["stats"]["rotary"] = json!(true);
    }
    if let Some((dropped, spacing)) = exact {
        // the radial map is a superset; the exact X-line stock confirms what it reports
        resp["stats"]["map_findings_not_confirmed"] = json!(dropped);
        resp["stats"]["exact_line_mm"] = json!(spacing);
        resp["error_mm"]["exact_lines"] = json!(spacing * std::f64::consts::SQRT_2 / 2.0);
    }
    if omitted > 0 {
        resp["groups_omitted"] = json!(omitted);
        resp["result"] = json!("INCOMPLETE");
    }
    progress(1, 1, "report");
    resp["stats"]["phases"]["report"] = json!(t.elapsed().as_secs_f64());
    resp["stats"]["seconds"] = json!(started.elapsed().as_secs_f64());
    Ok(resp)
}
