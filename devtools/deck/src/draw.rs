//! A key's image: the palette's surface, its label in the terminal's font (`JetBrains Mono`) with the Nerd Font
//! glyphs from Symbols Nerd Font Mono, as a JPEG turned upside down and mirrored (the way the Stream Deck
//! scans it). A label that starts with a glyph and a space ("󰕰 Spaces") shows the glyph large, the words
//! under it.

use std::process::Command;

use fontdue::{Font, FontSettings};

use crate::conf::{Key, Palette};

/// The two fonts the labels are drawn with.
#[derive(Debug)]
pub struct Fonts {
    text: Font,
    symbols: Option<Font>,
}

/// A fontconfig name (`JetBrains Mono:bold`) to its file, through `fc-match`.
fn font_file(name: &str) -> Option<String> {
    let out = Command::new("fc-match")
        .args(["-f", "%{file}", name])
        .output()
        .ok()?;
    let path = String::from_utf8(out.stdout).ok()?;
    (!path.is_empty()).then_some(path)
}

fn font(name: &str) -> Option<Font> {
    let bytes = std::fs::read(font_file(name)?).ok()?;
    Font::from_bytes(bytes, FontSettings::default()).ok()
}

impl Fonts {
    pub fn load(text: &str, symbols: &str) -> Result<Fonts, String> {
        let t = font(text)
            .or_else(|| font("monospace"))
            .ok_or("no font: fc-match finds neither the text font nor monospace")?;
        Ok(Fonts {
            text: t,
            symbols: font(symbols),
        })
    }

    fn for_char(&self, c: char) -> &Font {
        match &self.symbols {
            Some(s) if self.text.lookup_glyph_index(c) == 0 && s.lookup_glyph_index(c) != 0 => s,
            _ => &self.text,
        }
    }

    fn width(&self, line: &str, size: f32) -> f32 {
        line.chars()
            .map(|c| self.for_char(c).metrics(c, size).advance_width)
            .sum()
    }
}

/// An RGB image, px square.
struct Canvas {
    px: usize,
    rgb: Vec<u8>,
}

impl Canvas {
    fn new(px: usize, bg: [u8; 3]) -> Canvas {
        Canvas {
            px,
            rgb: bg.repeat(px * px),
        }
    }

    /// One line of text, centred across, its baseline at `baseline`.
    fn line(&mut self, fonts: &Fonts, line: &str, size: f32, baseline: f32, fg: [u8; 3]) {
        let mut x = (self.px as f32 - fonts.width(line, size)) / 2.0;
        for c in line.chars() {
            let (m, coverage) = fonts.for_char(c).rasterize(c, size);
            let left = (x + m.xmin as f32).round() as i64;
            let top = (baseline - m.height as f32 - m.ymin as f32).round() as i64;
            for row in 0..m.height {
                for col in 0..m.width {
                    let a = u32::from(coverage[row * m.width + col]);
                    let (cx, cy) = (left + col as i64, top + row as i64);
                    if a == 0 || cx < 0 || cy < 0 || cx >= self.px as i64 || cy >= self.px as i64 {
                        continue;
                    }
                    let i = (cy as usize * self.px + cx as usize) * 3;
                    for (ch, f) in self.rgb[i..i + 3].iter_mut().zip(fg) {
                        *ch = ((u32::from(*ch) * (255 - a) + u32::from(f) * a) / 255) as u8;
                    }
                }
            }
            x += m.advance_width;
        }
    }

    /// Upside down and mirrored (as the deck scans it), then JPEG.
    fn jpeg(mut self) -> Vec<u8> {
        let pixels: Vec<[u8; 3]> = self
            .rgb
            .chunks(3)
            .map(|p| [p[0], p[1], p[2]])
            .rev()
            .collect();
        self.rgb = pixels.concat();
        self.encode()
    }

    fn encode(self) -> Vec<u8> {
        let mut out = Vec::new();
        let enc = jpeg_encoder::Encoder::new(&mut out, 92);
        // a key image is at most 96 x 96: the encoder cannot fail on its size
        if enc
            .encode(
                &self.rgb,
                self.px as u16,
                self.px as u16,
                jpeg_encoder::ColorType::Rgb,
            )
            .is_err()
        {
            out.clear();
        }
        out
    }
}

/// The largest size up to `size` at which every line fits across the key.
fn fit(fonts: &Fonts, lines: &[&str], size: f32, room: f32) -> f32 {
    let mut at = size;
    while at > 6.0 && lines.iter().any(|l| fonts.width(l, at) > room) {
        at -= 0.5;
    }
    at
}

/// A glyph from the Private Use Areas (the Nerd Font icons).
fn is_icon(c: char) -> bool {
    matches!(u32::from(c), 0xe000..=0xf8ff | 0xf0000..=0xffffd)
}

/// The image of one key, as the deck wants it. `key` is None for an empty slot.
pub fn key(
    fonts: &Fonts,
    palette: &Palette,
    px: usize,
    font_px: u32,
    key: Option<&Key>,
    pressed: bool,
) -> Vec<u8> {
    let c = canvas(fonts, palette, px, font_px, key, pressed);
    c.jpeg()
}

/// The same, upright (`--preview`).
pub fn key_upright(
    fonts: &Fonts,
    palette: &Palette,
    px: usize,
    font_px: u32,
    key: Option<&Key>,
    pressed: bool,
) -> Vec<u8> {
    canvas(fonts, palette, px, font_px, key, pressed).encode()
}

fn canvas(
    fonts: &Fonts,
    palette: &Palette,
    px: usize,
    font_px: u32,
    key: Option<&Key>,
    pressed: bool,
) -> Canvas {
    let background = palette.get("background", [0x10, 0x10, 0x10]);
    let Some(key) = key.filter(|k| !k.label.is_empty() || !k.program.is_empty()) else {
        return Canvas::new(px, background);
    };
    let surface = palette.get("surface_2", palette.get("surface", [0x26, 0x26, 0x26]));
    let foreground = palette.get("foreground", [0xd0, 0xd0, 0xd0]);
    let accent = palette.get(
        key.color.as_deref().unwrap_or("accent"),
        palette.get("accent", [0xd0, 0x90, 0x30]),
    );
    let (bg, fg, icon_fg) = if pressed {
        (accent, background, background)
    } else {
        (surface, foreground, accent)
    };
    let mut canvas = Canvas::new(px, bg);
    let scale = px as f32 / 96.0;
    let room = px as f32 - 8.0 * scale;
    let size = font_px as f32 * scale;
    let metrics = |at: f32| {
        fonts
            .text
            .horizontal_line_metrics(at)
            .map_or((at * 0.8, at * 1.2), |m| (m.ascent, m.new_line_size))
    };

    let mut chars = key.label.chars();
    let icon = chars
        .next()
        .filter(|&f| is_icon(f) && matches!(chars.clone().next(), None | Some(' ' | '\n')));
    let text = if icon.is_some() {
        chars.as_str().trim_start()
    } else {
        key.label.as_str()
    };
    let lines: Vec<&str> = if text.is_empty() {
        Vec::new()
    } else {
        text.lines().collect()
    };

    if let Some(icon) = icon {
        let big = if lines.is_empty() { 52.0 } else { 40.0 } * scale;
        let fitted = fit(fonts, &lines, size, room);
        let (rise, line_h) = metrics(fitted);
        let text_h = line_h * lines.len() as f32;
        let gap = if lines.is_empty() { 0.0 } else { 4.0 * scale };
        let top = (px as f32 - big - gap - text_h) / 2.0;
        canvas.line(fonts, &icon.to_string(), big, top + big * 0.85, icon_fg);
        for (i, l) in lines.iter().enumerate() {
            canvas.line(
                fonts,
                l,
                fitted,
                top + big + gap + rise + line_h * i as f32,
                fg,
            );
        }
    } else {
        let fitted = fit(fonts, &lines, size, room);
        let (rise, line_h) = metrics(fitted);
        let top = (px as f32 - line_h * lines.len() as f32) / 2.0;
        for (i, l) in lines.iter().enumerate() {
            canvas.line(fonts, l, fitted, top + rise + line_h * i as f32, fg);
        }
    }
    canvas
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons() {
        assert!(is_icon('\u{f0570}'));
        assert!(is_icon('\u{e795}'));
        assert!(!is_icon('A'));
    }
}
