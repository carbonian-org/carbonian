//! The lens and picture settings (phone-ctl / carbonian-vr-phone tune), the same keys as the Java app and vr-phone.conf(5).
use std::fmt::Write as _;

#[derive(Clone, Copy)]
pub struct Params {
    pub k1: f32, pub k2: f32, pub fs: f32, pub lens: f32, pub voff: f32, pub aspect: f32, pub bright: f32, pub gamma: f32,
    pub warp: f32, pub shiftx: f32, pub shifty: f32, pub lensl: f32, pub lensr: f32, pub voffl: f32, pub voffr: f32,
    pub rot: f32, pub crop: f32, pub maskr: f32, pub soft: f32, pub wrap: f32,
    /// 0: the two eyes with the lens's distortion; 1: one flat view over the whole screen (the Dell renders one view of 2400x1080) and its field of view
    pub view: f32, pub flatfov: f32,
}

pub const KEYS: [&str; 22] = ["k1", "k2", "fs", "lens", "voff", "aspect", "bright", "gamma", "warp", "shiftx", "shifty", "lensl",
    "lensr", "voffl", "voffr", "rot", "crop", "maskr", "soft", "wrap", "view", "flatfov"];

impl Default for Params {
    fn default() -> Self {
        Params { k1: 0.20, k2: 0.10, fs: 0.75, lens: 0.225, voff: 0.0, aspect: 1.0, bright: 1.0, gamma: 1.0, warp: 1.0, shiftx: 0.0,
            shifty: 0.0, lensl: 0.0, lensr: 0.0, voffl: 0.0, voffr: 0.0, rot: 0.0, crop: 0.0, maskr: 0.0, soft: 0.1, wrap: 0.0, view: 0.0, flatfov: 90.0 }
    }
}

impl Params {
    pub fn get(&self, k: &str) -> Option<f32> {
        Some(match k {
            "k1" => self.k1, "k2" => self.k2, "fs" => self.fs, "lens" => self.lens, "voff" => self.voff, "aspect" => self.aspect,
            "bright" => self.bright, "gamma" => self.gamma, "warp" => self.warp, "shiftx" => self.shiftx, "shifty" => self.shifty,
            "lensl" => self.lensl, "lensr" => self.lensr, "voffl" => self.voffl, "voffr" => self.voffr, "rot" => self.rot,
            "crop" => self.crop, "maskr" => self.maskr, "soft" => self.soft, "wrap" => self.wrap, "view" => self.view, "flatfov" => self.flatfov,
            _ => return None,
        })
    }

    pub fn set(&mut self, k: &str, v: f32) -> bool {
        match k {
            "k1" => self.k1 = v, "k2" => self.k2 = v, "fs" => self.fs = v.max(0.05), "lens" => self.lens = v, "voff" => self.voff = v,
            "aspect" => self.aspect = v.max(0.2), "bright" => self.bright = v.max(0.0), "gamma" => self.gamma = v.max(0.2),
            "warp" => self.warp = if v > 0.5 { 1.0 } else { 0.0 }, "shiftx" => self.shiftx = v, "shifty" => self.shifty = v,
            "lensl" => self.lensl = v, "lensr" => self.lensr = v, "voffl" => self.voffl = v, "voffr" => self.voffr = v, "rot" => self.rot = v,
            "crop" => self.crop = v.clamp(0.0, 0.9), "maskr" => self.maskr = v.max(0.0), "soft" => self.soft = v.max(0.001),
            "wrap" => self.wrap = v.round().clamp(0.0, 3.0),
            "view" => self.view = if v > 0.5 { 1.0 } else { 0.0 },
            "flatfov" => self.flatfov = v.clamp(40.0, 170.0),
            _ => return false,
        }
        true
    }

    pub fn save(&self, path: &str) {
        let mut s = String::new();
        for k in KEYS {
            let _ = writeln!(s, "{} {}", k, self.get(k).unwrap_or(0.0));
        }
        let _ = std::fs::write(path, s);
    }

    pub fn load(&mut self, path: &str) {
        if let Ok(t) = std::fs::read_to_string(path) {
            for l in t.lines() {
                let mut it = l.split_whitespace();
                if let (Some(k), Some(v)) = (it.next(), it.next()) {
                    if let Ok(v) = v.parse::<f32>() {
                        self.set(k, v);
                    }
                }
            }
        }
    }
}
