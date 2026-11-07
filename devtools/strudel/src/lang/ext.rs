//! The methods and functions of Strudel's language beyond the first ones in the parent module: each is a port of the
//! definition in Strudel's `pattern.mjs` / `signal.mjs`, and each has a program in `tests/exprs.txt` that the JavaScript
//! engine gives the same events for.

use super::{Obj, apply, apply_n};
use crate::frac::Frac;
use crate::time::Span;
use crate::pattern::Pattern;
use crate::value::Value;
use std::sync::Arc;


use crate::pattern::truthy;
use crate::random;

/// The operators of Strudel's `Pattern` that take another pattern: `add` and the rest.
pub(super) const OPS: &[&str] = &[
    "add", "sub", "mul", "div", "mod", "pow", "band", "bor", "bxor", "blshift", "brshift", "lt", "gt", "lte", "gte", "eq", "eqt", "ne", "net", "and", "or", "set", "keep", "keepif",
];

fn loose_eq(a: &Value, b: &Value) -> bool {
    match (a.as_f64(), b.as_f64()) {
        (Some(x), Some(y)) => x == y,
        _ => a.json() == b.json(),
    }
}

/// One operator on two values, as Strudel applies it to the values of events.
pub(super) fn binop(op: &str, l: &Value, r: &Value) -> Value {
    if let (Value::Map(a), Value::Map(b)) = (l, r)
        && !matches!(op, "add" | "sub" | "mul")
    {
        let mut out = (**a).clone();
        for (k, bv) in b.iter() {
            let v = match a.get(k) {
                Some(av) => binop(op, av, bv),
                None => bv.clone(),
            };
            out.insert(k.clone(), v);
        }
        return Value::Map(Arc::new(out));
    }
    let num = |v: &Value| v.as_f64();
    let b2n = |b: bool| Value::Bool(b);
    match op {
        "add" | "sub" | "mul" => super::arith(op, l, r),
        "set" => if matches!(l, Value::Map(_)) && !matches!(r, Value::Map(_)) { l.clone() } else { r.clone() },
        "keep" | "keepif" => l.clone(),
        "and" => if truthy(l) { r.clone() } else { l.clone() },
        "or" => if truthy(l) { l.clone() } else { r.clone() },
        "eq" => b2n(loose_eq(l, r)),
        "ne" => b2n(!loose_eq(l, r)),
        "eqt" => b2n(std::mem::discriminant(l) == std::mem::discriminant(r) && loose_eq(l, r)),
        "net" => b2n(!(std::mem::discriminant(l) == std::mem::discriminant(r) && loose_eq(l, r))),
        _ => {
            let (Some(a), Some(b)) = (num(l), num(r)) else {
                return match op {
                    "lt" | "gt" | "lte" | "gte" => {
                        let (x, y) = (l.json(), r.json());
                        b2n(match op { "lt" => x < y, "gt" => x > y, "lte" => x <= y, _ => x >= y })
                    }
                    _ => l.clone(),
                };
            };
            let int = |x: f64| x as i64 as i32;
            match op {
                "div" => Value::Num(a / b),
                "mod" => Value::Num(a % b),
                "pow" => Value::Num(a.powf(b)),
                "band" => Value::Num(f64::from(int(a) & int(b))),
                "bor" => Value::Num(f64::from(int(a) | int(b))),
                "bxor" => Value::Num(f64::from(int(a) ^ int(b))),
                "blshift" => Value::Num(f64::from(int(a).wrapping_shl(int(b) as u32 & 31))),
                "brshift" => Value::Num(f64::from(int(a).wrapping_shr(int(b) as u32 & 31))),
                "lt" => b2n(a < b),
                "gt" => b2n(a > b),
                "lte" => b2n(a <= b),
                "gte" => b2n(a >= b),
                _ => l.clone(),
            }
        }
    }
}

/// `p.op.how(other)`: the operator with the structure from `how` (in: the left, out: the right, mix: both; squeeze
/// puts the other pattern inside each event of this one, squeezeout the other way round; reset and restart start the
/// other over at each event).
pub(super) fn op_how(op: &str, how: &str, p: &Pattern, other: &Pattern) -> Option<Pattern> {
    let o = op.to_owned();
    let f = move |l: &Value, r: &Value| binop(&o, l, r);
    let keepif = op == "keepif";
    let result = match how {
        "in" => p.app_left(other, f),
        "out" => p.app_right(other, f),
        "mix" => p.app_both(other, f),
        "squeeze" => {
            let other = other.clone();
            Pattern::bind_squeeze(p, move |a| {
                let (a, f) = (a.clone(), f.clone());
                other.fmap(move |b| f(&a, b))
            })
        }
        "squeezeout" => {
            let p = p.clone();
            Pattern::bind_squeeze(other, move |b| {
                let (b, f) = (b.clone(), f.clone());
                p.fmap(move |a| f(a, &b))
            })
        }
        "poly" => {
            // the other pattern is fitted to each step of this one: extended by this one's steps over its own
            let (other, own) = (other.clone(), p.steps());
            Pattern::bind_outer(p, move |b| {
                let (b, f) = (b.clone(), f.clone());
                let inner = other.fmap(move |a| f(a, &b));
                match (own, inner.steps()) {
                    (Some(o), Some(i)) if !i.is_zero() => expand(&inner.fast(o / i), o / i),
                    _ => inner,
                }
            })
        }
        "reset" | "restart" => {
            let p = p.clone();
            Pattern::bind_reset(other, how == "restart", move |b| {
                let (b, f) = (b.clone(), f.clone());
                p.fmap(move |a| f(a, &b))
            })
        }
        _ => return None,
    };
    Some(if keepif {
        // the other pattern says where: an event is kept where it is true
        let o = other.clone();
        let mask = o.fmap(|v| Value::Bool(truthy(v)));
        match how {
            "out" => p.clone().app_right(&mask, |l, r| if truthy(r) { l.clone() } else { Value::Str("\u{0}drop".into()) }),
            _ => p.app_left(&mask, |l, r| if truthy(r) { l.clone() } else { Value::Str("\u{0}drop".into()) }),
        }
        .filter_values(|v| !matches!(v, Value::Str(s) if &**s == "\u{0}drop"))
    } else {
        result
    })
}

/// The values of a list argument as patterns, for the functions that choose among them.
fn choices(args: &[Obj]) -> Result<Vec<Pattern>, String> {
    if let [Obj::List(items)] = args {
        return items.iter().map(Obj::pattern).collect();
    }
    args.iter().map(Obj::pattern).collect()
}

fn pick_with(lookup: Vec<Pattern>, idx: &Pattern, modulo: bool, how: &str) -> Pattern {
    let len = lookup.len() as i64;
    if len == 0 {
        return Pattern::silence();
    }
    let at = move |v: &Value| {
        let i = num_of(v).round() as i64;
        let k = if modulo { i.rem_euclid(len) } else { i.clamp(0, len - 1) };
        lookup[usize::try_from(k).unwrap_or(0)].clone()
    };
    match how {
        "inner" => Pattern::bind_inner(idx, at),
        "outer" => Pattern::bind_outer(idx, at),
        "squeeze" => Pattern::bind_squeeze(idx, at),
        "restart" => Pattern::bind_reset(idx, true, at),
        _ => Pattern::bind_reset(idx, false, at),
    }
}

fn rand_fmap(f: impl Fn(f64) -> Value + Send + Sync + 'static) -> Pattern {
    random::rand().fmap(move |v| f(num_of(v)))
}

fn run_n(n: f64) -> Pattern {
    Pattern::signal(|t: Frac| t.to_f64().rem_euclid(1.0)).range(0.0, n).fmap(|v| Value::Num(num_of(v).round())).segment(fr(n))
}

fn binary_bits(n: f64, n_bits: i64) -> Pattern {
    let bits = (0..n_bits).map(|i| pure_num(f64::from((n as i64 as i32).wrapping_shr(u32::try_from(n_bits - 1 - i).unwrap_or(0)) & 1))).collect();
    Pattern::fastcat(bits)
}


/// `p` with the controls `kv` set on every event (a Map value gets them added, anything else is left).
fn with_controls(p: &Pattern, kv: Vec<(&'static str, Value)>) -> Pattern {
    p.fmap(move |v| match v {
        Value::Map(_) => kv.iter().fold(v.clone(), |acc, (k, x)| acc.union(&Value::control(k, x.clone()))),
        other => other.clone(),
    })
}

fn jux_by(p: &Pattern, by: f64, f: &Arc<dyn Fn(Pattern) -> Pattern + Send + Sync>) -> Pattern {
    let pan = |p: &Pattern, d: f64| {
        p.fmap(move |v| {
            let cur = v.get("pan").and_then(Value::as_f64).unwrap_or(0.5);
            v.union(&Value::control("pan", Value::Num(cur + d)))
        })
    };
    Pattern::stack(vec![pan(p, -by / 2.0), f(pan(p, by / 2.0))])
}

fn slice_values(n: i64) -> Vec<Value> {
    (0..n)
        .map(|i| {
            let (b, e) = (i as f64 / n as f64, (i + 1) as f64 / n as f64);
            Value::control("begin", Value::Num(b)).union(&Value::control("end", Value::Num(e)))
        })
        .collect()
}

fn fade_gain(p: f64) -> f64 {
    if p < 0.5 { 1.0 } else { 1.0 - (p - 0.5) / 0.5 }
}

/// `[weight, pattern]` or a pattern (whose weight is its step count, or 1) as stepcat takes them.
fn step_items(args: &[Obj]) -> Result<Vec<(Frac, Pattern)>, String> {
    let list: Vec<Obj> = match args {
        [Obj::List(items)] if !matches!(items.first(), Some(Obj::Num(_))) => items.clone(),
        other => other.to_vec(),
    };
    list.iter()
        .map(|a| match a {
            Obj::List(pair) if pair.len() == 2 => Ok((fr(pair[0].number()?), pair[1].pattern()?)),
            other => {
                let p = other.pattern()?;
                Ok((p.steps().unwrap_or(Frac::ONE), p))
            }
        })
        .collect()
}

/// Patterns joined one after the other, each as wide as its weight (Strudel's `stepcat`); the result has the total as its steps.
pub(super) fn stepcat(items: Vec<(Frac, Pattern)>) -> Pattern {
    match items.len() {
        0 => Pattern::nothing(),
        1 => {
            let (w, p) = items.into_iter().next().unwrap_or((Frac::ZERO, Pattern::nothing()));
            p.with_steps(Some(w))
        }
        _ => {
            let total = items.iter().fold(Frac::ZERO, |a, (w, _)| a + *w);
            let mut begin = Frac::ZERO;
            let mut pats = Vec::new();
            for (w, p) in items {
                if w.is_zero() {
                    continue;
                }
                let end = begin + w;
                pats.push(p.compress(begin / total, end / total));
                begin = end;
            }
            Pattern::stack(pats).with_steps(Some(total))
        }
    }
}

fn gap(steps: Frac) -> Pattern {
    Pattern::silence().with_steps(Some(steps))
}

/// The pattern with `target` steps a cycle (`pace`).
fn pace(p: &Pattern, target: Frac) -> Pattern {
    match p.steps() {
        None => p.clone(),
        Some(s) if s.is_zero() => Pattern::nothing(),
        Some(s) => p.fast(target / s).with_steps(Some(target)),
    }
}

fn take(p: &Pattern, i: Frac) -> Pattern {
    let Some(steps) = p.steps() else { return Pattern::nothing() };
    if steps <= Frac::ZERO || i.is_zero() {
        return Pattern::nothing();
    }
    let flip = i < Frac::ZERO;
    let frac = (if flip { Frac::ZERO - i } else { i }) / steps;
    if frac <= Frac::ZERO {
        return Pattern::nothing();
    }
    if frac >= Frac::ONE {
        return p.clone();
    }
    if flip { p.zoom(Frac::ONE - frac, Frac::ONE) } else { p.zoom(Frac::ZERO, frac) }
}

fn drop_steps(p: &Pattern, i: Frac) -> Pattern {
    let Some(steps) = p.steps() else { return Pattern::nothing() };
    if i < Frac::ZERO { take(p, steps + i) } else { take(p, Frac::ZERO - (steps - i)) }
}

fn expand(p: &Pattern, factor: Frac) -> Pattern {
    p.clone().with_steps(p.steps().map(|s| s * factor))
}

/// The slices `shrink` and `grow` play (Strudel's `shrinklist`).
pub(super) fn shrinklist(p: &Pattern, amount: Frac, times: Option<i64>) -> Vec<Pattern> {
    let Some(steps) = p.steps() else { return vec![p.clone()] };
    let times = times.unwrap_or_else(|| steps.floor_i64());
    if times == 0 || amount.is_zero() {
        return vec![p.clone()];
    }
    let mut ranges = Vec::new();
    if amount > Frac::ZERO {
        let seg = Frac::ONE / steps * amount;
        for i in 0..times {
            let s = seg * Frac::int(i);
            if s > Frac::ONE {
                break;
            }
            ranges.push((s, Frac::ONE));
        }
    } else {
        let seg = Frac::ONE / steps * (Frac::ZERO - amount);
        for i in 0..times {
            let e = Frac::ONE - seg * Frac::int(i);
            if e < Frac::ZERO {
                break;
            }
            ranges.push((Frac::ZERO, e));
        }
    }
    ranges.into_iter().map(|(a, b)| p.zoom(a, b)).collect()
}

fn stack_with(pats: Vec<Pattern>, how: &str) -> Pattern {
    match pats.len() {
        0 => return Pattern::silence(),
        1 => return pats.into_iter().next().unwrap_or_else(Pattern::silence),
        _ => {}
    }
    let Some(steps) = pats.iter().filter_map(Pattern::steps).reduce(Frac::max) else { return Pattern::stack(pats) };
    let padded = pats
        .into_iter()
        .map(|p| {
            let have = p.steps().unwrap_or(steps);
            if have == steps {
                return p;
            }
            match how {
                "left" => stepcat(vec![(have, p), (steps - have, gap(steps - have))]),
                "right" => stepcat(vec![(steps - have, gap(steps - have)), (have, p)]),
                _ => {
                    let g = gap((steps - have) / Frac::int(2));
                    stepcat(vec![((steps - have) / Frac::int(2), g.clone()), (have, p), ((steps - have) / Frac::int(2), g)])
                }
            }
        })
        .collect();
    Pattern::stack(padded)
}

pub(super) fn stack_by(how: &str, pats: Vec<Pattern>) -> Pattern {
    let steps = pats.iter().filter_map(Pattern::steps).reduce(Frac::max);
    let result = match how {
        "repeat" => polymeter(&pats, steps),
        "expand" => Pattern::stack(pats),
        h => stack_with(pats, h),
    };
    result.with_steps(steps)
}

/// Patterns with different step counts played at the same step rate (`polymeter`): each one sped up or slowed down so a step
/// is the same length in all of them.
fn polymeter(pats: &[Pattern], steps: Option<Frac>) -> Pattern {
    let with: Vec<&Pattern> = pats.iter().filter(|p| p.steps().is_some()).collect();
    if with.is_empty() {
        return Pattern::silence();
    }
    let steps = steps.unwrap_or_else(|| with.iter().filter_map(|p| p.steps()).reduce(Frac::lcm).unwrap_or(Frac::ONE));
    if steps.is_zero() {
        return Pattern::nothing();
    }
    Pattern::stack(with.iter().map(|p| pace(p, steps)).collect()).with_steps(Some(steps))
}

fn tour(this: &Pattern, many: &[Pattern]) -> Pattern {
    let mut all: Vec<Pattern> = Vec::new();
    for i in 0..many.len() {
        let cut = many.len() - i;
        all.extend(many[..cut].iter().cloned());
        all.push(this.clone());
        all.extend(many[cut..].iter().cloned());
    }
    all.push(this.clone());
    all.extend(many.iter().cloned());
    stepcat(all.into_iter().map(|p| (p.steps().unwrap_or(Frac::ONE), p)).collect())
}

fn zip(pats: Vec<Pattern>) -> Pattern {
    let pats: Vec<Pattern> = pats.into_iter().filter(|p| p.steps().is_some()).collect();
    let steps = pats.iter().filter_map(Pattern::steps).reduce(Frac::lcm);
    let Some(steps) = steps else { return Pattern::silence() };
    let zipped = Pattern::slowcat(pats.iter().map(|p| p.slow(p.steps().unwrap_or(Frac::ONE))).collect());
    zipped.fast(steps).with_steps(Some(steps))
}

/// The events that share a span, together (Strudel's `collect`): in order of first appearance.
fn group_haps(haps: Vec<crate::pattern::Hap>) -> Vec<Vec<crate::pattern::Hap>> {
    let mut groups: Vec<Vec<crate::pattern::Hap>> = Vec::new();
    for h in haps {
        match groups.iter_mut().find(|g| g[0].whole == h.whole && g[0].part == h.part) {
            Some(g) => g.push(h),
            None => groups.push(vec![h]),
        }
    }
    groups
}

const NOT_MINE: &str = "\u{0}not here";

fn fr(x: f64) -> Frac {
    Frac::from_f64(x)
}

fn num_of(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

/// The first `k` arguments as numbers or patterns of numbers, combined (the left one's structure) and joined from the
/// inside: what Strudel's `register` does with the arguments of a method. `f` gets their values.
fn reg(args: &[Obj], k: usize, f: impl Fn(&[f64]) -> Pattern + Send + Sync + 'static) -> Result<Pattern, String> {
    if args.len() < k {
        return Err(format!("{k} argument(s) needed"));
    }
    let args = &args[..k];
    if let Some(nums) = args.iter().map(|a| if let Obj::Num(n) = a { Some(*n) } else { None }).collect::<Option<Vec<f64>>>() {
        return Ok(f(&nums));
    }
    let mut pats = args.iter().map(Obj::pattern);
    let first = pats.next().ok_or("an argument is needed")??;
    let mut combined = first.fmap(|v| Value::control("0", v.clone()));
    for (i, p) in pats.enumerate() {
        let key = (i + 1).to_string();
        combined = combined.app_left(&p?, move |l, r| l.union(&Value::control(&key, r.clone())));
    }
    Ok(Pattern::bind_inner(&combined, move |v| {
        let vals: Vec<f64> = (0..k).map(|i| v.get(&i.to_string()).map_or(0.0, num_of)).collect();
        f(&vals)
    }))
}

/// A function argument as a pattern-to-pattern closure (an error inside it makes silence; the first call is checked here).
fn func(f: &Obj) -> Result<Arc<dyn Fn(Pattern) -> Pattern + Send + Sync>, String> {
    apply(f, Obj::Pat(Pattern::silence())).and_then(|o| o.pattern())?;
    let f = f.clone();
    Ok(Arc::new(move |x| apply(&f, Obj::Pat(x)).and_then(|o| o.pattern()).unwrap_or_else(|_| Pattern::silence())))
}

fn pure_num(n: f64) -> Pattern {
    Pattern::pure(Value::Num(n), Vec::new())
}

fn pure_bool(b: bool) -> Pattern {
    Pattern::pure(Value::Bool(b), Vec::new())
}

/// `x.late(p)` with `p` a pattern of times.
fn late_by(x: &Pattern, times: &Pattern) -> Pattern {
    let steps = x.steps();
    let x = x.clone();
    Pattern::bind_inner(times, move |v| x.late(fr(num_of(v)))).with_steps(steps)
}

fn chunk(p: &Pattern, n: i64, f: Arc<dyn Fn(Pattern) -> Pattern + Send + Sync>, back: bool, fast: bool) -> Pattern {
    if n < 1 {
        return p.clone();
    }
    let bits: Vec<Pattern> = (0..n).map(|i| pure_bool(i == 0)).collect();
    let binary = Pattern::fastcat(bits).iter_by(n, !back);
    let base = if fast { p.clone() } else { p.repeat_cycles(Frac::int(n)) };
    base.when_on(&binary, move |x| f(x))
}

pub(super) fn method(p: &Pattern, name: &str, args: &[Obj]) -> Option<Result<Pattern, String>> {
    let r = method_inner(p, name, args);
    match &r {
        Err(e) if e == NOT_MINE => None,
        _ => Some(r),
    }
}

#[allow(clippy::too_many_lines)] // one arm for each method
fn method_inner(p: &Pattern, name: &str, args: &[Obj]) -> Result<Pattern, String> {
    let p = p.clone();
    let arg = |i: usize| args.get(i).ok_or_else(|| "an argument is needed".to_owned());
    Ok(match name {
        "zoom" | "zoomArc" | "zoomarc" => reg(args, 2, move |a| p.zoom(fr(a[0]), fr(a[1])))?,
        "compress" | "compressSpan" | "compressspan" => reg(args, 2, move |a| p.compress(fr(a[0]), fr(a[1])))?,
        "fastGap" | "fastgap" => reg(args, 1, move |a| p.fast_gap(fr(a[0])))?,
        "focus" | "focusSpan" | "focusspan" => reg(args, 2, move |a| p.focus(fr(a[0]), fr(a[1])))?,
        "hurry" => reg(args, 1, move |a| {
            let r = a[0];
            p.fast(fr(r)).fmap(move |v| match v {
                Value::Map(_) => {
                    let cur = v.get("speed").and_then(Value::as_f64).unwrap_or(1.0);
                    v.union(&Value::control("speed", Value::Num(cur * r)))
                }
                other => other.clone(),
            })
        })?,
        "inside" | "outside" => {
            let f = func(arg(1)?)?;
            let inside = name == "inside";
            reg(args, 1, move |a| {
                let n = fr(a[0]);
                if inside { f(p.slow(n)).fast(n) } else { f(p.fast(n)).slow(n) }
            })?
        }
        "linger" => reg(args, 1, move |a| p.linger(fr(a[0])))?,
        "swingBy" | "swing" => {
            let by_default = name == "swing";
            let (swing_arg, n_arg) = if by_default { (Obj::Num(1.0 / 3.0), arg(0)?.clone()) } else { (arg(0)?.clone(), arg(1)?.clone()) };
            reg(&[swing_arg, n_arg], 2, move |a| {
                let swing = a[0];
                let seq = Pattern::fastcat(vec![pure_num(0.0), pure_num(swing / 2.0)]);
                let late = move |x: Pattern| late_by(&x, &seq);
                late(p.slow(fr(a[1]))).fast(fr(a[1]))
            })?
        }
        "brak" => {
            let on = Pattern::slowcat(vec![pure_bool(false), pure_bool(true)]);
            p.when_on(&on, |x| Pattern::fastcat(vec![x, Pattern::silence()]).late(Frac::new(1, 4)))
        }
        "when" => {
            let on = arg(0)?.pattern()?;
            let f = func(arg(1)?)?;
            p.when_on(&on, move |x| f(x))
        }
        "press" => p.press_by(Frac::new(1, 2)),
        "pressBy" => reg(args, 1, move |a| p.press_by(fr(a[0])))?,
        "invert" | "inv" => p.invert(),
        "revv" => p.revv(),
        "iterBack" | "iterback" => reg(args, 1, move |a| p.iter_by(a[0] as i64, true))?,
        "repeatCycles" => reg(args, 1, move |a| p.repeat_cycles(fr(a[0])))?,
        "chunk" | "slowchunk" | "slowChunk" | "chunkBack" | "chunkback" | "fastchunk" | "fastChunk" => {
            let f = func(arg(1)?)?;
            let (back, fast) = (name.to_lowercase().contains("back"), name.to_lowercase().contains("fast"));
            reg(args, 1, move |a| chunk(&p, a[0] as i64, f.clone(), back, fast))?
        }
        "within" => {
            let f = func(arg(2)?)?;
            reg(args, 2, move |a| {
                let (lo, hi) = (fr(a[0]), fr(a[1]));
                let inside = move |t: Frac| {
                    let pos = t - t.sam();
                    pos >= lo && pos <= hi
                };
                Pattern::stack(vec![f(p.filter_when(inside)), p.filter_when(move |t| !inside(t))])
            })?
        }
        "applyN" => {
            let f = func(arg(1)?)?;
            reg(args, 1, move |a| (0..a[0] as i64).fold(p.clone(), |acc, _| f(acc)))?
        }
        "plyWith" | "plywith" | "plyForEach" | "plyforeach" => {
            let f = arg(1)?.clone();
            let for_each = name.to_lowercase() == "plyforeach";
            // checked once with a pattern and a number
            apply_n(&f, vec![Obj::Pat(Pattern::silence()), Obj::Num(1.0)])?;
            reg(args, 1, move |a| {
                let (factor, f) = (a[0] as i64, f.clone());
                Pattern::bind_squeeze(&p, move |v| {
                    let x = Pattern::pure(v.clone(), Vec::new());
                    let step = |i: i64, g: &Obj| apply_n(g, vec![Obj::Pat(x.clone()), Obj::Num(i as f64)]).and_then(|o| o.pattern()).unwrap_or_else(|_| Pattern::silence());
                    let parts: Vec<Pattern> = if for_each {
                        std::iter::once(x.clone()).chain((1..factor).map(|i| step(i, &f))).collect()
                    } else {
                        (0..factor)
                            .map(|i| (0..i).fold(x.clone(), |acc, _| apply(&f, Obj::Pat(acc)).and_then(|o| o.pattern()).unwrap_or_else(|_| Pattern::silence())))
                            .collect()
                    };
                    Pattern::slowcat(parts).fast(Frac::int(factor))
                })
            })?
        }
        "bypass" => reg(args, 1, move |a| if a[0] == 0.0 { p.clone() } else { Pattern::silence() })?,
        "sparsity" => reg(args, 1, move |a| p.slow(fr(a[0])))?,
        "log2" => p.fmap(|v| Value::Num(num_of(v).log2())),
        "toBipolar" => p.fmap(|v| Value::Num(num_of(v) * 2.0 - 1.0)),
        "fromBipolar" => p.fmap(|v| Value::Num(f64::midpoint(num_of(v), 1.0))),
        "rangex" => {
            let (lo, hi) = (arg(0)?.number()?, arg(1)?.number()?);
            p.range(lo.ln(), hi.ln()).fmap(|v| Value::Num(num_of(v).exp()))
        }
        "range2" => {
            let (lo, hi) = (arg(0)?.number()?, arg(1)?.number()?);
            p.fmap(|v| Value::Num(f64::midpoint(num_of(v), 1.0))).range(lo, hi)
        }

        "shuffle" | "scramble" => {
            let is_shuffle = name == "shuffle";
            reg(args, 1, move |a| {
            let n = a[0] as i64;
            if n < 1 {
                return Pattern::silence();
            }
            let pieces: Vec<Pattern> = (0..n).map(|i| p.zoom(Frac::new(i, n), Frac::new(i + 1, n))).collect();
            let order = if is_shuffle { random::randrun(n) } else { random::rand().fmap(move |v| Value::Num((num_of(v) * n as f64).trunc())).segment(Frac::int(n)) };
            Pattern::bind_inner(&order, move |v| pieces[(num_of(v) as usize).min(pieces.len() - 1)].repeat_cycles(Frac::int(n)).fast(Frac::int(n)))
        })?
        }
        "seed" => reg(args, 1, move |a| random::with_seed(&p, a[0]))?,
        "degradeByWith" => random::degrade_by_with(&p, &arg(0)?.pattern()?, arg(1)?.number()?),
        "undegrade" => random::undegrade_by(&p, 0.5),
        "someCyclesBy" | "someCycles" => {
            let (xarg, f) = if name == "someCycles" { (Obj::Num(0.5), func(arg(0)?)?) } else { (arg(0)?.clone(), func(arg(1)?)?) };
            reg(&[xarg], 1, move |a| {
                let x = a[0];
                let per_cycle = random::rand().segment(Frac::ONE);
                let flipped = random::rand().fmap(|v| Value::Num(1.0 - num_of(v))).segment(Frac::ONE);
                Pattern::stack(vec![random::degrade_by_with(&p, &per_cycle, x), f(random::degrade_by_with(&p, &flipped, 1.0 - x))])
            })?
        }
        "never" => p,
        "always" => func(arg(0)?)?(p),
        "choose" | "choose2" => {
            let xs = choices(args)?;
            let len = xs.len() as f64;
            let src = if name == "choose2" { p.fmap(|v| Value::Num(f64::midpoint(num_of(v), 1.0))) } else { p };
            if xs.is_empty() {
                Pattern::silence()
            } else {
                Pattern::bind_outer(&src.range(0.0, len), move |v| xs[(num_of(v).floor().max(0.0) as usize).min(xs.len() - 1)].clone())
            }
        }
        "arp" => {
            let idx = arg(0)?.pattern()?;
            Pattern::new(move |span| {
                let mut out = Vec::new();
                for cyc in span.cycles() {
                    let haps = p.query(cyc);
                    let mut groups: Vec<Vec<crate::pattern::Hap>> = Vec::new();
                    for h in haps {
                        match groups.iter_mut().find(|g| g[0].whole == h.whole && g[0].part == h.part) {
                            Some(g) => g.push(h),
                            None => groups.push(vec![h]),
                        }
                    }
                    for g in groups {
                        for ih in idx.query(g[0].part) {
                            let k = (num_of(&ih.value).round() as i64).rem_euclid(g.len() as i64);
                            let mut locs = g[0].locs.clone();
                            locs.extend(ih.locs.iter().copied());
                            out.push(crate::pattern::Hap { whole: ih.whole, part: ih.part, value: g[usize::try_from(k).unwrap_or(0)].value.clone(), locs, scale: g[0].scale.clone() });
                        }
                    }
                }
                out
            })
        }
        "pick" | "pickmod" | "pickOut" | "pickmodOut" | "pickRestart" | "pickmodRestart" | "pickReset" | "pickmodReset" | "inhabit" | "pickSqueeze" | "inhabitmod" | "pickmodSqueeze" => {
            let lookup = choices(&args[..1.min(args.len())])?;
            let lower = name.to_lowercase();
            let how = if lower.contains("out") { "outer" } else if lower.contains("restart") { "restart" } else if lower.contains("reset") { "reset" } else if lower.contains("squeeze") || lower.starts_with("inhabit") { "squeeze" } else { "inner" };
            pick_with(lookup, &p, lower.contains("mod"), how)
        }
        "pickF" | "pickmodF" => {
            let idx = arg(0)?.pattern()?;
            let Obj::List(fs) = arg(1)?.clone() else { return Err("a list of functions was expected".into()) };
            let fns = fs.iter().map(func).collect::<Result<Vec<_>, _>>()?;
            let outs: Vec<Pattern> = fns.iter().map(|f| f(p.clone())).collect();
            pick_with(outs, &idx, name == "pickmodF", "inner")
        }
        "ratio" => p.fmap(|v| match v {
            // `"3:2"`: the first number over the others
            Value::Str(t) if t.contains(':') => {
                let nums: Vec<f64> = t.split(':').filter_map(|x| x.parse().ok()).collect();
                nums.split_first().map_or_else(|| v.clone(), |(first, rest)| Value::Num(rest.iter().fold(*first, |a, n| a / n)))
            }
            other => other.clone(),
        }),
        "in" | "out" | "mix" | "squeeze" | "squeezeout" | "poly" => op_how("set", name, &p, &arg(0)?.pattern()?).ok_or("not an alignment")?,
        "structAll" => op_how("keep", "out", &p, &arg(0)?.pattern()?).ok_or("bad")?,
        "maskAll" => op_how("keep", "in", &p, &arg(0)?.pattern()?).ok_or("bad")?,
        "resetAll" => op_how("keep", "reset", &p, &arg(0)?.pattern()?).ok_or("bad")?,
        "restartAll" => op_how("keep", "restart", &p, &arg(0)?.pattern()?).ok_or("bad")?,
        n if OPS.contains(&n) && !matches!(n, "add" | "sub" | "mul") => op_how(n, "in", &p, &arg(0)?.pattern()?).ok_or("bad")?,

        "juxBy" | "juxby" | "jux" | "juxFlipBy" | "juxflipby" | "fluxBy" | "fluxby" | "juxFlip" | "juxflip" | "flux" => {
            let flip = name.to_lowercase().contains("flip") || name.to_lowercase().contains("flux");
            let single = matches!(name, "jux" | "juxFlip" | "juxflip" | "flux");
            let (by, f) = if single { (Obj::Num(1.0), func(arg(0)?)?) } else { (arg(0)?.clone(), func(arg(1)?)?) };
            if flip {
                // the amount alternates a cycle at a time: slowcat(by, -by)
                let by_pat = by.pattern()?;
                let alt = Pattern::slowcat(vec![by_pat.clone(), by_pat.fmap(|v| Value::Num(-num_of(v)))]);
                Pattern::bind_inner(&alt, move |v| jux_by(&p, num_of(v), &f))
            } else {
                reg(&[by], 1, move |a| jux_by(&p, a[0], &f))?
            }
        }
        "bite" => {
            let n = arg(0)?.pattern()?;
            let idx = arg(1)?.pattern()?;
            let pairs = idx.app_left(&n, |i, n| Value::control("i", i.clone()).union(&Value::control("n", n.clone())));
            Pattern::bind_squeeze(&pairs, move |v| {
                let i = v.get("i").map_or(0.0, num_of);
                let n = v.get("n").map_or(1.0, num_of);
                let a = (fr(i) / fr(n)).floor_i64();
                let a = fr(i) / fr(n) - Frac::int(a);
                p.zoom(a, a + Frac::ONE / fr(n))
            })
        }
        "isobite" | "cyclestruct" | "cycleStruct" => {
            let structure = arg(0)?.pattern()?;
            let s1 = structure.clone();
            let struct_pat = Pattern::new(move |span| {
                let cyc = Span::new(span.begin.sam(), span.begin.sam() + Frac::ONE);
                let mut haps: Vec<_> = s1.query(cyc).into_iter().filter(|h| h.whole.is_some() && num_of(&h.value) != 0.0 || matches!(h.value, Value::Bool(true))).collect();
                haps.sort_by_key(|h| h.whole.map(|w| w.begin));
                haps.into_iter()
                    .enumerate()
                    .filter_map(|(i, h)| Some(crate::pattern::Hap { part: span.intersect(h.part)?, value: Value::Num(i as f64), ..h }))
                    .collect()
            })
            .split_queries();
            let s2 = structure;
            let steps_pat = Pattern::new(move |span| {
                let cyc = Span::new(span.begin.sam(), span.begin.sam() + Frac::ONE);
                let n = s2.query(cyc).into_iter().filter(|h| num_of(&h.value) != 0.0 || matches!(h.value, Value::Bool(true))).count();
                vec![crate::pattern::Hap { whole: Some(cyc), part: span, value: Value::Num(n as f64), locs: Vec::new(), scale: None }]
            })
            .split_queries();
            let fast = Pattern::bind_inner(&steps_pat, {
                let p = p.clone();
                move |v| p.fast(fr(num_of(v)))
            });
            let pairs = struct_pat.app_left(&steps_pat, |i, n| Value::control("i", i.clone()).union(&Value::control("n", n.clone())));
            Pattern::bind_squeeze(&pairs, move |v| {
                let i = v.get("i").map_or(0.0, num_of);
                let n = v.get("n").map_or(1.0, num_of);
                let a = fr(i) / fr(n);
                let a = a - Frac::int(a.floor_i64());
                fast.zoom(a, a + Frac::ONE / fr(n))
            })
        }
        "ribbon" | "rib" => reg(args, 2, move |a| p.ribbon(fr(a[0]), fr(a[1])))?,
        "euclidRot" | "euclidrot" => reg(args, 3, move |a| p.euclid(a[0] as i64, a[1] as i64, a[2] as i64))?,
        "bjork" => {
            let list: Vec<f64> = match arg(0)? {
                Obj::List(items) => items.iter().map(Obj::number).collect::<Result<_, _>>()?,
                other => vec![other.number()?],
            };
            let pulses = list.first().copied().unwrap_or(0.0) as i64;
            p.euclid(pulses, list.get(1).map_or(pulses, |x| *x as i64), list.get(2).map_or(0, |x| *x as i64))
        }
        "euclidish" | "eish" => reg(args, 3, move |a| {
            let (pulses, steps) = (a[0] as i64, a[1] as i64);
            let morphed = Pattern::morph(&crate::pattern::bjorklund(pulses, steps), &vec![true; usize::try_from(pulses).unwrap_or(0)], fr(a[2]));
            p.struct_by(&morphed)
        })?,
        "beat" => reg(args, 2, move |a| {
            let div = fr(a[1]);
            let t = fr(a[0]) - div * Frac::int((fr(a[0]) / div).floor_i64());
            let (b, e) = (t / div, (t + Frac::ONE) / div);
            Pattern::bind_inner(&p, move |v| Pattern::pure(v.clone(), Vec::new()).compress(b, e))
        })?,
        "firstOf" => {
            let f = func(arg(1)?)?;
            reg(args, 1, move |a| p.every(a[0] as i64, |x| f(x)))?
        }
        "cpm" => reg(args, 1, move |a| p.fast(fr(a[0] / 60.0)))?,
        "into" | "chunkInto" | "chunkinto" | "chunkBackInto" | "chunkbackinto" => {
            let (pieces, f) = if name == "into" {
                (arg(0)?.pattern()?, func(arg(1)?)?)
            } else {
                let n = arg(0)?.number()? as i64;
                let bits: Vec<Pattern> = (0..n).map(|i| pure_bool(i == 0)).collect();
                let base = Pattern::fastcat(bits);
                let pieces = if name.to_lowercase().contains("back") { base.iter_by(n, false).early(Frac::ONE) } else { base.iter_by(n, true) };
                (pieces, func(arg(1)?)?)
            };
            p.apply_into(&pieces, move |x| f(x))
        }
        "seq" | "fastcat" | "sequence" | "cat" | "slowcat" => {
            let mut all = vec![p];
            all.extend(choices(args)?);
            if matches!(name, "cat" | "slowcat") { Pattern::slowcat(all) } else { Pattern::fastcat(all) }
        }
        "chop" => reg(args, 1, move |a| {
            let slices = slice_values(a[0] as i64);
            Pattern::bind_squeeze(&p, move |o| {
                Pattern::fastcat(
                    slices
                        .iter()
                        .map(|sl| {
                            let merged = match (o.get("begin").and_then(Value::as_f64), o.get("end").and_then(Value::as_f64)) {
                                (Some(b), Some(e)) => {
                                    let d = e - b;
                                    let (sb, se) = (sl.get("begin").map_or(0.0, num_of), sl.get("end").map_or(1.0, num_of));
                                    Value::control("begin", Value::Num(b + sb * d)).union(&Value::control("end", Value::Num(b + se * d)))
                                }
                                _ => sl.clone(),
                            };
                            Pattern::pure(o.union(&merged), Vec::new())
                        })
                        .collect(),
                )
            })
        })?,
        "striate" => reg(args, 1, move |a| {
            let n = a[0] as i64;
            let slices = Pattern::slowcat(slice_values(n).into_iter().map(|v| Pattern::pure(v, Vec::new())).collect());
            p.app_left(&slices, Value::union).fast(Frac::int(n))
        })?,
        "loopAt" | "loopat" | "loopAtCps" | "loopatcps" => {
            let with_cps = name.to_lowercase() == "loopatcps";
            reg(args, if with_cps { 2 } else { 1 }, move |a| {
                let factor = a[0];
                let c = if with_cps { a[1] } else { crate::ops::cps_or(0.5) };
                with_controls(&p, vec![("speed", Value::Num(1.0 / factor * c)), ("unit", Value::Str("c".into()))]).slow(fr(factor))
            })?
        }
        "slice" | "splice" => {
            let ipat = arg(1)?.pattern()?;
            let splice = name == "splice";
            reg(&args[..1], 1, move |a| {
                let n = a[0];
                let p = p.clone();
                let sliced = Pattern::bind_outer(&ipat, move |i| {
                    let i = num_of(i);
                    let p = p.clone();
                    Pattern::bind_outer(&p, move |o| {
                        let o = if matches!(o, Value::Map(_)) { o.clone() } else { Value::control("s", o.clone()) };
                        let base = Value::control("begin", Value::Num(i / n))
                            .union(&Value::control("end", Value::Num((i + 1.0) / n)))
                            .union(&Value::control("_slices", Value::Num(n)));
                        Pattern::pure(base.union(&o), Vec::new())
                    })
                });
                if !splice {
                    return sliced;
                }
                sliced.map_haps(|mut h| {
                    let dur = h.whole.map_or(1.0, |w| (w.end - w.begin).to_f64());
                    let slices = h.value.get("_slices").map_or(1.0, num_of);
                    let speed = crate::ops::cps_or(1.0) / slices / dur * h.value.get("speed").map_or(1.0, num_of);
                    h.value = Value::control("speed", Value::Num(speed)).union(&Value::control("unit", Value::Str("c".into()))).union(&h.value);
                    vec![h]
                })
            })?
        }
        "fit" => p.map_haps(|mut h| {
            let dur = h.whole.map_or(1.0, |w| (w.end - w.begin).to_f64());
            let slicedur = h.value.get("end").map_or(1.0, num_of) - h.value.get("begin").map_or(0.0, num_of);
            h.value = h.value.union(&Value::control("speed", Value::Num(crate::ops::cps_or(1.0) / dur * slicedur))).union(&Value::control("unit", Value::Str("c".into())));
            vec![h]
        }),
        "xfade" => {
            let pos = arg(0)?.pattern()?;
            let other = arg(1)?.pattern()?;
            let mul_gain = |factor: Pattern| {
                let f = factor;
                move |x: &Pattern| {
                    x.app_left(&f, |l, r| {
                        let g = r.get("gain").map_or(1.0, num_of);
                        match l.get("gain").and_then(Value::as_f64) {
                            Some(cur) => l.union(&Value::control("gain", Value::Num(cur * g))),
                            None => l.union(&Value::control("gain", Value::Num(g))),
                        }
                    })
                }
            };
            let ga = pos.fmap(|v| Value::control("gain", Value::Num(fade_gain(num_of(v)))));
            let gb = pos.fmap(|v| Value::control("gain", Value::Num(fade_gain(1.0 - num_of(v)))));
            Pattern::stack(vec![mul_gain(ga)(&p), mul_gain(gb)(&other)])
        }
        "soft" | "hard" | "cubic" | "diode" | "asym" | "fold" | "sinefold" | "chebyshev" => {
            let kind = name.to_owned();
            p.app_left(&arg(0)?.pattern()?, move |l, r| {
                let text = match r {
                    Value::Num(n) => format!("{n}:1:{kind}"),
                    Value::Str(t) if t.contains(':') => format!("{t}:{kind}"),
                    other => format!("{}:1:{kind}", other.json().trim_matches('"')),
                };
                l.union(&Value::control("distort", Value::Str(text.as_str().into())))
            })
        }
        "partials" | "phases" => {
            let key = name.to_owned();
            let list = match arg(0)? {
                Obj::List(items) => Obj::Str(items.iter().map(|i| i.number().map(|n| format!("{n}")).unwrap_or_default()).collect::<Vec<_>>().join(":"), 0),
                other => other.clone(),
            };
            p.app_left(&list.pattern()?, move |l, r| l.union(&Value::control(&key, r.clone())))
        }

        "pace" | "steps" => reg(args, 1, move |a| pace(&p, fr(a[0])))?,
        "take" | "s_add" => reg(args, 1, move |a| take(&p, fr(a[0])))?,
        "drop" | "s_sub" => reg(args, 1, move |a| drop_steps(&p, fr(a[0])))?,
        "expand" | "s_expand" => reg(args, 1, move |a| expand(&p, fr(a[0])))?,
        "contract" | "s_contract" => reg(args, 1, move |a| expand(&p, Frac::ONE / fr(a[0])))?,
        "extend" | "s_extend" => reg(args, 1, move |a| expand(&p.fast(fr(a[0])), fr(a[0])))?,
        "replicate" => reg(args, 1, move |a| expand(&p.repeat_cycles(fr(a[0])).fast(fr(a[0])), fr(a[0])))?,
        "shrink" | "s_taper" | "grow" => {
            let (amount, times) = match arg(0)? {
                Obj::List(items) => (items.first().ok_or("an amount")?.number()?, items.get(1).map(Obj::number).transpose()?.map(|t| t as i64)),
                other => (other.number()?, None),
            };
            let list = if name == "grow" {
                let mut l = shrinklist(&p, Frac::ZERO - fr(amount), times);
                l.reverse();
                l
            } else {
                shrinklist(&p, fr(amount), times)
            };
            let total = list.iter().filter_map(Pattern::steps).fold(Frac::ZERO, |a, b| a + b);
            stepcat(list.into_iter().map(|x| (x.steps().unwrap_or(Frac::ONE), x)).collect()).with_steps(Some(total))
        }
        "tour" | "s_tour" => tour(&p, &choices(args)?),
        "polymeter" | "s_polymeter" | "pm" => {
            let mut all = vec![p];
            all.extend(choices(args)?);
            polymeter(&all, None)
        }
        "zip" | "s_zip" => {
            let mut all = vec![p];
            all.extend(choices(args)?);
            zip(all)
        }
        "stackLeft" | "stackRight" | "stackCenter" | "stackCentre" | "stackRepeat" => {
            let mut all = vec![p];
            all.extend(choices(args)?);
            let how = match name {
                "stackLeft" => "left",
                "stackRight" => "right",
                "stackRepeat" => "repeat",
                _ => "center",
            };
            stack_by(how, all)
        }

        "filter" => {
            let f = arg(0)?.clone();
            apply(&f, Obj::Hap(crate::pattern::Hap { whole: None, part: Span::new(Frac::ZERO, Frac::ONE), value: Value::Num(0.0), locs: Vec::new(), scale: None }))?;
            let steps = p.steps();
            p.map_haps(move |h| match apply(&f, Obj::Hap(h.clone())) {
                Ok(r) if super::obj_truthy(&r) => vec![h],
                _ => Vec::new(),
            })
            .with_steps(steps)
        }
        "filterWhen" => {
            let f = arg(0)?.clone();
            apply(&f, Obj::Num(0.0))?;
            p.filter_when(move |t| apply(&f, Obj::Num(t.to_f64())).is_ok_and(|r| super::obj_truthy(&r)))
        }
        "collect" => {
            let steps = p.steps();
            Pattern::new(move |span| {
                group_haps(p.query(span))
                    .into_iter()
                    .map(|g| crate::pattern::Hap { value: Value::List(Arc::new(g.iter().map(|h| h.value.clone()).collect())), ..g[0].clone() })
                    .collect()
            })
            .with_steps(steps)
        }
        "arpWith" => {
            let f = arg(0)?.clone();
            Pattern::new(move |span| {
                let mut out = Vec::new();
                for cyc in span.cycles() {
                    for g in group_haps(p.query(cyc)) {
                        let haps = Obj::List(g.iter().cloned().map(Obj::Hap).collect());
                        let chosen: Pattern = match apply(&f, haps) {
                            Ok(Obj::Hap(h)) => Pattern::pure(h.value, Vec::new()),
                            Ok(Obj::List(items)) => Pattern::fastcat(
                                items
                                    .into_iter()
                                    .map(|o| match o {
                                        Obj::Hap(h) => Pattern::pure(h.value, Vec::new()),
                                        other => other.pattern().unwrap_or_else(|_| Pattern::silence()),
                                    })
                                    .collect(),
                            ),
                            _ => Pattern::silence(),
                        };
                        out.extend(chosen.query(g[0].part).into_iter().map(|h| crate::pattern::Hap { locs: g[0].locs.clone(), scale: g[0].scale.clone(), ..h }));
                    }
                }
                out
            })
        }
        "timeline" => {
            // a timeline outside a running scheduler: each id starts its pattern where its own event starts (0: from the beginning)
            let tpat = arg(0)?.pattern()?;
            let steps = p.steps();
            Pattern::new(move |span| {
                let mut out = Vec::new();
                for th in tpat.query(span) {
                    let offset = if num_of(&th.value) == 0.0 { Frac::ZERO } else { th.whole_or_part().begin };
                    out.extend(p.late(offset).query(th.part).into_iter().map(|mut h| {
                        h.locs.extend(th.locs.iter().copied());
                        h
                    }));
                }
                out
            })
            .with_steps(steps)
        }
        "modulate" => p,
        _ => return Err(NOT_MINE.to_owned()),
    })
}

/// The functions that make patterns, beyond the first ones.
pub(super) fn call(name: &str, args: &[Obj]) -> Option<Result<Pattern, String>> {
    let r = call_inner(name, args);
    match &r {
        Err(e) if e == NOT_MINE => None,
        _ => Some(r),
    }
}

#[allow(clippy::too_many_lines)] // one arm for each function
fn call_inner(name: &str, args: &[Obj]) -> Result<Pattern, String> {
    let arg = |i: usize| args.get(i).ok_or_else(|| format!("{name}() needs an argument"));
    Ok(match name {
        "pure" => match arg(0)? {
            Obj::Num(n) => pure_num(*n),
            Obj::Str(t, _) => Pattern::pure(Value::Str(t.as_str().into()), Vec::new()),
            other => other.pattern()?,
        },
        "polyrhythm" => Pattern::stack(choices(args)?),
        "run" => reg(args, 1, |a| run_n(a[0]))?,
        "irand" => reg(args, 1, |a| {
            let n = a[0];
            rand_fmap(move |x| Value::Num((x * n).trunc()))
        })?,
        "brandBy" => reg(args, 1, |a| {
            let p = a[0];
            rand_fmap(move |x| Value::Bool(x < p))
        })?,
        "randrun" => reg(args, 1, |a| random::randrun(a[0] as i64))?,
        "binary" => reg(args, 1, |a| binary_bits(a[0], (a[0].log2().floor() as i64 + 1).max(1)).with_steps(None))?,
        "binaryN" => reg(args, 2, |a| binary_bits(a[0], a[1] as i64)).or_else(|_| reg(args, 1, |a| binary_bits(a[0], 16)))?,
        "choose" | "chooseIn" => {
            let xs = choices(args)?;
            if xs.is_empty() {
                return Ok(Pattern::silence());
            }
            let len = xs.len() as f64;
            let at = move |v: &Value| xs[(num_of(v).floor().max(0.0) as usize).min(xs.len() - 1)].clone();
            let src = random::rand().range(0.0, len);
            if name == "choose" { Pattern::bind_outer(&src, at) } else { Pattern::bind_inner(&src, at) }
        }
        "chooseCycles" | "randcat" => random::choose_in_with(&random::rand().segment(Frac::ONE), choices(args)?),
        "wchoose" | "wchooseCycles" | "wrandcat" => {
            let mut values = Vec::new();
            let mut cum = Vec::new();
            let mut total = 0.0;
            for a in args {
                let Obj::List(pair) = a else { return Err("expected [value, weight]".into()) };
                values.push(pair.first().ok_or("a value")?.pattern()?);
                total += pair.get(1).ok_or("a weight")?.number()?;
                cum.push(total);
            }
            let at = move |v: &Value| {
                let find = num_of(v) * total;
                let k = cum.iter().position(|w| *w > find).unwrap_or(values.len().saturating_sub(1));
                values[k].clone()
            };
            if name == "wchoose" {
                Pattern::bind_outer(&random::rand(), at)
            } else {
                Pattern::bind_inner(&random::rand().segment(Frac::ONE), at)
            }
        }
        "steady" => match arg(0)? {
            Obj::Num(n) => {
                let n = *n;
                Pattern::signal(move |_| n)
            }
            other => other.pattern()?,
        },
        "signal" => {
            let f = arg(0)?.clone();
            Pattern::signal(move |t: Frac| match apply(&f, Obj::Num(t.to_f64())) {
                Ok(Obj::Num(n)) => n,
                _ => 0.0,
            })
        }

        "stepcat" | "timecat" | "timeCat" | "s_cat" => stepcat(step_items(args)?),
        "stepalt" | "s_alt" => {
            let groups: Vec<Vec<Pattern>> = args
                .iter()
                .map(|a| match a {
                    Obj::List(items) => items.iter().map(Obj::pattern).collect::<Result<Vec<_>, _>>(),
                    other => Ok(vec![other.pattern()?]),
                })
                .collect::<Result<_, _>>()?;
            let cycles = groups.iter().map(|g| Frac::int(g.len() as i64)).reduce(Frac::lcm).unwrap_or(Frac::ONE).floor_i64();
            let mut result = Vec::new();
            for cycle in 0..cycles {
                for g in &groups {
                    result.push(if g.is_empty() { Pattern::silence() } else { g[usize::try_from(cycle).unwrap_or(0) % g.len()].clone() });
                }
            }
            let result: Vec<Pattern> = result.into_iter().filter(|x| x.steps().is_some_and(|s| s > Frac::ZERO)).collect();
            let total = result.iter().filter_map(Pattern::steps).fold(Frac::ZERO, |a, b| a + b);
            stepcat(result.into_iter().map(|x| (x.steps().unwrap_or(Frac::ONE), x)).collect()).with_steps(Some(total))
        }
        "polymeter" | "s_polymeter" | "pm" => polymeter(&choices(args)?, None),
        "zip" | "s_zip" => zip(choices(args)?),
        "tour" | "s_tour" => {
            let all = choices(args)?;
            let (first, rest) = all.split_first().ok_or("a pattern")?;
            tour(first, rest)
        }
        "stackLeft" | "stackRight" | "stackCenter" | "stackCentre" | "stackRepeat" => {
            let how = match name {
                "stackLeft" => "left",
                "stackRight" => "right",
                "stackRepeat" => "repeat",
                _ => "center",
            };
            stack_by(how, choices(args)?)
        }
        "stackBy" => {
            let by = arg(0)?.pattern()?;
            let pats = choices(&args[1..])?;
            let steps = pats.iter().filter_map(Pattern::steps).reduce(Frac::max);
            Pattern::bind_inner(&by, move |v| {
                let how = match v {
                    Value::Str(w) => w.to_string(),
                    _ => "expand".to_owned(),
                };
                stack_by(if how == "centre" { "center" } else { &how }, pats.clone())
            })
            .with_steps(steps)
        }
        "nothing" => Pattern::nothing(),
        "squeeze" => {
            let idx = arg(0)?.pattern()?;
            pick_with(choices(&args[1..])?, &idx, true, "squeeze")
        }
        _ => return Err(NOT_MINE.to_owned()),
    })
}
