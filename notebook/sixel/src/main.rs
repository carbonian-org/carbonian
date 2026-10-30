//! carbonian-sixel: RGB pixels in, a sixel picture out, the palette's flat colours kept exact.
//!
//! ```text
//! carbonian-sixel --rgb WIDTHxHEIGHT [--colors N] [--pin-share F] < pixels   (width * height * 3 bytes)
//! carbonian-sixel [--colors N] [--pin-share F] FILE.ppm...                  (binary PPM, P6, maxval 255)
//! ```
//!
//! The first form is what `carbonian_sixel.py` uses (the picture already decoded and fitted to the pane);
//! the sixel goes to standard output as it is. The second prints each file's sixel and a newline.
//! N defaults to `CARBONIAN_MPLSIXEL_COLORS`, else 256; F to 0.002 (the share of the pixels a colour
//! needs to be kept exactly).

use std::io::{self, Read, Write};
use std::process::ExitCode;

use carbonian_sixel::{encode, quantize};

const USAGE: &str = "usage: carbonian-sixel --rgb WIDTHxHEIGHT [--colors N] [--pin-share F] < pixels\n       carbonian-sixel [--colors N] [--pin-share F] FILE.ppm...";

fn main() -> ExitCode {
    match run() {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("carbonian-sixel: {e}");
            ExitCode::from(2)
        }
    }
}

fn run() -> Result<(), String> {
    let mut colors: usize = std::env::var("CARBONIAN_MPLSIXEL_COLORS").ok().and_then(|v| v.parse().ok()).unwrap_or(256);
    let (mut pin_share, mut rgb_size, mut files) = (0.002f64, None, Vec::new());
    let mut args = std::env::args().skip(1);
    while let Some(a) = args.next() {
        match a.as_str() {
            "-h" | "--help" => {
                println!("{USAGE}");
                return Ok(());
            }
            "--version" => {
                println!("carbonian-sixel {}", env!("CARGO_PKG_VERSION"));
                return Ok(());
            }
            "--colors" => colors = args.next().and_then(|v| v.parse().ok()).ok_or("--colors needs a number")?,
            "--pin-share" => pin_share = args.next().and_then(|v| v.parse().ok()).ok_or("--pin-share needs a number")?,
            "--rgb" => rgb_size = Some(size(&args.next().ok_or("--rgb needs WIDTHxHEIGHT")?)?),
            _ if a.starts_with('-') => return Err(format!("unknown option {a}\n{USAGE}")),
            _ => files.push(a),
        }
    }
    let colors = colors.clamp(2, 256);
    let mut out = io::BufWriter::new(io::stdout().lock());
    let mut put = |rgb: &[u8], w: usize, h: usize, newline: bool| -> Result<(), String> {
        let img = quantize(rgb, w, h, colors, pin_share);
        out.write_all(&encode(&img)).map_err(|e| e.to_string())?;
        if newline {
            out.write_all(b"\n").map_err(|e| e.to_string())?;
        }
        Ok(())
    };
    match rgb_size {
        Some((w, h)) => {
            let mut rgb = Vec::with_capacity(w * h * 3);
            io::stdin().lock().read_to_end(&mut rgb).map_err(|e| e.to_string())?;
            if rgb.len() != w * h * 3 {
                return Err(format!("{w}x{h} needs {} bytes of RGB, got {}", w * h * 3, rgb.len()));
            }
            put(&rgb, w, h, false)?;
        }
        None if files.is_empty() => return Err(USAGE.to_string()),
        None => {
            for f in &files {
                let data = std::fs::read(f).map_err(|e| format!("{f}: {e}"))?;
                let (w, h, rgb) = ppm(&data).map_err(|e| format!("{f}: {e}"))?;
                put(rgb, w, h, true)?;
            }
        }
    }
    out.flush().map_err(|e| e.to_string())
}

fn size(s: &str) -> Result<(usize, usize), String> {
    let (w, h) = s.split_once(['x', 'X']).ok_or_else(|| format!("{s}: not WIDTHxHEIGHT"))?;
    match (w.parse(), h.parse()) {
        (Ok(w), Ok(h)) if w > 0 && h > 0 => Ok((w, h)),
        _ => Err(format!("{s}: not WIDTHxHEIGHT")),
    }
}

/// A binary PPM (P6, maxval 255): (width, height, the pixels).
fn ppm(data: &[u8]) -> Result<(usize, usize, &[u8]), String> {
    let mut pos = 0;
    let mut field = || -> Result<&[u8], String> {
        loop {
            while pos < data.len() && data[pos].is_ascii_whitespace() {
                pos += 1;
            }
            if pos < data.len() && data[pos] == b'#' {
                while pos < data.len() && data[pos] != b'\n' {
                    pos += 1;
                }
                continue;
            }
            break;
        }
        let start = pos;
        while pos < data.len() && !data[pos].is_ascii_whitespace() {
            pos += 1;
        }
        if start == pos { Err("a short PPM header".to_string()) } else { Ok(&data[start..pos]) }
    };
    if field()? != b"P6" {
        return Err("not a binary PPM (P6)".into());
    }
    let num = |f: &[u8]| std::str::from_utf8(f).ok().and_then(|s| s.parse::<usize>().ok()).ok_or("a bad number in the PPM header");
    let w = num(field()?)?;
    let h = num(field()?)?;
    if num(field()?)? != 255 {
        return Err("only maxval 255".into());
    }
    let body = &data[pos + 1..];
    if body.len() < w * h * 3 {
        return Err("the PPM is shorter than its header says".into());
    }
    Ok((w, h, &body[..w * h * 3]))
}
