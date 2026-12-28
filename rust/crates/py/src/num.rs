//! Python numbers. `5` and `5.0` print differently, and the NC text and revision digests depend on it.
use crate::{format_g, repr_float};
use serde_json::Value;

#[derive(Clone, Copy, Debug)]
pub enum Num {
    I(i64),
    F(f64),
}
use Num::{F, I};

impl Num {
    pub fn f(self) -> f64 {
        match self {
            I(v) => v as f64,
            F(v) => v,
        }
    }

    fn both(self, o: Num, int: fn(i64, i64) -> Option<i64>, float: fn(f64, f64) -> f64) -> Num {
        if let (I(a), I(b)) = (self, o) {
            if let Some(v) = int(a, b) {
                return I(v);
            }
        }
        F(float(self.f(), o.f()))
    }

    /// `round(v, digits)`: correctly rounded, ties to even, an int stays an int.
    pub fn round(self, digits: usize) -> Num {
        match self {
            I(v) => I(v),
            F(v) => F(round(v, digits)),
        }
    }

    /// Python `min(a, b)`: the first of equals.
    pub fn min(self, o: Num) -> Num {
        if o < self { o } else { self }
    }

    pub fn max(self, o: Num) -> Num {
        if o > self { o } else { self }
    }

    pub fn abs(self) -> Num {
        match self {
            I(v) => v.checked_abs().map_or(F((v as f64).abs()), I),
            F(v) => F(v.abs()),
        }
    }

    /// `format(v, "g")`.
    pub fn g(self) -> String {
        format_g(self.f())
    }

    pub fn json(self) -> Value {
        match self {
            I(v) => Value::from(v),
            F(v) => Value::from(v),
        }
    }
}

impl PartialEq for Num {
    fn eq(&self, o: &Num) -> bool {
        self.f() == o.f()
    }
}

impl PartialOrd for Num {
    fn partial_cmp(&self, o: &Num) -> Option<std::cmp::Ordering> {
        self.f().partial_cmp(&o.f())
    }
}

impl std::ops::Add for Num {
    type Output = Num;
    fn add(self, o: Num) -> Num {
        self.both(o, i64::checked_add, |a, b| a + b)
    }
}
impl std::ops::Sub for Num {
    type Output = Num;
    fn sub(self, o: Num) -> Num {
        self.both(o, i64::checked_sub, |a, b| a - b)
    }
}
impl std::ops::Mul for Num {
    type Output = Num;
    fn mul(self, o: Num) -> Num {
        self.both(o, i64::checked_mul, |a, b| a * b)
    }
}
impl std::ops::Div for Num {
    type Output = Num;
    fn div(self, o: Num) -> Num {
        F(self.f() / o.f())
    }
}
impl std::ops::Neg for Num {
    type Output = Num;
    fn neg(self) -> Num {
        match self {
            I(v) => v.checked_neg().map_or(F(-(v as f64)), I),
            F(v) => F(-v),
        }
    }
}

impl From<i64> for Num {
    fn from(v: i64) -> Num {
        I(v)
    }
}
impl From<f64> for Num {
    fn from(v: f64) -> Num {
        F(v)
    }
}

/// `str(v)`.
impl std::fmt::Display for Num {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            I(v) => write!(f, "{v}"),
            F(v) => f.write_str(&repr_float(*v)),
        }
    }
}

/// `round(float, digits)`.
pub fn round(v: f64, digits: usize) -> f64 {
    if !v.is_finite() {
        return v;
    }
    format!("{v:.digits$}").parse().unwrap_or(v)
}

/// `mill.number`: an int or float (not a bool) that is finite.
pub fn number(v: &Value) -> Option<Num> {
    match v {
        Value::Number(n) => match n.as_i64() {
            Some(i) => Some(I(i)),
            None => n.as_f64().filter(|f| f.is_finite()).map(F),
        },
        _ => None,
    }
}
