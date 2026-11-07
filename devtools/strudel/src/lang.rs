//! The program language: what you type in the editor. It reads like Strudel's JavaScript, `s("bd sd").fast(2)`,
//! but it is its own small language, read and run here (no JavaScript engine):
//!
//!   $: s("bd*2 sd").bank("x")        a pattern to play; `name:` works too, `_$:` is muted
//!   stack(a, b)  cat(a, b)  seq(a, b)  silence       combine patterns
//!   s(..) n(..) note(..)             the sound, the number, the pitch       .gain(..) .legato(..) .midichan(..)
//!   .fast(n) .slow(n) .early(t) .late(t) .rev() .every(n, x => x.rev()) .euclid(k, n) .add(n) .sub(n) .mul(n)
//!   setcps(0.5)  setcpm(120/4)       the tempo (cycles per second, per minute)
//!   use("lead", "obssynthct1", "Harmonic Scan Lead")   an instrument, started with its preset if it is not running;
//!   .to("lead")                      sends a pattern to it (without .to, notes go to the notes port, drums to the drums port)
//!   // comments, and 1 + 2 * 3 on numbers

use crate::frac::Frac;
use crate::mini;
use crate::controls::control_key;
use crate::random;
use crate::pattern::Pattern;
use crate::rig::Instrument;
use crate::tonal::{self, Scale};
use crate::value::Value;
use std::collections::HashMap;

#[derive(Clone, Debug, PartialEq)]
enum Tok {
    Ident(String),
    Num(f64),
    Str(String, usize),
    P(char),
    /// two-character operators: `==`, `<=`, `&&`...
    Op(&'static str),
    Arrow,
}

#[derive(Clone, Debug)]
enum Expr {
    Num(f64),
    Str(String, usize),
    Ident(String),
    List(Vec<Expr>),
    Call(String, Vec<Expr>),
    Method(Box<Expr>, String, Vec<Expr>),
    Lambda(Vec<String>, Box<Expr>),
    /// `{ a: 1, b: x }`: kept as a list of its values (options to functions that do not matter here).
    Object,
    Bin(char, Box<Expr>, Box<Expr>),
    /// comparisons and `&&`, `||`
    Cmp(&'static str, Box<Expr>, Box<Expr>),
    Not(Box<Expr>),
    Index(Box<Expr>, Box<Expr>),
    Neg(Box<Expr>),
}

#[derive(Debug)]
struct Stmt {
    label: Option<String>,
    muted: bool,
    /// `const name = ...` (or `let`): a name for the value, not a pattern to play.
    define: Option<String>,
    expr: Expr,
}

fn lex(src: &str) -> Result<Vec<(Tok, usize)>, String> {
    let b = src.as_bytes();
    let mut i = 0;
    let mut out = Vec::new();
    while i < b.len() {
        let c = b[i];
        if c.is_ascii_whitespace() {
            i += 1;
        } else if c == b'/' && b.get(i + 1) == Some(&b'/') {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
        } else if c == b'"' || c == b'\'' || c == b'`' {
            let start = i + 1;
            let mut j = start;
            while j < b.len() && b[j] != c {
                j += 1;
            }
            if j >= b.len() {
                return Err(format!("a string is not closed (it starts at {i})"));
            }
            out.push((Tok::Str(src[start..j].to_owned(), start), i));
            i = j + 1;
        } else if c.is_ascii_digit() || (c == b'.' && b.get(i + 1).is_some_and(u8::is_ascii_digit)) {
            let start = i;
            while i < b.len() && (b[i].is_ascii_digit() || b[i] == b'.') {
                i += 1;
            }
            let n = src[start..i].parse::<f64>().map_err(|_| format!("bad number {:?} at {start}", &src[start..i]))?;
            out.push((Tok::Num(n), start));
        } else if c.is_ascii_alphabetic() || c == b'_' || c == b'$' {
            let start = i;
            while i < b.len() && (b[i].is_ascii_alphanumeric() || b[i] == b'_' || b[i] == b'$') {
                i += 1;
            }
            out.push((Tok::Ident(src[start..i].to_owned()), start));
        } else if c == b'=' && b.get(i + 1) == Some(&b'>') {
            out.push((Tok::Arrow, i));
            i += 2;
        } else if let Some(op) = ["===", "!==", "==", "!=", "<=", ">=", "&&", "||", "<", ">", "!"].iter().find(|o| src[i..].starts_with(**o)) {
            out.push((Tok::Op(op), i));
            i += op.len();
        } else if b"()[]{},.:;+-*/=%".contains(&c) {
            out.push((Tok::P(c as char), i));
            i += 1;
        } else {
            return Err(format!("unexpected {:?} at {i}", c as char));
        }
    }
    Ok(out)
}

struct Parser {
    t: Vec<(Tok, usize)>,
    i: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.t.get(self.i).map(|(t, _)| t)
    }

    fn at(&self) -> usize {
        self.t.get(self.i).map_or(usize::MAX, |(_, p)| *p)
    }

    fn eat(&mut self, c: char) -> bool {
        if self.peek() == Some(&Tok::P(c)) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn want(&mut self, c: char) -> Result<(), String> {
        if self.eat(c) { Ok(()) } else { Err(format!("expected {c:?} at {}", self.at())) }
    }

    fn program(&mut self) -> Result<Vec<Stmt>, String> {
        let mut out = Vec::new();
        while self.peek().is_some() {
            if self.eat(';') {
                continue;
            }
            out.push(self.statement()?);
        }
        Ok(out)
    }

    fn statement(&mut self) -> Result<Stmt, String> {
        // `await samples(...)`: the await is nothing here
        if self.peek() == Some(&Tok::Ident("await".to_owned())) {
            self.i += 1;
        }
        // `loadCsound` and `loadOrc` followed by a template string: Csound is not here
        if let (Some(Tok::Ident(n)), Some((Tok::Str(..), _))) = (self.peek().cloned(), self.t.get(self.i + 1))
            && (n == "loadCsound" || n == "loadOrc")
        {
            self.i += 2;
            return Ok(Stmt { label: None, muted: false, define: None, expr: Expr::Ident("silence".into()) });
        }

        // `$:`, `_$:`, `name:`
        let (mut label, mut muted) = (None, false);
        if let (Some(Tok::Ident(name)), Some((Tok::P(':'), _))) = (self.peek().cloned(), self.t.get(self.i + 1)) {
            self.i += 2;
            muted = name.starts_with('_');
            label = Some(name.trim_start_matches('_').to_owned());
        }
        let mut define = None;
        if let (Some(Tok::Ident(kw)), Some((Tok::Ident(name), _)), Some((Tok::P('='), _))) =
            (self.peek().cloned(), self.t.get(self.i + 1).cloned(), self.t.get(self.i + 2).cloned())
            && (kw == "const" || kw == "let" || kw == "var")
        {
            self.i += 3;
            define = Some(name);
        }
        let expr = self.expr()?;
        self.eat(';');
        Ok(Stmt { label, muted, define, expr })
    }

    fn expr(&mut self) -> Result<Expr, String> {
        let mut l = self.and()?;
        while self.eat_op("||") {
            l = Expr::Cmp("||", Box::new(l), Box::new(self.and()?));
        }
        Ok(l)
    }

    fn eat_op(&mut self, op: &str) -> bool {
        if matches!(self.peek(), Some(Tok::Op(o)) if *o == op) {
            self.i += 1;
            true
        } else {
            false
        }
    }

    fn and(&mut self) -> Result<Expr, String> {
        let mut l = self.equality()?;
        while self.eat_op("&&") {
            l = Expr::Cmp("&&", Box::new(l), Box::new(self.equality()?));
        }
        Ok(l)
    }

    fn equality(&mut self) -> Result<Expr, String> {
        let mut l = self.relational()?;
        while let Some(op) = ["===", "!==", "==", "!="].into_iter().find(|o| self.eat_op(o)) {
            l = Expr::Cmp(op, Box::new(l), Box::new(self.relational()?));
        }
        Ok(l)
    }

    fn relational(&mut self) -> Result<Expr, String> {
        let mut l = self.additive()?;
        while let Some(op) = ["<=", ">=", "<", ">"].into_iter().find(|o| self.eat_op(o)) {
            l = Expr::Cmp(op, Box::new(l), Box::new(self.additive()?));
        }
        Ok(l)
    }

    fn additive(&mut self) -> Result<Expr, String> {
        let mut l = self.term()?;
        loop {
            let op = if self.eat('+') {
                '+'
            } else if self.eat('-') {
                '-'
            } else {
                break;
            };
            l = Expr::Bin(op, Box::new(l), Box::new(self.term()?));
        }
        Ok(l)
    }

    fn term(&mut self) -> Result<Expr, String> {
        let mut l = self.unary()?;
        loop {
            let op = if self.eat('*') {
                '*'
            } else if self.eat('/') {
                '/'
            } else if self.eat('%') {
                '%'
            } else {
                break;
            };
            l = Expr::Bin(op, Box::new(l), Box::new(self.unary()?));
        }
        Ok(l)
    }

    fn unary(&mut self) -> Result<Expr, String> {
        if self.eat('-') {
            return Ok(Expr::Neg(Box::new(self.unary()?)));
        }
        if self.eat_op("!") {
            return Ok(Expr::Not(Box::new(self.unary()?)));
        }
        let mut e = self.primary()?;
        loop {
            if self.eat('[') {
                let i = self.expr()?;
                self.want(']')?;
                e = Expr::Index(Box::new(e), Box::new(i));
                continue;
            }
            if !self.eat('.') {
                break;
            }
            let Some(Tok::Ident(mut name)) = self.peek().cloned() else { return Err(format!("a method name was expected at {}", self.at())) };
            self.i += 1;
            // `add.out(...)`: the operator and where the structure comes from
            if self.peek() == Some(&Tok::P('.'))
                && let Some((Tok::Ident(how), _)) = self.t.get(self.i + 1)
                && ["in", "out", "mix", "squeeze", "squeezeout", "reset", "restart", "poly"].contains(&how.as_str())
                && self.t.get(self.i + 2).is_some_and(|(t, _)| *t == Tok::P('('))
            {
                name = format!("{name}.{how}");
                self.i += 2;
            }
            let args = if self.eat('(') { self.args()? } else { Vec::new() };
            e = Expr::Method(Box::new(e), name, args);
        }
        Ok(e)
    }

    fn args(&mut self) -> Result<Vec<Expr>, String> {
        let mut args = Vec::new();
        if self.eat(')') {
            return Ok(args);
        }
        loop {
            args.push(self.expr()?);
            if self.eat(',') {
                if self.eat(')') {
                    break;
                }
                continue;
            }
            self.want(')')?;
            break;
        }
        Ok(args)
    }

    fn primary(&mut self) -> Result<Expr, String> {
        let at = self.at();
        match self.t.get(self.i).map(|(t, _)| t.clone()) {
            Some(Tok::Num(n)) => {
                self.i += 1;
                Ok(Expr::Num(n))
            }
            Some(Tok::Str(s, p)) => {
                self.i += 1;
                Ok(Expr::Str(s, p))
            }
            Some(Tok::Ident(name)) if name == "new" => {
                self.i += 1;
                if let Some(Tok::Ident(_)) = self.peek() {
                    self.i += 1;
                }
                if self.eat('(') {
                    self.args()?;
                }
                Ok(Expr::Object)
            }
            Some(Tok::Ident(name)) => {
                self.i += 1;
                if self.peek() == Some(&Tok::Arrow) {
                    self.i += 1;
                    return Ok(Expr::Lambda(vec![name], Box::new(self.expr()?)));
                }
                if self.eat('(') {
                    let args = self.args()?;
                    return Ok(Expr::Call(name, args));
                }
                Ok(Expr::Ident(name))
            }
            Some(Tok::P('(')) => {
                // `(x, i) => ...`
                let mut j = self.i + 1;
                let mut params = Vec::new();
                while let Some((Tok::Ident(n), _)) = self.t.get(j) {
                    params.push(n.clone());
                    j += 1;
                    match self.t.get(j) {
                        Some((Tok::P(','), _)) => j += 1,
                        _ => break,
                    }
                }
                if !params.is_empty() && self.t.get(j).is_some_and(|(t, _)| *t == Tok::P(')')) && self.t.get(j + 1).is_some_and(|(t, _)| *t == Tok::Arrow) {
                    self.i = j + 2;
                    return Ok(Expr::Lambda(params, Box::new(self.expr()?)));
                }
                self.i += 1;
                let e = self.expr()?;
                self.want(')')?;
                Ok(e)
            }
            Some(Tok::P('{')) => {
                self.i += 1;
                let mut values = Vec::new();
                while !self.eat('}') {
                    // `key: value`, `'key': value`, `...spread`, or a bare name
                    if self.peek() == Some(&Tok::P('.')) {
                        while self.eat('.') {}
                    }
                    let is_key = matches!(self.peek(), Some(Tok::Ident(_) | Tok::Str(..) | Tok::Num(_))) && self.t.get(self.i + 1).is_some_and(|(t, _)| *t == Tok::P(':'));
                    if is_key {
                        self.i += 2;
                    }
                    values.push(self.expr()?);
                    if !self.eat(',') && self.peek() != Some(&Tok::P('}')) {
                        return Err(format!("expected ',' or '}}' at {}", self.at()));
                    }
                }
                let _ = values;
                Ok(Expr::Object)
            }
            Some(Tok::P('[')) => {
                self.i += 1;
                let mut items = Vec::new();
                if !self.eat(']') {
                    loop {
                        items.push(self.expr()?);
                        if self.eat(',') {
                            continue;
                        }
                        self.want(']')?;
                        break;
                    }
                }
                Ok(Expr::List(items))
            }
            other => Err(format!("unexpected {other:?} at {at}")),
        }
    }
}

#[derive(Clone, Debug)]
enum Obj {
    Pat(Pattern),
    Num(f64),
    Str(String, usize),
    List(Vec<Obj>),
    Lambda(Vec<String>, Box<Expr>, Env),
    /// Something of the browser's synth libraries (`new Synth()`): kept so a program that names it still runs.
    Unknown,
    /// A method waiting for its pattern: `early(1/8)` is `x => x.early(1/8)`.
    Partial(Vec<(String, Vec<Obj>)>),
    /// `true`/`false` that came out of a comparison (a program's `true` is a pattern).
    Bool(bool),
    /// An event, for the functions that look at events: `filter(h => ...)`, `arpWith(haps => ...)`.
    Hap(crate::pattern::Hap),
    /// A span of an event: `h.whole`, `h.part`.
    Span(crate::time::Span),
    /// The value of an event (a set of controls, say): `h.value.n`.
    Val(Value),
}

impl Obj {
    fn pattern(&self) -> Result<Pattern, String> {
        match self {
            Obj::Pat(p) => Ok(p.clone()),
            Obj::Num(n) => Ok(Pattern::pure(Value::Num(*n), Vec::new())),
            Obj::Str(s, at) => mini::parse(s, *at),
            Obj::List(items) => Ok(Pattern::fastcat(items.iter().map(Obj::pattern).collect::<Result<_, _>>()?)),
            Obj::Unknown => Err("that is a browser synth object, not a pattern".into()),
            Obj::Lambda(..) | Obj::Partial(..) => Err("a function was given where a pattern was expected".into()),
            Obj::Bool(b) => Ok(Pattern::pure(Value::Bool(*b), Vec::new())),
            Obj::Val(v) => Ok(Pattern::pure(v.clone(), Vec::new())),
            Obj::Hap(h) => Ok(Pattern::pure(h.value.clone(), Vec::new())),
            Obj::Span(_) => Err("a time span is not a pattern".into()),
        }
    }

    fn number(&self) -> Result<f64, String> {
        match self {
            Obj::Num(n) => Ok(*n),
            _ => Err("a number was expected".into()),
        }
    }
}

/// What a program says: the patterns to play together, and the tempo if it sets one.
#[derive(Debug)]
pub struct Program {
    pub pattern: Pattern,
    pub cps: Option<f64>,
    /// The instruments the program asked for with `use(...)`.
    pub instruments: Vec<Instrument>,
    /// The plugins it asked for with `clap(...)`, played inside this program.
    pub claps: Vec<crate::clap::Spec>,
}


/// Reads and runs a program.
///
/// # Errors
/// The first thing wrong: a position in the text and what was expected.
pub fn run(src: &str) -> Result<Program, String> {
    let toks = lex(src)?;
    let stmts = Parser { t: toks, i: 0 }.program()?;
    let mut cps = None;
    let mut env = Env::new();
    let mut instruments = Vec::new();
    let mut claps = Vec::new();
    let mut labelled = Vec::new();
    let mut last_plain = None;
    for s in &stmts {
        // the tempo is a statement, not a pattern
        if let Expr::Call(name, args) = &s.expr
            && (name == "setcps" || name == "setcpm")
        {
            let v = args.first().map(|a| eval(a, &env)).transpose()?.ok_or("setcps needs a number")?.number()?;
            cps = Some(if name == "setcpm" { v / 60.0 } else { v });
            continue;
        }
        // setup calls of the browser (sample banks, the random generator, voicing ranges, hush) do nothing here
        if let Expr::Call(name, _) = &s.expr
            && ["samples", "useRNG", "loadCsound", "loadOrc", "backgroundImage", "csound", "setVoicingRange", "hush", "resetVoicings", "setDefaultVoicings", "registerVoicings", "addVoicings", "aliasBank", "soundAlias"].contains(&name.as_str())
        {
            continue;
        }
        // `clap("keys", "obssynth4d", "Lush Poly Pad")`: a plugin played inside this program, not a pattern
        if let Expr::Call(name, args) = &s.expr
            && name == "clap"
        {
            let text = |i: usize| match args.get(i) {
                Some(Expr::Str(t, _)) => Some(t.clone()),
                _ => None,
            };
            let (Some(n), Some(plugin)) = (text(0), text(1)) else { return Err("clap(\"name\", \"plugin\", \"preset\"): a name and a plugin are needed".into()) };
            claps.push(crate::clap::Spec { name: n, plugin, preset: text(2) });
            continue;
        }
        // `use("lead", "obssynthct1", "Harmonic Scan Lead")`: an instrument, not a pattern
        if let Expr::Call(name, args) = &s.expr
            && name == "use"
        {
            let text = |i: usize| match args.get(i) {
                Some(Expr::Str(t, _)) => Some(t.clone()),
                _ => None,
            };
            let (Some(n), Some(app)) = (text(0), text(1)) else { return Err("use(\"name\", \"instrument\", \"preset\"): a name and an instrument are needed".into()) };
            instruments.push(Instrument { name: n, app, preset: text(2) });
            continue;
        }
        if let Some(name) = &s.define {
            // a value this language cannot make (a browser synth) is kept as unknown: only using it is an error
            let v = eval(&s.expr, &env).unwrap_or(Obj::Unknown);
            env.insert(name.clone(), v);
            continue;
        }
        let pat = eval(&s.expr, &env)?.pattern()?;
        if s.label.is_some() {
            if !s.muted {
                labelled.push(pat);
            }
        } else {
            last_plain = Some(pat);
        }
    }
    let pattern = if labelled.is_empty() { last_plain.unwrap_or_else(Pattern::silence) } else { Pattern::stack(labelled) };
    Ok(Program { pattern, cps, instruments, claps })
}

mod ext;

type Env = HashMap<String, Obj>;

/// Methods that can stand alone as a function of a pattern: `.every(2, early(1/8))`, `.apply(rev)`.
const PARTIALS: &[&str] = &["div", "mod", "pow", "band", "bor", "bxor", "blshift", "brshift", "lt", "gt", "lte", "gte", "eq", "eqt", "ne", "net", "and", "or", "set", "keep", "keepif", "transpose", "iter", "fast", "slow", "early", "late", "rev", "add", "sub", "mul", "scale", "scaleTranspose", "struct", "mask", "segment", "range", "euclid"];

/// A function (a lambda, or a method waiting for its pattern) applied to a pattern.
fn apply(f: &Obj, x: Obj) -> Result<Obj, String> {
    apply_n(f, vec![x])
}

/// The same with several arguments: `(x, i) => ...` (the first is the pattern).
fn apply_n(f: &Obj, mut args: Vec<Obj>) -> Result<Obj, String> {
    match f {
        Obj::Lambda(params, body, captured) => {
            let mut env = captured.clone();
            for (p, a) in params.iter().zip(args) {
                env.insert(p.clone(), a);
            }
            eval(body, &env)
        }
        Obj::Partial(steps) => {
            if args.is_empty() {
                return Err("a function was expected".into());
            }
            let mut x = args.remove(0);
            for (name, extra) in steps {
                x = method(&x, name, extra)?;
            }
            Ok(x)
        }
        _ => Err("a function was expected (x => x.rev())".into()),
    }
}

fn eval(e: &Expr, env: &Env) -> Result<Obj, String> {
    match e {
        Expr::Num(n) => Ok(Obj::Num(*n)),
        Expr::Str(s, at) => Ok(Obj::Str(s.clone(), *at)),
        Expr::Object => Ok(Obj::Unknown),
        Expr::List(items) => Ok(Obj::List(items.iter().map(|i| eval(i, env)).collect::<Result<_, _>>()?)),
        Expr::Lambda(p, body) => Ok(Obj::Lambda(p.clone(), body.clone(), env.clone())),
        Expr::Neg(x) => Ok(Obj::Num(-eval(x, env)?.number()?)),
        Expr::Not(x) => Ok(Obj::Bool(!obj_truthy(&eval(x, env)?))),
        Expr::Index(list, i) => match (eval(list, env)?, eval(i, env)?) {
            (Obj::List(items), Obj::Num(n)) => Ok(usize::try_from(n as i64).ok().and_then(|k| items.get(k).cloned()).unwrap_or(Obj::Unknown)),
            _ => Err("only a list can be indexed, with a number".into()),
        },
        Expr::Cmp(op, a, b) => {
            let l = eval(a, env)?;
            match *op {
                "&&" => {
                    if obj_truthy(&l) { eval(b, env) } else { Ok(l) }
                }
                "||" => {
                    if obj_truthy(&l) { Ok(l) } else { eval(b, env) }
                }
                _ => Ok(Obj::Bool(compare(op, &l, &eval(b, env)?))),
            }
        }
        Expr::Bin(op, a, b) => {
            let (x, y) = (eval(a, env)?.number()?, eval(b, env)?.number()?);
            Ok(Obj::Num(match op {
                '+' => x + y,
                '-' => x - y,
                '*' => x * y,
                '%' => x % y,
                _ => x / y,
            }))
        }
        Expr::Ident(name) => match env.get(name) {
            Some(o) => Ok(o.clone()),
            None if name == "silence" => Ok(Obj::Pat(Pattern::silence())),
            None if name == "true" || name == "false" => Ok(Obj::Pat(Pattern::pure(Value::Bool(name == "true"), Vec::new()))),
            None if PARTIALS.contains(&name.as_str()) => Ok(Obj::Partial(vec![(name.clone(), Vec::new())])),
            None if note_number(name).is_some() && name.len() <= 4 && name.chars().last().is_some_and(|c| c.is_ascii_digit()) => Ok(Obj::Str(name.clone(), 0)),
            None if name == "rand" => Ok(Obj::Pat(random::rand())),
            None if name == "id" => Ok(Obj::Partial(Vec::new())),
            None if name == "nothing" => Ok(Obj::Pat(Pattern::silence())),
            None if name == "brand" => Ok(Obj::Pat(random::rand().fmap(|v| Value::Bool(v.as_f64().unwrap_or(0.0) < 0.5)))),
            None if name == "rand2" => Ok(Obj::Pat(random::rand().fmap(|v| Value::Num(v.as_f64().unwrap_or(0.0) * 2.0 - 1.0)))),
            None if name == "berlin" => Ok(Obj::Pat(random::berlin())),
            None if ["mouseX", "mouseY", "mousex", "mousey"].contains(&name.as_str()) => Ok(Obj::Pat(Pattern::signal(|_| 0.5))),
            None if name == "r" => Ok(Obj::Pat(Pattern::silence())),
            None if name == "Math" => Ok(Obj::Str("Math".into(), usize::MAX)),
            None if name == "perlin" => Ok(Obj::Pat(random::perlin())),
            None if signal(name).is_some() => Ok(Obj::Pat(signal(name).unwrap_or_else(Pattern::silence))),
            None => Err(format!("{name} is not defined")),
        },
        Expr::Call(name, args) => {
            let a: Vec<Obj> = args.iter().map(|x| eval(x, env)).collect::<Result<_, _>>()?;
            call(name, &a)
        }
        Expr::Method(obj, name, args) => {
            let recv = eval(obj, env)?;
            // what a `.tone(...)` is given is not looked at
            let a: Vec<Obj> = if name == "tone" { Vec::new() } else { args.iter().map(|x| eval(x, env)).collect::<Result<_, _>>()? };
            method(&recv, name, &a)
        }
    }
}

/// The continuous signals, each 0..1 over a cycle: `sine`, `cosine`, `saw`, `isaw`, `tri`, `square`.
fn signal(name: &str) -> Option<Pattern> {
    use std::f64::consts::TAU;
    // `sine2`, `saw2`...: the same from -1 to 1
    match name {
        "sine2" => return Some(Pattern::signal(move |x| (x.to_f64() * TAU).sin())),
        "cosine2" => return Some(Pattern::signal(move |x| ((x + Frac::new(1, 4)).to_f64() * TAU).sin())),
        _ => {}
    }
    if let Some(base) = name.strip_suffix('2').filter(|b| ["saw", "isaw", "tri", "square"].contains(b)) {
        return signal(base).map(|p| p.fmap(|v| Value::Num(v.as_f64().unwrap_or(0.0) * 2.0 - 1.0)));
    }
    let t = |x: Frac| x.to_f64();
    Some(match name {
        "sine" => Pattern::signal(move |x| f64::midpoint((t(x) * TAU).sin(), 1.0)),
        "cosine" => Pattern::signal(move |x| f64::midpoint(((x + Frac::new(1, 4)).to_f64() * TAU).sin(), 1.0)),
        "saw" => Pattern::signal(move |x| t(x).rem_euclid(1.0)),
        "isaw" => Pattern::signal(move |x| 1.0 - t(x).rem_euclid(1.0)),
        "tri" => Pattern::signal(move |x| {
            let p = t(x).rem_euclid(1.0);
            if p < 0.5 { p * 2.0 } else { 2.0 - p * 2.0 }
        }),
        "square" => Pattern::signal(move |x| if t(x).rem_euclid(1.0) < 0.5 { 0.0 } else { 1.0 }),
        _ => return None,
    })
}

/// `[2, pattern], [4, pattern]`: weights and patterns.
fn weighted(args: &[Obj]) -> Result<Vec<(f64, Pattern)>, String> {
    args.iter()
        .map(|a| match a {
            Obj::List(items) if items.len() == 2 => Ok((items[0].number()?, items[1].pattern()?)),
            _ => Err("expected [cycles, pattern]".to_owned()),
        })
        .collect()
}

fn pats(args: &[Obj]) -> Result<Vec<Pattern>, String> {
    // a single list argument is the list of patterns
    if let [Obj::List(items)] = args {
        return items.iter().map(Obj::pattern).collect();
    }
    args.iter().map(Obj::pattern).collect()
}

fn call(name: &str, args: &[Obj]) -> Result<Obj, String> {
    let one = || args.first().ok_or_else(|| format!("{name} needs an argument")).and_then(Obj::pattern);
    Ok(Obj::Pat(match name {
        "stack" => Pattern::stack(pats(args)?),
        "cat" | "slowcat" => Pattern::slowcat(pats(args)?),
        "seq" | "fastcat" | "sequence" => Pattern::fastcat(pats(args)?),
        "chord" => one()?.fmap(|v| Value::control("chord", v.clone())),
        "arrange" => {
            let total: f64 = weighted(args)?.iter().map(|(w, _)| *w).sum();
            let steps = weighted(args)?
                .into_iter()
                .map(|(w, p)| (Frac::from_f64(w), p.fast(Frac::from_f64(w))))
                .collect();
            Pattern::timecat(steps).slow(Frac::from_f64(total))
        }
        c if PARTIALS.contains(&c) => return Ok(Obj::Partial(vec![(name.to_owned(), args.to_vec())])),
        "silence" => Pattern::silence(),
        "s" | "sound" => one()?.fmap(sound_control),
        "n" => one()?.fmap(|v| Value::control("n", v.clone())),
        "note" => one()?.fmap(|v| Value::control("note", v.clone())),
        c if control_key(c).is_some() => one()?.fmap({
            let key = control_key(c).unwrap_or(c).to_owned();
            move |v| Value::control(&key, v.clone())
        }),
        _ => match ext::call(name, args) {
            Some(r) => r?,
            None => return Err(format!("{name}() is not a function I know")),
        },
    }))
}

/// `s("bd:3")` is the sound `bd`, number 3.
fn sound_control(v: &Value) -> Value {
    if let Value::Str(s) = v
        && let Some((name, n)) = s.split_once(':')
        && let Ok(num) = n.parse::<f64>()
    {
        return Value::control("s", Value::Str(name.into())).union(&Value::control("n", Value::Num(num)));
    }
    Value::control("s", v.clone())
}

/// A method that takes a time or a factor: a plain number goes straight in, anything else is a pattern of them.
fn patterned(arg: &Obj, recv: &Pattern, f: impl Fn(&Pattern, Frac) -> Pattern + Send + Sync + 'static) -> Result<Pattern, String> {
    if let Obj::Num(n) = arg {
        return Ok(f(recv, Frac::from_f64(*n)));
    }
    let arg = arg.pattern()?;
    let recv = recv.clone();
    Ok(Pattern::bind_inner(&arg, move |v| f(&recv, Frac::from_f64(v.as_f64().unwrap_or(0.0)))))
}

/// JavaScript's idea of true, for `&&`, `||` and `!`.
fn obj_truthy(o: &Obj) -> bool {
    match o {
        Obj::Bool(b) => *b,
        Obj::Num(n) => *n != 0.0 && !n.is_nan(),
        Obj::Str(s, _) => !s.is_empty(),
        Obj::Val(v) => crate::pattern::truthy(v),
        _ => true,
    }
}

fn scalar(o: &Obj) -> Option<f64> {
    match o {
        Obj::Num(n) | Obj::Val(Value::Num(n)) => Some(*n),
        Obj::Bool(b) => Some(f64::from(u8::from(*b))),
        Obj::Str(s, _) => s.parse().ok(),
        _ => None,
    }
}

fn text(o: &Obj) -> Option<String> {
    match o {
        Obj::Str(s, _) => Some(s.clone()),
        Obj::Val(Value::Str(s)) => Some(s.to_string()),
        _ => None,
    }
}

/// `a < b`, `a == b`... on numbers, or on words (JavaScript compares numbers exactly).
#[allow(clippy::float_cmp)]
fn compare(op: &str, l: &Obj, r: &Obj) -> bool {
    let strict = op.len() == 3;
    if let (Some(a), Some(b)) = (scalar(l), scalar(r)) {
        let same_kind = std::mem::discriminant(l) == std::mem::discriminant(r) || !strict;
        return match op {
            "<" => a < b,
            ">" => a > b,
            "<=" => a <= b,
            ">=" => a >= b,
            "==" | "===" => a == b && same_kind,
            _ => !(a == b && same_kind),
        };
    }
    let (a, b) = (text(l).unwrap_or_default(), text(r).unwrap_or_default());
    match op {
        "<" => a < b,
        ">" => a > b,
        "<=" => a <= b,
        ">=" => a >= b,
        "==" | "===" => a == b,
        _ => a != b,
    }
}

fn value_obj(v: &Value) -> Obj {
    match v {
        Value::Num(n) => Obj::Num(*n),
        Value::Str(s) => Obj::Str(s.to_string(), usize::MAX - 1),
        Value::Bool(b) => Obj::Bool(*b),
        other => Obj::Val(other.clone()),
    }
}

/// A method of something that is not a pattern: an event, a time, a list.
fn method_of_thing(recv: &Obj, name: &str, args: &[Obj]) -> Option<Result<Obj, String>> {
    match recv {
        Obj::Hap(h) => Some(Ok(match name {
            "value" => value_obj(&h.value),
            "whole" => h.whole.map_or(Obj::Unknown, Obj::Span),
            "part" => Obj::Span(h.part),
            "hasOnset" => Obj::Bool(h.has_onset()),
            _ => return Some(Err(format!(".{name} is not known on an event"))),
        })),
        Obj::Span(sp) => Some(Ok(match name {
            "begin" => Obj::Num(sp.begin.to_f64()),
            "end" => Obj::Num(sp.end.to_f64()),
            "duration" => Obj::Num((sp.end - sp.begin).to_f64()),
            "midpoint" => Obj::Num(f64::midpoint(sp.begin.to_f64(), sp.end.to_f64())),
            _ => return Some(Err(format!(".{name} is not known on a time span"))),
        })),
        Obj::Val(Value::Map(m)) => m.get(name).map(|v| Ok(value_obj(v))),
        Obj::Num(n) => Some(Ok(match name {
            "cyclePos" => Obj::Num(n - n.floor()),
            "sam" | "floor" => Obj::Num(n.floor()),
            "ceil" => Obj::Num(n.ceil()),
            "valueOf" | "toFraction" => Obj::Num(*n),
            "add" | "sub" | "mul" | "div" | "mod" => {
                let Some(Ok(b)) = args.first().map(Obj::number) else { return Some(Err(format!(".{name}() needs a number"))) };
                Obj::Num(match name {
                    "add" => n + b,
                    "sub" => n - b,
                    "mul" => n * b,
                    "div" => n / b,
                    _ => n % b,
                })
            }
            _ => return None,
        })),
        Obj::List(items) => Some(Ok(match name {
            "length" => Obj::Num(items.len() as f64),
            "reverse" => Obj::List(items.iter().rev().cloned().collect()),
            "slice" => {
                let n = items.len() as i64;
                let at = |i: Option<&Obj>, d: i64| -> usize {
                    let v = i.and_then(|o| o.number().ok()).map_or(d, |x| x as i64);
                    usize::try_from(if v < 0 { (n + v).max(0) } else { v.min(n) }).unwrap_or(0)
                };
                let (a, b) = (at(args.first(), 0), at(args.get(1), n));
                Obj::List(items.get(a..b.max(a)).unwrap_or(&[]).to_vec())
            }
            "at" => {
                let i = args.first().and_then(|o| o.number().ok()).unwrap_or(0.0) as i64;
                let k = if i < 0 { items.len() as i64 + i } else { i };
                usize::try_from(k).ok().and_then(|k| items.get(k).cloned()).unwrap_or(Obj::Unknown)
            }
            "map" | "filter" => {
                let f = args.first()?;
                let mut out = Vec::new();
                for item in items {
                    match apply(f, item.clone()) {
                        Ok(r) if name == "map" => out.push(r),
                        Ok(r) => {
                            if obj_truthy(&r) {
                                out.push(item.clone());
                            }
                        }
                        Err(e) => return Some(Err(e)),
                    }
                }
                Obj::List(out)
            }
            _ => return None,
        })),
        _ => None,
    }
}

fn method(recv: &Obj, name: &str, args: &[Obj]) -> Result<Obj, String> {
    // methods of a browser synth object give another one; `.tone(synth)` plays the pattern as it is
    if matches!(recv, Obj::Unknown) {
        return Ok(Obj::Unknown);
    }
    if name == "tone" {
        return Ok(Obj::Pat(recv.pattern()?));
    }
    // an event, a time or a list: its own methods
    if let Some(r) = method_of_thing(recv, name, args) {
        return r;
    }
    // a function chained: `transpose(7).late(0.1)` is `x => x.transpose(7).late(0.1)`
    if let Obj::Partial(steps) = recv {
        let mut steps = steps.clone();
        steps.push((name.to_owned(), args.to_vec()));
        return Ok(Obj::Partial(steps));
    }
    let rs = match recv {
        Obj::Str(_, usize::MAX) => None, // `Math`, not a pattern
        _ => recv.pattern().ok().and_then(|p| p.steps()),
    };
    method_inner(recv, name, args)
        .map(|o| match o {
            Obj::Pat(out) => Obj::Pat(steps_rule(name, rs, args, out)),
            other => other,
        })
        .map_err(|e| if e.starts_with('.') { e } else { format!(".{name}(): {e}") })
}

/// The step count a method leaves its result with, as Strudel's definitions give it: most keep the receiver's, some scale
/// it, some drop it (those that are joins or pick among patterns).
fn steps_rule(name: &str, rs: Option<Frac>, args: &[Obj], out: Pattern) -> Pattern {
    let factor = |i: usize| match args.get(i) {
        Some(Obj::Num(n)) => Some(Frac::from_f64(*n)),
        _ => None,
    };
    let first_is_number = matches!(args.first(), Some(Obj::Num(_)));
    let steps = match name {
        // these keep the receiver's step count whatever the implementation made of it (Strudel's `register` flag)
        "bypass" | "chunk" | "chunkBack" | "chunkback" | "degrade" | "degradeBy" | "early" | "fast" | "fastChunk" | "fastchunk" | "inv" | "invert" | "iter" | "iterBack" | "iterback"
        | "late" | "linger" | "palindrome" | "repeatCycles" | "rev" | "scale" | "slowChunk" | "slowchunk" | "undegrade" | "undegradeBy" | "seed" => rs,
        // these have no step count afterwards: joins, choices
        "every" | "lastOf" | "firstOf" | "sometimes" | "sometimesBy" | "often" | "rarely" | "almostNever" | "almostAlways" | "someCycles" | "someCyclesBy" | "pick" | "pickmod"
        | "pickRestart" | "pickmodRestart" | "pickReset" | "pickmodReset" | "inhabit" | "inhabitmod" | "pickSqueeze" | "pickmodSqueeze" | "pickF"
        | "pickmodF" | "squeeze" | "arpWith" | "voicings" | "arp" | "bite" | "isobite" | "cyclestruct" | "cycleStruct" | "ribbon" | "rib" | "beat" | "into" | "chunkInto" | "chunkinto"
        | "chunkBackInto" | "chunkbackinto" | "compress" | "compressSpan" | "compressspan" | "fastGap" | "fastgap" | "brak" | "when" | "press" | "pressBy" | "revv" | "shuffle"
        | "scramble" | "reset" | "restart" | "juxFlip" | "juxflip" | "flux" | "juxFlipBy" | "juxflipby" | "fluxBy" | "fluxby" => None,
        "juxBy" | "juxby" | "hurry" | "transpose" | "trans" | "scaleTranspose" | "scaleTrans" | "strans" if !first_is_number => None,
        // `add.squeeze` and the like: a join drops the count, the others keep what the alignment made
        n if n.contains('.') => match n.rsplit('.').next() {
            Some("squeeze" | "squeezeout" | "reset" | "restart") => None,
            _ => out.steps().or(rs),
        },
        "ply" | "plyWith" | "plywith" | "plyForEach" | "plyforeach" | "chop" | "striate" => rs.zip(factor(0)).map(|(a, b)| a * b),
        "zoom" | "zoomArc" | "zoomarc" => rs.zip(factor(0).zip(factor(1))).map(|(a, (s, e))| a * (e - s)),
        "segment" | "seg" => factor(0),
        "loopAt" | "loopat" => rs.zip(factor(0)).map(|(a, b)| a / b),
        "slice" | "splice" => args.get(1).and_then(|a| a.pattern().ok()).and_then(|p| p.steps()),
        "struct" | "structAll" => args.first().and_then(|a| a.pattern().ok()).and_then(|p| p.steps()),
        // everything else: what the implementation gave it, or the receiver's
        _ => out.steps().or(rs),
    };
    out.with_steps(steps)
}

#[allow(clippy::too_many_lines)] // one arm for each method of the language
fn method_inner(recv: &Obj, name: &str, args: &[Obj]) -> Result<Obj, String> {
    // `Math.pow(.4, n)`, `Math.PI`
    if let Obj::Str(m, usize::MAX) = recv
        && m == "Math"
    {
        let n = |i: usize| args.get(i).ok_or_else(|| format!("Math.{name} needs a number")).and_then(Obj::number);
        return Ok(Obj::Num(match name {
            "PI" => std::f64::consts::PI,
            "floor" => n(0)?.floor(),
            "ceil" => n(0)?.ceil(),
            "round" => n(0)?.round(),
            "abs" => n(0)?.abs(),
            "sqrt" => n(0)?.sqrt(),
            "sin" => n(0)?.sin(),
            "cos" => n(0)?.cos(),
            "tan" => n(0)?.tan(),
            "pow" => n(0)?.powf(n(1)?),
            "min" => n(0)?.min(n(1)?),
            "max" => n(0)?.max(n(1)?),
            _ => return Err(format!("Math.{name} is not known")),
        }));
    }
    // `add.out(x)`: an operator with the structure from the right (`in`: the left, the default; `mix`: both)
    if let Some((op, how)) = name.split_once('.')
        && ext::OPS.contains(&op)
    {
        let p = recv.pattern()?;
        let other = args.first().ok_or_else(|| format!(".{name}() needs an argument"))?.pattern()?;
        return ext::op_how(op, how, &p, &other).map(Obj::Pat).ok_or_else(|| format!(".{name}(): `{how}` is not a way to combine"));
    }
    let p = recv.pattern()?;
    let arg = |i: usize| args.get(i).ok_or_else(|| format!(".{name}() needs an argument"));
    // the slices of `shrink` and `grow`, as a list of patterns
    if matches!(name, "shrinklist" | "s_taperlist" | "growlist") {
        let (amount, times) = match arg(0)? {
            Obj::List(items) => (items.first().ok_or("an amount")?.number()?, items.get(1).map(Obj::number).transpose()?.map(|t| t as i64)),
            other => (other.number()?, None),
        };
        let mut list = ext::shrinklist(&p, Frac::from_f64(if name == "growlist" { -amount } else { amount }), times);
        if name == "growlist" {
            list.reverse();
        }
        return Ok(Obj::List(list.into_iter().map(Obj::Pat).collect()));
    }
    Ok(Obj::Pat(match name {
        "fast" => patterned(arg(0)?, &p, Pattern::fast)?,
        "slow" => patterned(arg(0)?, &p, Pattern::slow)?,
        "early" => patterned(arg(0)?, &p, Pattern::early)?,
        "late" => patterned(arg(0)?, &p, Pattern::late)?,
        "rev" => p.rev(),
        "segment" | "seg" => p.segment(Frac::from_f64(arg(0)?.number()?)),
        "range" => p.range(arg(0)?.number()?, arg(1)?.number()?),
        "every" => {
            let n = arg(0)?.number()? as i64;
            let f = arg(1)?.clone();
            let mut err = None;
            let out = p.every(n, |x| match apply(&f, Obj::Pat(x.clone())).and_then(|o| o.pattern()) {
                Ok(r) => r,
                Err(e) => {
                    err = Some(e);
                    x
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
            out
        }
        "degrade" => random::degrade_by_with(&p, &random::rand(), 0.5),
        "degradeBy" => match arg(0)? {
            Obj::Num(x) => random::degrade_by_with(&p, &random::rand(), *x),
            other => random::degrade_by_pattern(&p, &other.pattern()?),
        },
        "undegradeBy" => random::undegrade_by(&p, arg(0)?.number()?),
        "sometimesBy" => {
            let f = arg(1)?.clone();
            random::sometimes_by(&p, arg(0)?.number()?, |x| apply(&f, Obj::Pat(x)).and_then(|o| o.pattern()).unwrap_or_else(|_| Pattern::silence()))
        }
        "sometimes" | "often" | "rarely" | "almostNever" | "almostAlways" => {
            let x = match name {
                "sometimes" => 0.5,
                "often" => 0.75,
                "rarely" => 0.25,
                "almostNever" => 0.1,
                _ => 0.9,
            };
            let f = arg(0)?.clone();
            random::sometimes_by(&p, x, |y| apply(&f, Obj::Pat(y)).and_then(|o| o.pattern()).unwrap_or_else(|_| Pattern::silence()))
        }
        "palindrome" => p.last_of(2, |x| x.rev()),
        "lastOf" => {
            let f = arg(1)?.clone();
            let n = arg(0)?.number()? as i64;
            let mut err = None;
            let out = p.last_of(n, |x| match apply(&f, Obj::Pat(x.clone())).and_then(|o| o.pattern()) {
                Ok(r) => r,
                Err(e) => {
                    err = Some(e);
                    x
                }
            });
            if let Some(e) = err {
                return Err(e);
            }
            out
        }
        "echoWith" | "echowith" | "stutWith" | "stutwith" => {
            let times = arg(0)?.number()? as i64;
            let time = Frac::from_f64(arg(1)?.number()?);
            let f = arg(2)?.clone();
            let mut layers = Vec::new();
            for i in 0..times {
                let shifted = p.late(time * Frac::int(i));
                layers.push(apply_n(&f, vec![Obj::Pat(shifted), Obj::Num(i as f64)])?.pattern()?);
            }
            let steps = Pattern::lcm_steps(&layers);
            Pattern::stack(layers).split_queries().with_steps(steps)
        }
        "echo" | "stut" => {
            let times = arg(0)?.number()? as i64;
            let time = Frac::from_f64(arg(1)?.number()?);
            let feedback = arg(2)?.number()?;
            let layers = (0..times)
                .map(|i| {
                    let g = feedback.powi(i as i32);
                    p.late(time * Frac::int(i)).fmap(move |v| v.union(&Value::control("gain", Value::Num(g))))
                })
                .collect::<Vec<_>>();
            let steps = Pattern::lcm_steps(&layers);
            Pattern::stack(layers).split_queries().with_steps(steps)
        }
        "transpose" | "trans" => match arg(0)? {
            Obj::Num(n) => {
                let by = *n;
                p.fmap(move |v| transpose_value(v, by))
            }
            other => {
                let src = p.clone();
                Pattern::bind_inner(&other.pattern()?, move |v| {
                    let by = match v {
                        Value::Num(n) => *n,
                        Value::Str(t) => tonal::interval_text(t).unwrap_or(0.0),
                        _ => 0.0,
                    };
                    src.fmap(move |x| transpose_value(x, by))
                })
            }
        },
        "reset" | "restart" => p.reset(&arg(0)?.pattern()?, name == "restart"),
        "euclidLegato" => p.euclid_legato(arg(0)?.number()? as i64, arg(1)?.number()? as i64, 0),
        "ply" => match arg(0)? {
            Obj::Num(n) => p.ply(*n as i64),
            other => {
                let src = p.clone();
                Pattern::bind_inner(&other.pattern()?, move |v| src.ply(v.as_f64().unwrap_or(1.0) as i64))
            }
        },
        "euclidLegatoRot" => p.euclid_legato(arg(0)?.number()? as i64, arg(1)?.number()? as i64, arg(2)?.number()? as i64),
        "round" | "floor" | "ceil" => {
            let f: fn(f64) -> f64 = match name {
                "round" => f64::round,
                "floor" => f64::floor,
                _ => f64::ceil,
            };
            p.fmap(move |v| match v {
                Value::Num(x) => Value::Num(f(*x)),
                other => other.clone(),
            })
        }
        "s" | "sound" if args.is_empty() => p.fmap(sound_control),
        "iter" => {
            let n = arg(0)?.number()? as i64;
            Pattern::slowcat((0..n).map(|i| p.early(Frac::new(i, n))).collect())
        }
        "piano" => p.fmap(|v| v.union(&Value::control("s", Value::Str("piano".into())))),
        "rootNotes" => {
            let oct = arg(0)?.number()? as i32;
            p.fmap(move |v| root_note(v, oct))
        }
        "chord" if args.is_empty() => p.fmap(|v| match v {
            Value::Map(_) => v.clone(),
            other => Value::control("chord", other.clone()),
        }),
        "chord" => p.app_left(&arg(0)?.pattern()?, |l, r| l.union(&Value::control("chord", r.clone()))),
        "stack" => {
            let mut all = vec![p.clone()];
            for a in args {
                all.push(a.pattern()?);
            }
            Pattern::stack(all)
        }
        "voicings" => {
            let Obj::Str(dict, _) = arg(0)?.clone() else { return Err(".voicings(\"lefthand\"): a dictionary name".into()) };
            let last: std::sync::Arc<std::sync::Mutex<Option<i32>>> = std::sync::Arc::new(std::sync::Mutex::new(None));
            let (low, high) = if dict == "lefthand" { (53, 69) } else { (50, 69) };
            p.map_haps(move |h| {
                let Value::Str(sym) = &h.value else { return vec![h] };
                let Ok(mut last_top) = last.lock() else { return vec![h] };
                let Some(v) = tonal::nearest_top(tonal::voicings_in_range(sym, &dict, low, high), *last_top) else { return Vec::new() };
                *last_top = v.last().copied();
                v.into_iter().map(|n| crate::pattern::Hap { value: Value::Num(f64::from(n)), ..h.clone() }).collect()
            })
        }
        "layer" => Pattern::stack(args.iter().map(|f| apply(f, Obj::Pat(p.clone())).and_then(|o| o.pattern())).collect::<Result<_, _>>()?),
        "apply" => apply(arg(0)?, Obj::Pat(p.clone()))?.pattern()?,
        "superimpose" => {
            let mut all = vec![p.clone()];
            for f in args {
                all.push(apply(f, Obj::Pat(p.clone()))?.pattern()?);
            }
            Pattern::stack(all)
        }
        "off" => {
            let f = arg(1)?.clone();
            let shifted = patterned(arg(0)?, &p, Pattern::late)?;
            Pattern::stack(vec![p.clone(), apply(&f, Obj::Pat(shifted))?.pattern()?])
        }
        "mask" => p.mask(&arg(0)?.pattern()?),
        "struct" => p.struct_by(&arg(0)?.pattern()?),
        "scale" => {
            let spec = arg(0)?.pattern()?;
            let src = p.clone();
            Pattern::bind_inner(&spec, move |v| match v {
                Value::Str(name) => in_scale(&src, name),
                _ => src.clone(),
            })
        }
        "scaleTranspose" | "scaleTrans" | "strans" => {
            let by = arg(0)?;
            let src = p.clone();
            if let Obj::Num(n) = by {
                scale_transpose(&src, *n as i32)
            } else {
                Pattern::bind_inner(&by.pattern()?, move |v| scale_transpose(&src, v.as_f64().unwrap_or(0.0) as i32))
            }
        }
        "voicing" => p.map_haps(voice_chord),
        "dict" => p.fmap({
            let Obj::Str(d, _) = arg(0)?.clone() else { return Err(".dict(\"lefthand\"): a name".into()) };
            move |v| v.union(&Value::control("dict", Value::Str(d.clone().into())))
        }),
        "tune" | "csound" | "speak" | "hush" | "pianoroll" | "scope" | "tscope" | "spectrum" | "spiral" | "punchcard" | "wordfall" | "viz" | "pitchwheel"
        | "fscope" | "markcss" => p,
        "anchor" | "mode" => {
            let key = name.to_owned();
            p.app_left(&arg(0)?.pattern()?, move |l, r| l.union(&Value::control(&key, r.clone())))
        }
        "note" | "n" if args.is_empty() => {
            let key = name.to_owned();
            p.fmap(move |v| match v {
                Value::Map(_) => v.clone(),
                other => Value::control(&key, other.clone()),
            })
        }
        "euclid" => p.euclid(arg(0)?.number()? as i64, arg(1)?.number()? as i64, args.get(2).map_or(Ok(0.0), Obj::number)? as i64),
        "add" | "sub" | "mul" => {
            let op = name.to_owned();
            p.app_left(&arg(0)?.pattern()?, move |l, r| arith(&op, l, r))
        }
        "s" | "sound" => p.app_left(&arg(0)?.pattern()?, |l, r| l.union(&sound_control(r))),
        "n" | "note" => {
            let key = name.to_owned();
            p.app_left(&arg(0)?.pattern()?, move |l, r| l.union(&Value::control(&key, r.clone())))
        }
        c if control_key(c).is_some() => {
            let key = control_key(c).unwrap_or(c).to_owned();
            p.app_left(&arg(0)?.pattern()?, move |l, r| l.union(&Value::control(&key, r.clone())))
        }
        _ => match ext::method(&p, name, args) {
            Some(r) => r?,
            None => return Err(format!(".{name}() is not a method I know")),
        },
    }))
}

/// `.transpose(7)`: a note (a number, a note name or a `note` control) moved by semitones.
fn transpose_value(v: &Value, by: f64) -> Value {
    match v {
        Value::Num(x) => Value::Num(x + by),
        Value::Str(s) => note_number(s).map_or_else(|| v.clone(), |m| Value::Num(m + by)),
        Value::Map(m) => match m.get("note").and_then(|n| match n {
            Value::Num(x) => Some(*x),
            Value::Str(s) => note_number(s),
            _ => None,
        }) {
            Some(x) => v.union(&Value::control("note", Value::Num(x + by))),
            None => v.clone(),
        },
        Value::Bool(_) | Value::List(_) => v.clone(),
    }
}

/// `chord("Cm7").rootNotes(2)`: the root of a chord symbol in an octave.
fn root_note(v: &Value, oct: i32) -> Value {
    let (sym, wrap) = match v {
        Value::Str(s) => (s.to_string(), false),
        Value::Map(m) => match m.get("chord") {
            Some(Value::Str(s)) => (s.to_string(), true),
            _ => return v.clone(),
        },
        _ => return v.clone(),
    };
    let len = 1 + sym.chars().skip(1).take_while(|c| *c == 'b' || *c == '#').count().min(1);
    let midi = note_number(&format!("{}{oct}", &sym[..len.min(sym.len())])).unwrap_or(0.0);
    if wrap { Value::control("note", Value::Num(midi)) } else { Value::Num(midi) }
}

/// `.scale("C:minor")`: numbers are steps of the scale, notes are pulled to the nearest note of it; the hap remembers
/// the scale for `scaleTranspose`.
fn in_scale(pat: &Pattern, name: &str) -> Pattern {
    let Some(scale) = Scale::parse(name) else { return pat.clone() };
    let tag: std::sync::Arc<str> = name.into();
    pat.map_haps(move |mut h| {
        let (key, inner) = match &h.value {
            Value::Map(m) => match ["note", "n", "value"].iter().find_map(|k| m.get(*k).map(|v| ((*k).to_owned(), v.clone()))) {
                Some(kv) => kv,
                None => return vec![h],
            },
            other => (String::new(), other.clone()),
        };
        let midi = match &inner {
            Value::Num(x) if key == "note" => scale.nearest(*x),
            Value::Num(x) => scale.step(*x),
            Value::Str(s) => match note_number(s) {
                Some(m) => scale.nearest(m),
                None => match s.parse::<f64>() {
                    Ok(x) => scale.step(x),
                    Err(_) => return Vec::new(),
                },
            },
            _ => return vec![h],
        };
        h.value = match &h.value {
            Value::Map(m) => {
                let mut out = (**m).clone();
                for k in ["n", "value"] {
                    out.remove(k);
                }
                out.insert("note".to_owned(), Value::Num(midi));
                Value::Map(std::sync::Arc::new(out))
            }
            _ => Value::Num(midi),
        };
        h.scale = Some(tag.clone());
        vec![h]
    })
}

fn scale_transpose(pat: &Pattern, by: i32) -> Pattern {
    pat.map_haps(move |mut h| {
        let Some(scale) = h.scale.as_deref().and_then(Scale::parse) else { return vec![h] };
        let moved = match &h.value {
            Value::Num(x) => scale.offset(*x, by).map(Value::Num),
            Value::Map(m) => m.get("note").and_then(Value::as_f64).and_then(|x| scale.offset(x, by)).map(|x| h.value.union(&Value::control("note", Value::Num(x)))),
            _ => None,
        };
        if let Some(v) = moved {
            h.value = v;
        }
        vec![h]
    })
}

/// `chord("Cm7").voicing()`: each chord event becomes its notes.
fn voice_chord(h: crate::pattern::Hap) -> Vec<crate::pattern::Hap> {
    let sym = match &h.value {
        Value::Map(m) => m.get("chord").cloned(),
        Value::Str(s) => Some(Value::Str(s.clone())),
        _ => None,
    };
    let Some(Value::Str(sym)) = sym else { return vec![h] };
    let dict = h.value.get("dict").and_then(|d| if let Value::Str(s) = d { Some(s.to_string()) } else { None });
    let text = |k: &str| h.value.get(k).and_then(|d| if let Value::Str(s) = d { Some(s.to_string()) } else { None });
    let Some(notes) = tonal::voicing(&sym, dict.as_deref(), text("anchor").as_deref(), text("mode").as_deref()) else { return Vec::new() };
    notes
        .into_iter()
        .map(|n| {
            let mut out = crate::pattern::Hap { value: Value::control("note", Value::Num(n)), ..h.clone() };
            if let Value::Map(m) = &h.value {
                let mut all = (**m).clone();
                all.remove("chord");
                for k in ["dict", "anchor", "mode"] {
                    all.remove(k);
                }
                out.value = Value::Map(std::sync::Arc::new(all)).union(&out.value);
            }
            out
        })
        .collect()
}

/// Note names to MIDI numbers: c3 is 48 (the middle of the keyboard is c4... as in Strudel c3 = 48), `eb4`, `f#2`.
#[must_use]
pub fn note_number(s: &str) -> Option<f64> {
    let b = s.as_bytes();
    let base = match b.first()?.to_ascii_lowercase() {
        b'c' => 0,
        b'd' => 2,
        b'e' => 4,
        b'f' => 5,
        b'g' => 7,
        b'a' => 9,
        b'b' => 11,
        _ => return None,
    };
    let mut i = 1;
    let mut acc = 0;
    while i < b.len() && matches!(b[i], b'#' | b's' | b'b' | b'f') {
        acc += if b[i] == b'#' || b[i] == b's' { 1 } else { -1 };
        i += 1;
    }
    let oct: i32 = if i < b.len() { s[i..].parse().ok()? } else { 3 };
    Some(f64::from((oct + 1) * 12 + base + acc))
}

fn number_of(v: &Value) -> Option<f64> {
    match v {
        Value::Num(n) => Some(*n),
        Value::Str(s) => s.parse().ok().or_else(|| note_number(s)),
        _ => None,
    }
}

fn op(name: &str, a: f64, b: f64) -> f64 {
    match name {
        "add" => a + b,
        "sub" => a - b,
        _ => a * b,
    }
}

/// `.add(7)` on controls changes the pitch (`note`, `n`); between two numbers it is plain arithmetic.
fn arith(name: &str, l: &Value, r: &Value) -> Value {
    match (l, r) {
        // as in Strudel, a number added to a set of controls changes nothing (`n("0 1".add(7))` is the way)
        (Value::Map(_), r) if !matches!(r, Value::Map(_)) => l.clone(),
        (Value::Map(m), Value::Map(rm)) => {
            // two sets of controls: the keys of both are combined, the keys only the right has are added
            let mut out = (**m).clone();
            for (key, rv) in rm.iter() {
                match out.get(key).and_then(number_of).zip(number_of(rv)) {
                    Some((cur, by)) => {
                        out.insert(key.clone(), Value::Num(op(name, cur, by)));
                    }
                    None => {
                        out.entry(key.clone()).or_insert_with(|| rv.clone());
                    }
                }
            }
            Value::Map(std::sync::Arc::new(out))
        }
        (Value::Map(m), _) => {
            let mut out = (**m).clone();
            for key in ["note", "n"] {
                if let Some(cur) = out.get(key).and_then(number_of) {
                    let by = match r {
                        Value::Map(rm) => rm.get(key).and_then(number_of),
                        other => number_of(other),
                    };
                    if let Some(by) = by {
                        out.insert(key.to_owned(), Value::Num(op(name, cur, by)));
                    }
                }
            }
            Value::Map(std::sync::Arc::new(out))
        }
        _ => match (number_of(l), number_of(r)) {
            (Some(a), Some(b)) => Value::Num(op(name, a, b)),
            _ => l.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn out(src: &str, cycles: i64) -> Vec<String> {
        let prog = run(src).unwrap();
        let mut v: Vec<String> = prog
            .pattern
            .query_arc(Frac::ZERO, Frac::int(cycles))
            .iter()
            .filter(|h| h.has_onset())
            .map(|h| format!("{}-{} {}", h.whole_or_part().begin.show(), h.whole_or_part().end.show(), h.value.json()))
            .collect();
        v.sort();
        v
    }

    #[test]
    fn sounds_and_controls() {
        assert_eq!(out("s(\"bd sd\")", 1), ["0-1/2 {\"s\":\"bd\"}", "1/2-1 {\"s\":\"sd\"}"]);
        assert_eq!(out("s(\"bd:3\").gain(0.5)", 1), ["0-1 {\"gain\":0.5,\"n\":3,\"s\":\"bd\"}"]);
    }

    #[test]
    fn methods_chain_and_take_patterns() {
        assert_eq!(out("n(\"0 1\").fast(2)", 1).len(), 4);
        assert_eq!(out("n(\"0\").fast(\"<1 2>\")", 2).len(), 3);
        assert_eq!(out("n(\"0 1\".add(7))", 1), ["0-1/2 {\"n\":7}", "1/2-1 {\"n\":8}"]);
        assert_eq!(out("n(\"0 1\").add(n(\"7\"))", 1), ["0-1/2 {\"n\":7}", "1/2-1 {\"n\":8}"]);
    }

    #[test]
    fn every_takes_a_function() {
        let v = out("n(\"0 1\").every(2, x => x.rev())", 2);
        assert_eq!(v, ["0-1/2 {\"n\":1}", "1-3/2 {\"n\":0}", "1/2-1 {\"n\":0}", "3/2-2 {\"n\":1}"]);
    }

    #[test]
    fn to_names_the_instrument() {
        assert_eq!(out("s(\"bd\").to(\"drums\")", 1), ["0-1 {\"s\":\"bd\",\"to\":\"drums\"}"]);
    }

    #[test]
    fn clap_names_a_plugin_played_inside() {
        let p = run("clap(\"keys\", \"obssynth4d\", \"Warm Strings\")\nclap(\"d\", \"obsdrums\")\n$: s(\"bd\").to(\"d\")").unwrap();
        assert_eq!(p.claps.len(), 2);
        assert_eq!((p.claps[0].name.as_str(), p.claps[0].plugin.as_str(), p.claps[0].preset.as_deref()), ("keys", "obssynth4d", Some("Warm Strings")));
        assert_eq!(p.claps[1].preset, None);
        assert_eq!(p.instruments, Vec::new());
    }

    #[test]
    fn labels_and_tempo() {
        let p = run("setcpm(120/4)\n$: s(\"a\")\n_$: s(\"b\")\nx: s(\"c\")").unwrap();
        assert_eq!(p.cps, Some(0.5));
        assert_eq!(p.pattern.query_arc(Frac::ZERO, Frac::ONE).len(), 2);
    }

    #[test]
    fn note_names() {
        assert_eq!(note_number("c3"), Some(48.0));
        assert_eq!(note_number("a4"), Some(69.0));
        assert_eq!(note_number("eb3"), Some(51.0));
        assert_eq!(note_number("f#2"), Some(42.0));
    }

    #[test]
    fn errors_say_what_is_wrong() {
        assert!(run("s(\"bd\").nope()").unwrap_err().contains("nope"));
        assert!(run("s(\"bd").unwrap_err().contains("not closed"));
    }
}

#[cfg(test)]
mod signal_tests {
    use super::*;

    #[test]
    fn a_sine_sampled_in_steps() {
        // the structure comes from the left: one event a cycle, cut in four parts (only one starts it), as in Strudel
        let p = run("ccn(74).ccv(sine.segment(4))").unwrap().pattern;
        let haps = p.query_arc(Frac::ZERO, Frac::ONE);
        assert_eq!(haps.len(), 4);
        assert_eq!(haps.iter().filter(|h| h.has_onset()).count(), 1);
        // the way to automate: the steps first, the controller after
        let r = run("ccv(sine.segment(4)).ccn(74)").unwrap().pattern;
        assert_eq!(r.query_arc(Frac::ZERO, Frac::ONE).iter().filter(|h| h.has_onset()).count(), 4);
        let q = run("ccn(\"74*4\").ccv(sine.segment(4))").unwrap().pattern;
        let vals: Vec<f64> = q.query_arc(Frac::ZERO, Frac::ONE).iter().filter_map(|h| h.value.get("ccv").and_then(Value::as_f64)).collect();
        assert_eq!(vals.len(), 4);
        // a step takes the value at its start: the first quarter of a sine cycle starts at 0.5
        assert!((vals[0] - 0.5).abs() < 1e-9);
    }

    #[test]
    fn range_and_shapes() {
        let p = run("n(\"0*2\").add(0)").unwrap().pattern;
        assert_eq!(p.query_arc(Frac::ZERO, Frac::ONE).len(), 2);
        let s = run("saw.range(10, 20).segment(2)").unwrap().pattern;
        let vals: Vec<f64> = s.query_arc(Frac::ZERO, Frac::ONE).iter().filter_map(|h| h.value.as_f64()).collect();
        assert_eq!(vals, [10.0, 15.0]);
    }
}
