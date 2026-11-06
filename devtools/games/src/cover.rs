//! A game's cover, in sixel: Steam's library picture (600x900, `library_600x900.jpg` on Steam's CDN; the
//! 460x215 `header.jpg` when a game has none), fetched once with curl into ~/.cache/carbonian/games/covers,
//! decoded here (zune-jpeg), scaled to fit by area averaging, and encoded by carbonian-sixel (the house's
//! quantiser and encoder, the palette's flat colours kept exact). A game with no picture at all leaves a
//! `<appid>.none`, so it is not asked for again.

use crate::conf;
use std::fs;
use std::path::PathBuf;
use std::process::{Command, Stdio};

const CDN: &str = "https://cdn.cloudflare.steamstatic.com/steam/apps";
const PICTURES: [&str; 2] = ["library_600x900.jpg", "header.jpg"];

fn dir() -> PathBuf {
    conf::cache_dir().join("covers")
}

/// The cover's file, fetched the first time; None when Steam has no picture for the game.
#[must_use]
pub fn file(appid: u32) -> Option<PathBuf> {
    let d = dir();
    let jpg = d.join(format!("{appid}.jpg"));
    if jpg.is_file() {
        return Some(jpg);
    }
    let none = d.join(format!("{appid}.none"));
    if none.exists() || fs::create_dir_all(&d).is_err() {
        return None;
    }
    let tmp = d.join(format!(".{appid}.{}.jpg", std::process::id()));
    for name in PICTURES {
        let ok = Command::new("curl")
            .args(["-fsSL", "--max-time", "20", "-o"])
            .arg(&tmp)
            .arg(format!("{CDN}/{appid}/{name}"))
            .stdin(Stdio::null())
            .stderr(Stdio::null())
            .status()
            .is_ok_and(|s| s.success());
        if ok && fs::rename(&tmp, &jpg).is_ok() {
            return Some(jpg);
        }
    }
    let _ = fs::remove_file(&tmp);
    let _ = fs::write(none, "");
    None
}

/// RGB pixels, row by row.
#[derive(Debug)]
pub struct Rgb {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u8>,
}

/// # Errors
/// Not a JPEG zune-jpeg can read.
pub fn decode(data: &[u8]) -> Result<Rgb, String> {
    use zune_jpeg::zune_core::colorspace::ColorSpace;
    use zune_jpeg::zune_core::options::DecoderOptions;
    let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGB);
    let mut dec = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(data), opts);
    let px = dec.decode().map_err(|e| format!("jpeg: {e:?}"))?;
    let (w, h) = dec.dimensions().ok_or("jpeg: no size")?;
    if w == 0 || h == 0 || px.len() != w * h * 3 {
        return Err("jpeg: an odd size".into());
    }
    Ok(Rgb { w, h, px })
}

/// The largest size with the picture's proportions inside `max_w` x `max_h`, the height a multiple of 6
/// (a sixel band), never larger than the picture.
#[must_use]
pub fn fit(w: usize, h: usize, max_w: usize, max_h: usize) -> (usize, usize) {
    let s = (max_w as f64 / w as f64).min(max_h as f64 / h as f64).min(1.0);
    let tw = ((w as f64 * s) as usize).max(1);
    let th = (((h as f64 * s) as usize) / 6 * 6).max(6);
    (tw, th)
}

/// Downscaled by area averaging: each target pixel the mean of the source pixels it covers.
#[must_use]
pub fn scale(src: &Rgb, tw: usize, th: usize) -> Rgb {
    let mut px = vec![0u8; tw * th * 3];
    for ty in 0..th {
        let y0 = ty * src.h / th;
        let y1 = ((ty + 1) * src.h / th).max(y0 + 1).min(src.h);
        for tx in 0..tw {
            let x0 = tx * src.w / tw;
            let x1 = ((tx + 1) * src.w / tw).max(x0 + 1).min(src.w);
            let mut sum = [0u32; 3];
            for y in y0..y1 {
                let row = &src.px[(y * src.w + x0) * 3..(y * src.w + x1) * 3];
                for p in row.as_chunks::<3>().0 {
                    sum[0] += u32::from(p[0]);
                    sum[1] += u32::from(p[1]);
                    sum[2] += u32::from(p[2]);
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            let o = (ty * tw + tx) * 3;
            for c in 0..3 {
                px[o + c] = (sum[c] / n) as u8;
            }
        }
    }
    Rgb { w: tw, h: th, px }
}

/// The cover as a sixel picture at most `max_w` x `max_h` pixels; None when there is no cover.
#[must_use]
pub fn sixel(appid: u32, max_w: usize, max_h: usize) -> Option<Vec<u8>> {
    if appid >= crate::local::BASE {
        return None;   // a game outside Steam: no Steam art to fetch
    }
    let data = fs::read(file(appid)?).ok()?;
    let img = decode(&data).ok()?;
    let (tw, th) = fit(img.w, img.h, max_w, max_h);
    let small = scale(&img, tw, th);
    let q = carbonian_sixel::quantize(&small.px, small.w, small.h, 256, 0.002);
    Some(carbonian_sixel::encode(&q))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fits_inside_and_in_bands() {
        assert_eq!(fit(600, 900, 400, 1000), (400, 600));
        assert_eq!(fit(600, 900, 1000, 450), (300, 450));
        assert_eq!(fit(460, 215, 300, 900), (300, 138));
        assert_eq!(fit(100, 100, 1000, 1000), (100, 96));
    }

    #[test]
    fn scale_averages() {
        let src = Rgb { w: 2, h: 2, px: vec![0, 0, 0, 255, 255, 255, 0, 0, 0, 255, 255, 255] };
        assert_eq!(scale(&src, 1, 1).px, [127, 127, 127]);
    }
}
