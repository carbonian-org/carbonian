//! carbonian-steam-client: a Steam library without the Steam client. `SteamCMD` (the user's own cached login)
//! downloads; this lists the account's native Linux games, installs them into ~/steamapps and runs them.
//! Plan: carbonian-control/plans/steam-client.md.

mod conf;
mod install;
mod launch;
mod library;
mod steamcmd;
mod sys;
mod tui;
mod vdf;

use library::{Game, Runs};
use std::fmt::Write as _;
use std::io::Write as _;
use std::process::ExitCode;

const USAGE: &str = "\
usage: carbonian-steam-client [COMMAND [ARGS]]

  (no command)       the screen: the games, what is installed, installing one
  refresh            ask SteamCMD for the account's games (its cached login)
  list [--all]       the native Linux games (--all: every game, with how it runs)
  info GAME          a game's details
  install GAME       download a game into the library folder (~/steamapps)
  update [GAME]      update one game, or all installed ones
  run [--dry-run] GAME
                     start a game (--dry-run: print the command)
  status             the installed games, their size and build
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
            println!("carbonian-steam-client {}", env!("CARGO_PKG_VERSION"));
            ExitCode::SUCCESS
        }
        Some("refresh") => done(refresh()),
        Some("list") => done(list(&args[1..])),
        Some("install") => done(install_cmd(&args[1..])),
        Some("run") => done(run(&args[1..])),
        Some(cmd @ ("info" | "update" | "status" | "uninstall")) => {
            eprintln!("carbonian-steam-client: {cmd}: not written yet");
            ExitCode::FAILURE
        }
        Some(other) => {
            eprintln!("carbonian-steam-client: unknown command {other:?}\n\n{USAGE}");
            ExitCode::from(2)
        }
    }
}

fn done(r: Result<(), String>) -> ExitCode {
    match r {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("carbonian-steam-client: {e}");
            ExitCode::FAILURE
        }
    }
}

fn conf() -> conf::Conf {
    let mut problems = Vec::new();
    let c = conf::Conf::load(&mut problems);
    for p in problems {
        eprintln!("carbonian-steam-client: {p}");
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
    library::load()?.ok_or_else(|| "no games known yet: carbonian-steam-client refresh".to_owned())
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
    let games = match library::load()? {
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
    if g.runs != Runs::Native {
        return Err(format!("{}: only native Linux games for now ({})", g.name, g.runs.label()));
    }
    eprintln!("{} ({}) -> {}", g.name, g.appid, install::game_dir(&conf, g).display());
    let tty = std::io::IsTerminal::is_terminal(&std::io::stderr());
    let r = install::install(
        &conf,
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
    if let install::State::Installed { bytes, build } = install::state(&conf, g) {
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
