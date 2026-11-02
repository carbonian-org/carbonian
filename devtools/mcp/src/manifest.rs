// The tools the carbonian packages declare for their own command lines: each package installs
// /usr/share/carbonian/mcp/<package>.json (a person's own go in ~/.local/share/carbonian/mcp/), and a tool is
// offered only when its program is installed. A file:
//   {"package": "carbonian-vr", "tools": [{
//     "name": "vr_runtime", "title": "VR runtime", "tier": "read|change|confirm",
//     "description": "...", "program": "carbonian-vr", "args": ["{action}"],
//     "input": {"action": {"type": "string", "enum": ["start", "stop"]}}, "required": ["action"],
//     "timeout": 10, "partial": false, "detach": false, "paths": ["file"]}]}
// args is the command line after the program, each element a literal or one placeholder:
//   {x}            the value of x as one word (left out when x is not given)
//   {x*}           x split into words ('…' and "…" keep spaces)
//   {x:LITERAL}    LITERAL when x is given (and is not false): a flag, or a word that goes with x
// A value that is not one of its enum may not start with "-" (it would be an option); the properties in
// paths are files, made absolute (~/ allowed) and checked to exist. partial: the output is the answer even
// when the program exits non-zero (a status that read some but not all). detach: the program is left
// running on its own (a window) and only its start is checked.
use crate::run::words;
use serde_json::{Map, Value, json};
use std::path::PathBuf;

#[derive(Debug, Clone)]
pub struct Cli {
    pub program: String,
    args: Vec<String>,
    input: Map<String, Value>,
    paths: Vec<String>,
    pub timeout: u64,
    pub partial: bool,
    pub detach: bool,
}

#[derive(Debug)]
pub struct Declared {
    pub package: String,
    pub name: String,
    pub title: String,
    pub description: String,
    pub tier: String,
    pub schema: Value,
    pub cli: Cli,
}

pub fn dirs() -> Vec<PathBuf> {
    if let Ok(d) = std::env::var("CARBONIAN_MCP_DIRS") {
        return d.split(':').filter(|x| !x.is_empty()).map(PathBuf::from).collect();
    }
    let home = std::env::var("HOME").unwrap_or_default();
    let data_home = std::env::var("XDG_DATA_HOME").unwrap_or_else(|_| format!("{home}/.local/share"));
    vec![PathBuf::from("/usr/share/carbonian/mcp"), PathBuf::from(data_home).join("carbonian/mcp")]
}

pub fn installed(program: &str) -> bool {
    if program.contains('/') {
        return std::path::Path::new(program).is_file();
    }
    std::env::var_os("PATH").is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()))
}

fn parse_tool(package: &str, t: &Value) -> Result<Declared, String> {
    let get = |k: &str| t.get(k).and_then(Value::as_str).map(String::from);
    let name = get("name").ok_or("a tool without a name")?;
    if !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("{name}: a name of letters, digits and _"));
    }
    let program = get("program").ok_or(format!("{name}: no program"))?;
    let input = t.get("input").and_then(Value::as_object).cloned().unwrap_or_default();
    let args: Vec<String> = t.get("args").and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    for a in &args {
        if let Some(p) = a.strip_prefix('{').and_then(|x| x.strip_suffix('}')) {
            let key = p.split(':').next().unwrap_or_default().trim_end_matches('*');
            if !input.contains_key(key) {
                return Err(format!("{name}: {a} names no input"));
            }
        }
    }
    let required: Vec<Value> = t.get("required").and_then(Value::as_array).cloned().unwrap_or_default();
    let tier = get("tier").unwrap_or_else(|| "change".into());
    if !matches!(tier.as_str(), "read" | "change" | "confirm") {
        return Err(format!("{name}: tier read, change or confirm"));
    }
    let strs = |k: &str| t.get(k).and_then(Value::as_array).map(|a| a.iter().filter_map(|x| x.as_str().map(String::from)).collect()).unwrap_or_default();
    Ok(Declared {
        package: package.into(),
        title: get("title").unwrap_or_else(|| name.clone()),
        description: format!("{} ({program}, from {package})", get("description").unwrap_or_default()),
        tier,
        schema: json!({"type": "object", "properties": input, "required": required, "additionalProperties": false}),
        cli: Cli {
            program,
            args,
            input,
            paths: strs("paths"),
            timeout: t.get("timeout").and_then(Value::as_u64).unwrap_or(10).clamp(1, 120),
            partial: t.get("partial").and_then(Value::as_bool).unwrap_or(false),
            detach: t.get("detach").and_then(Value::as_bool).unwrap_or(false),
        },
        name,
    })
}

// every declared tool whose program is here, and what was wrong with the others' files
pub fn load() -> (Vec<Declared>, Vec<String>) {
    let (mut tools, mut problems) = (Vec::new(), Vec::new());
    for dir in dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else { continue };
        let mut files: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.extension().is_some_and(|x| x == "json")).collect();
        files.sort();
        for f in files {
            let parsed: Result<Value, String> = std::fs::read_to_string(&f).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string()));
            let v = match parsed {
                Ok(v) => v,
                Err(e) => {
                    problems.push(format!("{}: {e}", f.display()));
                    continue;
                }
            };
            let stem = f.file_stem().unwrap_or_default().to_string_lossy().into_owned();
            let package = v.get("package").and_then(Value::as_str).unwrap_or(&stem).to_string();
            for t in v.get("tools").and_then(Value::as_array).into_iter().flatten() {
                match parse_tool(&package, t) {
                    Ok(d) if installed(&d.cli.program) => tools.push(d),
                    Ok(_) => {}
                    Err(e) => problems.push(format!("{}: {e}", f.display())),
                }
            }
        }
    }
    (tools, problems)
}

fn word_of(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => Some(s.clone()),
        Value::Number(n) => Some(n.to_string()),
        Value::Bool(b) => Some(b.to_string()),
        _ => None,
    }
}

impl Cli {
    fn check(&self, key: &str, value: &Value) -> Result<(), String> {
        let spec = &self.input[key];
        if let Some(e) = spec.get("enum").and_then(Value::as_array) {
            if !e.contains(value) {
                return Err(format!("{key}: one of {}", e.iter().filter_map(word_of).collect::<Vec<_>>().join(", ")));
            }
            return Ok(());
        }
        match spec.get("type").and_then(Value::as_str) {
            Some("number" | "integer") if !value.is_number() => Err(format!("{key}: a number")),
            Some("boolean") if !value.is_boolean() => Err(format!("{key}: true or false")),
            Some("string") if !(value.is_string() || value.is_number()) => Err(format!("{key}: a string")),   // 23 for "23" too
            _ => Ok(()),
        }
    }

    // the command line for these arguments
    pub fn argv(&self, a: &Value) -> Result<Vec<String>, String> {
        let a = a.as_object().cloned().unwrap_or_default();
        for (k, v) in &a {
            if !self.input.contains_key(k) {
                return Err(format!("{k}: not an argument of this tool"));
            }
            self.check(k, v)?;
        }
        let free = |k: &str, w: &str| -> Result<(), String> {
            let enumed = self.input[k].get("enum").is_some();
            if !enumed && w.starts_with('-') {
                return Err(format!("{k}: cannot start with -"));
            }
            Ok(())
        };
        let mut out = Vec::new();
        for item in &self.args {
            let Some(p) = item.strip_prefix('{').and_then(|x| x.strip_suffix('}')) else {
                out.push(item.clone());
                continue;
            };
            if let Some((k, lit)) = p.split_once(':') {
                if a.get(k).is_some_and(|v| !v.is_null() && v != &Value::Bool(false)) {
                    out.push(lit.to_string());
                }
            } else if let Some(k) = p.strip_suffix('*') {
                if let Some(v) = a.get(k).and_then(word_of) {
                    for w in words(&v)? {
                        free(k, &w)?;
                        out.push(w);
                    }
                }
            } else if let Some(v) = a.get(p).and_then(word_of) {
                let v = if self.paths.iter().any(|x| x == p) { crate::tools::existing(&v)? } else { v };
                free(p, &v)?;
                if v.chars().any(char::is_control) {
                    return Err(format!("{p}: control characters"));
                }
                out.push(v);
            }
        }
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn house() -> Declared {
        let t = json!({"name": "house_aircon", "program": "carbonian-home", "tier": "change",
            "args": ["-q", "aircon", "{name*}", "{action}", "{value*}", "{dry:--dry-run}"],
            "input": {"name": {"type": "string"}, "action": {"type": "string", "enum": ["on", "off", "temp"]},
                "value": {"type": "string"}, "dry": {"type": "boolean"}}, "required": ["action"]});
        parse_tool("carbonian-home", &t).unwrap()
    }

    fn line(a: &Value) -> String {
        house().cli.argv(a).map_or_else(|e| format!("error: {e}"), |v| v.join(" "))
    }

    #[test]
    fn fills_the_line() {
        assert_eq!(line(&json!({"action": "on"})), "-q aircon on");
        assert_eq!(line(&json!({"name": "sala de jantar", "action": "temp", "value": 23})), "-q aircon sala de jantar temp 23");
        assert_eq!(line(&json!({"action": "off", "dry": true})), "-q aircon off --dry-run");
        assert!(line(&json!({"action": "heat"})).starts_with("error: action: one of"));
        assert!(line(&json!({"name": "--all", "action": "on"})).starts_with("error"));
        assert!(line(&json!({"action": "on", "other": 1})).starts_with("error"));
        assert!(line(&json!({"action": "on", "dry": "yes"})).starts_with("error"));
    }

    #[test]
    fn refuses_bad_files() {
        assert!(parse_tool("p", &json!({"name": "x y", "program": "p"})).is_err());
        assert!(parse_tool("p", &json!({"name": "x", "program": "p", "args": ["{nope}"]})).is_err());
        assert!(parse_tool("p", &json!({"name": "x", "program": "p", "tier": "maybe"})).is_err());
    }
}
