//! Strudel's random numbers (the legacy generator, its default): a signal of random numbers in 0..1 that depends
//! only on time, so the same cycle always gives the same numbers, and `degradeBy`, `?` and `sometimes` on top of it.

use crate::frac::Frac;
use crate::pattern::Pattern;
use crate::value::Value;

fn xorwise(x: i32) -> i32 {
    let a = x.wrapping_shl(13) ^ x;
    let b = (a >> 17) ^ a;
    b.wrapping_shl(5) ^ b
}

/// The random number at time `t` (cycles): 0..1.
#[must_use]
pub fn rand_at(t: f64) -> f64 {
    let f = t / 300.0;
    let frac = f - f.trunc();
    let seed = xorwise((frac * 536_870_912.0).trunc() as i32);
    (f64::from(seed % 536_870_912) / 536_870_912.0).abs()
}

/// The signal itself.
#[must_use]
pub fn rand() -> Pattern {
    Pattern::signal(|t: Frac| rand_at(t.to_f64()))
}

/// Smooth noise: random numbers at whole cycles, joined by a smooth curve.
#[must_use]
pub fn perlin() -> Pattern {
    Pattern::signal(|t: Frac| {
        let t = t.to_f64();
        let ta = t.floor();
        let (a, b) = (rand_at(ta), rand_at(ta + 1.0));
        let x = t - ta;
        a + (6.0 * x.powi(5) - 15.0 * x.powi(4) + 10.0 * x.powi(3)) * (b - a)
    })
}

/// `pat` with the events whose random number (taken over the event's whole) is not above `amount` left out.
#[must_use]
pub fn degrade_by_with(pat: &Pattern, rand: &Pattern, amount: f64) -> Pattern {
    let keep = rand.filter_values(move |v| v.as_f64().is_some_and(|x| x > amount));
    pat.app_left(&keep, |l, _| l.clone())
}

/// `degradeBy` with the amount a pattern too: each event is dropped if the random number at its start is not above
/// the amount at its start.
#[must_use]
pub fn degrade_by_pattern(pat: &Pattern, amount: &Pattern) -> Pattern {
    let tagged = pat.app_left(amount, |l, x| {
        let mut m = std::collections::BTreeMap::new();
        m.insert("v".to_owned(), l.clone());
        m.insert("x".to_owned(), x.clone());
        Value::Map(std::sync::Arc::new(m))
    });
    let with_rand = tagged.app_left(&rand(), |l, r| l.union(&Value::control("r", r.clone())));
    with_rand.map_haps(|mut h| {
        let (Some(v), Some(x), Some(r)) = (h.value.get("v").cloned(), h.value.get("x").and_then(Value::as_f64), h.value.get("r").and_then(Value::as_f64)) else {
            return vec![h];
        };
        if r > x {
            h.value = v;
            vec![h]
        } else {
            Vec::new()
        }
    })
}

/// The other half: only the events degrade_by_with leaves out (random numbers reversed).
#[must_use]
pub fn undegrade_by(pat: &Pattern, amount: f64) -> Pattern {
    let reversed = rand().fmap(|v| Value::Num(1.0 - v.as_f64().unwrap_or(0.0)));
    degrade_by_with(pat, &reversed, amount)
}

/// `x` of the time `f(pat)`, the rest of it `pat`.
#[must_use]
pub fn sometimes_by(pat: &Pattern, x: f64, f: impl Fn(Pattern) -> Pattern) -> Pattern {
    Pattern::stack(vec![degrade_by_with(pat, &rand(), x), f(undegrade_by(pat, 1.0 - x))])
}

/// One of `children` a cycle, picked by a random number (the mini notation's `a | b | c`).
#[must_use]
pub fn choose_in_with(rand_per_cycle: &Pattern, children: Vec<Pattern>) -> Pattern {
    let n = children.len();
    Pattern::bind_inner(rand_per_cycle, move |v| {
        let i = ((v.as_f64().unwrap_or(0.0) * n as f64).floor() as usize).min(n.saturating_sub(1));
        children[i].clone()
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_time_gives_the_same_number() {
        assert!((rand_at(1.25) - rand_at(1.25)).abs() < f64::EPSILON);
        assert!((0.0..1.0).contains(&rand_at(3.5)));
        assert!((rand_at(0.0) - rand_at(300.0)).abs() < f64::EPSILON, "it repeats every 300 cycles");
    }
}
