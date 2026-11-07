//! The methods and functions of Strudel's language beyond the first ones in the parent module: each is a port of the
//! definition in Strudel's `pattern.mjs` / `signal.mjs`, and each has a program in `tests/exprs.txt` that the JavaScript
//! engine gives the same events for.

use super::{Obj, apply, apply_n};
use crate::frac::Frac;
use crate::pattern::Pattern;
use crate::value::Value;
use std::sync::Arc;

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
    let x = x.clone();
    Pattern::bind_inner(times, move |v| x.late(fr(num_of(v))))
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
            })
            .map(|r| r)?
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
        "bypass" => reg(args, 1, move |a| if a[0] != 0.0 { Pattern::silence() } else { p.clone() })?,
        "sparsity" => reg(args, 1, move |a| p.slow(fr(a[0])))?,
        "log2" => p.fmap(|v| Value::Num(num_of(v).log2())),
        "toBipolar" => p.fmap(|v| Value::Num(num_of(v) * 2.0 - 1.0)),
        "fromBipolar" => p.fmap(|v| Value::Num((num_of(v) + 1.0) / 2.0)),
        "rangex" => {
            let (lo, hi) = (arg(0)?.number()?, arg(1)?.number()?);
            p.range(lo.ln(), hi.ln()).fmap(|v| Value::Num(num_of(v).exp()))
        }
        "range2" => {
            let (lo, hi) = (arg(0)?.number()?, arg(1)?.number()?);
            p.fmap(|v| Value::Num((num_of(v) + 1.0) / 2.0)).range(lo, hi)
        }
        _ => return Err(NOT_MINE.to_owned()),
    })
}

/// The functions that make patterns, beyond the first ones.
pub(super) fn call(_name: &str, _args: &[Obj]) -> Option<Result<Pattern, String>> {
    None
}
