//! The set-ups of the chosen way: stock, holding, where the tool may not work, and the job for the carve core.
use super::{option, rotary, rounded, tools, Notes, Part, AXES, FEED, SCALLOP, STEPDOWN, UPS};
use super::{rotary::Turned, tools::Cutter};
use crate::np::{self, P3};
use millroom_py::{format_g as g, repr, repr_float, round, Res};
use serde_json::{json, Map, Value};
use std::f64::consts::PI;

pub fn on_table(part: &Part, ups: &[usize], n: &mut Notes) -> Res<Vec<Value>> {
    const MARGIN: f64 = 6.0;
    let mut setups = vec![];
    for (i, up) in ups.iter().map(|i| &UPS[*i]).enumerate() {
        let turn = |p: &P3| up.rotation.map(|row| 0.0 + np::dot(row, *p));
        let mut ps: Vec<P3> = part.mesh.positions.iter().map(turn).collect();
        let (l, h) = np::bounds(&ps);
        let e = np::sub(h, l);
        let (stock, shift) = match part.stock {
            Some(stock) => {
                let [x0, y0, _, x1, y1, z1] = stock;
                let middle = |a: f64, b: f64, k: usize| (a + b) / 2.0 - (l[k] + h[k]) / 2.0;
                let shift = [middle(x0, x1, 0), middle(y0, y1, 1), z1 - h[2]];
                let inside = (0..3).all(|k| l[k] + shift[k] >= stock[k] - 1e-6 && h[k] + shift[k] <= stock[k + 3] + 1e-6);
                if !inside {
                    let text = format!(
                        "The part ({:.1} x {:.1} x {:.1} mm) does not fit the stock you stated {}.",
                        e[0], e[1], e[2], repr(&stock.to_vec().into())
                    );
                    let options = vec![
                        option("bigger_stock", "Give larger stock", "plan is made again"),
                        option("different_orientation", "Allow another orientation", "plan chooses again"),
                    ];
                    let why = "stock is the user's fact; the plan does not change it";
                    n.ask("stock_too_small", &text, why, options, true, Value::Null);
                }
                (stock, shift)
            }
            None => {
                let stock = [0.0, 0.0, -e[2], e[0] + 2.0 * MARGIN, e[1] + 2.0 * MARGIN, 0.0];
                if i == 0 {
                    let reason = format!("part size + {} mm frame on each side for tabs and clamps, thickness = part height; top at Z0 (G54 stock top)", g(MARGIN));
                    n.choose("stock", "Stock", stock.to_vec(), reason, vec!["your own stock: give --stock".into()]);
                    n.ask(
                        "stock",
                        "What stock do you have (x0 y0 z0 x1 y1 z1, top at Z0)? The plan assumed the part plus a frame.",
                        "stock size and material decide clamps and the roughing time",
                        vec![option("assumed", "Use the assumed stock", "plan stays")],
                        false,
                        "assumed",
                    );
                }
                (stock, [MARGIN - l[0], MARGIN - l[1], -h[2]])
            }
        };
        ps.iter_mut().for_each(|p| *p = np::add(*p, shift));
        let ([x0, y0, _], [x1, y1, _]) = np::bounds(&ps);
        let (model_path, digest) = part.save(i + 1, ps)?;
        // Tabs in the middle of each side of the outline (its box).
        let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
        let tabs = [[x0, cy], [x1, cy], [cx, y0], [cx, y1]].map(|at| {
            json!({
                "kind": "tab", "centre": rounded(&at, 2), "width_mm": 6.0, "height_mm": 2.0,
                "note": "position on the outline; the loop may slide it along the outline to avoid detail",
            })
        });
        let mut hold = json!({
            "kind": "tabs_and_clamps",
            "note": "Clamps or screws in the waste frame outside the design; tabs on the outline, away from detail",
            "regions": tabs,
        });
        if ups.len() == 2 {
            hold["registration"] = json!({
                "kind": "dowel_holes", "diameter_mm": 6.0,
                "positions": [rounded(&[stock[0] + 3.0, stock[1] + 3.0], 2), rounded(&[stock[3] - 3.0, stock[4] - 3.0], 2)],
                "note": "drilled in the waste frame before the first side; the part is turned over about the long axis through the dowels",
            });
        }
        setups.push(json!({
            "id": format!("S{}", i + 1), "mode": "planar", "up": up.name, "model_path": model_path, "model_sha256": digest,
            "transform": {"rotation": up.rotation, "translation": rounded(&shift, 4)}, "stock": rounded(&stock, 4),
            "hold": hold, "side": i + 1,
        }));
    }
    if ups.len() == 2 {
        n.choose(
            "registration",
            "Registration for the second side",
            "two 6 mm dowel holes in the waste frame",
            "the frame stays outside the design, the part is turned about its long axis",
            vec!["tooling plate".into(), "edge stop and re-zero (less exact)".into()],
        );
        let options = vec![
            option("yes", "Yes, two 6 mm pins", "plan stays"),
            option("edge_stop", "No: use an edge stop and re-zero", "accuracy between the sides is lower"),
        ];
        let text = "Do you have 6 mm dowel pins and room for two holes in the waste frame?";
        n.ask("dowels", text, "registration of the second side", options, false, "yes");
    }
    Ok(setups)
}

pub fn on_axis(part: &Part, t: &Turned, turned: &[Turned], n: &mut Notes) -> Res<Value> {
    let m = &part.machine;
    let cutters = part.cutters();
    let dims = tools::read_json(&part.ctx.root.join(rotary::DIMENSIONS))?;
    let core = rotary::Core::read(part.ctx.root, &dims)?;
    let ps = t.apply(&part.mesh.positions);
    let (low, high) = (np::min(ps.iter().map(|p| p[0])), np::max(ps.iter().map(|p| p[0])));
    let grip = m.grip;
    let longer = |label: &str, effect: &str| option("longer_stock", label, effect);
    let mut checked = None;
    let stock;
    if let Some(given) = part.stock {
        let [x0, y0, z0, x1, y1, z1] = given;
        stock = given;
        let r = y1.min(z1).min(-y0).min(-z0);
        if low < x0 - 1e-6 || high > x1 + 1e-6 || t.radius > r + 1e-6 {
            let text = format!(
                "Part needs length {:.1} mm and radius {:.1} mm about the best axis; the stock {} is smaller.",
                part.size[t.axis], t.radius, repr(&given.to_vec().into())
            );
            let options = vec![option("bigger_stock", "Give larger stock", "plan is made again")];
            n.ask("stock_too_small", &text, "stock is the user's fact", options, true, Value::Null);
        }
    } else {
        let r = ((t.radius + 0.5) * 2.0).ceil() / 2.0;
        let mut tries = 0;
        let (fit, found) = loop {
            // The core knows bodies the fit does not: widen and test again.
            let fit = rotary::fit(&dims, &ps, r, &cutters, m, 2.0 + 1.5 * tries as f64)?;
            let found = core.check_hold(&ps, [fit.x0, -r, -r, fit.x1, r, r], &cutters);
            if found["findings"].as_array().is_none_or(Vec::is_empty) || tries == 12 {
                break (fit, found);
            }
            tries += 1;
        };
        stock = [fit.x0, -r, -r, fit.x1, r, r];
        let reason = format!(
            "round bar of radius {} mm: {} mm before the part at the chuck end (grip {} mm, then room for cutter, shank and collet nut beside the jaws) and {} mm after it at the live centre (centre depth 3 mm and the cutter radius); total length {:.1} mm",
            repr_float(r), g(fit.start), g(grip), g(fit.end), fit.x1 - fit.x0
        );
        n.choose("stock", "Stock", stock.to_vec(), reason, vec!["your own bar: give --stock".into()]);
        n.ask(
            "stock",
            "What round stock or block do you have? The plan assumed a bar sized to the part.",
            "stock decides the grip, the roughing time and whether a block must be turned round first",
            vec![option("assumed", "Use the assumed bar", "plan stays")],
            false,
            "assumed",
        );
        checked = Some(found);
    }
    let (model_path, digest) = part.save(1, ps.clone())?;
    let axis = AXES[t.axis];
    let tried: Vec<String> = turned.iter().map(|t| format!("{} R{:.1}", AXES[t.axis], t.radius)).collect();
    n.choose(
        "axis",
        "Rotary axis",
        format!(
            "model {axis} becomes the machine X axis, passing through ({}) the centre of the smallest enclosing circle",
            if t.axis == 0 { "YZ" } else { "" }
        ),
        format!("smallest radius about this axis is {:.2} mm (axes tried: {})", t.radius, tried.join(", ")),
        vec![],
    );
    let radius = stock[4].min(stock[5]).min(-stock[1]).min(-stock[2]);
    let unit_check = match checked {
        Some(found) => found,
        None => {
            let fit = rotary::fit(&dims, &ps, radius, &cutters, m, 2.0)?;
            let (start, end) = (fit.start, fit.end);
            let found = core.check_hold(&ps, stock, &cutters);
            let (need0, need1) = (low - start, high + end);
            if stock[0] > need0 + 1e-6 || stock[3] < need1 - 1e-6 {
                let text = format!(
                    "The stock {} leaves {:.1} mm before and {:.1} mm after the part; jaws, centre, cutter and collet nut need {} mm and {} mm.",
                    repr(&stock.to_vec().into()), low - stock[0], stock[3] - high, g(start), g(end)
                );
                let options = vec![
                    longer(&format!("Use stock x {need0:.1} to {need1:.1} mm"), "length the plan needs; the part is not changed"),
                    option("shorter_stickout", "Use shorter stick-out or a smaller nut side", "needs a measured stick-out; the plan assumed flute + 3 mm"),
                    option("part_with_neck", "Machine only part of it and leave a longer neck", "needs a decision on the design; never done by the plan"),
                ];
                let why = "the cutter, shank or nut would run into the chuck jaws or the live centre";
                n.ask("stock_ends", &text, why, options, true, Value::Null);
            }
            found
        }
    };
    let grip_end = round(stock[0] + grip, 2);
    let unit = rotary::layout(&dims, stock[0], stock[3] - stock[0], radius)?;
    // The jaws grip 30 to 80 mm (jawMinDia, jawMaxDia).
    if !(15.0..=40.0).contains(&radius) {
        let text = format!("The round stock has a diameter of {} mm; the chuck jaws grip 30 to 80 mm.", g(2.0 * radius));
        let options = vec![
            option("larger_bar", "Use a bar of at least 30 mm diameter and mill the part from it", "more waste, longer roughing"),
            option("other_hold", "Hold it another way (collet, fixture)", "outside this plan"),
        ];
        n.ask("jaw_range", &text, "the part cannot be held in the jaws at this size", options, true, Value::Null);
    }
    if unit.span > m.travel_x() {
        let text = format!(
            "The unit with this stock spans {:.0} mm along X; the machine travels {:.0} mm.",
            unit.span,
            m.travel_x()
        );
        let options = vec![
            option("two_setups", "Machine it in two set-ups, one half at a time", "the plan is made again for each half"),
            option("other", "Another hold", "outside this plan"),
        ];
        n.ask("unit_length", &text, "unit and part do not fit on the table", options, true, Value::Null);
    }
    for w in &unit.warnings {
        n.unchecked("rotary unit layout warning", w);
    }
    if !unit.quill_ok {
        let options = vec![
            option("move_tailstock", "Move the tailstock along the slotted base", "needs the real tailstock position; give it and the plan is made again"),
            option("shorter", "Use a shorter bar", "the part is not changed; only waste is removed"),
        ];
        let text = "The live centre quill cannot reach the end of this stock with the tailstock in its slots.";
        n.ask("quill_reach", text, "the part would not be held at the far end", options, true, Value::Null);
    }
    let region = |x0: f64, x1: f64, role: &str, note: &str| {
        (x1 > x0 + 1e-6).then(|| json!({"kind": "cylinder_x", "x0": x0, "x1": x1, "radius": radius, "role": role, "note": note}))
    };
    let regions: Vec<Value> = [
        region(stock[0], grip_end, "grip", "chuck jaws hold this length: no cutting"),
        region(grip_end, round(low, 2), "neck", "room for cutter, shank and collet nut beside the jaws: left uncut; cut it off by hand afterwards"),
        region(round(high, 2), stock[3], "neck", "room beside the live centre (centre depth 3 mm plus cutter radius): left uncut; cut it off by hand afterwards"),
    ]
    .into_iter()
    .flatten()
    .collect();
    if let Some(e) = millroom_py::get_true(&unit_check, "error") {
        n.unchecked("chuck, jaw and live centre clearance with the validate core", millroom_py::str(e));
    } else if let Some([first, rest @ ..]) = unit_check["findings"].as_array().map(Vec::as_slice) {
        let text = format!(
            "The validate core still finds {} contact(s) with the unit ({}) at the ends of the part.",
            rest.len() + 1, millroom_py::str(&first["target"])
        );
        let options = vec![
            longer("Longer stock at the ends", "more margin; the part is not changed"),
            option("shorter_stickout", "Shorter stick-out", "needs a measured stick-out"),
        ];
        let why = "cutter, shank or nut touches the chuck, jaws or live centre";
        n.ask("hold_clearance", &text, why, options, true, Value::Null);
    }
    let hold = json!({
        "kind": "chuck_and_centre", "regions": regions,
        "note": format!("jaws grip the first {} mm of the stock, live centre in the end face; the necks stay as raw stock and are cut off after machining", g(grip)),
        "part_x_range": rounded(&[low, high], 2), "start_margin_mm": round(low - stock[0], 2),
        "end_margin_mm": round(stock[3] - high, 2), "total_length_mm": round(stock[3] - stock[0], 2),
        "jaw_outer_radius_mm": round(unit.jaw_radius, 1),
        "z_plate": {
            "front_from_cutter_mm": m.plate_front,
            "cutter_y_abs_max_mm": round(m.plate_front - unit.jaw_radius.max(50.0) - 1.0, 2),
            "note": "keep the cutter within this distance of the axis in Y so the Z plate clears the chuck and jaws (plate assumed centred in X, 101 mm wide)",
        },
        "unit_check": unit_check,
    });
    Ok(json!({
        "id": "S1", "mode": "rotary", "model_path": model_path, "model_sha256": digest,
        "transform": {"axis_order": t.order, "translation": rounded(&t.shift, 4)}, "stock": rounded(&stock, 4),
        "hold": hold, "axis_radius_mm": round(t.radius, 3),
        "rotary": {
            "unit": rotary::DIMENSIONS, "a_zero_deg": 0, "axis": "X", "axis_height_mm": m.axis_height,
            "stock_radius_mm": radius,
        },
    }))
}

/// The tapered ball, or the last cutter.
fn finish_tool<'p>(part: &'p Part) -> &'p Cutter {
    let mut cutters = part.tools.iter().map(|t| &t.cutter);
    cutters.clone().find(|c| c.ball.is_some()).or(cutters.next_back()).expect("a plan has at least one cutter")
}

pub fn expected(setups: &[Value], part: &Part, missed: f64, percent: f64, reasons: Map<String, Value>, reached: f64) -> Value {
    let tip = finish_tool(part).tip_radius().unwrap_or(0.8);
    let step = 2.0 * (2.0 * tip * SCALLOP - SCALLOP * SCALLOP).max(0.0).sqrt();
    let finish = reached / step / FEED as f64;
    let volumes = setups.iter().map(|s| {
        let v = |i: usize| s["stock"][i].as_f64().unwrap_or(0.0);
        if s["mode"] == "planar" {
            (v(3) - v(0)) * (v(4) - v(1)) * (v(5) - v(2))
        } else {
            PI * v(4).powf(2.0) * (v(3) - v(0))
        }
    });
    let stock = volumes.sum::<f64>() / if setups.len() == 2 { 2.0 } else { 1.0 };
    let across = 0.5 * part.tools[0].cutter.diameter;
    let rough = (stock - part.volume).max(0.0) / (across * STEPDOWN * FEED as f64);
    json!({
        "unreachable_mm2": missed, "unreachable_percent": round(percent, 2), "unreachable_reasons_mm2": reasons,
        "finish_scallop_mm": SCALLOP, "finish_stepover_mm": round(step, 3),
        "finish_note": "ball scallop only; the taper and the tool path on slopes add to it. Unreachable surface keeps the rough/semi-finish shape.",
        "minutes": {
            "rough": round(rough, 1), "finish": round(finish, 1), "total": round(rough + finish, 1),
            "basis": "synthetic feed 300 mm/min, stepdown 1 mm, 50 % stepover for the rough; finish from area / stepover / feed; tool changes and air moves not counted",
        },
    })
}

/// Adds what the loop reads: the carve job, where the tool may not work, and the limitations.
pub fn finish(setups: &mut [Value], part: &Part, percent: f64) {
    let tools: Vec<&Value> = part.tools.iter().map(|t| &t.cutter.json).collect();
    let mut allowance = vec![0.3; tools.len()];
    allowance[tools.len() - 1] = 0.0;
    let finish = finish_tool(part);
    for s in setups {
        let mut options = json!({
            "tolerance_mm": 0.02, "scallop_mm": SCALLOP, "allowance_mm": allowance,
            "stepdown_mm": vec![STEPDOWN; tools.len()], "feed_mm_min": FEED, "plunge_mm_min": 90,
            "spindle_rpm": vec![8000; tools.len()], "clearance_mm": 5.0, "synthetic": true,
        });
        let zones = s["hold"]["regions"].as_array().into_iter().flatten().filter(|r| r["kind"] == "cylinder_x");
        let avoid: Vec<Value> = zones
            .map(|r| {
                let mut r = r.clone();
                r["reason"] = if r["role"] == "neck" { "neck beside jaws or centre" } else { "holding" }.into();
                r
            })
            .collect();
        if s["mode"] == "rotary" {
            // Where the tool axis may not work. No padding: the margins already include cutter, shank, collet nut and
            // router body, checked with the validate core.
            options["avoid_regions"] = avoid
                .iter()
                .map(|r| {
                    let why = format!("{}: {}", r["role"].as_str().unwrap_or_default(), r["note"].as_str().unwrap_or_default());
                    json!({"x": [r["x0"], r["x1"]], "a_deg": [0, 360], "pad_mm": 0.0, "pad_a_deg": 0.0, "reason": why})
                })
                .collect();
        }
        s["carve"] = json!({"mode": s["mode"], "stock": s["stock"], "tools": tools, "options": options});
        s["avoid_regions"] = avoid.into();
        s["limitations"] = json!([
            format!(
                "unreachable {percent:.1} % of the design surface (finish tool {}, stick-out {} mm, line of sight and tool fit); reasons in expected.unreachable_reasons_mm2",
                finish.sku(), finish.stickout
            ),
            "synthetic speeds and feeds; stick-out is an assumption until answered",
        ]);
    }
}
