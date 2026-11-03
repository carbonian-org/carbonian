// carbonian-voice: the voice core of Carbonian, all on this machine (docs/voice.md, layer 2). A small box in its
// terminal: the microphone's indicator and level, what it does (ouvindo, pensando, falando), what it heard, the tool
// it called and the answer, which Piper also says. whisper-server and llama-server are started when they are not
// running (their models stay loaded), carbonian-mcp gives the tools.
//   carbonian-voice                 the box (and the core) in this terminal
//   carbonian-voice open            the box in a window (the service's, in the tmux session voice, when it runs)
//   carbonian-voice talk            push to talk: the next thing said is taken (a key of the shell can run it)
//   carbonian-voice mute [on|off|toggle]   the agent deaf (a meeting): a file, held with the box closed too
//   carbonian-voice auto|quit       auto listening on or off, the box closed
// Keys in the box: space talk, a auto, m mute, q quit. ~/.config/carbonian/voice.conf: "key value" lines (home, mic,
// mode ptt|auto, speak on|off, llm, whisper, llm-model, whisper-model, voice).
mod audio;
mod core;
mod http;
mod mcp;

use audio::Shared;
use carbonian_widget::common::{self, A, B, BAD, D, R, WARN};
use core::Event;
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::Arc;
use std::time::{Duration, Instant};

// the agent's mute: a file, so it holds with the box closed or restarted, and a Stream Deck key can show it
// (deck.conf: key N on ~/.local/state/carbonian/voice-muted)
fn mute_file() -> std::path::PathBuf {
    let home = std::env::var("HOME").unwrap_or_default();
    let state = std::env::var("XDG_STATE_HOME").unwrap_or_else(|_| format!("{home}/.local/state"));
    std::path::PathBuf::from(state).join("carbonian/voice-muted")
}

fn muted() -> bool {
    mute_file().exists()
}

fn set_muted(on: bool) {
    let f = mute_file();
    if on {
        if let Some(d) = f.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let _ = std::fs::write(&f, "");
    } else {
        let _ = std::fs::remove_file(&f);
    }
}

// carbonian-voice mute [on|off|toggle]: needs no box
fn mute_command(arg: Option<&str>) -> i32 {
    match arg {
        Some("on") => set_muted(true),
        Some("off") => set_muted(false),
        Some("toggle") | None => set_muted(!muted()),
        Some(_) => {
            eprintln!("usage: carbonian-voice mute [on|off|toggle]");
            return 2;
        }
    }
    println!("ok {}", if muted() { "muted" } else { "listening" });
    0
}

// carbonian-voice open: the box in a window of its own; the service's (tmux session voice) when it runs, else a new one
fn open() -> i32 {
    let running = Command::new("tmux").args(["has-session", "-t", "voice"]).stderr(Stdio::null()).status().is_ok_and(|s| s.success());
    let mut cmd = Command::new("carbonian-foot");
    cmd.args(["-a", "carbonian-voice", "-t", "Voz", "-s", "10", "--"]);
    if running {
        cmd.args(["tmux", "attach", "-t", "voice"]);
    } else {
        cmd.arg("carbonian-voice");
    }
    i32::from(!cmd.status().is_ok_and(|s| s.success()))
}

fn sock() -> String {
    format!("{}/carbonian-voice.sock", std::env::var("XDG_RUNTIME_DIR").unwrap_or_else(|_| "/tmp".into()))
}

#[derive(Debug)]
struct Conf(HashMap<String, String>);

impl Conf {
    fn load() -> Conf {
        let home = std::env::var("HOME").unwrap_or_default();
        let mut m = HashMap::new();
        for f in ["/etc/carbonian/voice.conf".to_string(), format!("{home}/.config/carbonian/voice.conf")] {
            for line in std::fs::read_to_string(f).unwrap_or_default().lines() {
                let line = line.trim();
                if line.starts_with('#') {
                    continue;
                }
                if let Some((k, v)) = line.split_once(char::is_whitespace) {
                    m.insert(k.to_string(), v.trim().to_string());
                }
            }
        }
        Conf(m)
    }
    fn get(&self, k: &str, default: &str) -> String {
        self.0.get(k).cloned().unwrap_or_else(|| default.to_string())
    }
    fn home(&self) -> String {
        let h = std::env::var("HOME").unwrap_or_default();
        self.get("home", &format!("{h}/.cache/carbonian-voice")).replace('~', &h)
    }
    fn path(&self, k: &str, default: &str) -> String {
        let v = self.get(k, &format!("{}/{default}", self.home()));
        v.replace('~', &std::env::var("HOME").unwrap_or_default())
    }
}

// the servers this box started (those already running are left alone), stopped with it
#[derive(Debug, Default)]
struct Servers(Vec<Child>);

impl Drop for Servers {
    fn drop(&mut self) {
        for c in &mut self.0 {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

fn port_of(url: &str) -> String {
    url.rsplit(':').next().unwrap_or_default().trim_end_matches('/').to_string()
}

fn start_servers(conf: &Conf, llm: &str, whisper: &str, ui: &mpsc::Sender<Event>) -> Result<Servers, String> {
    let home = conf.home();
    let mut s = Servers::default();
    let log = |name: &str| std::fs::File::create(format!("{home}/{name}.log")).map_or_else(|_| Stdio::null(), Stdio::from);
    if !http::alive(&format!("{whisper}/")) {
        let _ = ui.send(Event::State("carregando o whisper"));
        let bin = format!("{home}/src/whisper.cpp/build/bin/whisper-server");
        let model = conf.path("whisper-model", "models/ggml-large-v3-turbo-q5_0.bin");
        let c = Command::new(&bin)
            .args(["-m", &model, "-l", "pt", "--host", "127.0.0.1", "--port", &port_of(whisper), "-nt"])
            .stdin(Stdio::null()).stdout(log("whisper-server")).stderr(log("whisper-server.err"))
            .spawn().map_err(|e| format!("{bin}: {e}"))?;
        s.0.push(c);
    }
    if !http::alive(&format!("{llm}/health")) {
        let _ = ui.send(Event::State("carregando o modelo"));
        let bin = format!("{home}/src/llama.cpp/build/bin/llama-server");
        let model = conf.path("llm-model", "models/Qwen3-8B-Q4_K_M.gguf");
        // 8 GB of VRAM: one slot and 10k of context leave room for whisper
        let c = Command::new(&bin)
            .args(["-m", &model, "--host", "127.0.0.1", "--port", &port_of(llm), "-ngl", "99", "-c", "10240", "--parallel", "1",
                "-b", "1024", "-ub", "512", "-fa", "on", "-ctk", "q8_0", "-ctv", "q8_0", "--jinja"])
            .stdin(Stdio::null()).stdout(log("llama-server")).stderr(log("llama-server.err"))
            .spawn().map_err(|e| format!("{bin}: {e}"))?;
        s.0.push(c);
    }
    let start = Instant::now();
    while !(http::alive(&format!("{whisper}/")) && http::alive(&format!("{llm}/health"))) {
        if start.elapsed() > Duration::from_secs(180) {
            return Err(format!("the servers did not come up (logs in {home})"));
        }
        std::thread::sleep(Duration::from_millis(500));
    }
    Ok(s)
}

#[derive(Debug, Default)]
struct View {
    state: String,
    heard: String,
    tool: String,
    reply: String,
    error: String,
}

fn wrap(text: &str, width: usize, lines: usize) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in text.split_whitespace() {
        if !cur.is_empty() && cur.chars().count() + 1 + w.chars().count() > width {
            out.push(std::mem::take(&mut cur));
        }
        if !cur.is_empty() {
            cur.push(' ');
        }
        cur.push_str(w);
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    if out.len() > lines {
        out.truncate(lines);
        if let Some(l) = out.last_mut() {
            *l = format!("{}…", common::cut(l, width.saturating_sub(1)));
        }
    }
    out.into_iter().map(|l| common::cut(&l, width)).collect()
}

fn frame(v: &View, sh: &Shared, cols: usize, rows: usize) -> Vec<String> {
    let w = cols.max(24);
    let inner = w - 4;
    let mode = if sh.auto.load(Ordering::Relaxed) { "auto" } else { "apertar e falar" };
    let title = " voz ";
    let fill = w.saturating_sub(4 + title.chars().count() + mode.chars().count() + 2);
    let mut out = vec![format!("{D}╭─{R}{B}{title}{R}{D}{}{R} {D}{mode}{R} {D}╮{R}", "─".repeat(fill))];
    let row = |s: String, visible: usize| format!("{D}│{R} {s}{} {D}│{R}", " ".repeat(inner.saturating_sub(visible)));
    // the microphone: its glyph's colour says what it does, the bar how loud it is
    let muted = sh.muted.load(Ordering::Relaxed);
    let listening = sh.listening();
    let speech = sh.speech.load(Ordering::Relaxed);
    let (glyph, colour) = if !sh.alive.load(Ordering::Relaxed) || muted {
        ("○", BAD)
    } else if speech && listening {
        ("◉", B)
    } else if listening {
        ("●", A)
    } else {
        ("●", D)
    };
    let state = if muted { "mudo".to_string() } else if listening { if speech { "ouvindo…".into() } else { "ouvindo".into() } } else { v.state.clone() };
    let bar_w = inner.saturating_sub(state.chars().count() + 4).min(24);
    let level = ((sh.level_db() + 70.0) / 60.0).clamp(0.0, 1.0);   // -70 to -10 dB
    let lit = (level * bar_w as f32).round() as usize;
    let bar = format!("{}{}{R}{D}{}{R}", if listening { A } else { D }, "▮".repeat(lit), "▯".repeat(bar_w - lit));
    out.push(row(format!("{colour}{glyph}{R} {state}  {bar}"), 2 + state.chars().count() + 2 + bar_w));
    let body_rows = rows.saturating_sub(4).max(3);
    let mut body: Vec<(String, usize)> = Vec::new();
    if !v.heard.is_empty() {
        for (i, l) in wrap(&v.heard, inner - 6, 2).into_iter().enumerate() {
            let n = l.chars().count() + 6;
            body.push((format!("{D}{}{R}{l}", if i == 0 { "você: " } else { "      " }), n));
        }
    }
    if !v.tool.is_empty() {
        let l = common::cut(&v.tool, inner - 2);
        body.push((format!("{D}→ {l}{R}"), l.chars().count() + 2));
    }
    if !v.reply.is_empty() {
        for l in wrap(&v.reply, inner, body_rows.saturating_sub(body.len() + usize::from(!v.error.is_empty())).max(1)) {
            let n = l.chars().count();
            body.push((format!("{A}{l}{R}"), n));
        }
    }
    if !v.error.is_empty() {
        let l = common::cut(&v.error, inner);
        body.push((format!("{WARN}{l}{R}"), l.chars().count()));
    }
    body.truncate(body_rows);
    while body.len() < body_rows {
        body.push((String::new(), 0));
    }
    out.extend(body.into_iter().map(|(s, n)| row(s, n)));
    let keys = common::cut("espaço falar · a auto · m mudo · q sair", inner);
    out.push(row(format!("{D}{keys}{R}"), keys.chars().count()));
    out.push(format!("{D}╰{}╯{R}", "─".repeat(w - 2)));
    out
}

fn control(word: &str) -> i32 {
    let Ok(mut s) = UnixStream::connect(sock()) else {
        eprintln!("carbonian-voice: no box running ({})", sock());
        return 3;
    };
    let _ = writeln!(s, "{word}");
    let mut line = String::new();
    let _ = BufReader::new(s).read_line(&mut line);
    print!("{line}");
    i32::from(!line.starts_with("ok"))
}

fn act(word: &str, sh: &Shared, quit: &AtomicBool) -> &'static str {
    let flip = |b: &AtomicBool| b.store(!b.load(Ordering::Relaxed), Ordering::Relaxed);
    match word {
        "talk" => sh.armed.store(true, Ordering::Relaxed),
        "auto" => flip(&sh.auto),
        "mute" => set_muted(!muted()),
        "quit" => quit.store(true, Ordering::Relaxed),
        "state" => {}
        _ => return "error: talk, auto, mute, quit or state",
    }
    if sh.muted.load(Ordering::Relaxed) { "ok muted" } else if sh.auto.load(Ordering::Relaxed) { "ok auto" } else { "ok ptt" }
}

fn serve(sh: Arc<Shared>, quit: Arc<AtomicBool>) {
    let path = sock();
    if UnixStream::connect(&path).is_ok() {
        eprintln!("carbonian-voice: a box runs already");
        std::process::exit(1);
    }
    let _ = std::fs::remove_file(&path);
    let Ok(l) = UnixListener::bind(&path) else { return };
    std::thread::spawn(move || {
        for s in l.incoming().flatten() {
            let mut line = String::new();
            let mut r = BufReader::new(&s);
            if r.read_line(&mut line).is_ok() {
                let reply = act(line.trim(), &sh, &quit);
                let _ = writeln!(&s, "{reply}");
            }
        }
    });
}

fn readable(ms: i32) -> bool {
    let mut p = libc::pollfd { fd: 0, events: libc::POLLIN, revents: 0 };
    // SAFETY: one pollfd of ours
    unsafe { libc::poll(&raw mut p, 1, ms) > 0 }
}

#[allow(clippy::too_many_lines)]   // the box's setup and loop, in order
fn main() {
    let arg = std::env::args().nth(1).unwrap_or_default();
    match arg.as_str() {
        "--version" => {
            println!("carbonian-voice {}", env!("CARGO_PKG_VERSION"));
            return;
        }
        "mute" => std::process::exit(mute_command(std::env::args().nth(2).as_deref())),
        "open" => std::process::exit(open()),
        "talk" | "auto" | "quit" | "state" => std::process::exit(control(&arg)),
        "" => {}
        _ => {
            eprintln!("usage: carbonian-voice [open|talk|auto|mute [on|off|toggle]|quit|state]");
            std::process::exit(2);
        }
    }
    let conf = Conf::load();
    let shared = Arc::new(Shared::default());
    shared.auto.store(conf.get("mode", "ptt") == "auto", Ordering::Relaxed);
    let quit = Arc::new(AtomicBool::new(false));
    serve(shared.clone(), quit.clone());
    let (ui_tx, ui_rx) = mpsc::channel::<Event>();
    let (heard_tx, heard_rx) = mpsc::channel();
    let mic = std::env::var("CARBONIAN_VOICE_MIC").ok().or_else(|| Some(conf.get("mic", ""))).filter(|m| !m.is_empty());
    audio::listen(mic, shared.clone(), heard_tx);

    let llm = conf.get("llm", "http://127.0.0.1:8091");
    let whisper = conf.get("whisper", "http://127.0.0.1:8092");
    let cfg = core::Config {
        llm: llm.clone(),
        whisper: whisper.clone(),
        piper: vec![conf.path("piper", "venv/bin/piper"), "-m".into(), conf.path("voice", "models/pt_BR-faber-medium.onnx")],
        speak: conf.get("speak", "on") != "off",
    };
    // the servers and the tools come up behind the box: it shows the microphone at once
    let servers: Arc<std::sync::Mutex<Option<Servers>>> = Arc::default();
    {
        let (ui, sh, servers) = (ui_tx.clone(), shared.clone(), servers.clone());
        std::thread::spawn(move || {
            sh.busy.store(true, Ordering::Relaxed);
            match start_servers(&Conf::load(), &llm, &whisper, &ui) {
                Ok(s) => *servers.lock().expect("lock") = Some(s),
                Err(e) => {
                    let _ = ui.send(Event::Error(e));
                    return;
                }
            }
            let _ = ui.send(Event::State("abrindo as ferramentas"));
            match mcp::Mcp::start(&std::env::var("CARBONIAN_MCP").unwrap_or_else(|_| "carbonian-mcp".into())) {
                Ok(m) => {
                    let _ = ui.send(Event::State("pronto"));
                    sh.busy.store(false, Ordering::Relaxed);
                    core::Core::new(cfg, m, sh, ui, set_muted).run(&heard_rx);
                }
                Err(e) => {
                    let _ = ui.send(Event::Error(e));
                }
            }
        });
    }

    let _cb = common::Cbreak::on();
    let mut painter = common::Painter::default();
    let mut view = View { state: "começando".into(), ..View::default() };
    let mut last = (0, 0);
    // a log of what happened (home/voice.log): the events, and the level and state once a second
    let mut log = std::fs::OpenOptions::new().create(true).append(true).open(format!("{}/voice.log", conf.home())).ok();
    let mut note = |line: &str| {
        if let Some(f) = log.as_mut() {
            let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
            let _ = writeln!(f, "{t} {line}");
        }
    };
    let mut tick = Instant::now();
    while !quit.load(Ordering::Relaxed) {
        if tick.elapsed() >= Duration::from_secs(1) {
            tick = Instant::now();
            note(&format!("level {:.0} dB listening={} speech={} armed={} muted={} busy={}", shared.level_db(), shared.listening(),
                shared.speech.load(Ordering::Relaxed), shared.armed.load(Ordering::Relaxed), shared.muted.load(Ordering::Relaxed), shared.busy.load(Ordering::Relaxed)));
        }
        shared.muted.store(muted(), Ordering::Relaxed);   // the file, as carbonian-voice mute or the deck left it
        while let Ok(e) = ui_rx.try_recv() {
            note(&format!("{e:?}"));
            match e {
                Event::State(s) => view.state = s.into(),
                Event::Heard(h) => {
                    view.heard = h;
                    view.tool.clear();
                    view.reply.clear();
                    view.error.clear();
                }
                Event::Tool(t) => view.tool = t,
                Event::Reply(r) => view.reply = r,
                Event::Error(e) => view.error = e,
            }
        }
        let (cols, rows) = common::size((44, 10));
        painter.paint(&frame(&view, &shared, cols, rows), (cols, rows) != last);
        last = (cols, rows);
        if readable(60) {
            for k in common::read_keys().chars() {
                let word = match k {
                    ' ' => "talk",
                    'a' => "auto",
                    'm' => "mute",
                    'q' => "quit",
                    _ => continue,
                };
                act(word, &shared, &quit);
            }
        }
    }
    print!("\x1b[2J\x1b[H");
    let _ = std::fs::remove_file(sock());
    drop(servers.lock().map(|mut s| s.take()));
}
