//! Starting a game. Most run straight on Wayland; one marked `x11 APPID` in steam.conf runs inside an Xwayland
//! of its own: rootful (one window holding the X screen) of steam.conf's `window` size (no fullscreen for now:
//! the shell's Alt+Tab cannot leave one yet), `-terminate 10` (it ends 10 s after its last client
//! goes), and stopped here when the game ends anyway. No X server outlives its game.
//!
//! The Xwayland is carbonian-xcontainer's (carbonian-xcontainer(7): Debian's Xwayland in a bubblewrap container,
//! the system having no X server), else one on the PATH.

use crate::install::Plan;
use crate::sys;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::os::unix::process::ExitStatusExt as _;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

/// carbonian-xcontainer's launcher.
const XCONTAINER: &str = "/usr/lib/carbonian/xcontainer/xwayland";

/// The first display number free (from :7, clear of the usual :0 and :1). A socket nobody answers on is
/// what an X server killed outright leaves behind: removed, with its lock, and the number taken.
fn free_display() -> Option<u32> {
    (7..100).find(|n| {
        let socket = format!("/tmp/.X11-unix/X{n}");
        let lock = format!("/tmp/.X{n}-lock");
        if Path::new(&socket).exists() {
            if UnixStream::connect(&socket).is_ok() {
                return false;
            }
            let _ = std::fs::remove_file(&socket);
            let _ = std::fs::remove_file(&lock);
            return true;
        }
        !Path::new(&lock).exists()
    })
}

/// Runs the game inside its own Xwayland and waits for it.
///
/// # Errors
/// No Xwayland, no free display, Xwayland not answering, or the game not starting.
pub fn run_x11(plan: &Plan, (w, h): (u32, u32)) -> Result<ExitStatus, String> {
    let n = free_display().ok_or("no free X display number (:7 to :99 all taken)")?;
    let xwayland = if Path::new(XCONTAINER).exists() { XCONTAINER } else { "Xwayland" };
    let mut xw = Command::new(xwayland)
        .args([format!(":{n}"), "-geometry".into(), format!("{w}x{h}"), "-terminate".into(), "10".into()])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
        .map_err(|e| format!("{xwayland}: {e} (apt install carbonian-xcontainer)"))?;
    let socket = format!("/tmp/.X11-unix/X{n}");
    let deadline = Instant::now() + Duration::from_secs(10);
    while !Path::new(&socket).exists() {
        if let Ok(Some(st)) = xw.try_wait() {
            return Err(format!("Xwayland :{n} ended before it was ready ({st})"));
        }
        if Instant::now() > deadline {
            sys::terminate(xw.id());
            let _ = xw.wait();
            return Err(format!("Xwayland :{n} did not open {socket} in 10 s"));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    let display = format!(":{n}");
    let game = plan
        .command()
        .env_remove("WAYLAND_DISPLAY")
        .env("DISPLAY", &display)
        // SDL3 and SDL2 spell it differently; both would otherwise prefer Wayland.
        .env("SDL_VIDEO_DRIVER", "x11")
        .env("SDL_VIDEODRIVER", "x11")
        .spawn();
    let status = match game {
        Ok(mut game) => Ok(wait_either(&mut game, &mut xw)),
        Err(e) => Err(format!("{}: {e}", plan.exe.display())),
    };
    sys::terminate(xw.id());
    let _ = xw.wait();
    // killed with its container, it could not take its socket away
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_file(format!("/tmp/.X{n}-lock"));
    status
}

/// Waits for the game; if its X server ends first (its window closed by its X button), the game, left with
/// no screen, is asked to stop (SIGTERM, then SIGKILL after 5 s): a game does not outlive its window either.
fn wait_either(game: &mut Child, xw: &mut Child) -> ExitStatus {
    loop {
        if let Ok(Some(st)) = game.try_wait() {
            return st;
        }
        if let Ok(Some(_)) = xw.try_wait() {
            sys::terminate(game.id());
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Ok(Some(st)) = game.try_wait() {
                    return st;
                }
                std::thread::sleep(Duration::from_millis(100));
            }
            let _ = game.kill();
            return game.wait().unwrap_or_else(|_| ExitStatus::from_raw(9));
        }
        std::thread::sleep(Duration::from_millis(200));
    }
}
