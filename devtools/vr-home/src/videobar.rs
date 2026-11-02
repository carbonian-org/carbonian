//! The bar over a video around the head: big buttons the controllers' rays and the mouse's point at, drawn here
//! (shapes and a small figure font, no text library). Back 10 s, play / pause, ahead 10 s, the progress (a click
//! goes there) with the time, smaller, bigger, less depth, more depth, recentre, close.

use crate::floor::Colours;

pub const W: usize = 1600;
pub const H: usize = 120;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Act {
    Back,
    Play,
    Ahead,
    Seek(f32),
    Smaller,
    Bigger,
    Flatter,
    Deeper,
    Swap,
    Recentre,
    Close,
}

/// The buttons left to right: (x from, x to, what), in pixels of the bar; the progress between the two groups.
const LEFT: [Act; 3] = [Act::Back, Act::Play, Act::Ahead];
const RIGHT: [Act; 7] = [Act::Smaller, Act::Bigger, Act::Flatter, Act::Deeper, Act::Swap, Act::Recentre, Act::Close];
const BTN_L: usize = 110;
const BTN_R: usize = 100;
const GAP: usize = 20;
const PROG_X0: usize = 3 * BTN_L + GAP;
const PROG_X1: usize = W - 7 * BTN_R - GAP;

fn button_box(i: usize) -> (usize, usize) {
    if i < 3 { (i * BTN_L, (i + 1) * BTN_L) } else { (PROG_X1 + GAP + (i - 3) * BTN_R, PROG_X1 + GAP + (i - 2) * BTN_R) }
}

fn act_of(i: usize) -> Act {
    if i < 3 { LEFT[i] } else { RIGHT[i - 3] }
}

/// The progress's index among the buttons (after them all).
pub const PROGRESS: usize = 10;

/// What is at (u, v) across and down the bar (0..1), and which button (an index; the progress: PROGRESS).
pub fn hit(u: f32, v: f32) -> Option<(Act, usize)> {
    if !(0.0..=1.0).contains(&u) || !(0.0..=1.0).contains(&v) {
        return None;
    }
    let x = (u * W as f32) as usize;
    if (PROG_X0..PROG_X1).contains(&x) {
        return Some((Act::Seek((x - PROG_X0) as f32 / (PROG_X1 - PROG_X0) as f32), PROGRESS));
    }
    (0..PROGRESS).find(|&i| {
        let (a, b) = button_box(i);
        (a..b).contains(&x)
    })
    .map(|i| (act_of(i), i))
}

/// A 3x5 font for the time: 0-9, ':' and '/'.
fn glyph(c: char) -> [u8; 5] {
    match c {
        '0' => [7, 5, 5, 5, 7],
        '1' => [2, 6, 2, 2, 7],
        '2' => [7, 1, 7, 4, 7],
        '3' => [7, 1, 3, 1, 7],
        '4' => [5, 5, 7, 1, 1],
        '5' => [7, 4, 7, 1, 7],
        '6' => [7, 4, 7, 5, 7],
        '7' => [7, 1, 1, 1, 1],
        '8' => [7, 5, 7, 5, 7],
        '9' => [7, 5, 7, 1, 7],
        ':' => [0, 2, 0, 2, 0],
        '/' => [1, 1, 2, 4, 4],
        _ => [0; 5],
    }
}

struct Canvas {
    px: Vec<[f32; 4]>, // RGBA 0..1, premultiplied later
}

impl Canvas {
    fn put(&mut self, x: i32, y: i32, c: [f32; 3], a: f32) {
        if x < 0 || y < 0 || x >= W as i32 || y >= H as i32 {
            return;
        }
        let p = &mut self.px[y as usize * W + x as usize];
        for k in 0..3 {
            p[k] = p[k] * (1.0 - a) + c[k] * a;
        }
        p[3] = p[3] + a * (1.0 - p[3]);
    }
    fn rect(&mut self, x0: i32, y0: i32, x1: i32, y1: i32, c: [f32; 3], a: f32) {
        for y in y0..y1 {
            for x in x0..x1 {
                self.put(x, y, c, a);
            }
        }
    }
    /// A filled polygon (convex), its corners in order.
    fn poly(&mut self, pts: &[(f32, f32)], c: [f32; 3]) {
        let (mut x0, mut x1, mut y0, mut y1) = (f32::MAX, f32::MIN, f32::MAX, f32::MIN);
        for &(x, y) in pts {
            x0 = x0.min(x);
            x1 = x1.max(x);
            y0 = y0.min(y);
            y1 = y1.max(y);
        }
        for y in y0 as i32..=y1 as i32 {
            for x in x0 as i32..=x1 as i32 {
                // coverage by 4x4 samples: smooth edges
                let mut n = 0;
                for sy in 0..4 {
                    for sx in 0..4 {
                        let (px, py) = (x as f32 + (sx as f32 + 0.5) / 4.0, y as f32 + (sy as f32 + 0.5) / 4.0);
                        let mut sign = 0i32;
                        let mut inside = true;
                        for i in 0..pts.len() {
                            let (ax, ay) = pts[i];
                            let (bx, by) = pts[(i + 1) % pts.len()];
                            let cr = (bx - ax) * (py - ay) - (by - ay) * (px - ax);
                            let s = if cr > 0.0 { 1 } else { -1 };
                            if sign == 0 {
                                sign = s;
                            } else if s != sign {
                                inside = false;
                                break;
                            }
                        }
                        if inside {
                            n += 1;
                        }
                    }
                }
                if n > 0 {
                    self.put(x, y, c, n as f32 / 16.0);
                }
            }
        }
    }
    fn ring(&mut self, cx: f32, cy: f32, r: f32, w: f32, c: [f32; 3]) {
        for y in (cy - r - w) as i32..=(cy + r + w) as i32 {
            for x in (cx - r - w) as i32..=(cx + r + w) as i32 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let a = (w / 2.0 + 0.5 - (d - r).abs()).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.put(x, y, c, a);
                }
            }
        }
    }
    fn disc(&mut self, cx: f32, cy: f32, r: f32, c: [f32; 3]) {
        for y in (cy - r - 1.0) as i32..=(cy + r + 1.0) as i32 {
            for x in (cx - r - 1.0) as i32..=(cx + r + 1.0) as i32 {
                let d = ((x as f32 + 0.5 - cx).powi(2) + (y as f32 + 0.5 - cy).powi(2)).sqrt();
                let a = (r + 0.5 - d).clamp(0.0, 1.0);
                if a > 0.0 {
                    self.put(x, y, c, a);
                }
            }
        }
    }
    fn line(&mut self, (ax, ay): (f32, f32), (bx, by): (f32, f32), w: f32, c: [f32; 3]) {
        let (dx, dy) = (bx - ax, by - ay);
        let n = (dx * dx + dy * dy).sqrt().max(1e-3);
        let (ox, oy) = (-dy / n * w / 2.0, dx / n * w / 2.0);
        self.poly(&[(ax + ox, ay + oy), (bx + ox, by + oy), (bx - ox, by - oy), (ax - ox, ay - oy)], c);
    }
    fn text(&mut self, x: i32, y: i32, s: &str, k: i32, c: [f32; 3]) {
        let mut cx = x;
        for ch in s.chars() {
            let g = glyph(ch);
            for (row, bits) in g.iter().enumerate() {
                for col in 0..3 {
                    if bits & (4 >> col) != 0 {
                        self.rect(cx + col * k, y + row as i32 * k, cx + (col + 1) * k, y + (row as i32 + 1) * k, c, 1.0);
                    }
                }
            }
            cx += 4 * k;
        }
    }
}

fn lin(c: [u8; 3]) -> [f32; 3] {
    c.map(|v| f32::from(v) / 255.0)
}

fn clock(s: f32) -> String {
    let s = s.max(0.0) as u32;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// The bar's pixels (W x H, the swapchain's order, premultiplied alpha): `hover` the button pointed at (9: the
/// progress), `paused`, where it is and how long.
pub fn pixels(c: &Colours, hover: Option<usize>, paused: bool, at: f32, len: f32, bgra: bool) -> Vec<u8> {
    let bg = lin(c.background);
    let fg = lin(c.text);
    let acc = lin(c.accent);
    let dim = lin(c.line);
    let mut cv = Canvas { px: vec![[0.0; 4]; W * H] };
    // the back: a rounded bar, a little transparent
    let r = H as f32 / 2.0;
    for y in 0..H {
        for x in 0..W {
            let (px, py) = (x as f32 + 0.5, y as f32 + 0.5);
            let cx = px.clamp(r, W as f32 - r);
            let d = ((px - cx).powi(2) + (py - r).powi(2)).sqrt();
            let a = (r - d + 0.5).clamp(0.0, 1.0) * 0.82;
            if a > 0.0 {
                cv.px[y * W + x] = [bg[0], bg[1], bg[2], a];
            }
        }
    }
    let (my, h) = (H as f32 / 2.0, H as f32);
    for i in 0..PROGRESS {
        let (x0, x1) = button_box(i);
        let cx = (x0 + x1) as f32 / 2.0;
        let lit = hover == Some(i);
        if lit {
            cv.disc(cx, my, h * 0.4, dim);
        }
        let col = if lit { acc } else { fg };
        let s = h * 0.18; // the icons' half size
        match act_of(i) {
            Act::Back => {
                cv.poly(&[(cx, my - s), (cx, my + s), (cx - s * 1.2, my)], col);
                cv.poly(&[(cx + s * 1.2, my - s), (cx + s * 1.2, my + s), (cx, my)], col);
            }
            Act::Ahead => {
                cv.poly(&[(cx - s * 1.2, my - s), (cx, my), (cx - s * 1.2, my + s)], col);
                cv.poly(&[(cx, my - s), (cx + s * 1.2, my), (cx, my + s)], col);
            }
            Act::Play if paused => cv.poly(&[(cx - s * 0.7, my - s * 1.2), (cx + s * 1.1, my), (cx - s * 0.7, my + s * 1.2)], col),
            Act::Play => {
                cv.rect((cx - s * 0.8) as i32, (my - s * 1.1) as i32, (cx - s * 0.25) as i32, (my + s * 1.1) as i32, col, 1.0);
                cv.rect((cx + s * 0.25) as i32, (my - s * 1.1) as i32, (cx + s * 0.8) as i32, (my + s * 1.1) as i32, col, 1.0);
            }
            Act::Smaller => {
                cv.ring(cx, my, s * 0.55, 3.0, col);
            }
            Act::Bigger => {
                cv.ring(cx, my, s * 1.1, 3.0, col);
            }
            Act::Flatter => {
                // two circles apart: less depth
                cv.ring(cx - s * 0.75, my, s * 0.5, 3.0, col);
                cv.ring(cx + s * 0.75, my, s * 0.5, 3.0, col);
            }
            Act::Deeper => {
                // two circles overlapping: more depth
                cv.ring(cx - s * 0.3, my, s * 0.6, 3.0, col);
                cv.ring(cx + s * 0.3, my, s * 0.6, 3.0, col);
            }
            Act::Swap => {
                // two arrows, one each way: the eyes' pictures exchanged
                cv.line((cx - s * 1.1, my - s * 0.45), (cx + s * 1.1, my - s * 0.45), 3.0, col);
                cv.poly(&[(cx + s * 1.1, my - s * 0.9), (cx + s * 1.6, my - s * 0.45), (cx + s * 1.1, my)], col);
                cv.line((cx - s * 1.1, my + s * 0.45), (cx + s * 1.1, my + s * 0.45), 3.0, col);
                cv.poly(&[(cx - s * 1.1, my), (cx - s * 1.6, my + s * 0.45), (cx - s * 1.1, my + s * 0.9)], col);
            }
            Act::Recentre => {
                cv.ring(cx, my, s * 0.9, 3.0, col);
                cv.disc(cx, my, s * 0.3, col);
            }
            Act::Close => {
                cv.line((cx - s, my - s), (cx + s, my + s), 5.0, col);
                cv.line((cx - s, my + s), (cx + s, my - s), 5.0, col);
            }
            Act::Seek(_) => {}
        }
    }
    // the progress: a track, the part played, its knob; the time under it
    let (x0, x1) = (PROG_X0 as f32 + 10.0, PROG_X1 as f32 - 10.0);
    let frac = if len > 0.0 { (at / len).clamp(0.0, 1.0) } else { 0.0 };
    let ty = H as f32 * 0.4;
    let lit = hover == Some(PROGRESS);
    cv.rect(x0 as i32, (ty - 3.0) as i32, x1 as i32, (ty + 3.0) as i32, dim, 1.0);
    let xp = x0 + (x1 - x0) * frac;
    cv.rect(x0 as i32, (ty - 3.0) as i32, xp as i32, (ty + 3.0) as i32, acc, 1.0);
    cv.disc(xp, ty, if lit { 11.0 } else { 8.0 }, if lit { acc } else { fg });
    let t = format!("{} / {}", clock(at), clock(len));
    let k = 5;
    let tw = t.len() as i32 * 4 * k;
    cv.text(((x0 + x1) / 2.0) as i32 - tw / 2, (H as f32 * 0.6) as i32, &t, k, fg);
    // out: premultiplied, 8 bits, the swapchain's order
    let mut out = vec![0u8; W * H * 4];
    for (i, p) in cv.px.iter().enumerate() {
        let a = p[3].clamp(0.0, 1.0);
        let rgb = [p[0] * a, p[1] * a, p[2] * a].map(|v| (v.clamp(0.0, 1.0) * 255.0) as u8);
        let o = i * 4;
        let (r, b) = if bgra { (rgb[2], rgb[0]) } else { (rgb[0], rgb[2]) };
        out[o] = r;
        out[o + 1] = rgb[1];
        out[o + 2] = b;
        out[o + 3] = (a * 255.0) as u8;
    }
    out
}

#[cfg(test)]
mod tests {
    /// The bar's picture: its size, a button where it should be; with CARBONIAN_BAR_PNG, written there to look at.
    #[test]
    fn bar() {
        let c = crate::floor::Colours { background: [30, 30, 46], line: [88, 91, 112], accent: [250, 179, 135], text: [205, 214, 244] };
        let px = super::pixels(&c, Some(1), true, 75.0, 312.0, false);
        assert_eq!(px.len(), super::W * super::H * 4);
        assert_eq!(super::hit(0.05, 0.5).map(|x| x.0), Some(super::Act::Back));
        assert_eq!(super::hit(0.99, 0.5).map(|x| x.0), Some(super::Act::Close));
        assert!(matches!(super::hit(0.45, 0.5), Some((super::Act::Seek(_), super::PROGRESS))));
        if let Some(path) = std::env::var_os("CARBONIAN_BAR_PNG") {
            let f = std::fs::File::create(path).unwrap();
            let mut e = png::Encoder::new(std::io::BufWriter::new(f), super::W as u32, super::H as u32);
            e.set_color(png::ColorType::Rgba);
            e.write_header().unwrap().write_image_data(&px).unwrap();
        }
    }
}
