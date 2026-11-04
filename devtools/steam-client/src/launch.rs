//! Starting a game. Most run straight on Wayland; one marked `x11 APPID` in steam.conf runs inside an Xwayland
//! of its own: rootful (one window holding the X screen), fullscreen, `-terminate 10` (it ends 10 s after its last client
//! goes), and stopped here when the game ends anyway. No X server outlives its game.
//!
//! The Xwayland is carbonian-xcontainer's (carbonian-xcontainer(7): Debian's Xwayland in a bubblewrap container,
//! the system having no X server), else one on the PATH.

use crate::install::Plan;
use crate::sys;
use std::os::unix::net::UnixStream;
use std::path::Path;
use std::process::{Command, ExitStatus, Stdio};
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
pub fn run_x11(plan: &Plan) -> Result<ExitStatus, String> {
    let n = free_display().ok_or("no free X display number (:7 to :99 all taken)")?;
    let xwayland = if Path::new(XCONTAINER).exists() { XCONTAINER } else { "Xwayland" };
    let mut xw = Command::new(xwayland)
        .args([format!(":{n}").as_str(), "-fullscreen", "-terminate", "10"])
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
    let status = plan
        .command()
        .env_remove("WAYLAND_DISPLAY")
        .env("DISPLAY", &display)
        // SDL3 and SDL2 spell it differently; both would otherwise prefer Wayland.
        .env("SDL_VIDEO_DRIVER", "x11")
        .env("SDL_VIDEODRIVER", "x11")
        .status()
        .map_err(|e| format!("{}: {e}", plan.exe.display()));
    sys::terminate(xw.id());
    let _ = xw.wait();
    // killed with its container, it could not take its socket away
    let _ = std::fs::remove_file(&socket);
    let _ = std::fs::remove_file(format!("/tmp/.X{n}-lock"));
    status
}
