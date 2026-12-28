//! Triangle meshes and STL files.
use crate::np::{self, P3};
use millroom_py::{value, Res};

pub type Tri = [usize; 3];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mesh {
    pub positions: Vec<P3>,
    pub faces: Vec<Tri>,
}

impl Mesh {
    pub fn corners(&self, f: Tri) -> [P3; 3] {
        f.map(|i| self.positions[i])
    }

    /// Signed volume. Positive when the faces look outwards.
    pub fn volume(&self) -> f64 {
        let parts: Vec<f64> = self
            .faces
            .iter()
            .map(|f| {
                let [a, b, c] = self.corners(*f);
                np::dot(a, np::cross(b, c))
            })
            .collect();
        np::sum(&parts) / 6.0
    }
}

/// The triangles of a binary STL whose size matches its triangle count.
pub fn binary_stl(raw: &[u8]) -> Option<Vec<[P3; 3]>> {
    let count = u32::from_le_bytes(raw.get(80..84)?.try_into().ok()?) as usize;
    if count == 0 || raw.len() != 84 + 50 * count {
        return None;
    }
    let number = |r: &[u8], i: usize| f32::from_le_bytes([r[i], r[i + 1], r[i + 2], r[i + 3]]) as f64;
    let triangle = |r: &[u8; 50]| std::array::from_fn(|v| std::array::from_fn(|k| number(r, 12 + 12 * v + 4 * k)));
    Some(raw[84..].as_chunks::<50>().0.iter().map(triangle).collect())
}

/// A binary STL with zero normals, as `carve_job.write_stl` writes it.
pub fn stl_bytes(mesh: &Mesh) -> Res<Vec<u8>> {
    let Ok(count) = u32::try_from(mesh.faces.len()) else { return value("Too many triangles for an STL") };
    let mut out = Vec::with_capacity(84 + 50 * mesh.faces.len());
    out.extend([0; 80]);
    out.extend(count.to_le_bytes());
    for f in &mesh.faces {
        out.extend([0; 12]);
        for v in mesh.corners(*f).iter().flatten() {
            out.extend((*v as f32).to_le_bytes());
        }
        out.extend([0; 2]);
    }
    Ok(out)
}
