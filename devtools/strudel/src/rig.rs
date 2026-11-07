//! The instruments a program asks for: `use("lead", "obssynthct1", "Harmonic Scan Lead")` starts the program
//! (with its preset) when it is not running yet, and a pattern sent `.to("lead")` goes to it.

use alsa::seq::{ClientIter, Seq};
use std::process::{Child, Command, Stdio};
use std::sync::Mutex;
use std::time::{Duration, Instant};

/// A program a program can use: its command, the name of its MIDI client, and the option that picks the preset.
struct Kind {
    app: &'static str,
    client: &'static str,
    preset_flag: &'static str,
}

const KINDS: &[Kind] = &[
    Kind { app: "obssynth4d", client: "ObsSynth4D", preset_flag: "--preset" },
    Kind { app: "obsdrums", client: "ObsDrums", preset_flag: "--kit" },
    Kind { app: "obssynthct1", client: "ObsSynthCT1", preset_flag: "--preset" },
];

/// One `use(name, app, preset)`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Instrument {
    pub name: String,
    pub app: String,
    pub preset: Option<String>,
}

impl Instrument {
    /// The MIDI client this instrument is, if the program is one we know.
    #[must_use]
    pub fn client(&self) -> Option<&'static str> {
        KINDS.iter().find(|k| k.app == self.app).map(|k| k.client)
    }
}

/// Whether a MIDI client of this name is there.
#[must_use]
pub fn client_exists(name: &str) -> bool {
    let Ok(seq) = Seq::open(None, None, false) else { return false };
    let want = name.to_lowercase();
    ClientIter::new(&seq).any(|c| c.get_name().unwrap_or("").to_lowercase() == want)
}

/// Where to look for a program: the PATH, then `$CARBONIAN_SYNTH_DIR`.
fn find_binary(app: &str) -> Option<std::path::PathBuf> {
    let dirs = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect::<Vec<_>>()).unwrap_or_default();
    let extra = std::env::var_os("CARBONIAN_SYNTH_DIR").map(std::path::PathBuf::from);
    dirs.into_iter().chain(extra).map(|d| d.join(app)).find(|p| p.is_file())
}

/// A program this one started: kept, to be replaced when the program asks for another preset, and closed on exit.
struct Spawned {
    name: String,
    app: String,
    preset: Option<String>,
    handle: Handle,
}

/// How an instrument was started: as a child of this program, or in a tmux window of its own (so that the shell docks
/// its window there, in a space of its own, and not in the pane of the editor that asked for it).
enum Handle {
    Child(Child),
    Window(String),
}

/// Runs `tmux` with these arguments; its output when it worked.
fn tmux(args: &[&str]) -> Option<String> {
    let out = Command::new("tmux").args(args).stdin(Stdio::null()).stderr(Stdio::null()).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_owned())
}

/// The program in a new tmux window (named `nickname:Instrument`, as in `keys:ObsSynth4D`, and not selected), when there is a tmux to ask; its window id.
fn start_in_window(name: &str, bin: &std::path::Path, args: &[String]) -> Option<String> {
    let mut a: Vec<String> = ["new-window", "-d", "-P", "-F", "#{window_id}", "-n", name].map(str::to_owned).to_vec();
    // the new pane gets the server's environment, not ours: the display and the runtime directory go along
    for var in ["WAYLAND_DISPLAY", "XDG_RUNTIME_DIR", "CARBONIAN_SYNTH_DIR"] {
        if let Ok(v) = std::env::var(var) {
            a.push("-e".into());
            a.push(format!("{var}={v}"));
        }
    }
    a.push(bin.to_string_lossy().into_owned());
    a.extend(args.iter().cloned());
    let refs: Vec<&str> = a.iter().map(String::as_str).collect();
    tmux(&refs).filter(|id| id.starts_with('@'))
}

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

fn stop(s: &mut Spawned) {
    match &mut s.handle {
        Handle::Child(c) => {
            let _ = c.kill();
            let _ = c.wait();
        }
        Handle::Window(id) => {
            let _ = tmux(&["kill-window", "-t", id]);
        }
    }
}

/// Whether what was started is still there.
fn alive(s: &mut Spawned) -> bool {
    match &mut s.handle {
        Handle::Child(c) => c.try_wait().ok().flatten().is_none(),
        Handle::Window(id) => tmux(&["list-windows", "-a", "-F", "#{window_id}"]).is_some_and(|l| l.lines().any(|w| w == id)),
    }
}

/// Closes what this program started (the instruments it opened for a program are not left behind).
pub fn shutdown() {
    crate::clap::shutdown();
    if let Ok(mut all) = SPAWNED.lock() {
        for s in all.iter_mut() {
            stop(s);
        }
        all.clear();
    }
}

/// Starts the programs that are not running, with their presets, and waits for each to show its MIDI port.
/// The program asks again each time it is run: what is the same is left alone, an instrument this program
/// started with another preset is replaced (the new one comes up, then the old one is closed: no gap in the
/// port), and one somebody else started is kept as it is (a preset cannot be changed from outside).
///
/// # Errors
/// An instrument that is not known, not found, or that did not come up in time.
pub fn launch(list: &[Instrument]) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    for inst in list {
        let kind = KINDS.iter().find(|k| k.app == inst.app).ok_or_else(|| {
            format!("use(\"{}\"): {} is not an instrument I know ({})", inst.name, inst.app, KINDS.iter().map(|k| k.app).collect::<Vec<_>>().join(", "))
        })?;
        let mut replaced = None;
        if let Ok(mut all) = SPAWNED.lock() {
            // gone since (closed by hand)? forget it
            all.retain_mut(alive);
            if let Some(i) = all.iter().position(|s| s.name == inst.name) {
                if all[i].app == inst.app && all[i].preset == inst.preset {
                    continue;
                }
                replaced = Some(all.remove(i));
            }
        }
        if replaced.is_none() && client_exists(kind.client) {
            said.push(format!("{} is already running", kind.client));
            continue;
        }
        if let Some(mut old) = replaced {
            // one MIDI client of a kind at a time: the old one goes first, then the new one is started
            stop(&mut old);
            let gone = Instant::now() + Duration::from_secs(3);
            while client_exists(kind.client) && Instant::now() < gone {
                std::thread::sleep(Duration::from_millis(100));
            }
        }
        let bin = find_binary(kind.app).ok_or_else(|| format!("{} is not in the PATH (or in $CARBONIAN_SYNTH_DIR)", kind.app))?;
        let args: Vec<String> = inst.preset.iter().flat_map(|p| [kind.preset_flag.to_owned(), p.clone()]).collect();
        // in a tmux window of its own when there is a tmux (the shell docks the window there); else as a child
        let handle = if let Some(id) = start_in_window(&format!("{}:{}", inst.name, kind.client), &bin, &args) {
            Handle::Window(id)
        } else {
            let mut cmd = Command::new(&bin);
            cmd.args(&args).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
            std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
            Handle::Child(cmd.spawn().map_err(|e| format!("{}: {e}", kind.app))?)
        };
        if let Ok(mut all) = SPAWNED.lock() {
            all.push(Spawned { name: inst.name.clone(), app: inst.app.clone(), preset: inst.preset.clone(), handle });
        }
        let until = Instant::now() + Duration::from_secs(8);
        while !client_exists(kind.client) {
            if Instant::now() > until {
                return Err(format!("{} did not show its MIDI port in time", kind.client));
            }
            std::thread::sleep(Duration::from_millis(150));
        }
        said.push(format!("started {}{}", kind.client, inst.preset.as_ref().map_or(String::new(), |p| format!(" ({p})"))));
    }
    Ok(said)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_instruments_have_clients() {
        let i = Instrument { name: "lead".into(), app: "obssynthct1".into(), preset: None };
        assert_eq!(i.client(), Some("ObsSynthCT1"));
        let x = Instrument { name: "x".into(), app: "nope".into(), preset: None };
        assert_eq!(x.client(), None);
        assert!(launch(&[x]).unwrap_err().contains("not an instrument"));
    }
}
