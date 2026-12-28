//! The K12-100 rotary unit as collision bodies, from research/rotary/dimensions.json. A port of
//! rotaryUnit() / rotaryUnitBodies() in web/rotaryunit.mjs: the numbers must be the same. The A axis is
//! along X at y = z = 0. Rotating bodies turn with A (static in the material frame); fixed ones do not.
use serde_json::{json, Value};

#[derive(Clone, Debug)]
pub enum Shape {
    /// About the A axis: x in [x0, x1], radius r.
    XCyl { x0: f64, x1: f64, r: f64 },
    /// x range, centre in (y, z) at rotation 0, size in (y, z), rotated about X by `rot` radians.
    Box { x0: f64, x1: f64, c: [f64; 2], s: [f64; 2], rot: f64 },
}

#[derive(Clone, Debug)]
pub struct UnitBody {
    pub name: String,
    pub rotating: bool,
    pub est: bool,
    pub shape: Shape,
}

#[derive(Clone, Debug)]
pub struct Unit {
    pub bodies: Vec<UnitBody>,
    pub center_height: f64,
    /// Height of the table over the axis when the unit is sunk into it; without it the unit stands on the table.
    pub table: Option<f64>,
}

fn d(dims: &Value, k: &str) -> Result<f64, String> {
    let v = dims.get(k).ok_or(format!("rotary.unit.{k} is missing"))?;
    v.get("v").unwrap_or(v).as_f64().ok_or(format!("rotary.unit.{k} is not a number"))
}

impl Unit {
    /// `stock` = [x0, y0, z0, x1, y1, z1] with the A axis at y = z = 0 (radius stock[4]).
    pub fn build(dims: &Value, stock: [f64; 6], section: &millroom_geom::Section) -> Result<Unit, String> {
        let g = |k: &str| d(dims, k);
        let radius = stock[4];
        let jaw_proj = g("chuckTotalLen")? - g("chuckBodyLen")?;
        // on the flats of a tenon, and else as far out as the corners of the bar
        let (jaw_step, jaw_length, reach) = (g("jawStep")?, g("jawLength")?, g("jawReach")?);
        let seats = [0, 1, 2, 3].map(|j: usize| {
            let grip = section.tenon.map_or(radius, |t| t[j % 2]);
            // the first of the three steps that keeps the outer end of the jaw inside its reach
            let k = (0..2).find(|k| grip - *k as f64 * jaw_step + jaw_length <= reach + 1e-9).unwrap_or(2);
            (grip - k as f64 * jaw_step, jaw_proj * (3 - k) as f64 / 3.0)
        });
        let front = stock[0] + seats.iter().fold(g("gripLength")?, |m, s| m.min(s.1));
        let face = front - jaw_proj;
        let back = face - g("chuckBodyLen")?;
        let nose_back = back - g("noseLen")?;
        let hf = nose_back;
        let hb = hf - g("housingL")?;
        let pt = hb - g("motorPlateT")?;
        let pulley_mid = pt - g("pulleyGap")? - g("pulleyL")? / 2.0;
        let floor = -g("centerHeight")?;
        let block_z0 = floor + g("housingBottom")?;
        let block_z1 = block_z0 + g("housingH")?;
        let bx = (hf + hb) / 2.0;
        let mut out: Vec<UnitBody> = vec![];
        let mut add = |name: String, rotating: bool, est: bool, shape: Shape| out.push(UnitBody { name, rotating, est, shape });
        let xc = |cx: f64, r: f64, len: f64| Shape::XCyl { x0: cx - len / 2.0, x1: cx + len / 2.0, r };
        let bxs = |c: [f64; 3], s: [f64; 3], rot: f64| Shape::Box { x0: c[0] - s[0] / 2.0, x1: c[0] + s[0] / 2.0, c: [c[1], c[2]], s: [s[1], s[2]], rot };

        // rotating
        add("chuck body 1".into(), true, false, xc(face - g("chuckBodyLen")? / 2.0, g("chuckDia")? / 2.0, g("chuckBodyLen")?));
        add("chuck body 2".into(), true, false, xc(back - g("chuckRegDepth")? / 2.0, g("chuckRegDia")? / 2.0, g("chuckRegDepth")?));
        for (j, (tip, _)) in seats.into_iter().enumerate() {
            let a = j as f64 * std::f64::consts::FRAC_PI_2;
            for k in 0..3 {
                let r0 = tip + k as f64 * jaw_step;
                let r1 = if k < 2 { r0 + jaw_step } else { tip + jaw_length };
                let (rc, h) = ((r0 + r1) / 2.0, jaw_proj * (k + 1) as f64 / 3.0);
                add(format!("jaw {}", j + 1), true, true, bxs([face + h / 2.0, rc * a.cos(), rc * a.sin()], [h, r1 - r0, g("jawWidth")?], a));
            }
            // the root in the slot, which sticks out past the chuck
            let (rc, root) = (tip + jaw_length / 2.0, g("jawRoot")?);
            add(format!("jaw {}", j + 1), true, true, bxs([face - root / 2.0, rc * a.cos(), rc * a.sin()], [root, jaw_length, g("jawWidth")?], a));
        }
        add("chuck flange".into(), true, true, xc(back - g("flangeT")? / 2.0, g("noseRadius")?, g("flangeT")?));
        add("pulley".into(), true, true, xc(pulley_mid, g("pulleyRadius")?, g("pulleyL")?));
        // fixed headstock
        add("headstock base".into(), false, true, bxs([bx, 0.0, floor + g("baseT")? / 2.0], [g("housingL")?, g("headBaseW")?, g("baseT")?], 0.0));
        add("headstock housing".into(), false, true, bxs([bx, 0.0, (block_z0 + block_z1) / 2.0], [g("housingL")?, g("housingW")?, g("housingH")?], 0.0));
        let plate_y1 = g("motorPlateY")?;
        let plate_mid = g("motorPlateTop")? - g("motorPlateH")? / 2.0;
        let plate_y0 = -g("housingW")? / 2.0;
        add("motor plate".into(), false, true, bxs([hb - g("motorPlateT")? / 2.0, (plate_y0 + plate_y1) / 2.0, plate_mid], [g("motorPlateT")?, plate_y1 - plate_y0, g("motorPlateH")?], 0.0));
        add("motor".into(), false, false, bxs([hb + g("motorL")? / 2.0, g("motorY")?, g("motorZ")?], [g("motorL")?, g("motorFrame")?, g("motorFrame")?], 0.0));
        // tailstock
        let tip = stock[3] - g("centerDepth")?;
        let q_front = tip + g("liveConeL")? + g("liveBodyL")?;
        let tf = q_front + g("quillExt")?;
        let tb = tf + g("tailBodyL")?;
        let tmid = (tf + tb) / 2.0;
        let t_body_bottom = floor + g("tailBaseT")?;
        add("live center cone".into(), true, true, xc(tip + g("liveConeL")? / 2.0, g("liveTipDia")? / 2.0, g("liveConeL")?));
        add("live center body".into(), false, true, xc(tip + g("liveConeL")? + g("liveBodyL")? / 2.0, g("liveBodyRadius")?, g("liveBodyL")?));
        add("tailstock base".into(), false, false, bxs([tmid, 0.0, floor + g("tailBaseT")? / 2.0], [g("tailBodyL")?, g("tailBaseW")?, g("tailBaseT")?], 0.0));
        add("tailstock body".into(), false, false, bxs([tmid, 0.0, (t_body_bottom + g("tailTop")?) / 2.0], [g("tailBodyL")?, g("tailBodyW")?, g("tailTop")? - t_body_bottom], 0.0));
        add("quill".into(), false, true, xc((q_front + tf) / 2.0, g("quillRadius")?, tf - q_front + 10.0));
        add("handwheel 1".into(), false, false, xc(tb + 10.0, g("collarRadius")?, 20.0));
        add("handwheel 2".into(), false, false, xc(tb + 20.0 + g("wheelT")? / 2.0, g("wheelRadius")?, g("wheelT")?));
        let lr = g("lockRadius")?;
        add("quill lock".into(), false, true, bxs([tf + 18.0, g("tailBodyW")? / 2.0 + g("lockLen")? / 2.0, 0.0], [2.0 * lr, g("lockLen")?, 2.0 * lr], 0.0));
        Ok(Unit { bodies: out, center_height: g("centerHeight")?, table: None })
    }

    /// The unit sunk into the table: what stands around it, `{table, bodies: [{name, box}]}` in the frame of the bar.
    pub fn sink(&mut self, mount: &Value) -> Result<(), String> {
        self.table = Some(mount["table"].as_f64().ok_or("rotary.mount.table is not a number")?);
        for b in mount["bodies"].as_array().ok_or("rotary.mount.bodies is not a list")? {
            let v: Vec<f64> = b["box"].as_array().into_iter().flatten().filter_map(Value::as_f64).collect();
            let (Some(name), &[x0, y0, z0, x1, y1, z1]) = (b["name"].as_str(), &v[..]) else {
                return Err("rotary.mount.bodies needs a name and a box of six numbers".into());
            };
            let shape = Shape::Box { x0, x1, c: [(y0 + y1) / 2.0, (z0 + z1) / 2.0], s: [y1 - y0, z1 - z0], rot: 0.0 };
            self.bodies.push(UnitBody { name: name.into(), rotating: false, est: false, shape });
        }
        Ok(())
    }

    pub fn to_json(&self) -> Value {
        Value::Array(
            self.bodies
                .iter()
                .map(|b| match &b.shape {
                    Shape::XCyl { x0, x1, r } => json!({"name": b.name, "rotating": b.rotating, "estimate": b.est, "kind": "cylinder-x", "x0": x0, "x1": x1, "radius": r}),
                    Shape::Box { x0, x1, c, s, rot } => json!({"name": b.name, "rotating": b.rotating, "estimate": b.est, "kind": "oriented-box", "x0": x0, "x1": x1, "center": c, "size": s, "rotationX": rot}),
                })
                .collect(),
        )
    }
}
