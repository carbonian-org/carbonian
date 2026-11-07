//! Exact time: a fraction of i64 over i64, always reduced with a positive denominator (cycles are exact, never
//! 0.30000000000000004), the arithmetic done in i128 so a product cannot overflow on the way.

use std::cmp::Ordering;
use std::ops::{Add, Div, Mul, Neg, Sub};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct Frac {
    n: i64,
    d: i64,
}

fn gcd(mut a: i128, mut b: i128) -> i128 {
    while b != 0 {
        (a, b) = (b, a % b);
    }
    a.abs()
}

impl Frac {
    /// The least common multiple of two fractions, as Strudel's `Fraction.lcm`: lcm of the numerators over gcd of the denominators.
    #[must_use]
    pub fn lcm(self, o: Frac) -> Frac {
        if self.n == 0 || o.n == 0 {
            return Frac::ZERO;
        }
        let (a, b) = (i128::from(self.n).abs(), i128::from(o.n).abs());
        let l = a / gcd(a, b) * b;
        Frac::make(l, gcd(i128::from(self.d), i128::from(o.d)).max(1))
    }

    pub const ZERO: Frac = Frac { n: 0, d: 1 };
    pub const ONE: Frac = Frac { n: 1, d: 1 };

    fn make(n: i128, d: i128) -> Frac {
        assert!(d != 0, "fraction with a zero denominator");
        let g = gcd(n, d).max(1);
        let (mut n, mut d) = (n / g, d / g);
        if d < 0 {
            (n, d) = (-n, -d);
        }
        Frac { n: i64::try_from(n).unwrap_or(i64::MAX), d: i64::try_from(d).unwrap_or(i64::MAX) }
    }

    #[must_use]
    pub fn new(n: i64, d: i64) -> Frac {
        Frac::make(i128::from(n), i128::from(d))
    }

    #[must_use]
    pub fn int(n: i64) -> Frac {
        Frac { n, d: 1 }
    }

    /// The nearest simple fraction (a continued fraction, denominators up to a million): 0.25 is 1/4, 0.1 is 1/10.
    #[must_use]
    pub fn from_f64(x: f64) -> Frac {
        if !x.is_finite() {
            return Frac::ZERO;
        }
        let neg = x < 0.0;
        let x = x.abs();
        let (mut h0, mut h1, mut k0, mut k1) = (0i128, 1i128, 1i128, 0i128);
        let mut y = x;
        for _ in 0..40 {
            let a = y.floor();
            let ai = a as i128;
            let (h2, k2) = (ai * h1 + h0, ai * k1 + k0);
            if k2 > 1_000_000 {
                break;
            }
            (h0, h1, k0, k1) = (h1, h2, k1, k2);
            let frac = y - a;
            if (h1 as f64 / k1 as f64 - x).abs() < 1e-12 || frac < 1e-12 {
                break;
            }
            y = 1.0 / frac;
        }
        let f = Frac::make(h1, k1.max(1));
        if neg { -f } else { f }
    }

    #[must_use]
    pub fn to_f64(self) -> f64 {
        self.n as f64 / self.d as f64
    }

    /// The whole cycle this time is in (floor).
    #[must_use]
    pub fn sam(self) -> Frac {
        Frac::int(self.n.div_euclid(self.d))
    }

    #[must_use]
    pub fn next_sam(self) -> Frac {
        self.sam() + Frac::ONE
    }

    #[must_use]
    pub fn floor_i64(self) -> i64 {
        self.n.div_euclid(self.d)
    }

    #[must_use]
    pub fn is_zero(self) -> bool {
        self.n == 0
    }

    #[must_use]
    pub fn min(self, o: Frac) -> Frac {
        if self <= o { self } else { o }
    }

    #[must_use]
    pub fn max(self, o: Frac) -> Frac {
        if self >= o { self } else { o }
    }

    /// "1/3", or "2" for a whole number, as JavaScript's Fraction prints it.
    #[must_use]
    pub fn show(self) -> String {
        if self.d == 1 { self.n.to_string() } else { format!("{}/{}", self.n, self.d) }
    }
}

impl Add for Frac {
    type Output = Frac;
    fn add(self, o: Frac) -> Frac {
        Frac::make(i128::from(self.n) * i128::from(o.d) + i128::from(o.n) * i128::from(self.d), i128::from(self.d) * i128::from(o.d))
    }
}

impl Sub for Frac {
    type Output = Frac;
    fn sub(self, o: Frac) -> Frac {
        self + -o
    }
}

impl Mul for Frac {
    type Output = Frac;
    fn mul(self, o: Frac) -> Frac {
        Frac::make(i128::from(self.n) * i128::from(o.n), i128::from(self.d) * i128::from(o.d))
    }
}

impl Div for Frac {
    type Output = Frac;
    fn div(self, o: Frac) -> Frac {
        Frac::make(i128::from(self.n) * i128::from(o.d), i128::from(self.d) * i128::from(o.n))
    }
}

impl Neg for Frac {
    type Output = Frac;
    fn neg(self) -> Frac {
        Frac { n: -self.n, d: self.d }
    }
}

impl PartialOrd for Frac {
    fn partial_cmp(&self, o: &Frac) -> Option<Ordering> {
        Some(self.cmp(o))
    }
}

impl Ord for Frac {
    fn cmp(&self, o: &Frac) -> Ordering {
        (i128::from(self.n) * i128::from(o.d)).cmp(&(i128::from(o.n) * i128::from(self.d)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arithmetic_is_exact() {
        let third = Frac::new(1, 3);
        assert_eq!(third + third + third, Frac::ONE);
        assert_eq!(Frac::new(2, 4), Frac::new(1, 2));
        assert_eq!(Frac::new(1, -2), Frac::new(-1, 2));
        assert_eq!(third * Frac::int(3), Frac::ONE);
        assert_eq!(Frac::new(7, 2).sam(), Frac::int(3));
        assert_eq!(Frac::new(-1, 2).sam(), Frac::int(-1));
        assert!(Frac::new(1, 3) < Frac::new(1, 2));
    }

    #[test]
    fn floats_become_simple_fractions() {
        assert_eq!(Frac::from_f64(0.25), Frac::new(1, 4));
        assert_eq!(Frac::from_f64(0.1), Frac::new(1, 10));
        assert_eq!(Frac::from_f64(1.0 / 3.0), Frac::new(1, 3));
        assert_eq!(Frac::from_f64(-1.5), Frac::new(-3, 2));
        assert_eq!(Frac::from_f64(2.0), Frac::int(2));
    }

    #[test]
    fn show_like_the_js_engine() {
        assert_eq!(Frac::new(5, 12).show(), "5/12");
        assert_eq!(Frac::int(2).show(), "2");
    }
}
