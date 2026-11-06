//! carbonian-games: your game library. The games of your Steam account, without the Steam client: `SteamCMD`
//! (Valve's tool, with your own cached login) downloads them; this lists them, installs them into ~/steamapps
//! and runs them.
//! Plan: carbonian-control/plans/steam-client.md.

mod conf;
mod cover;
mod downloads;
mod install;
mod launch;
mod setup;
mod library;
mod local;
mod steamcmd;
mod sys;
mod tui;
mod vdf;

use library::{Game, Runs};
use std::fmt::Write as _;
use std::io::Write as _;
use std::process::ExitCode;

const USAGE: &str = "\
usage: carbonian-games [COMMAND [ARGS]]

  (no command)       the screen: the games, what is installed, installing one
  setup              fetch what is missing: SteamCMD and the runtime it runs in (Valve's downloads)
  login [ACCOUNT]    log SteamCMD in, once (it asks for the password itself, and keeps the login)
  refresh            ask SteamCMD for the account's games (its saved login)
  list [--all]       the native Linux games (--all: every game, with how it runs)
  info GAME          a game's details
  install GAME       download a game into the library folder (~/steamapps)
  update [GAME]      update one game, or all installed ones
  run [--dry-run] GAME
                     start a game (--dry-run: print the command)
  status             the installed games, their size and build
  cover GAME         a game's cover, in sixel, on this terminal
  uninstall GAME     remove a game from ~/steamapps

GAME is an appid or a name (a unique part of it is enough).
";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        None => done(screen()),
        Some("-h" | "--help" | "help") => {
            print!("{USAGE}");
            ExitCode::SUCCESS
        }
        Some("-V" | "--version") => {
            println!("carbonian-games {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("setup") => done(setup::setup(&conf())),
        Some("login") => done(match &args[1..] {
            [] => setup::login(&conf(), None),
            [a] => setup::login(&conf(), Some(a)),
            _ => Err("usage: login [ACCOUNT]".into()),
        }),
        Some("refresh") => done(refresh()),
        Some("list") => done(list(&args[1..])),
        Some("install") => done(install_cmd(&args[1..])),
        Some("run") => done(run(&args[1..])),
        Some("info") => done(info(&args[1..])),
        Some("update") => done(update(&args[1..])),
        Some("status") => done(status(&args[1..])),
        Some("uninstall") => done(uninstall(&args[1..])),
        Some("cover") => done(cover_cmd(&args[1..])),
        Some(other) => {
            eprintln!("carbonian-games: unknown command {other:?}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn done(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("carbonian-games: {e}");
            ExitCode::FAILURE
        }
    }
}

fn conf() -> conf::Conf {
    let mut problems = Vec::new();
    let c = conf::Conf::load(&mut problems);
    for p in problems {
        eprintln!("carbonian-games: {p}");
    }
    c
}

fn refresh() -> Result<(), String> {
    let games = library::refresh(&conf(), &mut |what| eprintln!("steamcmd: {what}..."))?;
    let native = games.iter().filter(|g| g.runs == Runs::Native).count();
    println!("{} games, {native} native Linux ({})", games.len(), library::cache_path().display());
    Ok(())
}

/// The games `refresh` kept, or the hint to run it.
fn games() -> Result<Vec<Game>, String> {
    library::with_local(library::load()?, &conf()).ok_or_else(|| "no games known yet: carbonian-games refresh".to_owned())
}

fn list(args: &[String]) -> Result<(), String> {
    let all = match args {
        [] => false,
        [a] if a == "--all" => true,
        _ => return Err("usage: list [--all]".into()),
    };
    let games = games()?;
    let mut text = String::new();
    let mut shown = None;
    for g in games.iter().filter(|g| all || g.runs == Runs::Native) {
        if all && shown != Some(g.runs) {
            let n = games.iter().filter(|o| o.runs == g.runs).count();
            let _ = writeln!(text, "{}== {} ({n})", if shown.is_some() { "\n" } else { "" }, g.runs.label());
            shown = Some(g.runs);
        }
        let _ = writeln!(text, "{:>8}  {}{}", g.appid, g.name, if g.demo { " [demo]" } else { "" });
    }
    // A closed pipe (`| head`) is the reader's choice, not an error.
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
    Ok(())
}

fn screen() -> Result<(), String> {
    let conf = conf();
    let games = match library::with_local(library::load()?, &conf) {
        Some(g) => g,
        None => library::refresh(&conf, &mut |what| eprintln!("steamcmd: {what}..."))?,
    };
    tui::run(conf, games)
}

/// A game by appid, exact name, or a part of its name that only one game has (case aside).
fn resolve<'a>(games: &'a [Game], what: &str) -> Result<&'a Game, String> {
    if let Ok(id) = what.parse::<u32>()
        && let Some(g) = games.iter().find(|g| g.appid == id)
    {
        return Ok(g);
    }
    // a game outside Steam by its games.conf ID
    if local::valid_id(what)
        && let Some(g) = games.iter().find(|g| g.local.is_some() && g.appid == local::appid(what))
    {
        return Ok(g);
    }
    let w = what.to_lowercase();
    if let Some(g) = games.iter().find(|g| g.name.to_lowercase() == w) {
        return Ok(g);
    }
    let hits: Vec<&Game> = games.iter().filter(|g| g.name.to_lowercase().contains(&w)).collect();
    match hits.as_slice() {
        [g] => Ok(g),
        [] => Err(format!("no game {what:?} in the account (refresh, if it is new)")),
        many => {
            let names: Vec<String> = many.iter().take(10).map(|g| format!("  {:>8}  {}", g.appid, g.name)).collect();
            Err(format!("{what:?} could be:\n{}", names.join("\n")))
        }
    }
}

fn install_cmd(args: &[String]) -> Result<(), String> {
    let [what] = args else { return Err("usage: install GAME".into()) };
    let conf = conf();
    let games = games()?;
    let g = resolve(&games, what)?;
    install_one(&conf, g)
}

/// Downloads (or updates: SteamCMD fetches only what changed, and checks the rest) one game.
fn install_one(conf: &conf::Conf, g: &Game) -> Result<(), String> {
    if g.runs != Runs::Native {
        return Err(format!("{}: only native Linux games for now ({})", g.name, g.runs.label()));
    }
    eprintln!("{} ({}) -> {}", g.name, g.appid, install::game_dir(conf, g).display());
    let tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let r = install::install(
        conf,
        g,
        &mut |l| match install::progress(l) {
            Some(p) if tty => eprint!(
                "\r\x1b[K{} {:.1}% ({} / {})",
                p.what,
                p.percent,
                install::human(p.done),
                install::human(p.total)
            ),
            None if l.starts_with("Success!") || l.starts_with("ERROR!") => {
                eprintln!("{}{}", if tty { "\r\x1b[K" } else { "" }, l.trim());
            }
            _ => {}
        },
        &mut |_| (),
    );
    r?;
    if let install::State::Installed { bytes, build } = install::state(conf, g) {
        println!("{}: installed, {} (build {build})", g.name, install::human(bytes));
    }
    Ok(())
}

fn run(args: &[String]) -> Result<(), String> {
    let (dry, what) = match args {
        [w] => (false, w),
        [d, w] | [w, d] if d == "--dry-run" => (true, w),
        _ => return Err("usage: run [--dry-run] GAME".into()),
    };
    let conf = conf();
    let games = games()?;
    let plan = install::plan(&conf, resolve(&games, what)?)?;
    if dry {
        println!("{}", plan.shell());
        return Ok(());
    }
    if let Some(size) = plan.x11 {
        let st = launch::run_x11(&plan, size)?;
        return if st.success() { Ok(()) } else { Err(format!("{} ended: {st}", plan.exe.display())) };
    }
    let e = std::os::unix::process::CommandExt::exec(&mut plan.command());
    Err(format!("{}: {e}", plan.exe.display()))
}

fn update(args: &[String]) -> Result<(), String> {
    let conf = conf();
    let games = games()?;
    let todo: Vec<&Game> = match args {
        [what] => vec![resolve(&games, what)?],
        [] => games.iter().filter(|g| g.local.is_none() && matches!(install::state(&conf, g), install::State::Installed { .. })).collect(),
        _ => return Err("usage: update [GAME]".into()),
    };
    if todo.is_empty() {
        println!("no game installed in {}", conf.library.display());
    }
    let mut failed = 0;
    for g in todo {
        if let Err(e) = install_one(&conf, g) {
            eprintln!("carbonian-games: {}: {e}", g.name);
            failed += 1;
        }
    }
    if failed == 0 { Ok(()) } else { Err(format!("{failed} game(s) not updated")) }
}

fn status(args: &[String]) -> Result<(), String> {
    if !args.is_empty() {
        return Err("usage: status".into());
    }
    let conf = conf();
    let games = games()?;
    let mut text = String::new();
    let mut total = 0;
    for g in &games {
        match install::state(&conf, g) {
            install::State::Installed { bytes, build } => {
                total += bytes;
                let _ = writeln!(text, "{:>8}  {:<40} {:>9}  build {build}", g.appid, g.name, install::human(bytes));
            }
            install::State::Partial => {
                let _ = writeln!(text, "{:>8}  {:<40} {:>9}  (install again to finish it)", g.appid, g.name, "partial");
            }
            install::State::Absent => {}
        }
    }
    let _ = writeln!(text, "{} in {}", install::human(total), conf.library.display());
    let _ = std::io::stdout().lock().write_all(text.as_bytes());
    Ok(())
}

fn uninstall(args: &[String]) -> Result<(), String> {
    let [what] = args else { return Err("usage: uninstall GAME".into()) };
    let conf = conf();
    let games = games()?;
    let g = resolve(&games, what)?;
    let freed = install::uninstall(&conf, g)?;
    println!("{}: removed, {} freed", g.name, install::human(freed));
    Ok(())
}

fn info(args: &[String]) -> Result<(), String> {
    let [what] = args else { return Err("usage: info GAME".into()) };
    let conf = conf();
    let games = games()?;
    let g = resolve(&games, what)?;
    let mut t = String::new();
    let _ = writeln!(t, "{} ({}){}", g.name, g.appid, if g.demo { " [demo]" } else { "" });
    let _ = writeln!(t, "  runs        {}", g.runs.label());
    let _ = writeln!(t, "  folder      {}", install::game_dir(&conf, g).display());
    let state = match install::state(&conf, g) {
        install::State::Installed { bytes, build } => format!("installed, {} (build {build})", install::human(bytes)),
        install::State::Partial => "partial (install again to finish it)".into(),
        install::State::Absent => "not installed".into(),
    };
    let _ = writeln!(t, "  state       {state}");
    for l in &g.launch {
        let _ = writeln!(t, "  launch      {} {}", l.executable, l.arguments);
    }
    if let Some(o) = conf.games.get(&g.appid) {
        if o.x11 {
            let _ = writeln!(t, "  games.conf  x11 (its own Xwayland, a window)");
        }
        for (k, v) in &o.env {
            let _ = writeln!(t, "  games.conf  env {k}={v}");
        }
        if !o.args.is_empty() {
            let _ = writeln!(t, "  games.conf  args {}", o.args);
        }
    }
    if let Ok(plan) = install::plan(&conf, g) {
        let _ = writeln!(t, "  starts as   {}", plan.shell());
    }
    if g.local.is_none() {
        let _ = writeln!(t, "  store       https://store.steampowered.com/app/{}", g.appid);
    }
    let _ = std::io::stdout().lock().write_all(t.as_bytes());
    Ok(())
}

fn cover_cmd(args: &[String]) -> Result<(), String> {
    let [what] = args else { return Err("usage: cover GAME".into()) };
    let games = games()?;
    let g = resolve(&games, what)?;
    // a third of the terminal's width in pixels, when it says; 300 pixels otherwise
    let w = sys::term_size(1).map_or(300, |(_, (xp, _))| if xp > 0 { usize::from(xp) / 3 } else { 300 });
    let six = cover::sixel(g.appid, w, w * 3 / 2).ok_or_else(|| format!("{}: Steam has no picture of it", g.name))?;
    let mut out = std::io::stdout().lock();
    let _ = out.write_all(&six);
    let _ = writeln!(out, "\n{} ({})", g.name, g.appid);
    Ok(())
}
