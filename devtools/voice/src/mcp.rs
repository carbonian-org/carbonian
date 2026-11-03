// carbonian-mcp as a child, spoken to on its stdin and stdout: the tools it gives, and calls
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Write};
use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

#[derive(Debug)]
pub struct Tool {
    pub name: String,
    pub title: String,
    pub tier: String,
    pub openai: Value,
}

#[derive(Debug)]
pub struct Mcp {
    child: Child,
    input: ChildStdin,
    output: BufReader<ChildStdout>,
    n: u64,
    pub tools: Vec<Tool>,
}

impl Mcp {
    pub fn start(program: &str) -> Result<Mcp, String> {
        let mut child = Command::new(program)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|e| format!("{program}: {e}"))?;
        let input = child.stdin.take().ok_or("no stdin")?;
        let output = BufReader::new(child.stdout.take().ok_or("no stdout")?);
        let mut m = Mcp { child, input, output, n: 0, tools: Vec::new() };
        m.ask("initialize", &json!({"protocolVersion": "2025-06-18", "capabilities": {}, "clientInfo": {"name": "carbonian-voice", "version": env!("CARGO_PKG_VERSION")}}))?;
        writeln!(m.input, "{}", json!({"jsonrpc": "2.0", "method": "notifications/initialized"})).map_err(|e| e.to_string())?;
        let list = m.ask("tools/list", &json!({}))?;
        for t in list["tools"].as_array().into_iter().flatten() {
            let desc = t["description"].as_str().unwrap_or_default();
            let tier = desc.rsplit_once("[tier: ").map_or("change", |(_, r)| r.trim_end_matches(']')).to_string();
            m.tools.push(Tool {
                name: t["name"].as_str().unwrap_or_default().into(),
                title: t["title"].as_str().unwrap_or_default().into(),
                tier,
                openai: json!({"type": "function", "function": {"name": t["name"], "description": desc, "parameters": t["inputSchema"]}}),
            });
        }
        Ok(m)
    }

    fn ask(&mut self, method: &str, params: &Value) -> Result<Value, String> {
        self.n += 1;
        writeln!(self.input, "{}", json!({"jsonrpc": "2.0", "id": self.n, "method": method, "params": params})).map_err(|e| e.to_string())?;
        self.input.flush().map_err(|e| e.to_string())?;
        let mut line = String::new();
        self.output.read_line(&mut line).map_err(|e| e.to_string())?;
        let v: Value = serde_json::from_str(&line).map_err(|e| format!("carbonian-mcp: {e}"))?;
        if let Some(e) = v.get("error") {
            return Err(e["message"].as_str().unwrap_or("error").to_string());
        }
        Ok(v["result"].clone())
    }

    // the tool's text, and whether it failed
    pub fn call(&mut self, name: &str, args: &Value) -> (String, bool) {
        match self.ask("tools/call", &json!({"name": name, "arguments": args})) {
            Ok(r) => {
                let text: Vec<&str> = r["content"].as_array().into_iter().flatten().map(|c| c["text"].as_str().unwrap_or("[image]")).collect();
                (text.join(" "), r["isError"].as_bool().unwrap_or(false))
            }
            Err(e) => (e, true),
        }
    }

    pub fn tool(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|t| t.name == name)
    }
}

impl Drop for Mcp {
    fn drop(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}
