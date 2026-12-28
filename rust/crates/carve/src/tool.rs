//! Cutter parsing and the height profile used by drop-cutter. The cutter axis is +Z, tip at Z 0.
use serde_json::Value;

#[derive(Clone, Debug)]
pub struct ToolIn {
    pub number: Value,
    pub tip: String,
    pub diameter: f64,
    pub tip_radius: Option<f64>,
    pub corner_radius: Option<f64>,
    pub angle_deg: Option<f64>,
    pub flute: f64,
    pub shank: Option<f64>,
    pub stickout: Option<f64>,
}

fn num(v: &Value, key: &str, what: &str) -> Result<Option<f64>, String> {
    match v.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(x) => match x.as_f64() {
            Some(f) if f.is_finite() => Ok(Some(f)),
            _ => Err(format!("{what}.{key} must be a finite number")),
        },
    }
}

pub fn parse_tool(v: &Value, i: usize) -> Result<ToolIn, String> {
    let what = format!("tools[{i}]");
    if !v.is_object() {
        return Err(format!("{what} must be an object"));
    }
    let tip = v
        .get("tip")
        .and_then(Value::as_str)
        .ok_or(format!("{what}.tip is missing"))?
        .to_string();
    let diameter = num(v, "diameter", &what)?.ok_or(format!("{what}.diameter is missing"))?;
    let flute = num(v, "flute", &what)?.ok_or(format!("{what}.flute is missing"))?;
    if diameter <= 0.0 || flute <= 0.0 {
        return Err(format!("{what} needs a positive diameter and flute"));
    }
    Ok(ToolIn {
        number: v.get("number").cloned().unwrap_or(Value::Null),
        tip,
        diameter,
        tip_radius: num(v, "tip_radius", &what)?,
        corner_radius: num(v, "corner_radius", &what)?,
        angle_deg: num(v, "angle_deg", &what)?,
        flute,
        shank: num(v, "shank", &what)?,
        stickout: num(v, "stickout", &what)?,
    })
}

#[derive(Clone, Copy, Debug)]
enum K {
    Flat,
    Ball { r: f64 },
    Bull { flat: f64, cr: f64 },
    Taper { rho: f64, join: f64, s: f64, c: f64, cot: f64 },
    Vee { t: f64, cot: f64 },
}

/// Cutter shape grown by the allowance, with its shank. All heights are above the grown tip.
#[derive(Clone, Debug)]
pub struct Prof {
    k: K,
    /// Radius where the cutting surface ends (flute top or the largest radius).
    pub rcut: f64,
    /// Radius of the cylinder above the flute.
    pub shr: f64,
    pub flute: f64,
    /// Original tip height minus grown tip height.
    pub shift: f64,
    pub flat: bool,
    /// Radius that describes the tip for the scallop formula.
    pub rho: f64,
    pub feat: f64,
    pub notes: Vec<String>,
}

const SHRINK: f64 = 1e-6;

impl Prof {
    pub fn new(t: &ToolIn, a: f64) -> Result<Prof, String> {
        let r0 = t.diameter / 2.0;
        let mut notes = Vec::new();
        let (k, r, feat, rho) = match t.tip.as_str() {
            "flat" => {
                if a > 0.0 {
                    (K::Bull { flat: r0, cr: a }, r0 + a, r0, r0)
                } else {
                    (K::Flat, r0, r0, r0)
                }
            }
            "ball" => (K::Ball { r: r0 + a }, r0 + a, r0 + a, r0 + a),
            "bull" => {
                let cr = t
                    .corner_radius
                    .filter(|c| *c > 0.0 && *c <= r0)
                    .ok_or("bull tool needs 0 < corner_radius <= radius")?;
                (
                    K::Bull { flat: r0 - cr, cr: cr + a },
                    r0 + a,
                    (cr + a).max(0.5 * r0),
                    cr + a,
                )
            }
            "tapered_ball" => {
                let rho = t
                    .tip_radius
                    .filter(|c| *c > 0.0 && *c < r0)
                    .ok_or("tapered_ball needs 0 < tip_radius < radius")?;
                let ang = t
                    .angle_deg
                    .filter(|c| *c > 0.0 && *c < 45.0)
                    .ok_or("tapered_ball needs angle_deg in (0, 45)")?;
                notes.push(format!(
                    "angle_deg {ang} is taken as per side from the axis (the catalog does not say)"
                ));
                let (s, c) = ang.to_radians().sin_cos();
                let rho = rho + a;
                (
                    K::Taper { rho, join: rho * c, s, c, cot: c / s },
                    r0 + a / c,
                    rho,
                    rho,
                )
            }
            "vee" => {
                if a > 0.0 {
                    return Err("an allowance on a vee tip is not supported".into());
                }
                let ang = t
                    .angle_deg
                    .filter(|c| *c > 0.0 && *c < 89.0)
                    .ok_or("vee needs angle_deg in (0, 89)")?;
                let tr = t.tip_radius.unwrap_or(0.0).max(0.0);
                (K::Vee { t: tr, cot: 1.0 / ang.to_radians().tan() }, r0, 0.5 * r0, tr.max(0.2))
            }
            other => return Err(format!("unknown tip {other:?}")),
        };
        let flute = t.flute + a;
        let mut p = Prof {
            k,
            rcut: r,
            shr: 0.0,
            flute,
            shift: a,
            flat: matches!(k, K::Flat),
            rho,
            feat,
            notes,
        };
        if p.h(r) > flute {
            let (mut lo, mut hi) = (0.0, r);
            for _ in 0..80 {
                let m = 0.5 * (lo + hi);
                if p.h(m) > flute {
                    hi = m;
                } else {
                    lo = m;
                }
            }
            p.rcut = lo;
        }
        p.rcut = (p.rcut - SHRINK).max(1e-6);
        let shank = match t.shank {
            Some(s) if s > 0.0 => s / 2.0 + a,
            _ => {
                p.notes
                    .push("shank diameter unknown, taken as the cutting diameter".into());
                r
            }
        };
        p.shr = (shank.max(p.rcut + SHRINK) - SHRINK).max(p.rcut);
        if t.stickout.is_none() {
            p.notes
                .push("stickout unknown, the holder is not modelled".into());
        }
        Ok(p)
    }


    pub fn h(&self, r: f64) -> f64 {
        match self.k {
            K::Flat => 0.0,
            K::Ball { r: big } => big - (big * big - r * r).max(0.0).sqrt(),
            K::Bull { flat, cr } => {
                if r <= flat {
                    0.0
                } else {
                    let d = r - flat;
                    cr - (cr * cr - d * d).max(0.0).sqrt()
                }
            }
            K::Taper { rho, join, s, c, cot } => {
                if r <= join {
                    rho - (rho * rho - r * r).max(0.0).sqrt()
                } else {
                    rho * (1.0 - s) + (r - join) * cot + 0.0 * c
                }
            }
            K::Vee { t, cot } => (r - t).max(0.0) * cot,
        }
    }

    /// Radius that maximises `g r - h(r)` over [0, rcut].
    pub fn rstar(&self, g: f64) -> f64 {
        // A slope below this is flat for a flat or bull tip: the contact stays at the centre.
        let g = if g < 1e-4 { 0.0 } else { g };
        let r = match self.k {
            K::Flat => {
                if g > 0.0 {
                    self.rcut
                } else {
                    0.0
                }
            }
            K::Ball { r } => r * g / (1.0 + g * g).sqrt(),
            K::Bull { flat, cr } => {
                if g > 0.0 {
                    flat + cr * g / (1.0 + g * g).sqrt()
                } else {
                    0.0
                }
            }
            K::Taper { rho, cot, .. } => {
                if g < cot {
                    rho * g / (1.0 + g * g).sqrt()
                } else {
                    self.rcut
                }
            }
            K::Vee { t, cot } => {
                if g <= 0.0 {
                    0.0
                } else if g < cot {
                    t
                } else {
                    self.rcut
                }
            }
        };
        r.min(self.rcut)
    }

    /// Distance from a point to the cutting surface, in the (radius, height above tip) half-plane.
    pub fn gap(&self, rp: f64, dz: f64) -> f64 {
        let f = |r: f64| (rp - r).hypot(dz - self.h(r));
        let n = 64usize;
        let (mut bi, mut bv) = (0usize, f64::INFINITY);
        for i in 0..=n {
            let v = f(self.rcut * i as f64 / n as f64);
            if v < bv {
                bv = v;
                bi = i;
            }
        }
        let step = self.rcut / n as f64;
        let (mut lo, mut hi) = ((bi as f64 - 1.0).max(0.0) * step, ((bi + 1) as f64 * step).min(self.rcut));
        let phi = 0.618_033_988_749_894_9;
        for _ in 0..40 {
            let (a, b) = (hi - phi * (hi - lo), lo + phi * (hi - lo));
            if f(a) < f(b) {
                hi = b;
            } else {
                lo = a;
            }
        }
        bv = bv.min(f(0.5 * (lo + hi)));
        let top = self.h(self.rcut);
        if dz >= top {
            bv = bv.min((rp - self.rcut).hypot(dz - dz.min(self.flute)));
        }
        bv
    }

    /// Distance between passes (along the surface) that leaves a cusp of `s`.
    pub fn surface_step(&self, s: f64) -> f64 {
        (8.0 * self.rho.max(1e-3) * s).sqrt().min(2.0 * self.rcut)
    }
}
