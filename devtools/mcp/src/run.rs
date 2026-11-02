// A program run with its arguments as they are (never through a shell), its output kept, and killed if it
// takes longer than it should: a tool call never hangs the server.
use std::fmt::Write as _;
use std::io::Read;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Output {
    pub ok: bool,
    pub out: Vec<u8>,
    pub err: String,
}

impl Output {
    pub fn text(&self) -> String {
        String::from_utf8_lossy(&self.out).trim_end().to_string()
    }

    // what to tell the model: the output, or why there is none
    pub fn told(&self) -> String {
        let out = self.text();
        let err = self.err.trim_end();
        match (out.is_empty(), err.is_empty()) {
            (false, true) => out,
            (true, false) => err.to_string(),
            (false, false) => format!("{out}\n{err}"),
            (true, true) if self.ok => "ok".to_string(),
            (true, true) => "failed (no output)".to_string(),
        }
    }
}

fn drain(mut r: impl Read + Send + 'static) -> thread::JoinHandle<Vec<u8>> {
    thread::spawn(move || {
        let mut buf = Vec::new();
        let _ = r.read_to_end(&mut buf);
        buf
    })
}

pub fn run(program: &str, args: &[&str], timeout: Duration) -> Output {
    run_env(program, args, &[], timeout)
}

pub fn run_env(program: &str, args: &[&str], env: &[(&str, &str)], timeout: Duration) -> Output {
    let mut cmd = Command::new(program);
    cmd.args(args).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = match cmd.spawn() {
        Ok(c) => c,
        Err(e) => return Output { ok: false, out: Vec::new(), err: format!("{program}: {e}") },
    };
    let out = drain(child.stdout.take().expect("piped"));
    let err = drain(child.stderr.take().expect("piped"));
    let start = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if start.elapsed() < timeout => thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = out.join().unwrap_or_default();
    let mut err = String::from_utf8_lossy(&err.join().unwrap_or_default()).into_owned();
    if status.is_none() {
        let _ = write!(err, "{program}: no answer in {} s, stopped", timeout.as_secs());
    }
    Output { ok: status.is_some_and(|s| s.success()), out, err }
}

// "a b 'c d'" → [a, b, c d]: words, with '…' and "…" keeping spaces (no escapes, no expansion)
pub fn words(s: &str) -> Result<Vec<String>, String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quote: Option<char> = None;
    let mut any = false;
    for c in s.chars() {
        if c.is_control() && c != '\t' {
            return Err("control characters are not allowed".into());
        }
        match quote {
            Some(q) if c == q => quote = None,
            None if c == '\'' || c == '"' => {
                quote = Some(c);
                any = true;
            }
            None if c.is_whitespace() => {
                if any || !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
                any = false;
            }
            Some(_) | None => cur.push(c),
        }
    }
    if quote.is_some() {
        return Err("an unclosed quote".into());
    }
    if any || !cur.is_empty() {
        out.push(cur);
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn splits_words() {
        assert_eq!(words("play flat '/a b/c.mp4'").unwrap(), ["play", "flat", "/a b/c.mp4"]);
        assert_eq!(words("  on  ").unwrap(), ["on"]);
        assert_eq!(words("").unwrap(), Vec::<String>::new());
        assert_eq!(words("x \"\"").unwrap(), ["x", ""]);
        assert!(words("'open").is_err());
        assert!(words("a\nb").is_err());
    }

    #[test]
    fn times_out() {
        let o = run("sleep", &["5"], Duration::from_millis(200));
        assert!(!o.ok);
        assert!(o.err.contains("stopped"));
    }
}
