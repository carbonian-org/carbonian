//! The floor: the palette's background, a line every metre (every 4 m in the accent), a ruler on the two axes under
//! the seat (a tick every 10 cm, a longer one every 50 cm, the metres written) and the seat as a cross; fading out
//! towards the edges. Drawn on the CPU once, and again when the palette changes.

pub const PX: usize = 1024;
pub const METRES: f32 = 16.0;

const PALETTE: &str = "/var/lib/carbonian/palette/palette";

/// The colours the floor uses, from the palette file (Carbonian's built-in ones where it says nothing).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Colours {
    pub background: [u8; 3],
    pub line: [u8; 3],
    pub accent: [u8; 3],
    pub text: [u8; 3],
}

fn hex(v: &str) -> Option<[u8; 3]> {
    let v = v.strip_prefix('#')?;
    if v.len() != 6 {
        return None;
    }
    let n = u32::from_str_radix(v, 16).ok()?;
    Some([(n >> 16) as u8, (n >> 8) as u8, n as u8])
}

pub fn palette() -> Colours {
    let mut c = Colours {
        background: [0x10, 0x10, 0x10],
        line: [0x40, 0x40, 0x40],
        accent: [0xd0, 0x90, 0x30],
        text: [0xe0, 0xb0, 0x50],
    };
    if let Ok(text) = std::fs::read_to_string(PALETTE) {
        for l in text.lines() {
            let Some((k, v)) = l.split_once('=') else { continue };
            let Some(rgb) = hex(v.trim()) else { continue };
            match k.trim() {
                "background" => c.background = rgb,
                "line" => c.line = rgb,
                "accent" => c.accent = rgb,
                "highlight" => c.text = rgb,
                _ => {}
            }
        }
    }
    c
}

pub fn palette_mtime() -> Option<std::time::SystemTime> {
    std::fs::metadata(PALETTE).and_then(|m| m.modified()).ok()
}

// 3x5 digits
const DIGITS: [[u8; 5]; 10] = [
    [7, 5, 5, 5, 7],
    [2, 6, 2, 2, 7],
    [7, 1, 7, 4, 7],
    [7, 1, 7, 1, 7],
    [5, 5, 7, 1, 1],
    [7, 4, 7, 1, 7],
    [7, 4, 7, 5, 7],
    [7, 1, 1, 1, 1],
    [7, 5, 7, 5, 7],
    [7, 5, 7, 1, 7],
];

struct Canvas {
    px: Vec<u8>,
    bgra: bool,
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, c: [u8; 3]) {
        if x < 0 || y < 0 || x >= PX as i32 || y >= PX as i32 {
            return;
        }
        let i = (y as usize * PX + x as usize) * 4;
        let (a, b) = if self.bgra { (c[2], c[0]) } else { (c[0], c[2]) };
        self.px[i] = a;
        self.px[i + 1] = c[1];
        self.px[i + 2] = b;
        self.px[i + 3] = 0xff;
    }

    fn number(&mut self, cx: i32, cy: i32, n: u32, c: [u8; 3]) {
        let text = n.to_string();
        let scale = 3;
        let gw = 4 * scale;
        let x0 = cx - text.len() as i32 * gw / 2;
        let y0 = cy - 5 * scale / 2;
        for (i, ch) in text.bytes().enumerate() {
            let d = DIGITS[(ch - b'0') as usize];
            for (row, bits) in d.iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) == 0 {
                        continue;
                    }
                    for sy in 0..scale {
                        for sx in 0..scale {
                            self.put(x0 + i as i32 * gw + col * scale + sx, y0 + row as i32 * scale + sy, c);
                        }
                    }
                }
            }
        }
    }
}

/// `a` towards `b` by `t` (0..1).
fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    [0, 1, 2].map(|i| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t) as u8)
}


/// The floor's pixels, BGRA or RGBA as the swapchain wants, opaque.
pub fn pixels(c: &Colours, bgra: bool) -> Vec<u8> {
    let bg = mix(c.background, [0, 0, 0], crate::settings::cfg().floor_darken);
    let (line, major_line) = (mix(bg, c.line, crate::settings::cfg().floor_grid), mix(bg, c.accent, crate::settings::cfg().floor_grid_major));
    let (tick, cross) = (mix(bg, c.text, crate::settings::cfg().floor_ruler), mix(bg, c.accent, crate::settings::cfg().floor_ruler));
    let mut cv = Canvas { px: vec![0; PX * PX * 4], bgra };
    let per_m = PX as f32 / METRES;
    for y in 0..PX {
        for x in 0..PX {
            let (mx, my) = (x as f32 / per_m, y as f32 / per_m);
            let fx = (mx - mx.round()).abs() * per_m;
            let fy = (my - my.round()).abs() * per_m;
            let mut col = bg;
            if fx < 1.2 || fy < 1.2 {
                let major = (fx < 1.2 && (mx.round() as i32) % 4 == 0) || (fy < 1.2 && (my.round() as i32) % 4 == 0);
                col = if major { major_line } else { line };
            }
            cv.put(x as i32, y as i32, col);
        }
    }
    let mid = (PX / 2) as i32;
    for i in 1..=(METRES / 2.0 * 10.0) as i32 {
        let off = (i as f32 * per_m / 10.0).round() as i32;
        let len = if i % 10 == 0 { 14 } else if i % 5 == 0 { 9 } else { 5 };
        for sign in [-1, 1] {
            for k in -len..=len {
                cv.put(mid + sign * off, mid + k, tick);
                cv.put(mid + k, mid + sign * off, tick);
            }
            if i % 10 == 0 {
                cv.number(mid + sign * off, mid + 26, (i / 10) as u32, tick);
                cv.number(mid + 30, mid + sign * off, (i / 10) as u32, tick);
            }
        }
    }
    for k in -18..=18 {
        cv.put(mid + k, mid, cross);
        cv.put(mid, mid + k, cross);
    }
    // fade to black towards the edges (a circle)
    for y in 0..PX {
        for x in 0..PX {
            let dx = (x as f32 - mid as f32) / mid as f32;
            let dy = (y as f32 - mid as f32) / mid as f32;
            let d = (dx * dx + dy * dy).sqrt();
            let k = if d < 0.55 { 1.0 } else if d > 1.0 { 0.0 } else { (1.0 - d) / 0.45 };
            if k >= 1.0 {
                continue;
            }
            let i = (y * PX + x) * 4;
            for ch in 0..3 {
                cv.px[i + ch] = (f32::from(cv.px[i + ch]) * k) as u8;
            }
        }
    }
    cv.px
}
