//! carbonian-widget: Carbonian's widgets, one small binary (ADR 0005: what stays running is Rust), each a subcommand
//! that draws in its pane of the widgets area with the terminal's ANSI colours (the palette decides them), and sleeps
//! with no timer while the widgets are hidden (the compositor's `watch`).
//!
//!     carbonian-widget about|calendar|glance|nowplaying|todo|weather [--once]
//!     carbonian-widget quick [--once]           the quick settings panel (carbonian-quick)
//!
//! `--once` draws one frame and exits. They replace the Python widgets of carbonian-theme (/usr/lib/carbonian/widget-*
//! now start these), and the quick settings (/usr/lib/carbonian/quick-settings).

mod about;
mod calendar;
mod common;
mod glance;
mod nowplaying;
mod quick;
mod todo;
mod weather;

const USAGE: &str = "usage: carbonian-widget about|calendar|glance|nowplaying|todo|weather|quick [--once]";

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let once = args.iter().any(|a| a == "--once");
    match args.iter().find(|a| !a.starts_with('-')).map(String::as_str) {
        Some("about") => about::main(once),
        Some("calendar") => calendar::main(once),
        Some("glance") => glance::main(once),
        Some("nowplaying") => nowplaying::main(once),
        Some("todo") => todo::main(once),
        Some("quick") => quick::main(once),
        Some("weather") => weather::main(once),
        _ if args.iter().any(|a| a == "--version") => println!("carbonian-widget {}", env!("CARGO_PKG_VERSION")),
        _ => {
            eprintln!("{USAGE}");
            std::process::exit(2);
        }
    }
}
