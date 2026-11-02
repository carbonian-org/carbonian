// The tools: one per verb of the shell's control socket (from carbonian-ctl describe, so they follow the shell),
// and a chosen few of the system's own utilities. Each has a tier:
//   read     only tells
//   change   changes something the same tool puts back
//   confirm  a person says yes first (the client asks: destructiveHint); the voice core asks out loud
// Programs are run with their arguments as given, never through a shell.
use crate::run::{Output, run, run_env, words};
use serde_json::{Value, json};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;

const QUICK: Duration = Duration::from_secs(10);
const SLOW: Duration = Duration::from_secs(30);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    Read,
    Change,
    Confirm,
}

impl Tier {
    fn of(s: &str) -> Tier {
        match s {
            "read" => Tier::Read,
            "confirm" => Tier::Confirm,
            _ => Tier::Change,
        }
    }
    pub fn name(self) -> &'static str {
        match self {
            Tier::Read => "read",
            Tier::Change => "change",
            Tier::Confirm => "confirm",
        }
    }
}

#[derive(Debug, Clone)]
enum Kind {
    Ctl(Vec<String>),
    Status,
    Audio,
    Network,
    NetworkSet,
    Brightness,
    Palette,
    Notify,
    Apps,
    OpenApp,
    OpenFile,
    View3d,
    Vr,
    Screenshot,
    Man,
    Suspend,
    HouseStatus,
    HouseScene,
    HouseAircon,
    HouseTv,
}

#[derive(Debug, Clone)]
pub struct Tool {
    pub name: String,
    title: String,
    description: String,
    schema: Value,
    pub tier: Tier,
    kind: Kind,
}

pub fn ctl_program() -> String {
    std::env::var("CARBONIAN_CTL").unwrap_or_else(|_| "carbonian-ctl".into())
}

fn ctl(args: &[&str]) -> Output {
    run(&ctl_program(), args, QUICK)
}

// a program on its own (its window outlives the call), its output nowhere
fn detach(program: &str, args: &[&str]) -> Result<(), String> {
    let found = std::env::var_os("PATH")
        .is_some_and(|p| std::env::split_paths(&p).any(|d| d.join(program).is_file()));
    if !found && !Path::new(program).is_file() {
        return Err(format!("{program} is not installed"));
    }
    Command::new("setsid")
        .arg("-f")
        .arg(program)
        .args(args)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|e| format!("setsid: {e}"))
        .and_then(|s| if s.success() { Ok(()) } else { Err(format!("{program} did not start")) })
}

fn obj(props: &Value, required: &[&str]) -> Value {
    json!({"type": "object", "properties": props, "required": required, "additionalProperties": false})
}

fn tool(name: &str, title: &str, tier: Tier, kind: Kind, description: &str, schema: Value) -> Tool {
    Tool { name: name.into(), title: title.into(), description: description.into(), schema, tier, kind }
}

// the shell's verbs, as carbonian-ctl describes them; none when it is older than describe or absent
fn ctl_tools() -> (Vec<Tool>, Option<String>) {
    let o = ctl(&["describe"]);
    let parsed: Option<Value> = if o.ok { serde_json::from_slice(&o.out).ok() } else { None };
    let Some(verbs) = parsed.as_ref().and_then(|d| d["verbs"].as_array()) else {
        return (Vec::new(), Some(format!("carbonian-ctl describe: {}", o.told())));
    };
    let mut tools = Vec::new();
    for v in verbs {
        if v["internal"].as_bool().unwrap_or(true) {
            continue;
        }
        let verb = v["verb"].as_str().unwrap_or_default();
        let args = v["args"].as_str().unwrap_or_default();
        let tier = Tier::of(v["tier"].as_str().unwrap_or_default());
        let bare = if v["bare"] == "reads" { "With no arguments it only answers how it is." } else { "With no arguments it acts (opens, toggles or starts)." };
        let mut d = format!("{} (carbonian-ctl {verb}). ", v["help"].as_str().unwrap_or_default());
        if args.is_empty() {
            d.push_str("It takes no arguments.");
        } else {
            let _ = write!(d, "Arguments: {args}. {bare}");
        }
        if tier == Tier::Confirm {
            d.push_str(" Ask the person before running it.");
        }
        d.push_str(" Answers \"ok ...\" or \"error: ...\".");
        let schema = if args.is_empty() {
            obj(&json!({}), &[])
        } else {
            obj(&json!({"args": {"type": "string", "description": format!("the words after \"{verb}\": {args} (quote a file name with spaces)")}}), &[])
        };
        let name = format!("ctl_{}", verb.replace(' ', "_"));
        let title = format!("Shell: {verb}");
        tools.push(tool(&name, &title, tier, Kind::Ctl(verb.split(' ').map(String::from).collect()), &d, schema));
    }
    (tools, None)
}

fn utilities() -> Vec<Tool> {
    use Kind as K;
    use Tier::{Change, Confirm, Read};
    vec![
        tool("system_status", "System status", Read, K::Status,
            "The machine now: name, system, kernel, uptime, load, memory, battery, disk space of / and the home.",
            obj(&json!({}), &[])),
        tool("audio", "Volume", Change, K::Audio,
            "The volume of the default output (speakers, headphones) or input (microphone), through PipeWire (wpctl). get answers the volume and whether it is muted; set takes percent (0 to 100); up and down move it by percent (5 if not given).",
            obj(&json!({
                "action": {"type": "string", "enum": ["get", "set", "up", "down", "mute", "unmute", "toggle_mute"]},
                "device": {"type": "string", "enum": ["output", "input"], "description": "output by default"},
                "percent": {"type": "number", "minimum": 0, "maximum": 100}}), &["action"])),
        tool("network", "Network status", Read, K::Network,
            "The network devices and their state, the active and known connections (NetworkManager); with wifi true also the Wi-Fi networks in reach (from the last scan).",
            obj(&json!({"wifi": {"type": "boolean"}}), &[])),
        tool("network_set", "Network change", Confirm, K::NetworkSet,
            "Bring a known connection up or down by name (as network lists it), or Wi-Fi on or off. Taking the network down can cut this very conversation: ask the person first.",
            obj(&json!({
                "action": {"type": "string", "enum": ["up", "down", "wifi_on", "wifi_off"]},
                "name": {"type": "string", "description": "the connection, for up and down"}}), &["action"])),
        tool("brightness", "Screen brightness", Change, K::Brightness,
            "The brightness of the built-in screen (a laptop's backlight): get, set to percent, up or down by percent (10 if not given). A desktop screen has none: its own buttons.",
            obj(&json!({
                "action": {"type": "string", "enum": ["get", "set", "up", "down"]},
                "percent": {"type": "number", "minimum": 1, "maximum": 100}}), &["action"])),
        tool("palette", "Colour palette", Change, K::Palette,
            "The system's colour palette (every app, the shell, the terminal): list the names, the current one, or set one by name.",
            obj(&json!({
                "action": {"type": "string", "enum": ["list", "current", "set"]},
                "name": {"type": "string"}}), &["action"])),
        tool("notify", "Notification", Change, K::Notify,
            "Show a notification (a toast of the shell) with a summary line and a body.",
            obj(&json!({"summary": {"type": "string"}, "body": {"type": "string"}}), &["summary"])),
        tool("apps", "Installed apps", Read, K::Apps,
            "The apps that can be opened (their desktop files): id and name, those matching query if given.",
            obj(&json!({"query": {"type": "string"}}), &[])),
        tool("open_app", "Open an app", Change, K::OpenApp,
            "Open an app by its id (as apps gives it). With vr true its window shows in the VR home instead (the home must be on).",
            obj(&json!({"id": {"type": "string"}, "vr": {"type": "boolean"}}), &["id"])),
        tool("open_file", "Open a file", Change, K::OpenFile,
            "Open a file or a URL with the app that opens it by default.",
            obj(&json!({"path": {"type": "string", "description": "a file (absolute, or ~/...) or an http(s) URL"}}), &["path"])),
        tool("view_3d", "Show a 3D model", Change, K::View3d,
            "Show a 3D file (OBJ with its MTL, STL, PLY) in a window of its own (carbonian-view3d: drag turns it, the wheel sizes it), or with vr true as an object in the VR home.",
            obj(&json!({"path": {"type": "string"}, "vr": {"type": "boolean"}}), &["path"])),
        tool("vr_status", "VR status", Read, K::Vr,
            "The VR runtime (carbonian-vr status): which runtime, whether it runs, the headsets plugged in.",
            obj(&json!({}), &[])),
        tool("screenshot", "Look at the screen", Read, K::Screenshot,
            "A picture of the screens as they are now (grim), half size unless scale is given; screen names one (as ctl_caps lists them). The picture goes to the model: ask before looking when the person may have private things open.",
            obj(&json!({"screen": {"type": "string"}, "scale": {"type": "number", "minimum": 0.1, "maximum": 1}}), &[])),
        tool("manual", "Read a manual page", Read, K::Man,
            "A manual page as text: every carbonian program and file has one (carbonian(7) is the overview, carbonian-ctl(1) the shell's verbs), and so do the system's.",
            obj(&json!({"name": {"type": "string"}, "section": {"type": "string"}}), &["name"])),
        tool("suspend", "Suspend", Confirm, K::Suspend,
            "Suspend the machine (carbonian-suspend: locks first). It stops this conversation until the person wakes it: ask first.",
            obj(&json!({}), &[])),
        // the house's devices: carbonian-home(1), each maker through its cloud (LG ThinQ, Samsung SmartThings)
        tool("house_status", "House: status", Read, K::HouseStatus,
            "The house's devices (carbonian-home, not the VR home): every air conditioner (on or off, mode, target, fan, the room's temperature) and TV (on or off, input, volume, sound mode). kind narrows it to aircon or tv, name to one device. Read through the makers' clouds: a few seconds.",
            obj(&json!({
                "kind": {"type": "string", "enum": ["all", "aircon", "tv"]},
                "name": {"type": "string", "description": "a device's name as in the maker's app (any case, accents optional, a unique start), or its id"}}), &[])),
        tool("house_scene", "House: scenes", Change, K::HouseScene,
            "The scenes of home.conf (several devices set at once, e.g. inverno, sair, filme): with no name the list and their lines; with a name it runs it; dry_run shows what it would send and sends nothing.",
            obj(&json!({"name": {"type": "string"}, "dry_run": {"type": "boolean"}}), &[])),
        tool("house_aircon", "House: air conditioner", Change, K::HouseAircon,
            "Set an air conditioner (LG ThinQ): on, off, temp (the target in °C, for the mode it is in), mode (cool, air_dry, fan, heat, auto), fan (low, mid, high, auto). name is the unit (or all); without it, the one home.conf names or the only one.",
            obj(&json!({
                "name": {"type": "string"},
                "action": {"type": "string", "enum": ["on", "off", "temp", "mode", "fan"]},
                "value": {"type": "string", "description": "the temperature, mode or fan speed"}}), &["action"])),
        tool("house_tv", "House: TV", Change, K::HouseTv,
            "Control a TV (Samsung SmartThings): on, off (an older set does not turn on over the network), volume (N, up or down), mute, unmute, input (tv, hdmi1...), sound (a sound mode), key (a remote key: HOME, BACK, UP, DOWN, LEFT, RIGHT, OK, MENU, SOURCE, 0 to 9, CHUP, CHDOWN). name is the TV (or all); without it, the only one.",
            obj(&json!({
                "name": {"type": "string"},
                "action": {"type": "string", "enum": ["on", "off", "volume", "mute", "unmute", "input", "sound", "key"]},
                "value": {"type": "string"}}), &["action"])),
    ]
}

#[derive(Debug)]
pub struct Catalog {
    pub tools: Vec<Tool>,
    pub warning: Option<String>,
}

impl Catalog {
    pub fn load() -> Catalog {
        let (mut tools, warning) = ctl_tools();
        tools.extend(utilities());
        Catalog { tools, warning }
    }

    pub fn list(&self) -> Value {
        let tools: Vec<Value> = self
            .tools
            .iter()
            .map(|t| {
                json!({
                    "name": t.name,
                    "title": t.title,
                    "description": format!("{} [tier: {}]", t.description, t.tier.name()),
                    "inputSchema": t.schema,
                    "annotations": {
                        "title": t.title,
                        "readOnlyHint": t.tier == Tier::Read,
                        "destructiveHint": t.tier == Tier::Confirm,
                        "openWorldHint": false,
                    },
                })
            })
            .collect();
        json!({"tools": tools})
    }

    pub fn find(&self, name: &str) -> Option<&Tool> {
        self.tools.iter().find(|t| t.name == name)
    }
}

// what a call gives back: MCP content blocks, or an error the model reads
pub type Reply = Result<Vec<Value>, String>;

#[allow(clippy::unnecessary_wraps)]   // the shape every tool answers in
fn text(s: impl Into<String>) -> Reply {
    Ok(vec![json!({"type": "text", "text": s.into()})])
}

fn answer(o: &Output) -> Reply {
    if o.ok { text(o.told()) } else { Err(o.told()) }
}

fn s<'a>(a: &'a Value, k: &str) -> Option<&'a str> {
    a.get(k).and_then(Value::as_str)
}

fn home_path(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(std::env::var("HOME").unwrap_or_default()).join(rest),
        None => PathBuf::from(p),
    }
}

fn existing(p: &str) -> Result<String, String> {
    let path = home_path(p);
    if !path.is_absolute() {
        return Err(format!("{p}: give an absolute path (or ~/...)"));
    }
    path.canonicalize().map(|c| c.to_string_lossy().into_owned()).map_err(|e| format!("{p}: {e}"))
}

#[allow(clippy::too_many_lines)]   // one arm per tool, each short
pub fn call(t: &Tool, a: &Value) -> Reply {
    match &t.kind {
        Kind::Ctl(verb) => {
            let extra = words(s(a, "args").unwrap_or_default())?;
            if extra.len() > 64 || extra.iter().map(String::len).sum::<usize>() > 1500 {
                return Err("too many arguments".into());
            }
            let all: Vec<&str> = verb.iter().chain(extra.iter()).map(String::as_str).collect();
            answer(&ctl(&all))
        }
        Kind::Status => text(crate::status::report()),
        Kind::Audio => audio(a),
        Kind::Network => {
            let mut o = run("nmcli", &["-t", "-f", "DEVICE,TYPE,STATE,CONNECTION", "device"], QUICK).told();
            o = format!("devices (device:type:state:connection):\n{o}\n\nknown connections (name:type:device):\n{}",
                run("nmcli", &["-t", "-f", "NAME,TYPE,DEVICE", "connection", "show"], QUICK).told());
            if a.get("wifi").and_then(Value::as_bool) == Some(true) {
                let w = run("nmcli", &["-t", "-f", "IN-USE,SSID,SIGNAL,SECURITY", "device", "wifi", "list", "--rescan", "no"], QUICK);
                let _ = write!(o, "\n\nWi-Fi in reach (in use:ssid:signal:security):\n{}", w.told());
            }
            text(o)
        }
        Kind::NetworkSet => {
            let name = s(a, "name");
            let o = match (s(a, "action"), name) {
                (Some("up"), Some(n)) => run("nmcli", &["connection", "up", "id", n], SLOW),
                (Some("down"), Some(n)) => run("nmcli", &["connection", "down", "id", n], SLOW),
                (Some("wifi_on"), _) => run("nmcli", &["radio", "wifi", "on"], QUICK),
                (Some("wifi_off"), _) => run("nmcli", &["radio", "wifi", "off"], QUICK),
                (Some("up" | "down"), None) => return Err("name: which connection".into()),
                _ => return Err("action: up, down, wifi_on or wifi_off".into()),
            };
            answer(&o)
        }
        Kind::Brightness => brightness(a),
        Kind::Palette => {
            let o = match (s(a, "action"), s(a, "name")) {
                (Some("list"), _) => run("carbonian-palette", &["list"], QUICK),
                (Some("current"), _) => run("carbonian-palette", &["current"], QUICK),
                (Some("set"), Some(n)) => run("carbonian-palette", &["set", n], SLOW),
                (Some("set"), None) => return Err("name: which palette (palette list)".into()),
                _ => return Err("action: list, current or set".into()),
            };
            answer(&o)
        }
        Kind::Notify => {
            let summary = s(a, "summary").ok_or("summary")?;
            let body = s(a, "body").unwrap_or_default();
            let o = run("busctl", &["--user", "call", "org.freedesktop.Notifications", "/org/freedesktop/Notifications",
                "org.freedesktop.Notifications", "Notify", "susssasa{sv}i", "carbonian-mcp", "0", "", summary, body, "0", "0", "8000"], QUICK);
            if o.ok { text("shown") } else { Err(o.told()) }
        }
        Kind::Apps => {
            let q = s(a, "query").map(str::to_lowercase);
            let mut out = String::new();
            for (id, app) in crate::apps::all() {
                if q.as_ref().is_none_or(|q| id.to_lowercase().contains(q) || app.name.to_lowercase().contains(q)) {
                    let _ = writeln!(out, "{id}\t{}", app.name);
                }
            }
            text(if out.is_empty() { "no app matches".into() } else { out })
        }
        Kind::OpenApp => {
            let id = s(a, "id").ok_or("id")?;
            let apps = crate::apps::all();
            let app = apps.get(id.trim_end_matches(".desktop")).ok_or_else(|| format!("{id}: no such app (apps lists them)"))?;
            if a.get("vr").and_then(Value::as_bool) == Some(true) {
                answer(&ctl(&["vr", "home", "open", &app.command()]))
            } else {
                detach("gio", &["launch", &app.file.to_string_lossy()]).and_then(|()| text(format!("{} opened", app.name)))
            }
        }
        Kind::OpenFile => {
            let p = s(a, "path").ok_or("path")?;
            let target = if p.starts_with("http://") || p.starts_with("https://") { p.to_string() } else { existing(p)? };
            detach("gio", &["open", &target]).and_then(|()| text(format!("{target} opened")))
        }
        Kind::View3d => {
            let p = existing(s(a, "path").ok_or("path")?)?;
            if a.get("vr").and_then(Value::as_bool) == Some(true) {
                answer(&ctl(&["vr", "home", "view", &p]))
            } else {
                detach("carbonian-view3d", &[&p]).and_then(|()| text(format!("{p} in a window")))
            }
        }
        Kind::Vr => answer(&run("carbonian-vr", &["status"], QUICK)),
        Kind::Screenshot => screenshot(a),
        Kind::Man => {
            let name = s(a, "name").ok_or("name")?;
            if name.starts_with('-') || name.contains('/') {
                return Err("name: a page's name".into());
            }
            let mut args = vec!["-P", "cat"];
            if let Some(sec) = s(a, "section").filter(|x| !x.is_empty() && !x.starts_with('-')) {
                args.push(sec);
            }
            args.push(name);
            let o = run_env("man", &args, &[("MANWIDTH", "100"), ("MAN_KEEP_FORMATTING", "")], QUICK);
            if o.ok { text(plain(&o.text())) } else { Err(o.told()) }
        }
        Kind::Suspend => detach("carbonian-suspend", &[]).and_then(|()| text("suspending")),
        Kind::HouseStatus | Kind::HouseScene | Kind::HouseAircon | Kind::HouseTv => house(&t.kind, a),
    }
}

// a manual page's bold and underline (c\bc, _\bc) taken out
pub fn plain(s: &str) -> String {
    let mut out: Vec<char> = Vec::with_capacity(s.len());
    for c in s.chars() {
        if c == '\u{8}' {
            out.pop();
            continue;
        }
        out.push(c);
    }
    out.into_iter().collect()
}

fn audio(a: &Value) -> Reply {
    let dev = if s(a, "device") == Some("input") { "@DEFAULT_AUDIO_SOURCE@" } else { "@DEFAULT_AUDIO_SINK@" };
    let pct = a.get("percent").and_then(Value::as_f64);
    let step = pct.unwrap_or(5.0).clamp(0.0, 100.0);
    let set = |v: String| run("wpctl", &["set-volume", "-l", "1.0", dev, &v], QUICK);
    let o = match s(a, "action") {
        Some("get") => run("wpctl", &["get-volume", dev], QUICK),
        Some("set") => set(format!("{}%", pct.ok_or("percent: the volume to set")?.clamp(0.0, 100.0))),
        Some("up") => set(format!("{step}%+")),
        Some("down") => set(format!("{step}%-")),
        Some("mute") => run("wpctl", &["set-mute", dev, "1"], QUICK),
        Some("unmute") => run("wpctl", &["set-mute", dev, "0"], QUICK),
        Some("toggle_mute") => run("wpctl", &["set-mute", dev, "toggle"], QUICK),
        _ => return Err("action: get, set, up, down, mute, unmute or toggle_mute".into()),
    };
    if !o.ok {
        return Err(o.told());
    }
    answer(&run("wpctl", &["get-volume", dev], QUICK))   // what it is now: "Volume: 0.40 [MUTED]"
}

fn brightness(a: &Value) -> Reply {
    let pct = a.get("percent").and_then(Value::as_f64);
    let step = pct.unwrap_or(10.0).clamp(1.0, 100.0);
    let o = match s(a, "action") {
        Some("get") => run("brightnessctl", &["-c", "backlight", "-m", "info"], QUICK),
        Some("set") => run("brightnessctl", &["-c", "backlight", "-m", "set", &format!("{}%", pct.ok_or("percent")?.clamp(1.0, 100.0))], QUICK),
        Some("up") => run("brightnessctl", &["-c", "backlight", "-m", "set", &format!("+{step}%")], QUICK),
        Some("down") => run("brightnessctl", &["-c", "backlight", "-m", "set", &format!("{step}%-")], QUICK),
        _ => return Err("action: get, set, up or down".into()),
    };
    if !o.ok {
        return Err(format!("no backlight here (a desktop screen is set with its own buttons): {}", o.told()));
    }
    // device,class,value,percent,max
    let line = o.text();
    let f: Vec<&str> = line.lines().next().unwrap_or_default().split(',').collect();
    text(if f.len() >= 4 { format!("{} {}", f[0], f[3]) } else { line })
}

fn screenshot(a: &Value) -> Reply {
    let scale = a.get("scale").and_then(Value::as_f64).unwrap_or(0.5).clamp(0.1, 1.0);
    let sc = format!("{scale}");
    let mut args = vec!["-s", &sc, "-l", "6"];
    if let Some(o) = s(a, "screen") {
        args.extend(["-o", o]);
    }
    args.push("-");
    let o = run("grim", &args, QUICK);
    if !o.ok || o.out.is_empty() {
        return Err(o.told());
    }
    Ok(vec![json!({"type": "image", "mimeType": "image/png", "data": crate::base64(&o.out)})])
}

// carbonian-home's words for a call: [-q, kind, name words..., action, value...]
fn house_args(kind: &Kind, a: &Value) -> Result<Vec<String>, String> {
    let mut v = vec!["-q".to_string()];
    let name = || words(s(a, "name").unwrap_or_default());
    match kind {
        Kind::HouseStatus => match s(a, "kind").unwrap_or("all") {
            "all" if s(a, "name").is_none() => v.push("status".into()),
            k @ ("aircon" | "tv") => {
                v.push(k.into());
                v.extend(name()?);
                v.push("status".into());
            }
            _ => return Err("kind aircon or tv, to name a device".into()),
        },
        Kind::HouseScene => {
            v.push("scene".into());
            v.extend(name()?);
            if a.get("dry_run").and_then(Value::as_bool) == Some(true) {
                v.push("--dry-run".into());
            }
        }
        _ => {
            v.push(if matches!(kind, Kind::HouseTv) { "tv" } else { "aircon" }.into());
            v.extend(name()?);
            let action = s(a, "action").ok_or("action")?;
            v.push(action.into());
            let value = words(s(a, "value").unwrap_or_default())?;
            if matches!(action, "temp" | "mode" | "fan" | "volume" | "input" | "sound" | "key") && value.is_empty() {
                return Err(format!("value: {action} needs one"));
            }
            v.extend(value);
        }
    }
    if v.iter().skip(1).any(|w| w.starts_with('-') && w != "--dry-run") {
        return Err("a name or value cannot start with -".into());
    }
    Ok(v)
}

fn house(kind: &Kind, a: &Value) -> Reply {
    let args = house_args(kind, a)?;
    let o = run("carbonian-home", &args.iter().map(String::as_str).collect::<Vec<_>>(), SLOW);
    if o.err.contains("No such file") {
        return Err("carbonian-home is not installed (the package carbonian-home)".into());
    }
    // status says what it could read even when a unit is offline (exit 1): that is still an answer
    if matches!(kind, Kind::HouseStatus) && !o.out.is_empty() { text(o.told()) } else { answer(&o) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn args(kind: &Kind, a: &Value) -> String {
        house_args(kind, a).map_or_else(|e| format!("error: {e}"), |v| v.join(" "))
    }

    #[test]
    fn house_words() {
        assert_eq!(args(&Kind::HouseStatus, &json!({})), "-q status");
        assert_eq!(args(&Kind::HouseStatus, &json!({"kind": "tv"})), "-q tv status");
        assert_eq!(args(&Kind::HouseAircon, &json!({"name": "sala de jantar", "action": "temp", "value": "23"})), "-q aircon sala de jantar temp 23");
        assert_eq!(args(&Kind::HouseTv, &json!({"action": "volume", "value": "up"})), "-q tv volume up");
        assert_eq!(args(&Kind::HouseScene, &json!({"name": "inverno", "dry_run": true})), "-q scene inverno --dry-run");
        assert!(args(&Kind::HouseAircon, &json!({"action": "temp"})).starts_with("error"));
        assert!(args(&Kind::HouseTv, &json!({"name": "--x", "action": "on"})).starts_with("error"));
    }
}
