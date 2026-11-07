//! More of Strudel's pattern operations, ported from its `pattern.mjs`: the joins (outer, squeeze), zooming and focusing,
//! the time shuffles built on them (`linger`, `iter`, `chunk`, `swing`...), and the small helpers they need.

use crate::frac::Frac;
use crate::pattern::{Hap, Pattern, truthy};
use crate::time::Span;
use crate::value::Value;

use std::sync::atomic::{AtomicU64, Ordering};

/// Cycles per second, for the methods that fit sounds to the tempo (`loopAt`, `splice`, `fit`); Strudel's default is 0.5.
static CPS: AtomicU64 = AtomicU64::new(0x7FF8_0000_0000_0000); // NaN: not set

/// The tempo a program set, or `default` (Strudel's methods differ: `loopAt` falls back to 0.5, `splice` and `fit` to 1).
#[must_use]
pub fn cps_or(default: f64) -> f64 {
    let x = f64::from_bits(CPS.load(Ordering::Relaxed));
    if x.is_nan() { default } else { x }
}

pub fn set_cps(x: f64) {
    CPS.store(x.to_bits(), Ordering::Relaxed);
}

/// The span with `f` applied to the cycle position of both ends (Strudel's `withCycle`).
fn with_cycle(span: Span, f: &impl Fn(Frac) -> Frac) -> Span {
    let sam = span.begin.sam();
    Span::new(sam + f(span.begin - sam), sam + f(span.end - sam))
}

impl Pattern {
    /// The queried span changed before the pattern is asked.
    #[must_use]
    pub fn with_query_span(&self, f: impl Fn(Span) -> Span + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(f(span)))
    }

    /// The whole and the part of every event changed, each by `f` on its own.
    #[must_use]
    pub fn with_hap_span(&self, f: impl Fn(Span) -> Span + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(span).into_iter().map(|h| Hap { whole: h.whole.map(&f), part: f(h.part), ..h }).collect())
    }

    /// Events whose whole starts at a time `test` likes (events with no whole are dropped, as in Strudel).
    #[must_use]
    pub fn filter_when(&self, test: impl Fn(Frac) -> bool + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::new(move |span| p.query(span).into_iter().filter(|h| h.whole.is_some_and(|w| test(w.begin))).collect()).with_steps(self.steps())
    }

    /// The whole from `outer`; the value and the part from what `make` gives, asked over the outer event's part
    /// (Strudel's outerJoin).
    #[must_use]
    pub fn bind_outer(outer: &Pattern, make: impl Fn(&Value) -> Pattern + Send + Sync + 'static) -> Pattern {
        let outer_steps = outer.steps();
        let outer = outer.clone();
        Pattern::new(move |span| {
            outer
                .query(span)
                .into_iter()
                .flat_map(|o| {
                    make(&o.value)
                        .query(o.part)
                        .into_iter()
                        .map(|i| {
                            let mut locs = o.locs.clone();
                            locs.extend(i.locs.iter().copied());
                            Hap { whole: o.whole, part: i.part, value: i.value, locs, scale: o.scale.clone().or(i.scale) }
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        })
        .with_steps(outer_steps)
    }

    /// Each outer event's whole is filled with the inner pattern, squeezed into it (Tidal's squeezeJoin).
    #[must_use]
    pub fn bind_squeeze(outer: &Pattern, make: impl Fn(&Value) -> Pattern + Send + Sync + 'static) -> Pattern {
        let outer = outer.clone();
        Pattern::new(move |span| {
            outer
                .query(span)
                .into_iter()
                .filter(|o| o.whole.is_some())
                .flat_map(|o| {
                    let w = o.whole_or_part();
                    make(&o.value)
                        .focus(w.begin, w.end)
                        .query(o.part)
                        .into_iter()
                        .filter_map(|i| {
                            let whole = match (o.whole, i.whole) {
                                (Some(a), Some(b)) => Some(a.intersect(b)?),
                                _ => None,
                            };
                            let part = o.part.intersect(i.part)?;
                            let mut locs = o.locs.clone();
                            locs.extend(i.locs.iter().copied());
                            Some(Hap { whole, part, value: i.value, locs, scale: o.scale.clone().or(i.scale) })
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    }

    /// Each outer event's inner pattern, started over at the start of the event's whole (`restart`) or of its cycle (`reset`).
    #[must_use]
    pub fn bind_reset(outer: &Pattern, restart: bool, make: impl Fn(&Value) -> Pattern + Send + Sync + 'static) -> Pattern {
        let outer = outer.clone();
        Pattern::new(move |span| {
            outer
                .query(span)
                .into_iter()
                .filter_map(|o| o.whole.map(|w| (o, w)))
                .flat_map(|(o, w)| {
                    let by = if restart { w.begin } else { w.begin - w.begin.sam() };
                    make(&o.value)
                        .late(by)
                        .query(span)
                        .into_iter()
                        .filter_map(|i| {
                            let whole = match i.whole {
                                Some(iw) => Some(iw.intersect(w)?),
                                None => None,
                            };
                            let part = i.part.intersect(o.part)?;
                            let mut locs = o.locs.clone();
                            locs.extend(i.locs.iter().copied());
                            Some(Hap { whole, part, value: i.value, locs, scale: o.scale.clone().or(i.scale) })
                        })
                        .collect::<Vec<_>>()
                })
                .collect()
        })
    }

    /// Plays the part of each cycle from `b` to `e` (cycle fractions), stretched to the whole cycle.
    #[must_use]
    pub fn focus(&self, b: Frac, e: Frac) -> Pattern {
        if e <= b {
            return Pattern::silence();
        }
        self.early(b.sam()).fast(Frac::ONE / (e - b)).late(b)
    }

    /// The pattern from `s` to `e` of each cycle, stretched over the cycle.
    #[must_use]
    pub fn zoom(&self, s: Frac, e: Frac) -> Pattern {
        if s >= e {
            return Pattern::silence();
        }
        let d = e - s;
        self.with_query_span(move |span| with_cycle(span, &|t| t * d + s))
            .with_hap_span(move |span| with_cycle(span, &|t| (t - s) / d))
            .split_queries()
            .with_steps(self.steps().map(|n| n * d))
    }

    /// Cycle `n` plays cycle `n / times` (floor) of the pattern: each of its cycles `times` times over.
    #[must_use]
    pub fn repeat_cycles(&self, n: Frac) -> Pattern {
        if n.is_zero() {
            return Pattern::silence();
        }
        let p = self.clone();
        Pattern::new(move |span| {
            let cycle = span.begin.sam();
            let source = (cycle / n).sam();
            let delta = cycle - source;
            p.query(span.map(|t| t - delta)).into_iter().map(|h| Hap { whole: h.whole.map(|w| w.map(|t| t + delta)), part: h.part.map(|t| t + delta), ..h }).collect()
        })
        .split_queries()
        .with_steps(self.steps())
    }

    /// Each cycle shifted by one more `1/times`: `iter`, or `iterBack` (later instead of earlier).
    #[must_use]
    pub fn iter_by(&self, times: i64, back: bool) -> Pattern {
        if times <= 0 {
            return self.clone();
        }
        Pattern::slowcat((0..times).map(|i| if back { self.late(Frac::new(i, times)) } else { self.early(Frac::new(i, times)) }).collect()).with_steps(self.steps())
    }

    /// Repeats the first `t` of the pattern (or, for a negative `t`, the last) to fill the cycle.
    #[must_use]
    pub fn linger(&self, t: Frac) -> Pattern {
        if t.is_zero() {
            return Pattern::silence();
        }
        if t < Frac::ZERO {
            return self.zoom(t + Frac::ONE, Frac::ONE).slow(t);
        }
        self.zoom(Frac::ZERO, t).slow(t)
    }

    /// Each event starts `r` of the way through its own span.
    #[must_use]
    pub fn press_by(&self, r: Frac) -> Pattern {
        Pattern::bind_squeeze(self, move |v| Pattern::pure(v.clone(), Vec::new()).compress(r, Frac::ONE))
    }

    /// `f` of the pattern where `on` is true, the pattern as it is elsewhere.
    #[must_use]
    pub fn when_on(&self, on: &Pattern, f: impl Fn(Pattern) -> Pattern + Send + Sync + 'static) -> Pattern {
        let p = self.clone();
        Pattern::bind_inner(on, move |v| if truthy(v) { f(p.clone()) } else { p.clone() })
    }

    /// `f` applied on the pieces `pieces` marks (a true value: `f` of that piece, as `ribbon` takes it), the rest of
    /// the time the pattern as it is; the structure comes from the pieces (Strudel's `into`).
    #[must_use]
    pub fn apply_into(&self, pieces: &Pattern, f: impl Fn(Pattern) -> Pattern + Send + Sync + 'static) -> Pattern {
        let (p, pieces) = (self.clone(), pieces.clone());
        Pattern::new(move |span| {
            let mut out = Vec::new();
            for o in pieces.query(span) {
                let Some(w) = o.whole else { continue };
                let inner = if truthy(&o.value) { f(p.ribbon(w.begin, w.end - w.begin)) } else { p.clone() };
                for i in inner.query(o.part) {
                    let mut locs = o.locs.clone();
                    locs.extend(i.locs.iter().copied());
                    out.push(Hap { locs, ..i });
                }
            }
            out
        })
    }

    /// A stretch of `cycles` cycles from `offset`, repeated.
    #[must_use]
    pub fn ribbon(&self, offset: Frac, cycles: Frac) -> Pattern {
        self.early(offset).reset(&Pattern::pure(Value::Num(1.0), Vec::new()).slow(cycles), true)
    }

    /// The steps of `from` slid towards those of `to` by `by` (0..1): `euclidish`.
    #[must_use]
    pub fn morph(from: &[bool], to: &[bool], by: Frac) -> Pattern {
        if from.is_empty() {
            return Pattern::silence();
        }
        let dur = Frac::ONE / Frac::int(from.len() as i64);
        let positions = |l: &[bool]| -> Vec<Frac> { l.iter().enumerate().filter(|(_, v)| **v).map(|(i, _)| Frac::new(i as i64, l.len() as i64)).collect() };
        let arcs: Vec<Span> = positions(from)
            .into_iter()
            .zip(positions(to))
            .map(|(a, b)| {
                let begin = by * (b - a) + a;
                Span::new(begin, begin + dur)
            })
            .collect();
        let count = Frac::int(from.len() as i64);
        Pattern::new(move |span| {
            let cycle = span.begin.sam();
            let cycle_arc = Span::new(span.begin - cycle, span.end - cycle);
            arcs.iter()
                .filter_map(|whole| {
                    let part = whole.intersect(cycle_arc)?;
                    Some(Hap {
                        whole: Some(whole.map(|x| x + cycle)),
                        part: part.map(|x| x + cycle),
                        value: Value::Bool(true),
                        locs: Vec::new(),
                        scale: None,
                    })
                })
                .collect()
        })
        .split_queries()
        .with_steps(Some(count))
    }

    /// Booleans turned over (`invert`).
    #[must_use]
    pub fn invert(&self) -> Pattern {
        self.fmap(|v| Value::Bool(!truthy(v)))
    }

    /// Time run backwards, forever (not cycle by cycle like `rev`).
    #[must_use]
    pub fn revv(&self) -> Pattern {
        let neg = |s: Span| Span::new(Frac::ZERO - s.end, Frac::ZERO - s.begin);
        self.with_query_span(neg).with_hap_span(neg)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(p: &Pattern, b: i64, e: i64) -> Vec<String> {
        let mut v: Vec<String> = p
            .query_arc(Frac::int(b), Frac::int(e))
            .iter()
            .map(|h| format!("{}-{} {}", h.whole_or_part().begin.show(), h.whole_or_part().end.show(), h.value.json()))
            .collect();
        v.sort();
        v
    }

    fn seq4() -> Pattern {
        Pattern::fastcat((1..=4).map(|i| Pattern::pure(Value::Num(f64::from(i)), Vec::new())).collect())
    }

    #[test]
    fn zoom_takes_a_piece_of_the_cycle() {
        assert_eq!(texts(&seq4().zoom(Frac::new(1, 4), Frac::new(3, 4)), 0, 1), ["0-1/2 2", "1/2-1 3"]);
    }

    #[test]
    fn linger_repeats_the_start() {
        assert_eq!(texts(&seq4().linger(Frac::new(1, 2)), 0, 1), ["0-1/4 1", "1/2-3/4 1", "1/4-1/2 2", "3/4-1 2"]);
    }

    #[test]
    fn press_by_starts_each_event_late() {
        assert_eq!(texts(&seq4().press_by(Frac::new(1, 2)), 0, 1), ["1/8-1/4 1", "3/8-1/2 2", "5/8-3/4 3", "7/8-1 4"]);
    }
}
