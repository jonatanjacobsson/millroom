//! Pictures for the start page: what each saved program cuts, drawn from its own moves, and the picture of the
//! finished thing that was sent with a series. Only to recognise a job by. Nothing here judges a program.
use crate::app::App;
use crate::bar_picture::Bar;
use crate::series::{cutter, parse, Turn};
use crate::util::{float, list, mkdirs, read_json, rename, six, write};
use base64::Engine;
use flate2::write::ZlibEncoder;
use flate2::{Compression, Crc};
use millroom_geom::{outline, Cutter, Section, Tip};
use millroom_py::{get, item, sha256, value, Res};
use serde_json::Value;
use std::io::Write;
use std::path::Path;

/// Goes into the name of a kept picture: count it up when the drawing changes.
const VERSION: u32 = 3;
pub(crate) const WIDTH: usize = 480;
/// Drawn this much larger, then averaged.
pub(crate) const FINE: usize = 2;
const COLUMNS: f64 = 1100.0;
const LIMIT: usize = 3_000_000;
/// Wood this program leaves alone, and the surface it makes.
pub(crate) const WOOD: [f64; 3] = [0.40, 0.27, 0.18];
pub(crate) const CUT: [f64; 3] = [0.96, 0.80, 0.56];

struct Board {
    x0: f64,
    y0: f64,
    cell: f64,
    nx: usize,
    ny: usize,
    z: Vec<f32>,
    own: Vec<bool>,
}

impl Board {
    fn new(s: &[f64; 6]) -> Board {
        let (w, d) = (s[3] - s[0], s[4] - s[1]);
        let cell = w.max(d) / COLUMNS;
        let (nx, ny) = ((w / cell).ceil().max(1.0) as usize, (d / cell).ceil().max(1.0) as usize);
        Board { x0: s[0], y0: s[1], cell, nx, ny, z: vec![s[5] as f32; nx * ny], own: vec![false; nx * ny] }
    }

    fn stamp(&mut self, rows: &[(isize, isize, f32)], at: [f64; 3], own: bool) {
        let col = ((at[0] - self.x0) / self.cell).floor() as isize;
        let row = ((at[1] - self.y0) / self.cell).floor() as isize;
        for &(i, j, h) in rows {
            let (x, y) = (col + i, row + j);
            if x < 0 || y < 0 || x >= self.nx as isize || y >= self.ny as isize {
                continue;
            }
            let k = y as usize * self.nx + x as usize;
            let z = at[2] as f32 + h;
            if z < self.z[k] - 0.005 {
                self.z[k] = z;
                self.own[k] = own;
            }
        }
    }

    fn cut(&mut self, tool: &Cutter, moves: &[[f64; 6]], own: bool) {
        // A cutter thinner than a cell still leaves a line.
        let reach = tool.radius().max(self.cell * 0.5);
        let n = (reach / self.cell).ceil() as isize;
        let mut rows = Vec::new();
        for j in -n..=n {
            for i in -n..=n {
                let r = (i as f64).hypot(j as f64) * self.cell;
                if r <= reach {
                    rows.push((i, j, tool.height(r.min(tool.radius())).unwrap_or(0.0) as f32));
                }
            }
        }
        for m in moves {
            let length = (m[3] - m[0]).hypot(m[4] - m[1]);
            let steps = (length / self.cell).ceil().clamp(1.0, 20_000.0);
            for k in 0..=steps as usize {
                let t = k as f64 / steps;
                self.stamp(&rows, [0, 1, 2].map(|a| m[a] + (m[a + 3] - m[a]) * t), own);
            }
        }
    }

    /// A program that takes away almost nothing here works on wood the simulation does not know, a glued in piece
    /// for example. Then the places it goes over are what it makes.
    fn mark(&mut self, tool: &Cutter, moves: &[[f64; 6]], top: f64) {
        let r = tool.reach(0.5).max(self.cell * 0.5);
        for m in moves.iter().filter(|m| m[2].max(m[5]) < top) {
            let steps = ((m[3] - m[0]).hypot(m[4] - m[1]) / self.cell).ceil().clamp(1.0, 20_000.0);
            for k in 0..=steps as usize {
                let t = k as f64 / steps;
                let (x, y) = (m[0] + (m[3] - m[0]) * t, m[1] + (m[4] - m[1]) * t);
                let n = (r / self.cell).floor() as isize;
                for (i, j) in (-n..=n).flat_map(|j| (-n..=n).map(move |i| (i, j))) {
                    let (a, b) = (i as f64 * self.cell, j as f64 * self.cell);
                    if a.hypot(b) <= r {
                        if let Some(k) = self.at(x + a, y + b) {
                            self.own[k] = true;
                        }
                    }
                }
            }
        }
    }

    fn at(&self, x: f64, y: f64) -> Option<usize> {
        let (i, j) = ((x - self.x0) / self.cell, (y - self.y0) / self.cell);
        (i >= 0.0 && j >= 0.0 && i < self.nx as f64 && j < self.ny as f64).then(|| j as usize * self.nx + i as usize)
    }

    /// The light on the surface of a cell.
    fn light(&self, k: usize) -> f64 {
        let (i, j) = (k % self.nx, k / self.nx);
        let z = |i: usize, j: usize| self.z[j * self.nx + i] as f64;
        let dx = z((i + 1).min(self.nx - 1), j) - z(i.saturating_sub(1), j);
        let dy = z(i, (j + 1).min(self.ny - 1)) - z(i, j.saturating_sub(1));
        let n = [-dx / (2.0 * self.cell), -dy / (2.0 * self.cell), 1.0];
        let size = (n[0] * n[0] + n[1] * n[1] + 1.0).sqrt();
        0.42 + 0.68 * ((-0.55 * n[0] - 0.25 * n[1] + 0.80) / size).max(0.0)
    }

    /// Seen from the front, a little from the right and above. RGBA, width and height.
    fn draw(&self, floor: f64, top: f64) -> (Vec<u8>, usize, usize) {
        let (turn_s, turn_c) = 24f64.to_radians().sin_cos();
        let (tilt_s, tilt_c) = 50f64.to_radians().sin_cos();
        let (w, d) = (self.nx as f64 * self.cell, self.ny as f64 * self.cell);
        let (cx, cy) = (self.x0 + w / 2.0, self.y0 + d / 2.0);
        let (wide, deep) = (w * turn_c + d * turn_s, w * turn_s + d * turn_c);
        let big = WIDTH * FINE;
        let pixel = wide / big as f64;
        let tall = ((deep * tilt_s + (top - floor) * tilt_c) / pixel).ceil() as usize;
        let high = tall.max(1).div_ceil(FINE) * FINE;
        let mut out = vec![[0f32; 4]; big * high];
        let steps = (deep / pixel * 1.5).ceil() as usize;
        for col in 0..big {
            let u = (col as f64 + 0.5) * pixel - wide / 2.0;
            let mut filled = 0usize; // rows from below that are done
            let mut before = false; // the cell in front is made by this program
            for k in 0..steps {
                let v = (k as f64 + 0.5) / steps as f64 * deep - deep / 2.0;
                let Some(cell) = self.at(cx + u * turn_c - v * turn_s, cy + u * turn_s + v * turn_c) else { continue };
                let z = self.z[cell] as f64;
                let row = |z: f64| (((v + deep / 2.0) * tilt_s + (z - floor) * tilt_c) / pixel).max(0.0) as usize;
                let from = filled.max(row(floor));
                if z <= floor + 0.02 {
                    filled = from; // open right through
                    before = self.own[cell];
                    continue;
                }
                let to = (row(z) + 1).min(high);
                for r in from..to {
                    // more than the step to the next sample is a wall facing the viewer
                    let wall = to - r > 2;
                    let light = if wall { 0.50 } else { self.light(cell) };
                    let base = if self.own[cell] || (wall && before) { CUT } else { WOOD };
                    let c = base.map(|c| (c * light).clamp(0.0, 1.0) as f32);
                    out[(high - 1 - r) * big + col] = [c[0], c[1], c[2], 1.0];
                }
                filled = from.max(to);
                before = self.own[cell];
            }
        }
        shrink(&out, high)
    }
}

/// The drawing in its own size, RGBA, width and height. `out` is WIDTH * FINE wide.
pub(crate) fn shrink(out: &[[f32; 4]], high: usize) -> (Vec<u8>, usize, usize) {
    let big = WIDTH * FINE;
    let (width, height) = (WIDTH, high / FINE);
    let mut pixels = Vec::with_capacity(width * height * 4);
    for y in 0..height {
        for x in 0..width {
            let mut sum = [0f32; 4];
            for (a, b) in (0..FINE).flat_map(|a| (0..FINE).map(move |b| (a, b))) {
                let p = out[(y * FINE + a) * big + x * FINE + b];
                (0..4).for_each(|i| sum[i] += p[i]);
            }
            let part = sum[3].max(1.0);
            pixels.extend([0, 1, 2].map(|i| (sum[i] / part * 255.0) as u8));
            pixels.push((sum[3] / (FINE * FINE) as f32 * 255.0) as u8);
        }
    }
    (pixels, width, height)
}

fn png(pixels: &[u8], width: usize, height: usize) -> std::io::Result<Vec<u8>> {
    let mut raw = ZlibEncoder::new(Vec::new(), Compression::default());
    for row in pixels.chunks(width * 4) {
        raw.write_all(&[1])?; // each byte as the difference to the pixel on its left
        let line: Vec<u8> = (0..row.len()).map(|i| row[i].wrapping_sub(if i < 4 { 0 } else { row[i - 4] })).collect();
        raw.write_all(&line)?;
    }
    let mut out = b"\x89PNG\r\n\x1a\n".to_vec();
    let mut chunk = |name: &[u8; 4], data: &[u8]| {
        let mut crc = Crc::new();
        crc.update(name);
        crc.update(data);
        out.extend((data.len() as u32).to_be_bytes());
        out.extend(name);
        out.extend(data);
        out.extend(crc.sum().to_be_bytes());
    };
    let mut head = Vec::new();
    head.extend((width as u32).to_be_bytes());
    head.extend((height as u32).to_be_bytes());
    head.extend([8, 6, 0, 0, 0]);
    chunk(b"IHDR", &head);
    chunk(b"IDAT", &raw.finish()?);
    chunk(b"IEND", &[]);
    Ok(out)
}

/// The shape of a cutter as the job states it. One that cannot be read is drawn as a flat end mill.
fn shape(tool: &Value) -> Cutter {
    let c = cutter(tool);
    let size = |k: &str| get(&c, k).and_then(|v| float(v).ok()).filter(|v| *v > 0.0);
    let diameter = size("diameter").unwrap_or(6.0).min(200.0);
    let flute = size("flute").unwrap_or(30.0);
    let angle = size("angle_deg").filter(|a| *a < 90.0);
    let tip = match (c["tip"].as_str().unwrap_or(""), angle) {
        ("ball", _) => Tip::Ball,
        ("bull", _) => Tip::Bull(size("corner_radius").unwrap_or(0.0).min(diameter / 2.0)),
        ("tapered_ball", Some(angle)) => match size("tip_radius") {
            Some(tip_radius) if tip_radius < diameter / 2.0 => Tip::TaperedBall { tip_radius, angle },
            _ => Tip::Ball,
        },
        ("vee", Some(angle)) => Tip::Vee { tip_radius: size("tip_radius").unwrap_or(0.0), angle },
        ("profile", _) => {
            let points: Vec<[f64; 2]> = list(&c, "profile")
                .iter()
                .filter_map(|p| Some([p.get(0)?.as_f64()?, p.get(1)?.as_f64()?]))
                .collect();
            outline(&points, diameter, flute).unwrap_or(Tip::Flat)
        }
        _ => Tip::Flat,
    };
    Cutter { tip, diameter, flute }
}

/// The moves of an earlier step of a bar: X Y Z A from and to.
fn turns(moves: &Value) -> Res<Vec<Turn>> {
    serde_json::from_value(moves.clone()).or_else(|e| value(format!("moves of an earlier step cannot be read: {e}")))
}

/// A PNG or JPEG sent as base64 text: its bytes and file ending.
fn decode(text: &str) -> Res<(Vec<u8>, &'static str)> {
    if text.len() > LIMIT / 3 * 4 + 4 {
        return value(format!("picture must be under {} MB", LIMIT / 1_000_000));
    }
    let Ok(raw) = base64::engine::general_purpose::STANDARD.decode(text.trim()) else {
        return value("picture must be a PNG or JPEG file as base64 text");
    };
    match &raw[..] {
        [0x89, b'P', b'N', b'G', ..] => Ok((raw, "png")),
        [0xff, 0xd8, 0xff, ..] => Ok((raw, "jpg")),
        _ => value("picture must be a PNG or JPEG file as base64 text"),
    }
}

impl App {
    /// Keep the picture of the finished thing. Returns its file name, which changes with its content.
    pub(crate) fn save_picture(&self, folder: &Path, text: &str) -> Res<String> {
        let (raw, kind) = decode(text)?;
        let name = format!("product-{}.{kind}", &sha256(&raw)[..8]);
        let draft = folder.join("product.tmp");
        write(&draft, raw)?;
        rename(&draft, &folder.join(&name))?;
        Ok(name)
    }

    /// The picture of one saved program, drawn once and kept until a step it stands on changes.
    pub fn step_picture(&self, n: u64, step: u64) -> Res<Vec<u8>> {
        let mut state = format!("{VERSION}");
        for k in 1..=step {
            let known = std::fs::metadata(self.series_path(n, k)).ok().and_then(|m| Some((m.len(), m.modified().ok()?)));
            state += &format!(" {k} {known:?}");
        }
        let folder = self.root.join("out/pictures");
        let start = format!("{n:03}-{step:02}-");
        let path = folder.join(format!("{start}{}.png", &sha256(state.as_bytes())[..16]));
        // One at a time: a page asks for many at once, and the machine is watched by the same server.
        let _turn = self.picture_lock.lock().unwrap_or_else(|e| e.into_inner());
        if let Ok(kept) = std::fs::read(&path) {
            return Ok(kept);
        }
        let source = self.series_path(n, step);
        if !source.is_file() {
            return value(format!("Series {n:03} has no step {step:02}"));
        }
        let raw = self.draw_step(&read_json(&source)?)?;
        mkdirs(&folder)?;
        for old in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            if old.file_name().to_string_lossy().starts_with(&start) {
                let _ = std::fs::remove_file(old.path());
            }
        }
        let draft = path.with_extension("tmp");
        write(&draft, &raw)?;
        rename(&draft, &path)?;
        Ok(raw)
    }

    fn draw_step(&self, job: &Value) -> Res<Vec<u8>> {
        parse(job)?;
        let stock = six(item(job, "stock")?)?;
        let sizes = [0, 1, 2].map(|i| stock[i + 3] - stock[i]);
        if sizes.iter().any(|s| !s.is_finite() || *s <= 0.0) {
            return value("stock has no size");
        }
        let done = |(pixels, width, height): (Vec<u8>, usize, usize)| {
            png(&pixels, width, height)
                .map_err(|e| millroom_py::PyError::new(millroom_py::Kind::Os, millroom_py::os_text(&e)))
        };
        if crate::workshop::is_bar(&stock) {
            let section = Section::read(job.get("section"), stock[5]).or_else(value)?;
            let mut bar = Bar::new(&stock, &section);
            for p in list(&self.earlier(job)?, "prior") {
                bar.cut(&shape(&p["tool"]), &turns(&p["moves"])?, false);
            }
            for (tool, moves) in self.read_bar_feeds(job)? {
                bar.cut(&shape(&tool), &moves, true);
            }
            return done(bar.draw());
        }
        let mut board = Board::new(&stock);
        for p in list(&self.earlier(job)?, "prior") {
            let moves = list(p, "moves").iter().map(six).collect::<Res<Vec<_>>>()?;
            board.cut(&shape(&p["tool"]), &moves, false);
        }
        let feeds = self.feed_moves(job)?;
        for (tool, moves) in feeds.iter() {
            board.cut(&shape(tool), moves, true);
        }
        if board.own.iter().filter(|o| **o).count() * 100 < board.own.len() {
            for (tool, moves) in feeds.iter() {
                board.mark(&shape(tool), moves, stock[5]);
            }
        }
        done(board.draw(stock[2], stock[5]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slot_is_seen_and_a_hole_is_open() {
        let mut b = Board::new(&[0.0, 0.0, -4.0, 100.0, 60.0, 0.0]);
        let tool = Cutter { tip: Tip::Flat, diameter: 6.0, flute: 20.0 };
        b.cut(&tool, &[[20.0, 30.0, -2.0, 80.0, 30.0, -2.0]], true);
        let k = b.at(50.0, 30.0).unwrap();
        assert!((b.z[k] + 2.0).abs() < 1e-3 && b.own[k]);
        assert!(!b.own[b.at(50.0, 35.0).unwrap()]);
        let solid = b.draw(-4.0, 0.0).0.chunks(4).filter(|p| p[3] == 255).count();
        b.cut(&tool, &[[40.0, 30.0, -4.2, 60.0, 30.0, -4.2]], true);
        let (pixels, w, h) = b.draw(-4.0, 0.0);
        assert!(pixels.chunks(4).filter(|p| p[3] == 255).count() < solid);
        assert_eq!(&png(&pixels, w, h).unwrap()[..4], b"\x89PNG");
    }
}
