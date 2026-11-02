//! The arrangement kept between sessions: the main panel (where, how wide, its curve), the floor, the areas taken off
//! the arc, the panels put away. Only in the stage space (the runtime's, fixed to the room); a local space starts
//! where the head is, so nothing kept would mean anything there. A text file of its own, one thing a line:
//!
//! ```text
//! main  px py pz qx qy qz qw width radius
//! floor px py pz qx qy qz qw
//! area  i px py pz qx qy qz qw scale radius
//! hidden i
//! head  px py pz qx qy qz qw
//! ```
//!
//! `head` is where the head last was, tracked (written when the rest changes, and at the end): at the start, until
//! the cameras find the headset, the main panel is shown locked to the view where it would be seen from there.
//!
//! In `$XDG_STATE_HOME/carbonian/vr-home-layout` (`~/.local/state/...`).

use openxr as xr;
use std::path::PathBuf;

#[derive(Default)]
pub struct Layout {
    pub main: Option<(xr::Posef, f32, f32)>,
    pub floor: Option<xr::Posef>,
    pub areas: Vec<(usize, xr::Posef, f32, f32)>,
    pub hidden: Vec<usize>,
    pub head: Option<xr::Posef>,
}

fn path() -> Option<PathBuf> {
    let dir = std::env::var_os("XDG_STATE_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/state")))?;
    Some(dir.join("carbonian/vr-home-layout"))
}

fn pose(w: &[f32]) -> Option<xr::Posef> {
    let [px, py, pz, qx, qy, qz, qw] = *w.get(..7)? else { return None };
    let n = (qx * qx + qy * qy + qz * qz + qw * qw).sqrt();
    if !(n > 0.5 && n < 1.5) || ![px, py, pz].iter().all(|v| v.is_finite() && v.abs() < 50.0) {
        return None;
    }
    Some(xr::Posef {
        orientation: xr::Quaternionf { x: qx / n, y: qy / n, z: qz / n, w: qw / n },
        position: xr::Vector3f { x: px, y: py, z: pz },
    })
}

fn put(p: xr::Posef) -> String {
    let (a, q) = (p.position, p.orientation);
    format!("{} {} {} {} {} {} {}", a.x, a.y, a.z, q.x, q.y, q.z, q.w)
}

pub fn load() -> Layout {
    let mut l = Layout::default();
    let Some(text) = path().and_then(|p| std::fs::read_to_string(p).ok()) else { return l };
    for line in text.lines() {
        let mut it = line.split_whitespace();
        let Some(key) = it.next() else { continue };
        let words: Vec<&str> = it.collect();
        let nums: Vec<f32> = words.iter().filter_map(|w| w.parse().ok()).collect();
        match key {
            "main" if nums.len() == 9 => {
                if let Some(p) = pose(&nums) {
                    l.main = Some((p, nums[7].clamp(0.3, 8.0), nums[8].clamp(0.4, 8.0)));
                }
            }
            "floor" if nums.len() == 7 => l.floor = pose(&nums),
            "area" if nums.len() == 10 => {
                if let (Some(p), Ok(i)) = (pose(&nums[1..]), words[0].parse::<usize>()) {
                    l.areas.push((i, p, nums[8].clamp(0.3, 4.0), nums[9].clamp(0.4, 4.0)));
                }
            }
            "head" if nums.len() == 7 => l.head = pose(&nums),
            "hidden" => l.hidden.extend(words.first().and_then(|w| w.parse::<usize>().ok())),
            _ => {}
        }
    }
    l
}

impl Layout {
    pub fn text(&self) -> String {
        let mut s = String::new();
        if let Some((p, w, r)) = self.main {
            s += &format!("main {} {w} {r}\n", put(p));
        }
        if let Some(p) = self.floor {
            s += &format!("floor {}\n", put(p));
        }
        for &(i, p, scale, r) in &self.areas {
            s += &format!("area {i} {} {scale} {r}\n", put(p));
        }
        for i in &self.hidden {
            s += &format!("hidden {i}\n");
        }
        if let Some(p) = self.head {
            s += &format!("head {}\n", put(p));
        }
        s
    }
}

/// Written whole, through a file beside it (a crash leaves the old one).
pub fn save(text: &str) {
    let Some(p) = path() else { return };
    if let Some(dir) = p.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let tmp = p.with_extension("new");
    if std::fs::write(&tmp, text).is_ok() {
        std::fs::rename(&tmp, &p).ok();
    }
}
