//! carbonian-strudel: live coding patterns in the terminal (docs/strudel.md).

mod clap;
mod controls;
mod editor;
mod frac;
mod lang;
mod maps;
mod midi;
mod ops;
mod mini;
mod pattern;
mod play;
mod random;
mod rig;
mod scales;
mod sys;
mod tonal;
mod voicings;
mod time;
mod tui;
mod value;
mod viz;

use frac::Frac;

/// Note names as MIDI numbers (the differential test compares numbers: the JavaScript side does the same).
fn notes_as_numbers(v: &value::Value) -> value::Value {
    use value::Value;
    match v {
        Value::Str(s) => lang::note_number(s).map_or_else(|| v.clone(), Value::Num),
        Value::Map(m) => {
            let mut out = (**m).clone();
            if let Some(Value::Str(s)) = out.get("note").cloned()
                && let Some(n) = lang::note_number(&s)
            {
                out.insert("note".to_owned(), Value::Num(n));
            }
            Value::Map(std::sync::Arc::new(out))
        }
        _ => v.clone(),
    }
}

/// `query EXPR BEGIN END`: the events of the program between two cycles, one per line (what the differential
/// test compares with the JavaScript engine).
fn query(args: &[String]) -> Result<(), String> {
    let [src, b, e] = args else { return Err("usage: carbonian-strudel query 'PROGRAM' BEGIN END".into()) };
    let prog = lang::run(src)?;
    let (b, e) = (Frac::from_f64(b.parse().map_err(|_| "BEGIN is a number")?), Frac::from_f64(e.parse().map_err(|_| "END is a number")?));
    let mut lines: Vec<(Frac, String)> = prog
        .pattern
        .query_arc(b, e)
        .iter()
        .map(|h| {
            let w = h.whole_or_part();
            let whole = h.whole.map_or("~".into(), |w| format!("{} {}", w.begin.show(), w.end.show()));
            let _ = w;
            (h.part.begin, format!("{whole} | {} {} | {}", h.part.begin.show(), h.part.end.show(), notes_as_numbers(&h.value).json()))
        })
        .collect();
    lines.sort();
    // STRUDEL_STEPS=1: the step count first, as tests/diff-steps.sh compares it
    if std::env::var_os("STRUDEL_STEPS").is_some() {
        println!("steps: {}", prog.pattern.steps().map_or("undef".to_owned(), Frac::show));
    }
    for (_, l) in lines {
        println!("{l}");
    }
    Ok(())
}

/// `[--to PORT] [FILE]`: the editor.
fn edit(args: &[String]) -> Result<(), String> {
    let (mut file, mut dest, mut drums) = (None, None, None);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--to" => dest = Some(it.next().ok_or("--to needs a MIDI port (part of its name, or client:port)")?.clone()),
            "--drums" => drums = Some(it.next().ok_or("--drums needs a MIDI port")?.clone()),
            "-h" | "--help" => return Err("usage: carbonian-strudel [--to PORT] [--drums PORT] [FILE]   |   query 'PROGRAM' BEGIN END   |   play 'PROGRAM' [--to PORT] [--drums PORT] [--secs N]   (man carbonian-strudel)".into()),
            f => file = Some(std::path::PathBuf::from(f)),
        }
    }
    tui::run(tui::Options { file, dest, drums })
}

/// `play 'PROGRAM' [--to PORT] [--drums PORT] [--secs N]`: plays a program through MIDI for N seconds (a test of the whole line
/// before the editor exists).
fn play_cmd(args: &[String]) -> Result<(), String> {
    let (mut src, mut to, mut drums, mut secs) = (None, None, None, 8.0_f64);
    let mut it = args.iter();
    while let Some(a) = it.next() {
        match a.as_str() {
            "--to" => to = it.next().cloned(),
            "--drums" => drums = it.next().cloned(),
            "--secs" => secs = it.next().and_then(|s| s.parse().ok()).ok_or("--secs needs a number")?,
            _ => src = Some(a.clone()),
        }
    }
    let prog = lang::run(&src.ok_or("usage: carbonian-strudel play 'PROGRAM' [--to PORT] [--drums PORT] [--secs N]")?)?;
    let mut told = rig::launch(&prog.instruments)?;
    told.extend(clap::launch(&prog.claps)?);
    for t in told {
        eprintln!("carbonian-strudel: {t}");
    }
    let out = midi::Out::open(to.as_deref(), drums.as_deref())?;
    let shared = std::sync::Arc::new(std::sync::Mutex::new(play::Shared::new()));
    if let Ok(mut s) = shared.lock() {
        s.pattern = prog.pattern;
        s.cps = prog.cps.unwrap_or(0.5);
        s.playing = true;
        s.instruments = prog.instruments;
        s.generation = 1;
    }
    let stopper = shared.clone();
    std::thread::spawn(move || {
        std::thread::sleep(std::time::Duration::from_secs_f64(secs));
        if let Ok(mut s) = stopper.lock() {
            s.quit = true;
        }
    });
    play::run(&shared, &out);
    std::thread::sleep(std::time::Duration::from_millis(600));
    rig::shutdown();
    Ok(())
}

/// `clap KIND [--secs N]`: loads a CLAP plugin (`obssynth4d`, `obsdrums`, `obssynthct1`, or a path), lists its parameters and plays a chord
/// on it: the first test of the host.
fn clap_cmd(args: &[String]) -> Result<(), String> {
    let kind = args.first().ok_or("usage: carbonian-strudel clap KIND [--secs N] [--gui]")?;
    let secs: f64 = args.iter().position(|a| a == "--secs").and_then(|i| args.get(i + 1)).and_then(|s| s.parse().ok()).unwrap_or(4.0);
    let eng = clap::start_with("test", kind, args.iter().any(|a| a == "--gui"))?;
    for p in &eng.params {
        println!("{:>5}  {:<28} {:<14} {} .. {} (default {}, now {:.4})  [{}]", p.id, p.name, p.module, p.min, p.max, p.default, p.value, p.samples.join(" | "));
        if !p.choices.is_empty() {
            println!("       choices: {}", p.choices.iter().map(|(_, t)| t.as_str()).collect::<Vec<_>>().join(" | "));
        }
    }
    let now = std::time::Instant::now() + std::time::Duration::from_millis(200);
    for (i, key) in [48i16, 55, 60, 64].into_iter().enumerate() {
        let at = now + std::time::Duration::from_millis(250 * i as u64);
        eng.send(at, clap::Ev::NoteOn { key, channel: 0, velocity: 0.8 });
        eng.send(at + std::time::Duration::from_millis(2000), clap::Ev::NoteOff { key, channel: 0 });
    }
    std::thread::sleep(std::time::Duration::from_secs_f64(secs));
    clap::shutdown();
    Ok(())
}

fn main() -> std::process::ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let r = match args.first().map(String::as_str) {
        Some("play") => play_cmd(&args[1..]),
        Some("query") => query(&args[1..]),
        Some("clap") => clap_cmd(&args[1..]),
        _ => edit(&args),
    };
    match r {
        Ok(()) => std::process::ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("carbonian-strudel: {e}");
            std::process::ExitCode::FAILURE
        }
    }
}
