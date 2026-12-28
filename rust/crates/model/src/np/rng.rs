//! `np.random.default_rng(seed)`: PCG64 seeded by a SeedSequence, and the draws the scripts make.
const MULT: u128 = 0x2360ed051fc65da44385df649fccf645;

pub struct Rng {
    state: u128,
    inc: u128,
    half: Option<u32>,
}

fn seed_words(seed: u64) -> [u64; 4] {
    const MULT_A: u32 = 0x931e8875;
    let mut a: u32 = 0x43b0d7e5;
    let mut hashmix = |mut v: u32| {
        v ^= a;
        a = a.wrapping_mul(MULT_A);
        v = v.wrapping_mul(a);
        v ^ (v >> 16)
    };
    let mix = |x: u32, y: u32| {
        let r = x.wrapping_mul(0xca01f9dd).wrapping_sub(y.wrapping_mul(0x4973f715));
        r ^ (r >> 16)
    };
    let entropy = [seed as u32, (seed >> 32) as u32, 0, 0];
    let mut pool = entropy.map(&mut hashmix);
    for from in 0..4 {
        for to in 0..4 {
            if from != to {
                pool[to] = mix(pool[to], hashmix(pool[from]));
            }
        }
    }
    let mut b: u32 = 0x8b51f9dd;
    let words: [u32; 8] = std::array::from_fn(|i| {
        let mut v = pool[i % 4] ^ b;
        b = b.wrapping_mul(0x58f38ded);
        v = v.wrapping_mul(b);
        v ^ (v >> 16)
    });
    std::array::from_fn(|i| words[2 * i] as u64 | (words[2 * i + 1] as u64) << 32)
}

impl Rng {
    pub fn new(seed: u64) -> Self {
        let w = seed_words(seed);
        let wide = |a: u64, b: u64| (a as u128) << 64 | b as u128;
        let mut rng = Rng { state: 0, inc: wide(w[2], w[3]) << 1 | 1, half: None };
        rng.step();
        rng.state = rng.state.wrapping_add(wide(w[0], w[1]));
        rng.step();
        rng
    }

    fn step(&mut self) {
        self.state = self.state.wrapping_mul(MULT).wrapping_add(self.inc);
    }

    fn next64(&mut self) -> u64 {
        self.step();
        ((self.state >> 64) as u64 ^ self.state as u64).rotate_right((self.state >> 122) as u32)
    }

    fn next32(&mut self) -> u32 {
        if let Some(v) = self.half.take() {
            return v;
        }
        let v = self.next64();
        self.half = Some((v >> 32) as u32);
        v as u32
    }

    /// 0..=top, for a top below 2^32 - 1.
    fn bounded(&mut self, top: usize) -> usize {
        let top = u32::try_from(top).expect("fewer than 2^32 choices");
        if top == 0 {
            return 0;
        }
        let n = top + 1;
        let mut m = self.next32() as u64 * n as u64;
        if (m as u32) < n {
            let least = (u32::MAX - top) % n;
            while (m as u32) < least {
                m = self.next32() as u64 * n as u64;
            }
        }
        (m >> 32) as usize
    }

    pub fn random(&mut self) -> f64 {
        (self.next64() >> 11) as f64 / (1u64 << 53) as f64
    }

    /// `rng.random(n)`
    pub fn randoms(&mut self, n: usize) -> Vec<f64> {
        (0..n).map(|_| self.random()).collect()
    }

    /// `rng.choice(len(p), size=n, p=p)`
    pub fn choice(&mut self, p: &[f64], n: usize) -> Vec<usize> {
        let mut total = 0.0;
        let mut cdf: Vec<f64> = p
            .iter()
            .map(|v| {
                total += v;
                total
            })
            .collect();
        cdf.iter_mut().for_each(|v| *v /= total);
        (0..n)
            .map(|_| {
                let u = self.random();
                cdf.partition_point(|c| *c <= u)
            })
            .collect()
    }

    fn shuffle(&mut self, data: &mut [usize], first: usize) {
        for i in (first..data.len()).rev() {
            let j = self.bounded(i);
            data.swap(i, j);
        }
    }

    /// `rng.choice(n, size=size, replace=False)`
    pub fn sample(&mut self, n: usize, size: usize) -> Vec<usize> {
        assert!(size <= n, "Cannot take a larger sample than population when replace is False");
        if n > 10000 && size > n / 50 {
            let mut all: Vec<usize> = (0..n).collect();
            self.shuffle(&mut all, (n - size).max(1));
            return all.split_off(n - size);
        }
        let mut seen = std::collections::HashSet::new();
        let mut out = Vec::with_capacity(size);
        for j in n - size..n {
            let v = self.bounded(j);
            let v = if seen.insert(v) { v } else { j };
            seen.insert(v);
            out.push(v);
        }
        self.shuffle(&mut out, 1);
        out
    }
}
