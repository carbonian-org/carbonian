#!/usr/bin/env python3
# The VR home's settings, one table: generates src/settings.rs, the commented file of the defaults
# (carbonian/branding/carbonian-vr/etc/carbonian/vr-home.conf) and its man page (.../man5/vr-home.conf.5).
#   python3 settings-table.py      (writes settings.rs, vr-home.conf, vr-home.conf.5 here; copy them to their places)
# (CONST, key, unit, default stored value, what it is) -- unit: m, deg (stored degrees), rad (written in degrees,
# stored radians), pct (stored 0..1), s, x (a plain number)
T = [
 ("PANEL_DISTANCE","panel_distance","m",1.3,"the main panel's distance (and its curve's radius)"),
 ("PANEL_WIDTH","panel_width","m",1.5,"the main panel's width at the start"),
 ("PANEL_DROP","panel_drop","m",0.12,"how far under the eyes the main panel's middle is"),
 ("NEW_TERMINAL_DISTANCE","terminal_distance","m",1.5,"a new VR terminal (B, the mouse's middle button): this far along the ray"),
 ("KEYBOARD_DISTANCE","keyboard_distance","m",0.45,"the keyboard (Y): this far ahead"),
 ("KEYBOARD_DROP","keyboard_drop","m",0.35,"... this far under the eyes"),
 ("KEYBOARD_TILT","keyboard_tilt","deg",45.0,"... its top tilted away this much"),
 ("FIGURE_DISTANCE","figure_distance","m",1.1,"a first figure: this far"),
 ("FIGURE_TURN","figure_turn","rad",0.45,"... this far to the right of where the head looks"),
 ("MODEL_DISTANCE","model_distance","m",0.9,"a new 3D model: this far ahead"),
 ("MODEL_DROP","model_drop","m",0.25,"... this far under the eyes"),
 ("MODEL_FIT","model_fit","m",0.5,"... fitted into a box this big (unless at its real size)"),
 ("MODEL_GAP","model_gap","m",0.6,"... the next one this far to the right when the place is taken"),
 ("CONTROLLERS","controllers","b",1.0,"the controllers: off, not drawn and not read (the mouse and the keyboard only); the quick settings' VR controllers tile"),
 ("ANIMATION_SPEED","animation_speed","pct",1.0,"the 3D models' animations (spin, orbit, path...) at this speed: 100% as written (an orbit given in real time: real time), 0% stopped, 8640000% a day a hundredth of a second"),
 ("MODEL_RAD_PER_PX","model_turn_speed","rad",0.006,"the mouse's drag turns a model this much a pixel"),
 ("ZOOM_DISTANCE","zoom_distance","m",0.7,"the zoom: the panel this far ahead"),
 ("ZOOM_MAX_W","zoom_width","m",1.35,"... as big as fits this wide"),
 ("ZOOM_MAX_H","zoom_height","m",0.85,"... and this high"),
 ("ZOOM_MAX_GROW","zoom_grow","x",2.5,"... at most this many times as big as it looked"),
 ("FOCUS_DIM","focus_dim","pct",0.88,"the focus: how dark the other panels go"),
 ("FOCUS_RATE","focus_speed","x",8.0,"... how fast it fades (a rate a second)"),
 ("MOUSE_RAD_PER_PX","mouse_speed","rad",0.0015,"the mouse in the space: how much a pixel of its motion turns the pointer"),
 ("MOUSE_PITCH_MAX","mouse_pitch","rad",1.2,"... how far up or down it may point"),
 ("MOUSE_SHOW_S","mouse_hide","s",5.0,"... its dot goes this long after the mouse last moved"),
 ("CONTROLLERS_HIDE","controllers_hide","s",5.0,"a controller still this long is not drawn"),
 ("FADE_START_HOLD_S","fade_start_hold","s",0.3,"the start: black this long"),
 ("FADE_START_S","fade_start","s",1.5,"... then the fade in"),
 ("FADE_IN_S","fade_in","s",0.4,"back from another VR app: the fade in"),
 ("VIDEO_DIP_S","video_dip","s",0.35,"a video around the head: the dip to black into it and out"),
 ("VIDEO_IN_S","video_in","s",0.6,"... and back from black"),
 ("CINEMA_RADIUS","cinema_radius","m",4.0,"a flat video's cinema screen: its curve's radius"),
 ("CINEMA_ANGLE","cinema_angle","rad",1.3,"... how much of the view it takes"),
 ("VIDEO_PANEL_DISTANCE","video_panel_distance","m",1.4,"a video as a panel: this far"),
 ("VIDEO_PANEL_WIDTH","video_panel_width","m",1.2,"... this wide"),
 ("OSD_SHOW_S","video_bar_hide","s",3.0,"a video's progress bar shows this long after a control"),
 ("PANEL_SIZE_STEP","panel_size_step","x",1.1,"Super + the wheel: a panel's size changes by this factor a step"),
 ("PANEL_PUSH_STEP","panel_push_step","m",0.1,"Super + Shift + the wheel: its distance by this much a step"),
 ("MEASURE_SURFACE","measure_surface","m",0.0,"measuring the floor (left menu held, carbonian-ctl vr home floor): the height of what the controller lies on (0: the floor; a desk the cameras see: its height)"),
 ("DARKEN","floor_darken","pct",0.55,"the floor: the palette's background darkened by this much"),
 ("GRID","floor_grid","pct",0.2,"... the grid's lines with this much of their colour"),
 ("GRID_MAJOR","floor_grid_major","pct",0.28,"... every fourth metre's"),
 ("RULER","floor_ruler","pct",0.4,"... the ruler's ticks and numbers, and the seat's cross"),
]
import math, sys


T = T + [("EYE_HEIGHT","eye_height","m",1.35,"the head's height over the floor, seated (vr.conf's, shared with the lab)")]
def field(c): return c.lower().replace("_s","_s") if False else {"MOUSE_RAD_PER_PX":"mouse_speed","MODEL_RAD_PER_PX":"model_turn_speed"}.get(c, None) or None
names = {c: k for c,k,_,_,_ in T}
rs = []
rs.append('''//! The VR home's settings: /etc/carbonian/vr-home.conf, then ~/.config/carbonian/vr-home.conf (its lines win), and
//! vr.conf's eye_height (shared with the lab). `key value` a line, the value with its unit (1.5m, 45cm, 70deg, 88%,
//! 0.4s); a key not known, or a value that does not read, is said in the log and the default kept. Read at the start
//! and again when a file changes (looked at once a second) or on `carbonian-ctl vr home reload`: no restart.
//! Generated from one table (devtools/vr-home/settings-table.py), with the commented file of the defaults.

use std::path::PathBuf;
use std::sync::{Mutex, RwLock};

#[derive(Clone, Copy, Debug)]
pub struct Settings {''')
for c,k,u,d,doc in T:
    rs.append(f"    /// {doc} ({ {'m':'metres','deg':'degrees','rad':'radians','pct':'0..1','s':'seconds','x':'a number','b':'1 on, 0 off'}[u] })")
    rs.append(f"    pub {k}: f32,")
rs.append("}\n\npub const DEFAULT: Settings = Settings {")
for c,k,u,d,doc in T:
    rs.append(f"    {k}: {float(d)!r},".replace("e-","e-"))
rs.append("};\n")
rs.append("/// (key, unit) for each setting, in the struct's order.\nconst KEYS: &[(&str, &str)] = &[")
for c,k,u,d,doc in T:
    rs.append(f'    ("{k}", "{u}"),')
rs.append("];\n")
rs.append('''static NOW: RwLock<Settings> = RwLock::new(DEFAULT);
static STAMPS: Mutex<Vec<(PathBuf, Option<std::time::SystemTime>)>> = Mutex::new(Vec::new());

/// The settings now.
pub fn cfg() -> Settings {
    *NOW.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn set(s: &mut Settings, key: &str, v: f32) {
    match key {''')
for c,k,u,d,doc in T:
    rs.append(f'        "{k}" => s.{k} = v,')
rs.append('''        _ => {}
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
''')
open('settings.rs','w').write("\n".join(rs))
# the conf file
units = {'m':'m','deg':'deg','rad':'deg','pct':'%','s':'s','x':'','b':''}
def fmt(u,d):
    if u=='m': return (f"{d*100:g}cm" if d < 1 else f"{d:g}m")
    if u=='rad': return f"{math.degrees(d):.3g}deg"
    if u=='deg': return f"{d:g}deg"
    if u=='pct': return f"{d*100:g}%"
    if u=='s': return f"{d:g}s"
    if u=='b': return "on" if d else "off"
    return f"{d:g}"
conf = ["# vr-home.conf: Carbonian's VR home (carbonian-vr-home; carbonian-ctl vr home on). Yours goes in",
        "# ~/.config/carbonian/vr-home.conf: a line there wins over the same line here. Read again as soon as a file",
        "# changes (or carbonian-ctl vr home reload): no restart. Units: m, cm, mm; deg; % ; s, ms; on, off.",
        "# eye_height (the head's height over the floor, seated) is vr.conf's: the lab reads it too.",""]
sections = [("what: where things go", ["panel_distance","panel_width","panel_drop","terminal_distance","keyboard_distance","keyboard_drop","keyboard_tilt","figure_distance","figure_turn","model_distance","model_drop","model_fit","model_gap","zoom_distance","zoom_width","zoom_height","zoom_grow","cinema_radius","cinema_angle","video_panel_distance","video_panel_width"]),
            ("how it feels", ["measure_surface", "mouse_speed","mouse_pitch","mouse_hide","model_turn_speed","animation_speed","controllers","panel_size_step","panel_push_step","controllers_hide","focus_speed","video_bar_hide"]),
            ("how it looks", ["focus_dim","fade_start_hold","fade_start","fade_in","video_dip","video_in","floor_darken","floor_grid","floor_grid_major","floor_ruler"])]
byk = {k:(c,k,u,d,doc) for c,k,u,d,doc in T}
for title, keys in sections:
    conf.append(f"# {title}")
    for k in keys:
        c,_,u,d,doc = byk[k]
        conf.append(f"# {k} {fmt(u,d)}".ljust(36) + f"{doc}")
    conf.append("")
open('vr-home.conf','w').write("\n".join(conf))
missing = set(byk) - {k for _,ks in sections for k in ks} - {"eye_height"}
print("not in the file:", missing)

# the man page
out = [r'.TH VR-HOME.CONF 5 "November 2026" "Carbonian" "Carbonian Manual"', '.SH NAME', r'vr\-home.conf \- Carbonian\(aqs VR home', '.SH DESCRIPTION',
 r'One \fBkey value\fR per line; \fB#\fR starts a comment. /etc/carbonian/vr\-home.conf is read first, then ~/.config/carbonian/vr\-home.conf, whose lines win.',
 r'.BR carbonian\-vr\-home (1)',
 r'reads them when it starts, again within a second of a change to either file, and on \fBcarbonian\-ctl vr home reload\fR: no restart. A key it does not know, or a value that does not read, is said in its log (the session journal) with the file and the line, and the default is kept.',
 r'Values carry their unit: \fBm\fR, \fBcm\fR, \fBmm\fR; \fBdeg\fR; \fB%\fR; \fBs\fR, \fBms\fR. The head\(aqs height over the floor, seated, is',
 r'.BR vr.conf (5)\(aqs', r'\fBeye_height\fR (the VR lab reads it too).', '.SH KEYS']
for c,k,u,d,doc in T:
    if k == "eye_height":
        continue
    out += ['.TP', rf'.B {k} {fmt(u,d)}', doc[0].upper()+doc[1:].replace("-", r"\-") + '.']
out += ['.SH FILES', '.I /etc/carbonian/vr-home.conf', '.br', '.I ~/.config/carbonian/vr-home.conf', '.SH SEE ALSO', r'.BR vr.conf (5),', r'.BR carbonian\-ctl (1)']
open('vr-home.conf.5','w').write("\n".join(out)+"\n")
