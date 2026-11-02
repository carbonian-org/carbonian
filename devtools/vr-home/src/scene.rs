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
//!
//! Animations, added to that pose as it is drawn (any together): `spin 30deg/s [x|y|z]` (round its own axis, y by
//! default), `bob 5cm 4s` (up and down, a period), `move DX DY DZ PERIOD` (to and fro along that, metres),
//! `pulse 10% 2s` (its size, a period), `orbit A PERIOD [ecc E] [peri DEG] [tilt DEG] [node DEG] [phase DEG]
//! [around NAME]` (a Kepler orbit: A the semi-major axis, round where it was put or round the model called NAME,
//! counterclockwise seen from above; its plane tilted by `tilt` about the line at `node`, the nearest point at `peri`
//! from the node, `phase` the mean anomaly at the start), `path PERIOD X Y Z X Y Z ... [bounce] [face]` (a smooth
//! round through those points, metres from where it was put; `bounce` there and back, not round; `face` turned the
//! way it goes). Periods in s, ms, min, h, d (days) or y (years). `since UNIX` (seconds since 1970): the time the
//! animations start from, so an orbit is where it should be whenever the home starts (else: from the home's start).
//! The home's `animation_speed` (vr-home.conf) runs them all faster, slower, or stops them (0%).
//! `carbonian-ctl vr home animate ...` sets them on the last model touched.
//!
//! `atmosphere`: a thin air around a `sunlit` planet, seen at its limb: blue by day, orange at dusk, none by night.
//!
//! `scenery`: only scenery (a ground, a planet far off): the mouse, the hands, A, the middle button and Super leave it
//! alone, and it is drawn behind the panels (as a pinned one is).
//!
//! And how a model looks: `name NAME` (for `around` and `sunlit`), `glow` (not lit: its colours as they are), `star` (a sun: white-hot
//! in the middle, orange and darker to the limb, an orange halo),
//! `sunlit NAME [from X Y Z]` (lit by the model called NAME only, the far side dark; `from`: as if NAME were as far as
//! the stars, in the direction it is seen from that point: the Moon's phases seen from the Earth).

use openxr as xr;
use std::path::PathBuf;

/// A Kepler orbit (see above): metres, seconds, degrees.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Orbit {
    pub a: f32,
    pub period: f64,
    pub ecc: f32,
    pub peri: f32,
    pub tilt: f32,
    pub node: f32,
    pub phase: f32,
    pub around: Option<String>,
}

impl Orbit {
    /// Where it is at `t` seconds, from the centre (the stage's axes: the orbit's plane the floor's when not tilted).
    pub fn at(&self, t: f64) -> [f32; 3] {
        let m = (f64::from(self.phase).to_radians() + std::f64::consts::TAU * t / self.period).rem_euclid(std::f64::consts::TAU);
        let e = f64::from(self.ecc.clamp(0.0, 0.99));
        let mut ea = if e > 0.8 { std::f64::consts::PI } else { m };
        for _ in 0..12 {
            ea -= (ea - e * ea.sin() - m) / (1.0 - e * ea.cos());
        }
        let a = f64::from(self.a);
        let (x, y) = (a * (ea.cos() - e), a * (1.0 - e * e).sqrt() * ea.sin());
        // in the plane, turned by the nearest point's angle, tilted about the node line, the node turned
        let (w, i, o) = (f64::from(self.peri).to_radians(), f64::from(self.tilt).to_radians(), f64::from(self.node).to_radians());
        let (x, y) = (x * w.cos() - y * w.sin(), x * w.sin() + y * w.cos());
        let (y, z) = (y * i.cos(), y * i.sin());
        let (x, y) = (x * o.cos() - y * o.sin(), x * o.sin() + y * o.cos());
        // the orbit's axes (x, y in the plane, z up) as the stage's (x right, y up, -z ahead)
        [x as f32, z as f32, -y as f32]
    }
}

/// A path (see above): metres from where the model was put, a period.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Path {
    pub period: f64,
    pub points: Vec<[f32; 3]>,
    pub bounce: bool,
}

impl Path {
    /// Where it is at `t`, a Catmull-Rom curve through the points (round, or there and back).
    pub fn at(&self, t: f64) -> [f32; 3] {
        let n = self.points.len();
        if n == 0 {
            return [0.0; 3];
        }
        if n == 1 {
            return self.points[0];
        }
        let u = (t / self.period).rem_euclid(1.0);
        let p = |i: isize| -> [f32; 3] {
            if self.bounce {
                self.points[i.clamp(0, n as isize - 1) as usize]
            } else {
                self.points[i.rem_euclid(n as isize) as usize]
            }
        };
        let (seg, f) = if self.bounce {
            // there and back: 0..1..0 along n-1 segments, eased at the ends
            let v = 1.0 - (2.0 * u - 1.0).abs();
            let s = v * (n - 1) as f64;
            let k = (s.floor() as usize).min(n - 2);
            (k as isize, (s - k as f64) as f32)
        } else {
            let s = u * n as f64;
            let k = (s.floor() as usize).min(n - 1);
            (k as isize, (s - k as f64) as f32)
        };
        let (p0, p1, p2, p3) = (p(seg - 1), p(seg), p(seg + 1), p(seg + 2));
        let (f2, f3) = (f * f, f * f * f);
        [0, 1, 2].map(|i| {
            0.5 * (2.0 * p1[i]
                + (-p0[i] + p2[i]) * f
                + (2.0 * p0[i] - 5.0 * p1[i] + 4.0 * p2[i] - p3[i]) * f2
                + (-p0[i] + 3.0 * p1[i] - 3.0 * p2[i] + p3[i]) * f3)
        })
    }
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Anim {
    /// Degrees a second round its own axis (0, 1, 2: x, y, z).
    pub spin: f32,
    pub axis: usize,
    /// To and fro along this (metres), over this period (seconds).
    pub travel: [f32; 3],
    pub travel_period: f32,
    /// Its size up and down by this (0..1), over this period.
    pub pulse: f32,
    pub pulse_period: f32,
    pub orbit: Option<Orbit>,
    pub path: Option<Path>,
    /// Turned the way it goes (along its path or orbit).
    pub face: bool,
    /// The time the animations start from (seconds since 1970); 0: the home's start.
    pub since: f64,
}

fn len(t: &str) -> Option<f32> {
    if let Some(v) = t.strip_suffix("cm") {
        v.parse::<f32>().ok().map(|v| v / 100.0)
    } else if let Some(v) = t.strip_suffix("mm") {
        v.parse::<f32>().ok().map(|v| v / 1000.0)
    } else {
        t.strip_suffix('m').unwrap_or(t).parse().ok()
    }
}

fn secs(t: &str) -> Option<f64> {
    for (suffix, k) in [("ms", 0.001), ("min", 60.0), ("h", 3600.0), ("d", 86400.0), ("y", 365.25 * 86400.0), ("s", 1.0)] {
        if let Some(v) = t.strip_suffix(suffix) {
            return v.parse::<f64>().ok().map(|v| v * k).filter(|v| *v > 0.0);
        }
    }
    t.parse::<f64>().ok().filter(|v| *v > 0.0)
}

fn deg(t: &str) -> Option<f32> {
    t.strip_suffix("deg").unwrap_or(t).parse().ok()
}

/// A period as said: the biggest unit it is a round number of.
fn said(s: f64) -> String {
    for (suffix, k) in [("y", 365.25 * 86400.0), ("d", 86400.0), ("h", 3600.0), ("min", 60.0)] {
        if s >= k && ((s / k) * 1e6).round() == (s / k * 1e6) {
            return format!("{}{suffix}", s / k);
        }
    }
    format!("{s}s")
}

impl Anim {
    /// The words of animations read into it (spin, bob, move, pulse, orbit, path, face, since, stop); the words not
    /// understood returned.
    pub fn read(&mut self, w: &[String]) -> Vec<String> {
        let mut bad = Vec::new();
        let mut i = 0;
        while i < w.len() {
            match w[i].as_str() {
                "stop" => *self = Anim::default(),
                "face" => self.face = true,
                "since" => match w.get(i + 1).and_then(|t| t.parse::<f64>().ok()) {
                    Some(v) => {
                        self.since = v.max(0.0);
                        i += 1;
                    }
                    None => bad.push("since".into()),
                },
                "spin" => {
                    let v = w.get(i + 1).and_then(|t| t.trim_end_matches("/s").trim_end_matches("deg").parse::<f32>().ok());
                    match v {
                        Some(v) => {
                            self.spin = v;
                            i += 1;
                            if let Some(a) = w.get(i + 1).and_then(|t| ["x", "y", "z"].iter().position(|x| x == t)) {
                                self.axis = a;
                                i += 1;
                            } else {
                                self.axis = 1;
                            }
                        }
                        None => bad.push("spin".into()),
                    }
                }
                "bob" => match (w.get(i + 1).and_then(|t| len(t)), w.get(i + 2).and_then(|t| secs(t))) {
                    (Some(a), Some(p)) => {
                        self.travel = [0.0, a, 0.0];
                        self.travel_period = p as f32;
                        i += 2;
                    }
                    _ => bad.push("bob".into()),
                },
                "move" => {
                    let v: Vec<f32> = w.iter().skip(i + 1).take(3).filter_map(|t| len(t)).collect();
                    match (v.len(), w.get(i + 4).and_then(|t| secs(t))) {
                        (3, Some(p)) => {
                            self.travel = [v[0], v[1], v[2]];
                            self.travel_period = p as f32;
                            i += 4;
                        }
                        _ => bad.push("move".into()),
                    }
                }
                "pulse" => {
                    let amt = w.get(i + 1).and_then(|t| match t.strip_suffix('%') {
                        Some(v) => v.parse::<f32>().ok().map(|v| v / 100.0),
                        None => t.parse().ok(),
                    });
                    match (amt, w.get(i + 2).and_then(|t| secs(t))) {
                        (Some(a), Some(p)) => {
                            self.pulse = a.clamp(0.0, 0.9);
                            self.pulse_period = p as f32;
                            i += 2;
                        }
                        _ => bad.push("pulse".into()),
                    }
                }
                "orbit" => match (w.get(i + 1).and_then(|t| len(t)), w.get(i + 2).and_then(|t| secs(t))) {
                    (Some(a), Some(period)) => {
                        let mut o = Orbit { a, period, ..Orbit::default() };
                        i += 2;
                        // its options, any order, while they come
                        loop {
                            let (Some(k), v) = (w.get(i + 1), w.get(i + 2)) else { break };
                            let num = v.and_then(|t| deg(t));
                            match (k.as_str(), num) {
                                ("ecc", Some(x)) => o.ecc = x.clamp(0.0, 0.99),
                                ("peri", Some(x)) => o.peri = x,
                                ("tilt", Some(x)) => o.tilt = x,
                                ("node", Some(x)) => o.node = x,
                                ("phase", Some(x)) => o.phase = x,
                                ("around", _) if v.is_some() => o.around = v.cloned(),
                                _ => break,
                            }
                            i += 2;
                        }
                        self.orbit = Some(o);
                    }
                    _ => bad.push("orbit".into()),
                },
                "path" => match w.get(i + 1).and_then(|t| secs(t)) {
                    Some(period) => {
                        i += 1;
                        let mut pts = Vec::new();
                        while let (Some(x), Some(y), Some(z)) = (
                            w.get(i + 1).and_then(|t| len(t)),
                            w.get(i + 2).and_then(|t| len(t)),
                            w.get(i + 3).and_then(|t| len(t)),
                        ) {
                            pts.push([x, y, z]);
                            i += 3;
                        }
                        let bounce = w.get(i + 1).is_some_and(|t| t == "bounce");
                        if bounce {
                            i += 1;
                        }
                        if pts.len() >= 2 {
                            self.path = Some(Path { period, points: pts, bounce });
                        } else {
                            bad.push("path".into());
                        }
                    }
                    None => bad.push("path".into()),
                },
                other => bad.push(other.to_string()),
            }
            i += 1;
        }
        bad
    }

    /// The name of the model its orbit goes round, if another.
    pub fn around(&self) -> Option<&str> {
        self.orbit.as_ref().and_then(|o| o.around.as_deref())
    }

    /// The pose and scale drawn at `t` seconds (from `since`, or the home's start): the base ones animated; `centre`
    /// where the model it orbits is (else round its own place).
    pub fn apply(&self, pose: xr::Posef, scale: f32, t: f64, centre: Option<xr::Vector3f>) -> (xr::Posef, f32) {
        let mut p = pose;
        let mut heading: Option<[f32; 3]> = None;
        if let Some(o) = &self.orbit {
            let c = centre.unwrap_or(pose.position);
            let r = o.at(t);
            p.position = xr::Vector3f { x: c.x + r[0], y: c.y + r[1], z: c.z + r[2] };
            let r2 = o.at(t + o.period * 1e-4);
            heading = Some([r2[0] - r[0], r2[1] - r[1], r2[2] - r[2]]);
        }
        if let Some(path) = &self.path {
            let a = path.at(t);
            p.position.x += a[0];
            p.position.y += a[1];
            p.position.z += a[2];
            let b = path.at(t + path.period * 1e-4);
            heading = Some([b[0] - a[0], b[1] - a[1], b[2] - a[2]]);
        }
        if let (true, Some(h)) = (self.face, heading) {
            // -z (ahead) along the way it goes: yaw then pitch, before its own turn
            let flat = (h[0] * h[0] + h[2] * h[2]).sqrt();
            if flat + h[1].abs() > 1e-9 {
                let yaw = (-h[0]).atan2(-h[2]);
                let pitch = h[1].atan2(flat);
                let qy = xr::Quaternionf { x: 0.0, y: (yaw / 2.0).sin(), z: 0.0, w: (yaw / 2.0).cos() };
                let qx = xr::Quaternionf { x: (pitch / 2.0).sin(), y: 0.0, z: 0.0, w: (pitch / 2.0).cos() };
                p.orientation = qmul(qmul(qy, qx), p.orientation);
            }
        }
        if self.spin != 0.0 {
            let h = ((f64::from(self.spin) * t).rem_euclid(360.0) as f32).to_radians() / 2.0;
            let mut a = [0.0f32; 3];
            a[self.axis.min(2)] = h.sin();
            // round its own axis: the turn after its orientation
            p.orientation = qmul(p.orientation, xr::Quaternionf { x: a[0], y: a[1], z: a[2], w: h.cos() });
        }
        if self.travel_period > 0.0 && self.travel != [0.0; 3] {
            let k = ((t / f64::from(self.travel_period)).rem_euclid(1.0) as f32 * std::f32::consts::TAU).sin();
            p.position.x += self.travel[0] * k;
            p.position.y += self.travel[1] * k;
            p.position.z += self.travel[2] * k;
        }
        let s = if self.pulse_period > 0.0 && self.pulse != 0.0 {
            scale * (1.0 + self.pulse * ((t / f64::from(self.pulse_period)).rem_euclid(1.0) as f32 * std::f32::consts::TAU).sin())
        } else {
            scale
        };
        (p, s)
    }

    /// As the scene file says it (empty: none).
    pub fn text(&self) -> String {
        let mut s = String::new();
        if self.since > 0.0 {
            s += &format!(" since {}", self.since);
        }
        if self.spin != 0.0 {
            s += &format!(" spin {}deg/s{}", self.spin, ["", " x", "", " z"][if self.axis == 1 { 0 } else { self.axis + 1 }]);
        }
        if self.travel_period > 0.0 && self.travel != [0.0; 3] {
            if self.travel[0] == 0.0 && self.travel[2] == 0.0 {
                s += &format!(" bob {}cm {}s", self.travel[1] * 100.0, self.travel_period);
            } else {
                s += &format!(" move {} {} {} {}s", self.travel[0], self.travel[1], self.travel[2], self.travel_period);
            }
        }
        if self.pulse_period > 0.0 && self.pulse != 0.0 {
            s += &format!(" pulse {}% {}s", self.pulse * 100.0, self.pulse_period);
        }
        if let Some(o) = &self.orbit {
            s += &format!(" orbit {} {}", o.a, said(o.period));
            for (k, v) in [("ecc", o.ecc), ("peri", o.peri), ("tilt", o.tilt), ("node", o.node), ("phase", o.phase)] {
                if v != 0.0 {
                    s += &format!(" {k} {v}");
                }
            }
            if let Some(n) = &o.around {
                s += &format!(" around {n}");
            }
        }
        if let Some(p) = &self.path {
            s += &format!(" path {}", said(p.period));
            for q in &p.points {
                s += &format!(" {} {} {}", q[0], q[1], q[2]);
            }
            if p.bounce {
                s += " bounce";
            }
        }
        if self.face {
            s += " face";
        }
        s
    }
}

fn qmul(a: xr::Quaternionf, b: xr::Quaternionf) -> xr::Quaternionf {
    xr::Quaternionf {
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
    }
}

/// How a model is lit (see above): the room's, none (it glows), or by the model called this only (seen from a point:
/// as if it were as far as the stars).
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Light {
    #[default]
    Room,
    Glow,
    /// A star: it glows, white-hot in the middle, orange and darker to the limb, a halo around it.
    Star,
    Sun(String, Option<[f32; 3]>),
}

#[derive(Clone, Debug)]
pub struct Placed {
    pub path: PathBuf,
    pub pose: xr::Posef,
    pub scale: f32,
    pub pinned: bool,
    pub anim: Anim,
    pub name: Option<String>,
    pub light: Light,
    pub scenery: bool,
    pub atmosphere: bool,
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
        let mut p = Placed { path: expand(&w[1]), pose: xr::Posef::IDENTITY, scale: 1.0, pinned: false, anim: Anim::default(), name: None, light: Light::Room, scenery: false, atmosphere: false };
        let mut rest: Vec<String> = Vec::new();
        let num = |s: &String| s.trim_end_matches("deg").parse::<f32>().ok();
        let mut i = 2;
        while i < w.len() {
            match w[i].as_str() {
                "pin" => p.pinned = true,
                "glow" => p.light = Light::Glow,
                "star" => p.light = Light::Star,
                "scenery" => p.scenery = true,
                "atmosphere" => p.atmosphere = true,
                "name" if i + 1 < w.len() => {
                    p.name = Some(w[i + 1].clone());
                    i += 1;
                }
                "sunlit" if i + 1 < w.len() => {
                    let from = if w.get(i + 2).is_some_and(|t| t == "from") && i + 5 < w.len() {
                        let v: Vec<f32> = w[i + 3..i + 6].iter().filter_map(num).collect();
                        (v.len() == 3).then(|| [v[0], v[1], v[2]])
                    } else {
                        None
                    };
                    p.light = Light::Sun(w[i + 1].clone(), from);
                    i += if from.is_some() { 5 } else { 1 };
                }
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
                _ => rest.push(w[i].clone()), // an animation's words, read below
            }
            i += 1;
        }
        p.anim.read(&rest);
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
            "model {}{}{}{}{}{} at {:.4} {:.4} {:.4} rotate {:.5} {:.5} {:.5} {:.5} scale {:.6}{}\n",
            shorten(&m.path),
            m.name.as_ref().map(|n| format!(" name {n}")).unwrap_or_default(),
            if m.pinned { " pin" } else { "" },
            if m.scenery { " scenery" } else { "" },
            if m.atmosphere { " atmosphere" } else { "" },
            match &m.light {
                Light::Room => String::new(),
                Light::Glow => " glow".into(),
                Light::Star => " star".into(),
                Light::Sun(n, None) => format!(" sunlit {n}"),
                Light::Sun(n, Some(f)) => format!(" sunlit {n} from {} {} {}", f[0], f[1], f[2]),
            },
            p.x, p.y, p.z, q.x, q.y, q.z, q.w, m.scale,
            m.anim.text()
        );
    }
    s
}

/// When the scene file last changed (none: no file).
pub fn mtime() -> Option<std::time::SystemTime> {
    file().and_then(|f| std::fs::metadata(f).ok()).and_then(|m| m.modified().ok())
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
