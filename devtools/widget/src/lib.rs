//! carbonian-widget: Carbonian's widgets, a small binary each (ADR 0005: what stays running is Rust; not one multi-call
//! binary, busybox's way: each program updated, named in ps and pgrep, and failing on its own), this library the code
//! they share. Each draws in its pane of the widgets area with the terminal's ANSI colours (the palette decides them), and sleeps
//! with no timer while the widgets are hidden (the compositor's `watch`).
//!
//!     carbonian-widget-about|-calendar|-glance|-nowplaying|-todo|-weather [--once]
//!     carbonian-quick-settings [--once]         the quick settings panel (carbonian-quick)
//!
//! `--once` draws one frame and exits. They replace the Python widgets of carbonian-theme (/usr/lib/carbonian/widget-*
//! now start these), and the quick settings (/usr/lib/carbonian/quick-settings).

pub mod about;
pub mod calendar;
pub mod common;
pub mod glance;
pub mod nowplaying;
pub mod quick;
pub mod todo;
pub mod weather;

/// A program's start: --version, --once, or its loop. Its name in ps, top and pgrep -x is the short one (the kernel
/// keeps 15 bytes: every carbonian-widget-* would read "carbonian-widge"): widget-about, quick-settings...
pub fn entry(name: &str, run: fn(bool)) {
    let short = name.strip_prefix("carbonian-").unwrap_or(name);
    if let Ok(c) = std::ffi::CString::new(short) {
        // SAFETY: PR_SET_NAME reads a NUL-ended string (cut to 15 bytes by the kernel).
        unsafe { libc::prctl(libc::PR_SET_NAME, c.as_ptr()) };
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--version") {
        println!("{name} {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Some(bad) = args.iter().find(|a| *a != "--once") {
        eprintln!("{name}: unknown {bad}\nusage: {name} [--once]");
        std::process::exit(2);
    }
    run(args.iter().any(|a| a == "--once"));
}
