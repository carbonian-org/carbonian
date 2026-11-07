//! What a hap carries: a number, a word, a flag, or a set of controls (`s`, `note`, `gain`...).

use std::collections::BTreeMap;
use std::sync::Arc;

#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    Num(f64),
    Str(Arc<str>),
    Bool(bool),
    Map(Arc<BTreeMap<String, Value>>),
    /// Several values together (what `collect` makes of the events that share a span).
    List(Arc<Vec<Value>>),
}

impl Value {
    #[must_use]
    pub fn control(key: &str, v: Value) -> Value {
        let mut m = BTreeMap::new();
        m.insert(key.to_owned(), v);
        Value::Map(Arc::new(m))
    }

    #[must_use]
    pub fn as_f64(&self) -> Option<f64> {
        match self {
            Value::Num(n) => Some(*n),
            Value::Str(s) => s.parse().ok(),
            _ => None,
        }
    }

    #[must_use]
    pub fn get(&self, key: &str) -> Option<&Value> {
        match self {
            Value::Map(m) => m.get(key),
            _ => None,
        }
    }

    /// Two sets of controls as one; the right side's keys win.
    #[must_use]
    pub fn union(&self, other: &Value) -> Value {
        match (self, other) {
            (Value::Map(a), Value::Map(b)) => {
                let mut m = (**a).clone();
                m.extend(b.iter().map(|(k, v)| (k.clone(), v.clone())));
                Value::Map(Arc::new(m))
            }
            (_, o) => o.clone(),
        }
    }

    /// As the JavaScript engine's JSON.stringify prints it (keys in order, whole numbers without a point): the
    /// differential tests compare these lines.
    #[must_use]
    pub fn json(&self) -> String {
        match self {
            Value::Num(n) if n.fract() == 0.0 && n.abs() < 1e15 => format!("{}", *n as i64),
            Value::Num(n) if *n != 0.0 && n.is_finite() && (n.abs() < 1e-6 || n.abs() >= 1e21) => {
                // as JavaScript prints it: 1.5e-7, 1e+21
                let t = format!("{n:e}");
                match t.split_once('e') {
                    Some((m, e)) if !e.starts_with('-') => format!("{m}e+{e}"),
                    _ => t,
                }
            }
            Value::Num(n) => format!("{n}"),
            Value::Str(s) => format!("\"{s}\""),
            Value::Bool(b) => b.to_string(),
            Value::List(items) => format!("[{}]", items.iter().map(Value::json).collect::<Vec<_>>().join(",")),
            Value::Map(m) => {
                let parts: Vec<String> = m.iter().map(|(k, v)| format!("\"{k}\":{}", v.json())).collect();
                format!("{{{}}}", parts.join(","))
            }
        }
    }
}
