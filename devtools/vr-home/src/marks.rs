//! The small pictures the home draws with quads: a hand (where a controller is and how it is turned), the ray
//! (where it points) and the dot (where the ray meets the panel). RGBA or BGRA as the swapchain wants, with alpha.

use crate::floor::Colours;

fn put(px: &mut [u8], w: usize, x: usize, y: usize, c: [u8; 3], a: f32, bgra: bool) {
    let i = (y * w + x) * 4;
    let (r, b) = if bgra { (c[2], c[0]) } else { (c[0], c[2]) };
    px[i] = r;
    px[i + 1] = c[1];
    px[i + 2] = b;
    px[i + 3] = (a.clamp(0.0, 1.0) * 255.0) as u8;
}

pub const RAY_W: usize = 8;
pub const RAY_H: usize = 256;

/// A thin beam in the accent, bright at the hand, fading towards its end; soft at both sides.
pub fn ray(c: &Colours, bgra: bool) -> Vec<u8> {
    let mut px = vec![0; RAY_W * RAY_H * 4];
    for y in 0..RAY_H {
        // y = 0 is the far end (the quad's top), RAY_H - 1 the hand
        let along = y as f32 / (RAY_H - 1) as f32;
        for x in 0..RAY_W {
            let across = 1.0 - ((x as f32 + 0.5) / RAY_W as f32 * 2.0 - 1.0).abs();
            put(&mut px, RAY_W, x, y, c.accent, across * (0.25 + 0.75 * along), bgra);
        }
    }
    px
}

pub const DOT: usize = 64;

/// A round dot in the highlight, with a dark rim so it shows on any text.
pub fn dot(c: &Colours, bgra: bool) -> Vec<u8> {
    let mut px = vec![0; DOT * DOT * 4];
    let r = DOT as f32 / 2.0;
    for y in 0..DOT {
        for x in 0..DOT {
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt() / r;
            if d < 0.62 {
                put(&mut px, DOT, x, y, c.text, 1.0, bgra);
            } else if d < 0.85 {
                put(&mut px, DOT, x, y, c.background, 0.9, bgra);
            } else if d < 1.0 {
                put(&mut px, DOT, x, y, c.background, (1.0 - d) / 0.15 * 0.9, bgra);
            }
        }
    }
    px
}

pub const HAND_W: usize = 64;
pub const HAND_H: usize = 160;

fn mix(a: [u8; 3], b: [u8; 3], t: f32) -> [u8; 3] {
    let t = t.clamp(0.0, 1.0);
    [0, 1, 2].map(|i| (f32::from(a[i]) * (1.0 - t) + f32::from(b[i]) * t) as u8)
}

/// A controller's body: a capsule shaded as a round bar (light along its middle, dark at its sides), an accent
/// cap where it points (the top). Two of these, crossed along the controller, give it volume from any side.
pub fn hand(c: &Colours, bgra: bool) -> Vec<u8> {
    let mut px = vec![0; HAND_W * HAND_H * 4];
    let (w, h) = (HAND_W as f32, HAND_H as f32);
    let rad = w / 2.0;
    for y in 0..HAND_H {
        for x in 0..HAND_W {
            let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
            let cy = fy.clamp(rad, h - rad);
            let (dx, dy) = ((fx - rad) / rad, (fy - cy) / rad);
            let d = (dx * dx + dy * dy).sqrt();
            if d > 1.0 {
                continue;
            }
            let light = (1.0 - d * d).sqrt(); // the bar's roundness, lit from the front
            let base = if fy < h * 0.16 { c.accent } else { c.line };
            let col = mix(mix(c.background, base, 0.35 + 0.65 * light), c.text, (light - 0.75).max(0.0) * 1.6);
            put(&mut px, HAND_W, x, y, col, ((1.0 - d) * rad / 2.0).min(1.0) * 0.95, bgra);
        }
    }
    px
}

pub const RING: usize = 96;

/// A ring around where the controller points, its band shaded as a tube: the accent, light on its crest.
pub fn ring(c: &Colours, bgra: bool) -> Vec<u8> {
    let mut px = vec![0; RING * RING * 4];
    let r = RING as f32 / 2.0;
    for y in 0..RING {
        for x in 0..RING {
            let d = ((x as f32 + 0.5 - r).powi(2) + (y as f32 + 0.5 - r).powi(2)).sqrt() / r;
            let band = (d - 0.83).abs() / 0.15; // 0 on the crest, 1 at the band's edges
            if band >= 1.0 {
                continue;
            }
            let light = (1.0 - band * band).sqrt();
            let col = mix(mix(c.background, c.accent, 0.4 + 0.6 * light), c.text, (light - 0.8).max(0.0) * 2.0);
            put(&mut px, RING, x, y, col, ((1.0 - band) * 4.0).min(1.0) * 0.95, bgra);
        }
    }
    px
}

pub const ARROW_W: usize = 32;
pub const ARROW_H: usize = 48;

/// The mouse's arrow: the tip at the top left corner, the text colour with a dark outline.
pub fn arrow(c: &Colours, bgra: bool) -> Vec<u8> {
    let mut px = vec![0; ARROW_W * ARROW_H * 4];
    // inside the arrow: left of the line from the tip to (0.6, 0.62) and above the one back to the tail
    let inside = |x: f32, y: f32| -> bool {
        if y < 0.0 || x < 0.0 {
            return false;
        }
        let head = y <= 0.72 && x <= y * 0.82; // the triangle
        let tail = x >= 0.22 && x <= 0.42 && y >= 0.55 && y <= 0.98 && (x - 0.22) <= (y - 0.55) * 1.2 + 0.2;
        head || tail
    };
    for y in 0..ARROW_H {
        for x in 0..ARROW_W {
            let (fx, fy) = ((x as f32 + 0.5) / ARROW_H as f32, (y as f32 + 0.5) / ARROW_H as f32);
            if inside(fx, fy) {
                let rim = !(inside(fx - 0.045, fy) && inside(fx + 0.045, fy) && inside(fx, fy - 0.045) && inside(fx, fy + 0.045));
                put(&mut px, ARROW_W, x, y, if rim { c.background } else { c.text }, 1.0, bgra);
            }
        }
    }
    px
}
