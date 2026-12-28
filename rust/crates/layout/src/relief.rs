//! A picture made into a closed solid that can be cut and measured against: light is high, or a dark figure is
//! rounded up out of a flat ground.
use crate::place::n;
use millroom_cam::flat::opt;
use serde_json::{json, Value};

/// Brightness 0 to 1, row by row from the top. What is transparent is white.
pub struct Picture {
    pub w: usize,
    pub h: usize,
    pub light: Vec<f32>,
}

const PIXELS: usize = 60_000_000;

pub fn decode(raw: &[u8]) -> Result<Picture, String> {
    let bad = |e: String| format!("the picture cannot be read: {e}");
    let (w, h, step, data) = if raw.starts_with(b"\x89PNG") {
        let mut d = png::Decoder::new_with_limits(std::io::Cursor::new(raw), png::Limits { bytes: 4 * PIXELS });
        d.set_transformations(png::Transformations::normalize_to_color8());
        let mut r = d.read_info().map_err(|e| bad(e.to_string()))?;
        let size = r.output_buffer_size().filter(|s| *s <= 4 * PIXELS).ok_or("the picture is too large")?;
        let mut buffer = vec![0; size];
        let info = r.next_frame(&mut buffer).map_err(|e| bad(e.to_string()))?;
        (info.width as usize, info.height as usize, info.color_type.samples(), buffer)
    } else if raw.starts_with(b"\xff\xd8") {
        use zune_jpeg::zune_core::{bytestream::ZCursor, colorspace::ColorSpace, options::DecoderOptions};
        let options = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB).set_max_width(12000).set_max_height(12000);
        let mut d = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(raw), options);
        let data = d.decode().map_err(|e| bad(e.to_string()))?;
        let (w, h) = d.dimensions().ok_or("the picture has no size")?;
        (w, h, 3, data)
    } else {
        return Err("the picture must be PNG or JPEG".into());
    };
    if w < 2 || h < 2 || data.len() < w * h * step {
        return Err("the picture is too small".into());
    }
    let light = data.chunks_exact(step).take(w * h).map(|p| {
        let grey = if step < 3 { p[0] as f32 } else { 0.2126 * p[0] as f32 + 0.7152 * p[1] as f32 + 0.0722 * p[2] as f32 } / 255.0;
        let solid = if step % 2 == 0 { p[step - 1] as f32 / 255.0 } else { 1.0 };
        1.0 - solid * (1.0 - grey)
    });
    Ok(Picture { w, h, light: light.collect() })
}

/// The average of the picture in every cell, from the bottom row up.
fn sampled(p: &Picture, nx: usize, ny: usize) -> Vec<f64> {
    let mut out = Vec::with_capacity(nx * ny);
    let span = |i: usize, n: usize, all: usize| {
        let a = i * all / n;
        a..((i + 1) * all).div_ceil(n).clamp(a + 1, all)
    };
    for j in (0..ny).rev() {
        for i in 0..nx {
            let (xs, ys) = (span(i, nx, p.w), span(j, ny, p.h));
            let count = xs.len() * ys.len();
            let sum: f64 = ys.map(|y| p.light[y * p.w..][xs.clone()].iter().map(|v| *v as f64).sum::<f64>()).sum();
            out.push(sum / count as f64);
        }
    }
    out
}

/// Distance in cells from every cell to the nearest one that is not `inside`, outside the picture counted as not.
fn distance(inside: &[bool], nx: usize, ny: usize) -> Vec<f64> {
    // two passes of the lower envelope of parabolas, on a field with one row and column more all around
    let (w, h) = (nx + 2, ny + 2);
    let mut f = vec![0.0; w * h];
    for j in 0..ny {
        for i in 0..nx {
            if inside[j * nx + i] {
                f[(j + 1) * w + i + 1] = 1.0e12;
            }
        }
    }
    let pass = |line: &mut [f64]| {
        let (mut at, mut from) = (vec![0usize], vec![f64::NEG_INFINITY]);
        for q in 1..line.len() {
            loop {
                let v = *at.last().expect("one");
                let s = ((line[q] + (q * q) as f64) - (line[v] + (v * v) as f64)) / (2 * (q - v)) as f64;
                if s <= *from.last().expect("one") {
                    at.pop();
                    from.pop();
                } else {
                    at.push(q);
                    from.push(s);
                    break;
                }
            }
        }
        let old = line.to_vec();
        let mut k = 0;
        for (q, v) in line.iter_mut().enumerate() {
            while k + 1 < at.len() && from[k + 1] < q as f64 {
                k += 1;
            }
            *v = (q as f64 - at[k] as f64).powi(2) + old[at[k]];
        }
    };
    for row in f.chunks_mut(w) {
        pass(row);
    }
    for i in 0..w {
        let mut column: Vec<f64> = (0..h).map(|j| f[j * w + i]).collect();
        pass(&mut column);
        for (j, v) in column.into_iter().enumerate() {
            f[j * w + i] = v;
        }
    }
    (0..ny).flat_map(|j| (0..nx).map(move |i| (j, i))).map(|(j, i)| f[(j + 1) * w + i + 1].sqrt()).collect()
}

/// Three box averages after each other, close to a Gaussian.
fn smooth(z: &mut [f64], nx: usize, ny: usize, r: usize) {
    if r == 0 {
        return;
    }
    let line = |v: &[f64]| -> Vec<f64> {
        let at = |i: isize| v[i.clamp(0, v.len() as isize - 1) as usize];
        let r = r as isize;
        let mut sum: f64 = (-r..=r).map(at).sum();
        (0..v.len() as isize)
            .map(|i| {
                let out = sum / (2 * r + 1) as f64;
                sum += at(i + r + 1) - at(i - r);
                out
            })
            .collect()
    };
    for _ in 0..3 {
        for row in z.chunks_mut(nx) {
            row.copy_from_slice(&line(row));
        }
        for i in 0..nx {
            let column: Vec<f64> = (0..ny).map(|j| z[j * nx + i]).collect();
            for (j, v) in line(&column).into_iter().enumerate() {
                z[j * nx + i] = v;
            }
        }
    }
}

/// The solid as a binary STL, and what was made. `plan`: width, depth, and as wanted x, y (lower left corner, else in
/// the middle), style grey or rounded, invert, round, smooth, detail.
pub fn relief(picture: &Picture, stock: &[f64; 6], plan: &Value) -> Result<(Vec<u8>, Value), String> {
    let get = |k: &str| opt(plan, k, "plan");
    let need = |k: &str, why: &str| get(k)?.filter(|v| *v > 0.0).ok_or(format!("plan.{k} required: {why}"));
    let width = need("width", "how wide the picture gets, mm")?;
    let depth = need("depth", "from the highest to the lowest place of the relief, mm")?;
    let height = width * picture.h as f64 / picture.w as f64;
    if stock[5] - stock[2] - depth < 1.0 {
        return Err("plan.depth leaves less than 1 mm of the board".into());
    }
    let x = get("x")?.unwrap_or((stock[0] + stock[3] - width) / 2.0);
    let y = get("y")?.unwrap_or((stock[1] + stock[4] - height) / 2.0);
    if x < stock[0] - 1e-6 || y < stock[1] - 1e-6 || x + width > stock[3] + 1e-6 || y + height > stock[4] + 1e-6 {
        return Err(format!("the relief is {} x {} mm and does not fit on the board there", n(width), n(height)));
    }
    let long = width.max(height);
    let c = get("detail")?.unwrap_or((long / 400.0).max(0.15)).max(long / 700.0);
    let (nx, ny) = (((width / c).round() as usize).max(2), ((height / c).round() as usize).max(2));
    let mut light = sampled(picture, nx, ny);
    if plan["invert"] == true {
        light.iter_mut().for_each(|v| *v = 1.0 - *v);
    }
    let style = plan["style"].as_str().unwrap_or("grey");
    let mut z: Vec<f64> = match style {
        "grey" => {
            // the whole depth is used, whatever contrast the picture has
            let (lo, hi) = light.iter().fold((1.0f64, 0.0f64), |(a, b), v| (a.min(*v), b.max(*v)));
            if hi - lo < 0.02 {
                return Err("the picture has one brightness all over".into());
            }
            light.iter().map(|v| (v - hi) / (hi - lo) * depth).collect()
        }
        "rounded" => {
            let inside: Vec<bool> = light.iter().map(|v| *v < 0.5).collect();
            if inside.iter().all(|v| *v) || !inside.iter().any(|v| *v) {
                return Err("rounded needs a dark figure on a light ground, or invert".into());
            }
            let round = get("round")?.unwrap_or(depth).max(c);
            distance(&inside, nx, ny).into_iter().map(|d| ((d * c - c / 2.0).max(0.0) / round).min(1.0)).map(|t| -depth + depth * (1.0 - (1.0 - t).powi(2)).sqrt()).collect()
        }
        _ => return Err("plan.style must be grey or rounded".into()),
    };
    let soft = get("smooth")?.unwrap_or(c).max(0.0);
    smooth(&mut z, nx, ny, (soft / c).round() as usize);

    // heights at the middle of every cell; the ends are moved out to the edge of the picture
    let axis = |lo: f64, size: f64, count: usize, a: f64, b: f64| {
        let mut v: Vec<(f64, Option<usize>)> = (0..count).map(|i| (lo + size * i as f64 / (count - 1) as f64, Some(i))).collect();
        if lo - a > 0.02 {
            v.splice(0..0, [(a, None), (lo - 0.01, None)]);
        }
        if b - lo - size > 0.02 {
            v.extend([(lo + size + 0.01, None), (b, None)]);
        }
        v
    };
    let (xs, ys) = (axis(x, width, nx, stock[0], stock[3]), axis(y, height, ny, stock[1], stock[4]));
    let (w, h) = (xs.len(), ys.len());
    let top = |i: usize, j: usize| -> [f64; 3] {
        let z = match (xs[i].1, ys[j].1) {
            (Some(i), Some(j)) => z[j * nx + i],
            _ => 0.0,
        };
        [xs[i].0, ys[j].0, stock[5] + z]
    };
    let low = |p: [f64; 3]| [p[0], p[1], stock[2]];
    let mut out = vec![0u8; 84];
    let mut count = 0u32;
    let mut face = |t: [[f64; 3]; 3]| {
        out.extend([0; 12]);
        t.iter().flatten().for_each(|v| out.extend((*v as f32).to_le_bytes()));
        out.extend([0; 2]);
        count += 1;
    };
    for j in 0..h - 1 {
        for i in 0..w - 1 {
            let (a, b, d, e) = (top(i, j), top(i + 1, j), top(i + 1, j + 1), top(i, j + 1));
            face([a, b, d]);
            face([a, d, e]);
        }
    }
    let rim: Vec<[f64; 3]> =
        (0..w - 1).map(|i| top(i, 0)).chain((0..h - 1).map(|j| top(w - 1, j))).chain((1..w).rev().map(|i| top(i, h - 1))).chain((1..h).rev().map(|j| top(0, j))).collect();
    let middle = [(stock[0] + stock[3]) / 2.0, (stock[1] + stock[4]) / 2.0, stock[2]];
    for (k, a) in rim.iter().enumerate() {
        let b = rim[(k + 1) % rim.len()];
        face([*a, low(*a), low(b)]);
        face([*a, low(b), b]);
        face([middle, low(b), low(*a)]);
    }
    out[80..84].copy_from_slice(&count.to_le_bytes());
    let r2 = |v: f64| n((v * 100.0).round() / 100.0);
    Ok((out, json!({"style": style, "x": r2(x), "y": r2(y), "width": r2(width), "height": r2(height), "depth": n(depth), "detail_mm": r2(c), "triangles": count})))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    fn triangles(stl: &[u8]) -> Vec<[[f32; 3]; 3]> {
        stl[84..].chunks_exact(50).map(|t| [0, 1, 2].map(|c| [0, 1, 2].map(|k| f32::from_le_bytes(t[12 + c * 12 + k * 4..][..4].try_into().unwrap())))).collect()
    }

    #[test]
    fn a_dark_disc_becomes_a_closed_dome() {
        let (w, h) = (200, 100);
        let light = (0..w * h).map(|k| if ((k % w) as f64 - 99.5).hypot((k / w) as f64 - 49.5) < 40.0 { 0.0 } else { 1.0 }).collect();
        let p = Picture { w, h, light };
        let plan = json!({"width": 100, "depth": 4, "round": 20, "style": "rounded", "smooth": 0, "detail": 0.5});
        let (stl, facts) = relief(&p, &[0.0, 0.0, -10.0, 120.0, 80.0, 0.0], &plan).unwrap();
        assert_eq!((facts["x"].as_f64(), facts["y"].as_f64(), facts["height"].as_f64()), (Some(10.0), Some(15.0), Some(50.0)));
        let t = triangles(&stl);
        // every edge is used once in each direction: nothing is open
        let mut edges: HashMap<_, i32> = HashMap::new();
        let key = |p: [f32; 3]| p.map(f32::to_bits);
        for f in &t {
            for k in 0..3 {
                *edges.entry((key(f[k]), key(f[(k + 1) % 3]))).or_default() += 1;
            }
        }
        assert!(edges.iter().all(|((a, b), c)| *c == 1 && edges.get(&(*b, *a)) == Some(&1)));
        let volume: f64 = t.iter().map(|f| f.map(|p| p.map(|v| v as f64))).map(|[a, b, c]| (a[0] * (b[1] * c[2] - b[2] * c[1]) - a[1] * (b[0] * c[2] - b[2] * c[0]) + a[2] * (b[0] * c[1] - b[1] * c[0])) / 6.0).sum();
        // half an ellipsoid of 20 x 20 x 4 stands in a pocket of 100 x 50 x 4
        let want = 120.0 * 80.0 * 10.0 - 100.0 * 50.0 * 4.0 + 2.0 / 3.0 * std::f64::consts::PI * 20.0 * 20.0 * 4.0;
        assert!((volume - want).abs() < 150.0, "{volume} {want}");
        let at = |x: f32, y: f32| t.iter().flatten().filter(|p| (p[0] - x).abs() < 0.3 && (p[1] - y).abs() < 0.3).map(|p| p[2]).fold(-9.0, f32::max);
        assert!(at(60.0, 40.0) > -0.05 && at(15.0, 20.0) < -3.95 && at(5.0, 5.0) <= 0.0);
    }

    #[test]
    fn grey_uses_the_whole_depth_and_keeps_the_picture_the_right_way_up() {
        let p = Picture { w: 10, h: 10, light: (0..100).map(|k| 0.8 - 0.05 * (k / 10) as f32).collect() };
        let (stl, _) = relief(&p, &[0.0, 0.0, -10.0, 50.0, 50.0, 0.0], &json!({"width": 50, "depth": 3, "smooth": 0, "detail": 5})).unwrap();
        let t = triangles(&stl);
        let row = |y: f32| t.iter().flatten().filter(|p| (p[1] - y).abs() < 0.1 && p[2] > -9.0).map(|p| p[2]).fold(-9.0, f32::max);
        assert!((row(50.0) - 0.0).abs() < 1e-3 && (row(0.0) + 3.0).abs() < 1e-3);
        assert!(relief(&p, &[0.0, 0.0, -10.0, 40.0, 50.0, 0.0], &json!({"width": 50, "depth": 3})).is_err());
    }
}
