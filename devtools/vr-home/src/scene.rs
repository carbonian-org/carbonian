//! The home's scene: the 3D models placed in it, kept between sessions in ~/.config/carbonian/vr-scene.conf (the
//! user's: written by the home when a model moves, and fine to edit by hand). One model a line:
//!
//! ```text
//! model ~/models/vase.obj pin at 0.80 0.00 -1.40 turn 35deg scale 0.004
//! model "~/my models/robot.ply" at -0.60 0.75 -1.10 rotate 0 0.17 0 0.98 scale 0.3
//! ```
//!
//! The file (quoted when it has spaces; ~ for the home directory), `pin` (a decoration: the mouse and the grip leave
//! it alone), `at` where its centre is (metres, the stage space: the room's), its turn (`turn` about the vertical,
//! or `rotate` a quaternion x y z w), `scale` (metres per unit of the file). Only in the stage space.

use openxr as xr;
use std::path::PathBuf;

#[derive(Clone, Debug)]
pub struct Placed {
    pub path: PathBuf,
    pub pose: xr::Posef,
    pub scale: f32,
    pub pinned: bool,
}

fn file() -> Option<PathBuf> {
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))?;
    Some(base.join("carbonian/vr-scene.conf"))
}

fn home() -> String {
    std::env::var("HOME").unwrap_or_default()
}

fn expand(p: &str) -> PathBuf {
    match p.strip_prefix("~/") {
        Some(rest) => PathBuf::from(home()).join(rest),
        None => PathBuf::from(p),
    }
}

fn shorten(p: &std::path::Path) -> String {
    let s = p.to_string_lossy().into_owned();
    let h = home();
    let s = if !h.is_empty() && s.starts_with(&(h.clone() + "/")) { format!("~{}", &s[h.len()..]) } else { s };
    if s.contains(' ') { format!("\"{s}\"") } else { s }
}

/// The words of a line, a "quoted" one kept whole.
fn words(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    for ch in line.chars() {
        match ch {
            '"' => quoted = !quoted,
            c if c.is_whitespace() && !quoted => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            c => cur.push(c),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

pub fn load() -> Vec<Placed> {
    let Some(text) = file().and_then(|f| std::fs::read_to_string(f).ok()) else { return Vec::new() };
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.split('#').next().unwrap_or("");
        let w = words(line);
        if w.len() < 2 || w[0] != "model" {
            continue;
        }
        let mut p = Placed { path: expand(&w[1]), pose: xr::Posef::IDENTITY, scale: 1.0, pinned: false };
        let num = |s: &String| s.trim_end_matches("deg").parse::<f32>().ok();
        let mut i = 2;
        while i < w.len() {
            match w[i].as_str() {
                "pin" => p.pinned = true,
                "at" if i + 3 < w.len() => {
                    if let (Some(x), Some(y), Some(z)) = (num(&w[i + 1]), num(&w[i + 2]), num(&w[i + 3])) {
                        p.pose.position = xr::Vector3f { x, y, z };
                    }
                    i += 3;
                }
                "turn" if i + 1 < w.len() => {
                    if let Some(deg) = num(&w[i + 1]) {
                        let h = deg.to_radians() / 2.0;
                        p.pose.orientation = xr::Quaternionf { x: 0.0, y: h.sin(), z: 0.0, w: h.cos() };
                    }
                    i += 1;
                }
                "rotate" if i + 4 < w.len() => {
                    let q: Vec<f32> = w[i + 1..i + 5].iter().filter_map(num).collect();
                    if q.len() == 4 {
                        let n = (q.iter().map(|v| v * v).sum::<f32>()).sqrt();
                        if n > 0.5 {
                            p.pose.orientation = xr::Quaternionf { x: q[0] / n, y: q[1] / n, z: q[2] / n, w: q[3] / n };
                        }
                    }
                    i += 4;
                }
                "scale" if i + 1 < w.len() => {
                    if let Some(s) = num(&w[i + 1]).filter(|s| *s > 0.0 && s.is_finite()) {
                        p.scale = s;
                    }
                    i += 1;
                }
                _ => {}
            }
            i += 1;
        }
        out.push(p);
    }
    out
}

pub fn text(models: &[Placed]) -> String {
    let mut s = String::from(
        "# The VR home's scene (carbonian-vr-home): one 3D model a line. Written by the home when a model moves;\n\
         # fine to edit (the home reads it when it starts). See the comment in carbonian/devtools/vr-home/src/scene.rs.\n",
    );
    for m in models {
        let (p, q) = (m.pose.position, m.pose.orientation);
        s += &format!(
            "model {}{} at {:.3} {:.3} {:.3} rotate {:.4} {:.4} {:.4} {:.4} scale {:.5}\n",
            shorten(&m.path),
            if m.pinned { " pin" } else { "" },
            p.x, p.y, p.z, q.x, q.y, q.z, q.w, m.scale
        );
    }
    s
}

pub fn save(text: &str) {
    let Some(f) = file() else { return };
    if let Some(dir) = f.parent() {
        std::fs::create_dir_all(dir).ok();
    }
    let tmp = f.with_extension("new");
    if std::fs::write(&tmp, text).is_ok() {
        std::fs::rename(&tmp, &f).ok();
    }
}
