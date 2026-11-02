// carbonian-mcp: Carbonian as an MCP server (Model Context Protocol, JSON-RPC 2.0 a line at a time on stdin and
// stdout). Its tools are the shell's control verbs, made from carbonian-ctl describe so they follow the shell,
// and a chosen few of the system's utilities (volume, network, brightness, palette, apps, notifications, the
// screen, manual pages, VR); its resources are the shell's state and every carbonian manual page.
// A model client (Claude Code: claude mcp add carbonian -- carbonian-mcp) or the voice core runs it.
// Nothing leaves the machine through it: it only runs local programs, with their arguments as given.
mod apps;
mod manifest;
mod run;
mod status;
mod tools;

use serde_json::{Value, json};
use std::io::{BufRead, Write};
use tools::Catalog;

const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

const INSTRUCTIONS: &str = "This is Carbonian, a Debian-based system whose desktop is carbonian-shell (a Wayland \
compositor with a terminal at its heart, panels drawn by tmux programs, and a VR home). The ctl_* tools are the \
shell's own verbs (carbonian-ctl); the others are the system's utilities. Each tool's description ends with its \
tier: read only tells, change can be put back by the same tool, confirm needs the person's yes before it runs \
(lock, screens off, the display layout, the network, suspend). With no arguments most ctl_* tools only answer how \
things are; panel tools (ctl_drawer, ctl_quick...) toggle. When unsure what something does, read its manual page \
(the manual tool, or the man:// resources): carbonian(7) is the overview.";

#[must_use]
pub fn base64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (u32::from(c[0]) << 16) | (u32::from(*c.get(1).unwrap_or(&0)) << 8) | u32::from(*c.get(2).unwrap_or(&0));
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            out.push(if i <= c.len() { char::from(A[(n >> shift) as usize & 63]) } else { '=' });
        }
    }
    out
}

// the manual pages the carbonian packages install (their dpkg file lists): (name, section)
fn manuals() -> Vec<(String, String)> {
    let mut v = Vec::new();
    let Ok(dir) = std::fs::read_dir("/var/lib/dpkg/info") else { return v };
    for e in dir.flatten() {
        let f = e.file_name().to_string_lossy().into_owned();
        if !(f.starts_with("carbonian") && std::path::Path::new(&f).extension().is_some_and(|x| x == "list")) {
            continue;
        }
        for line in std::fs::read_to_string(e.path()).unwrap_or_default().lines() {
            let Some(rest) = line.strip_prefix("/usr/share/man/man") else { continue };
            let Some((_, file)) = rest.split_once('/') else { continue };
            let file = file.strip_suffix(".gz").unwrap_or(file);
            if let Some((name, sec)) = file.rsplit_once('.')
                && !name.is_empty()
                && sec.starts_with(|c: char| c.is_ascii_digit())
            {
                v.push((name.to_string(), sec.to_string()));
            }
        }
    }
    v.sort();
    v.dedup();
    v
}

const LIVE: [(&str, &str, &[&str]); 4] = [
    ("carbonian://state", "What panels are open, the session or the login screen", &["state"]),
    ("carbonian://windows", "The mapped windows and the panels, one line each", &["windows"]),
    ("carbonian://caps", "The renderer and every screen", &["caps"]),
    ("carbonian://verbs", "Every verb of the shell's control socket, as JSON", &["describe"]),
];

fn resources() -> Value {
    let mut list: Vec<Value> = LIVE
        .iter()
        .map(|(uri, d, _)| json!({"uri": uri, "name": uri.trim_start_matches("carbonian://"), "description": d, "mimeType": "text/plain"}))
        .collect();
    for (name, sec) in manuals() {
        list.push(json!({"uri": format!("man://{name}.{sec}"), "name": format!("{name}({sec})"), "mimeType": "text/plain"}));
    }
    json!({"resources": list})
}

fn read_resource(uri: &str) -> Result<Value, (i64, String)> {
    let text = if let Some((_, _, args)) = LIVE.iter().find(|(u, _, _)| *u == uri) {
        run::run(&tools::ctl_program(), args, std::time::Duration::from_secs(10)).told()
    } else if let Some(page) = uri.strip_prefix("man://") {
        let (name, sec) = page.rsplit_once('.').ok_or((-32002, format!("{uri}: man://NAME.SECTION")))?;
        if !manuals().iter().any(|(n, s)| n == name && s == sec) {
            return Err((-32002, format!("{uri}: no such page")));
        }
        let o = run::run_env("man", &["-P", "cat", sec, name], &[("MANWIDTH", "100")], std::time::Duration::from_secs(10));
        tools::plain(&o.text())
    } else {
        return Err((-32002, format!("{uri}: no such resource")));
    };
    Ok(json!({"contents": [{"uri": uri, "mimeType": "text/plain", "text": text}]}))
}

fn handle(cat: &Catalog, method: &str, params: &Value) -> Result<Value, (i64, String)> {
    match method {
        "initialize" => {
            let asked = params["protocolVersion"].as_str().unwrap_or_default();
            let version = VERSIONS.iter().find(|v| **v == asked).unwrap_or(&VERSIONS[0]);
            Ok(json!({
                "protocolVersion": version,
                "capabilities": {"tools": {"listChanged": false}, "resources": {"listChanged": false}},
                "serverInfo": {"name": "carbonian", "title": "Carbonian", "version": env!("CARGO_PKG_VERSION")},
                "instructions": INSTRUCTIONS,
            }))
        }
        "ping" => Ok(json!({})),
        "tools/list" => Ok(cat.list()),
        "tools/call" => {
            let name = params["name"].as_str().unwrap_or_default();
            let t = cat.find(name).ok_or((-32602, format!("unknown tool {name}")))?;
            let args = params.get("arguments").cloned().unwrap_or(json!({}));
            eprintln!("carbonian-mcp: {name} {args}");
            Ok(match cat.call(t, &args) {
                Ok(content) => json!({"content": content, "isError": false}),
                Err(e) => json!({"content": [{"type": "text", "text": e}], "isError": true}),
            })
        }
        "resources/list" => Ok(resources()),
        "resources/templates/list" => Ok(json!({"resourceTemplates": [
            {"uriTemplate": "man://{name}.{section}", "name": "manual page", "description": "A carbonian manual page", "mimeType": "text/plain"}]})),
        "resources/read" => read_resource(params["uri"].as_str().unwrap_or_default()),
        _ => Err((-32601, format!("{method}: not a method of this server"))),
    }
}

fn reply(id: &Value, r: Result<Value, (i64, String)>) -> Value {
    match r {
        Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
        Err((code, message)) => json!({"jsonrpc": "2.0", "id": id, "error": {"code": code, "message": message}}),
    }
}

fn main() {
    if std::env::args().nth(1).as_deref() == Some("--version") {
        println!("carbonian-mcp {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let cat = Catalog::load();
    for w in &cat.warnings {
        eprintln!("carbonian-mcp: {w}");
    }
    if std::env::args().nth(1).as_deref() == Some("--list") {   // the tools, a line each: name, tier
        for t in &cat.tools {
            println!("{}\t{}\t{}", t.name, t.tier.name(), t.package);
        }
        return;
    }
    let stdin = std::io::stdin();
    let mut stdout = std::io::stdout().lock();
    for line in stdin.lock().lines() {
        let Ok(line) = line else { break };
        if line.trim().is_empty() {
            continue;
        }
        let msg: Value = match serde_json::from_str(&line) {
            Ok(v) => v,
            Err(e) => {
                let r = reply(&Value::Null, Err((-32700, format!("not JSON: {e}"))));
                let _ = writeln!(stdout, "{r}");
                let _ = stdout.flush();
                continue;
            }
        };
        let Some(id) = msg.get("id") else { continue };   // a notification (initialized, cancelled): nothing to answer
        if msg.get("method").is_none() {
            continue;   // an answer to something we never asked
        }
        let method = msg["method"].as_str().unwrap_or_default();
        let r = reply(id, handle(&cat, method, msg.get("params").unwrap_or(&Value::Null)));
        let _ = writeln!(stdout, "{r}");
        let _ = stdout.flush();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn encodes() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }
}
