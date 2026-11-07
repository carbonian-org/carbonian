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
    child: Child,
}

static SPAWNED: Mutex<Vec<Spawned>> = Mutex::new(Vec::new());

fn stop(s: &mut Spawned) {
    let _ = s.child.kill();
    let _ = s.child.wait();
}

/// Closes what this program started (the instruments it opened for a program are not left behind).
pub fn shutdown() {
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
            all.retain_mut(|s| s.child.try_wait().ok().flatten().is_none());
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
        let mut cmd = Command::new(bin);
        if let Some(p) = &inst.preset {
            cmd.arg(kind.preset_flag).arg(p);
        }
        cmd.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null());
        std::os::unix::process::CommandExt::process_group(&mut cmd, 0);
        let child = cmd.spawn().map_err(|e| format!("{}: {e}", kind.app))?;
        if let Ok(mut all) = SPAWNED.lock() {
            all.push(Spawned { name: inst.name.clone(), app: inst.app.clone(), preset: inst.preset.clone(), child });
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
