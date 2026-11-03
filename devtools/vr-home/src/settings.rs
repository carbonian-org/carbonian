//! The VR home's settings: /etc/carbonian/vr-home.conf, then ~/.config/carbonian/vr-home.conf (its lines win), and
//! vr.conf's eye_height (shared with the lab). `key value` a line, the value with its unit (1.5m, 45cm, 70deg, 88%,
//! 0.4s); a key not known, or a value that does not read, is said in the log and the default kept. Read at the start
//! and again when a file changes (looked at once a second) or on `carbonian-ctl vr home reload`: no restart.
//! Generated from one table (devtools/vr-home/settings-table.py), with the commented file of the defaults.

use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

#[derive(Clone, Copy, Debug)]
pub struct Settings {
    /// the main panel's distance (and its curve's radius) (metres)
    pub panel_distance: f32,
    /// the main panel's width at the start (metres)
    pub panel_width: f32,
    /// how far under the eyes the main panel's middle is (metres)
    pub panel_drop: f32,
    /// a new VR terminal (B, the mouse's middle button): this far along the ray (metres)
    pub terminal_distance: f32,
    /// the keyboard (Y): this far ahead (metres)
    pub keyboard_distance: f32,
    /// ... this far under the eyes (metres)
    pub keyboard_drop: f32,
    /// ... its top tilted away this much (degrees)
    pub keyboard_tilt: f32,
    /// a first figure: this far (metres)
    pub figure_distance: f32,
    /// ... this far to the right of where the head looks (radians)
    pub figure_turn: f32,
    /// a new 3D model: this far ahead (metres)
    pub model_distance: f32,
    /// ... this far under the eyes (metres)
    pub model_drop: f32,
    /// ... fitted into a box this big (unless at its real size) (metres)
    pub model_fit: f32,
    /// ... the next one this far to the right when the place is taken (metres)
    pub model_gap: f32,
    /// the controllers: off, not drawn and not read (the mouse and the keyboard only); the quick settings' VR controllers tile (1 on, 0 off)
    pub controllers: f32,
    /// the 3D models' animations (spin, orbit, path...) at this speed: 100% as written (an orbit given in real time: real time), 0% stopped, 8640000% a day a hundredth of a second (0..1)
    pub animation_speed: f32,
    /// the mouse's drag turns a model this much a pixel (radians)
    pub model_turn_speed: f32,
    /// the zoom: the panel this far ahead (metres)
    pub zoom_distance: f32,
    /// ... as big as fits this wide (metres)
    pub zoom_width: f32,
    /// ... and this high (metres)
    pub zoom_height: f32,
    /// ... at most this many times as big as it looked (a number)
    pub zoom_grow: f32,
    /// the focus: how dark the other panels go (0..1)
    pub focus_dim: f32,
    /// ... how fast it fades (a rate a second) (a number)
    pub focus_speed: f32,
    /// the mouse in the space: how much a pixel of its motion turns the pointer (radians)
    pub mouse_speed: f32,
    /// ... how far up or down it may point (radians)
    pub mouse_pitch: f32,
    /// ... its dot goes this long after the mouse last moved (seconds)
    pub mouse_hide: f32,
    /// ... the dot where the pointer meets a panel: its size seen from the eyes (radians)
    pub dot_size: f32,
    /// a controller still this long is not drawn (seconds)
    pub controllers_hide: f32,
    /// the start: black this long (seconds)
    pub fade_start_hold: f32,
    /// ... then the fade in (seconds)
    pub fade_start: f32,
    /// back from another VR app: the fade in (seconds)
    pub fade_in: f32,
    /// a video around the head: the dip to black into it and out (seconds)
    pub video_dip: f32,
    /// ... and back from black (seconds)
    pub video_in: f32,
    /// a flat video's cinema screen: its curve's radius (metres)
    pub cinema_radius: f32,
    /// ... how much of the view it takes (radians)
    pub cinema_angle: f32,
    /// a video as a panel: this far (metres)
    pub video_panel_distance: f32,
    /// ... this wide (metres)
    pub video_panel_width: f32,
    /// a video's progress bar shows this long after a control (seconds)
    pub video_bar_hide: f32,
    /// Super + the wheel: a panel's size changes by this factor a step (a number)
    pub panel_size_step: f32,
    /// Super + Shift + the wheel: its distance by this much a step (metres)
    pub panel_push_step: f32,
    /// measuring the floor (left menu held, carbonian-ctl vr home floor): the height of what the controller lies on (0: the floor; a desk the cameras see: its height) (metres)
    pub measure_surface: f32,
    /// the floor: the palette's background darkened by this much (0..1)
    pub floor_darken: f32,
    /// ... the grid's lines with this much of their colour (0..1)
    pub floor_grid: f32,
    /// ... every fourth metre's (0..1)
    pub floor_grid_major: f32,
    /// ... the ruler's ticks and numbers, and the seat's cross (0..1)
    pub floor_ruler: f32,
    /// the head's height over the floor, seated (vr.conf's, shared with the lab) (metres)
    pub eye_height: f32,
}

pub const DEFAULT: Settings = Settings {
    panel_distance: 1.3,
    panel_width: 1.5,
    panel_drop: 0.12,
    terminal_distance: 1.5,
    keyboard_distance: 0.45,
    keyboard_drop: 0.35,
    keyboard_tilt: 45.0,
    figure_distance: 1.1,
    figure_turn: 0.45,
    model_distance: 0.9,
    model_drop: 0.25,
    model_fit: 0.5,
    model_gap: 0.6,
    controllers: 1.0,
    animation_speed: 1.0,
    model_turn_speed: 0.006,
    zoom_distance: 0.7,
    zoom_width: 1.35,
    zoom_height: 0.85,
    zoom_grow: 2.5,
    focus_dim: 0.88,
    focus_speed: 8.0,
    mouse_speed: 0.0015,
    mouse_pitch: 1.2,
    mouse_hide: 5.0,
    dot_size: 0.012,
    controllers_hide: 5.0,
    fade_start_hold: 0.3,
    fade_start: 1.5,
    fade_in: 0.4,
    video_dip: 0.35,
    video_in: 0.6,
    cinema_radius: 4.0,
    cinema_angle: 1.3,
    video_panel_distance: 1.4,
    video_panel_width: 1.2,
    video_bar_hide: 3.0,
    panel_size_step: 1.1,
    panel_push_step: 0.1,
    measure_surface: 0.0,
    floor_darken: 0.55,
    floor_grid: 0.2,
    floor_grid_major: 0.28,
    floor_ruler: 0.4,
    eye_height: 1.35,
};

/// (key, unit) for each setting, in the struct's order.
const KEYS: &[(&str, &str)] = &[
    ("panel_distance", "m"),
    ("panel_width", "m"),
    ("panel_drop", "m"),
    ("terminal_distance", "m"),
    ("keyboard_distance", "m"),
    ("keyboard_drop", "m"),
    ("keyboard_tilt", "deg"),
    ("figure_distance", "m"),
    ("figure_turn", "rad"),
    ("model_distance", "m"),
    ("model_drop", "m"),
    ("model_fit", "m"),
    ("model_gap", "m"),
    ("controllers", "b"),
    ("animation_speed", "pct"),
    ("model_turn_speed", "rad"),
    ("zoom_distance", "m"),
    ("zoom_width", "m"),
    ("zoom_height", "m"),
    ("zoom_grow", "x"),
    ("focus_dim", "pct"),
    ("focus_speed", "x"),
    ("mouse_speed", "rad"),
    ("mouse_pitch", "rad"),
    ("mouse_hide", "s"),
    ("dot_size", "rad"),
    ("controllers_hide", "s"),
    ("fade_start_hold", "s"),
    ("fade_start", "s"),
    ("fade_in", "s"),
    ("video_dip", "s"),
    ("video_in", "s"),
    ("cinema_radius", "m"),
    ("cinema_angle", "rad"),
    ("video_panel_distance", "m"),
    ("video_panel_width", "m"),
    ("video_bar_hide", "s"),
    ("panel_size_step", "x"),
    ("panel_push_step", "m"),
    ("measure_surface", "m"),
    ("floor_darken", "pct"),
    ("floor_grid", "pct"),
    ("floor_grid_major", "pct"),
    ("floor_ruler", "pct"),
    ("eye_height", "m"),
];

static NOW: RwLock<Settings> = RwLock::new(DEFAULT);
static STAMPS: Mutex<Vec<(PathBuf, Option<std::time::SystemTime>)>> = Mutex::new(Vec::new());

/// The settings now.
pub fn cfg() -> Settings {
    *NOW.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn set(s: &mut Settings, key: &str, v: f32) {
    match key {
        "panel_distance" => s.panel_distance = v,
        "panel_width" => s.panel_width = v,
        "panel_drop" => s.panel_drop = v,
        "terminal_distance" => s.terminal_distance = v,
        "keyboard_distance" => s.keyboard_distance = v,
        "keyboard_drop" => s.keyboard_drop = v,
        "keyboard_tilt" => s.keyboard_tilt = v,
        "figure_distance" => s.figure_distance = v,
        "figure_turn" => s.figure_turn = v,
        "model_distance" => s.model_distance = v,
        "model_drop" => s.model_drop = v,
        "model_fit" => s.model_fit = v,
        "model_gap" => s.model_gap = v,
        "controllers" => s.controllers = v,
        "animation_speed" => s.animation_speed = v,
        "model_turn_speed" => s.model_turn_speed = v,
        "zoom_distance" => s.zoom_distance = v,
        "zoom_width" => s.zoom_width = v,
        "zoom_height" => s.zoom_height = v,
        "zoom_grow" => s.zoom_grow = v,
        "focus_dim" => s.focus_dim = v,
        "focus_speed" => s.focus_speed = v,
        "mouse_speed" => s.mouse_speed = v,
        "mouse_pitch" => s.mouse_pitch = v,
        "mouse_hide" => s.mouse_hide = v,
        "dot_size" => s.dot_size = v.clamp(0.002, 0.2),
        "controllers_hide" => s.controllers_hide = v,
        "fade_start_hold" => s.fade_start_hold = v,
        "fade_start" => s.fade_start = v,
        "fade_in" => s.fade_in = v,
        "video_dip" => s.video_dip = v,
        "video_in" => s.video_in = v,
        "cinema_radius" => s.cinema_radius = v,
        "cinema_angle" => s.cinema_angle = v,
        "video_panel_distance" => s.video_panel_distance = v,
        "video_panel_width" => s.video_panel_width = v,
        "video_bar_hide" => s.video_bar_hide = v,
        "panel_size_step" => s.panel_size_step = v,
        "panel_push_step" => s.panel_push_step = v,
        "measure_surface" => s.measure_surface = v,
        "floor_darken" => s.floor_darken = v,
        "floor_grid" => s.floor_grid = v,
        "floor_grid_major" => s.floor_grid_major = v,
        "floor_ruler" => s.floor_ruler = v,
        "eye_height" => s.eye_height = v,
        _ => {}
    }
}

fn files() -> Vec<(PathBuf, bool)> {
    // (the file, whether it is vr.conf: only eye_height is read there)
    let user = std::env::var_os("XDG_CONFIG_HOME")
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|h| PathBuf::from(h).join(".config")))
        .map(|d| d.join("carbonian"));
    let mut v = vec![(PathBuf::from("/etc/carbonian/vr.conf"), true)];
    if let Some(u) = &user {
        v.push((u.join("vr.conf"), true));
    }
    v.push((PathBuf::from("/etc/carbonian/vr-home.conf"), false));
    if let Some(u) = &user {
        v.push((u.join("vr-home.conf"), false));
    }
    v
}

/// A value in its unit: m (also cm, mm), deg, rad (written in degrees), pct (88% or 0.88), s (also ms), x.
fn value(unit: &str, text: &str) -> Option<f32> {
    let num = |t: &str| t.trim().parse::<f32>().ok().filter(|v| v.is_finite());
    let v = match unit {
        "m" => {
            if let Some(t) = text.strip_suffix("cm") {
                num(t)? / 100.0
            } else if let Some(t) = text.strip_suffix("mm") {
                num(t)? / 1000.0
            } else {
                num(text.strip_suffix('m').unwrap_or(text))?
            }
        }
        "deg" => num(text.strip_suffix("deg").unwrap_or(text))?,
        "rad" => num(text.strip_suffix("deg").unwrap_or(text))?.to_radians(),
        "pct" => match text.strip_suffix('%') {
            Some(t) => num(t)? / 100.0,
            None => num(text)?,
        },
        "s" => match text.strip_suffix("ms") {
            Some(t) => num(t)? / 1000.0,
            None => num(text.strip_suffix('s').unwrap_or(text))?,
        },
        "b" => match text.trim() {
            "on" | "yes" | "true" | "1" => 1.0,
            "off" | "no" | "false" | "0" => 0.0,
            _ => return None,
        },
        _ => num(text.strip_suffix('x').unwrap_or(text))?,
    };
    (v >= 0.0).then_some(v)
}

/// The files read again (from the defaults); what did not read, for the log.
pub fn load() -> Vec<String> {
    let mut s = DEFAULT;
    let mut said = Vec::new();
    let mut stamps = Vec::new();
    for (path, vr_conf) in files() {
        stamps.push((path.clone(), std::fs::metadata(&path).and_then(|m| m.modified()).ok()));
        let Ok(text) = std::fs::read_to_string(&path) else { continue };
        for (n, line) in text.lines().enumerate() {
            let line = line.split('#').next().unwrap_or("");
            let mut w = line.split_whitespace();
            let (Some(key), Some(val)) = (w.next(), w.next()) else { continue };
            if vr_conf && key != "eye_height" {
                continue;
            }
            match KEYS.iter().find(|(k, _)| *k == key) {
                Some((k, unit)) => match value(unit, val) {
                    Some(v) => set(&mut s, k, v),
                    None => said.push(format!("{}:{}: {key} {val}: not a value", path.display(), n + 1)),
                },
                None => said.push(format!("{}:{}: {key}: not a setting", path.display(), n + 1)),
            }
        }
    }
    *NOW.write().unwrap_or_else(std::sync::PoisonError::into_inner) = s;
    *STAMPS.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = stamps;
    said
}

/// True (and read again) when a file changed since the last reading.
pub fn reload_if_changed() -> Option<Vec<String>> {
    let changed = {
        let stamps = STAMPS.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        stamps.is_empty() || stamps.iter().any(|(p, t)| std::fs::metadata(p).and_then(|m| m.modified()).ok() != *t)
    };
    changed.then(load)
}
