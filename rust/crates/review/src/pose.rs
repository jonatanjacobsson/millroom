//! A tiny insertion-ordered axis map, like the reference's dict of X/Y/Z/A.

pub const AX: [char; 4] = ['X', 'Y', 'Z', 'A'];

#[derive(Clone, Copy, Default, Debug)]
pub struct Pose {
    n: u8,
    ax: [u8; 4],
    v: [f64; 4],
}

impl Pose {
    pub fn get(&self, a: u8) -> Option<f64> {
        (0..self.n as usize)
            .find(|&i| self.ax[i] == a)
            .map(|i| self.v[i])
    }
    pub fn contains(&self, a: u8) -> bool {
        (0..self.n as usize).any(|i| self.ax[i] == a)
    }
    pub fn set(&mut self, a: u8, value: f64) {
        for i in 0..self.n as usize {
            if self.ax[i] == a {
                self.v[i] = value;
                return;
            }
        }
        let i = self.n as usize;
        self.ax[i] = a;
        self.v[i] = value;
        self.n += 1;
    }
    pub fn remove(&mut self, a: u8) {
        if let Some(i) = (0..self.n as usize).find(|&i| self.ax[i] == a) {
            for k in i..self.n as usize - 1 {
                self.ax[k] = self.ax[k + 1];
                self.v[k] = self.v[k + 1];
            }
            self.n -= 1;
        }
    }
    pub fn is_empty(&self) -> bool {
        self.n == 0
    }
    pub fn has_xyz(&self) -> bool {
        self.contains(0) && self.contains(1) && self.contains(2)
    }
    pub fn update(&mut self, other: &Pose) {
        for (a, v) in other.iter() {
            self.set(a, v);
        }
    }
    pub fn iter(&self) -> impl Iterator<Item = (u8, f64)> + '_ {
        (0..self.n as usize).map(|i| (self.ax[i], self.v[i]))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_insertion_order() {
        let mut p = Pose::default();
        p.set(0, 1.0);
        p.set(1, 2.0);
        p.set(0, 3.0);
        p.remove(0);
        p.set(0, 4.0);
        let v: Vec<_> = p.iter().collect();
        assert_eq!(v, vec![(1, 2.0), (0, 4.0)]);
    }
}
