//! The sixel core of `carbonian_sixel.py` in Rust: the same quantiser (the colours that cover a
//! share of the picture kept exact, the rest median-cut) and the same encoder (carbonian-map's),
//! byte for byte. tests/differential.py holds it to the Python, which stays the reference.

use std::io::Write;

/// A picture reduced to at most 256 colours: one palette index per pixel, row by row.
#[derive(Debug)]
pub struct Indexed {
    pub width: usize,
    pub height: usize,
    pub pixels: Vec<u8>,
    pub palette: Vec<[u8; 3]>,
}

/// `rgb`: width * height * 3 bytes. As `quantize` in `carbonian_sixel.py`: colours covering at least
/// `pin_share` of the pixels are kept exactly (at most `ncolors / 2` of them, the most used first);
/// all others are median-cut into the remaining entries; every colour maps to its nearest entry.
///
/// # Panics
///
/// Never: every pixel's colour is one of the distinct colours counted from the same pixels.
#[must_use]
pub fn quantize(rgb: &[u8], width: usize, height: usize, ncolors: usize, pin_share: f64) -> Indexed {
    let keys: Vec<u32> = rgb
        .as_chunks::<3>()
        .0
        .iter()
        .map(|p| (u32::from(p[0]) << 16) | (u32::from(p[1]) << 8) | u32::from(p[2]))
        .collect();
    // the distinct colours in ascending order and how many pixels each covers (np.unique)
    let mut sorted = keys.clone();
    sorted.sort_unstable();
    let mut uniq: Vec<u32> = Vec::new();
    let mut cnt: Vec<u64> = Vec::new();
    for &k in &sorted {
        if uniq.last() == Some(&k) {
            *cnt.last_mut().expect("a count for every colour") += 1;
        } else {
            uniq.push(k);
            cnt.push(1);
        }
    }
    let cols: Vec<[i64; 3]> = uniq
        .iter()
        .map(|&k| [i64::from((k >> 16) & 255), i64::from((k >> 8) & 255), i64::from(k & 255)])
        .collect();
    let pal: Vec<[f64; 3]> = if uniq.len() <= ncolors {
        cols.iter().map(|c| c.map(|v| v as f64)).collect()
    } else {
        median_cut(&cols, &cnt, keys.len(), ncolors, pin_share)
    };
    let near: Vec<u8> = cols.iter().map(|c| nearest(c, &pal)).collect();
    // one lookup per run of equal pixels (flat areas are long runs)
    let mut pixels = Vec::with_capacity(keys.len());
    let (mut last_key, mut last_idx) = (u32::MAX, 0u8);
    for &k in &keys {
        if k != last_key {
            last_idx = near[uniq.binary_search(&k).expect("every pixel's colour is in uniq")];
            last_key = k;
        }
        pixels.push(last_idx);
    }
    let palette = pal.iter().map(|c| c.map(|v| v.round_ties_even() as u8)).collect();
    Indexed { width, height, pixels, palette }
}

/// The nearest palette entry, the first one on a tie (`np.argmin`). The distance is summed as
/// `NumPy`'s reduction over the last axis does it, first + (second + third), so a tie between two
/// entries resolves as it does in the Python.
fn nearest(c: &[i64; 3], pal: &[[f64; 3]]) -> u8 {
    let c = c.map(|v| v as f64);
    let (mut best, mut best_d) = (0usize, f64::INFINITY);
    for (i, p) in pal.iter().enumerate() {
        let d0 = (c[0] - p[0]) * (c[0] - p[0]);
        let d1 = (c[1] - p[1]) * (c[1] - p[1]);
        let d2 = (c[2] - p[2]) * (c[2] - p[2]);
        let d = d0 + (d1 + d2);
        if d < best_d {
            best_d = d;
            best = i;
        }
    }
    best as u8
}

/// (weighted spread, channel) of a box: how much splitting it would help.
fn score(b: &[usize], cols: &[[i64; 3]], cnt: &[u64]) -> (f64, usize) {
    if b.len() < 2 {
        return (-1.0, 0);
    }
    let (mut lo, mut hi, mut weight) = ([i64::MAX; 3], [i64::MIN; 3], 0u64);
    for &i in b {
        for ch in 0..3 {
            lo[ch] = lo[ch].min(cols[i][ch]);
            hi[ch] = hi[ch].max(cols[i][ch]);
        }
        weight += cnt[i];
    }
    let span = [hi[0] - lo[0], hi[1] - lo[1], hi[2] - lo[2]];
    let mut ch = 0;
    for c in 1..3 {
        if span[c] > span[ch] {
            ch = c;
        }
    }
    (span[ch] as f64 * (weight as f64).powf(0.5), ch)
}

fn median_cut(cols: &[[i64; 3]], cnt: &[u64], npixels: usize, ncolors: usize, pin_share: f64) -> Vec<[f64; 3]> {
    // most used first; a stable sort, so ties keep the colour order (np.argsort(kind='stable'))
    let mut order: Vec<usize> = (0..cols.len()).collect();
    order.sort_by(|&a, &b| cnt[b].cmp(&cnt[a]));
    let pinned: Vec<usize> = order
        .iter()
        .take(ncolors / 2)
        .copied()
        .filter(|&i| cnt[i] as f64 >= pin_share * npixels as f64)
        .collect();
    let mut pal: Vec<[f64; 3]> = pinned.iter().map(|&i| cols[i].map(|v| v as f64)).collect();
    let mut is_pinned = vec![false; cols.len()];
    for &i in &pinned {
        is_pinned[i] = true;
    }
    let b0: Vec<usize> = (0..cols.len()).filter(|&i| !is_pinned[i]).collect();
    let mut boxes: Vec<((f64, usize), Vec<usize>)> = vec![(score(&b0, cols, cnt), b0)];
    while boxes.len() < ncolors - pinned.len() {
        let mut bi = 0;
        for k in 1..boxes.len() {
            if boxes[k].0.0 > boxes[bi].0.0 {
                bi = k;
            }
        }
        let ((sc, ch), mut b) = boxes.remove(bi);
        if sc < 0.0 {
            boxes.push(((sc, ch), b));
            break;
        }
        b.sort_by_key(|&i| cols[i][ch]);
        let mut cum = Vec::with_capacity(b.len());
        let mut sum = 0u64;
        for &i in &b {
            sum += cnt[i];
            cum.push(sum);
        }
        let half = sum as f64 / 2.0;
        let pos = cum.partition_point(|&c| (c as f64) < half);
        let cut = (pos + 1).max(1).min(b.len() - 1);
        let right = b.split_off(cut);
        boxes.push((score(&b, cols, cnt), b));
        boxes.push((score(&right, cols, cnt), right));
    }
    // each box's colour: the mean of its colours weighted by their pixels (the sums are exact)
    for (_, b) in &boxes {
        if b.is_empty() {
            continue;
        }
        let (mut s, mut weight) = ([0u64; 3], 0u64);
        for &i in b {
            for ch in 0..3 {
                s[ch] += cols[i][ch] as u64 * cnt[i];
            }
            weight += cnt[i];
        }
        let w = weight as f64;
        pal.push([s[0] as f64 / w, s[1] as f64 / w, s[2] as f64 / w]);
    }
    pal
}

fn rle(out: &mut Vec<u8>, ch: u8, n: usize) {
    if n > 3 {
        write!(out, "!{n}").expect("writing to a Vec");
        out.push(ch);
    } else {
        out.extend(std::iter::repeat_n(ch, n));
    }
}

/// The sixel picture, as `encode_sixel` in `carbonian_sixel.py`: only the palette entries in use are
/// registered, in index order; each band of six rows draws one colour at a time, runs merged.
#[must_use]
pub fn encode(img: &Indexed) -> Vec<u8> {
    let (w, h, buf) = (img.width, img.height, &img.pixels);
    let mut used = [false; 256];
    for &p in buf {
        used[p as usize] = true;
    }
    let mut reg = [0usize; 256];
    let mut nreg = 0;
    let mut out = Vec::with_capacity(w * h / 2 + 4096);
    write!(out, "\x1bP0;1;0q\"1;1;{w};{h}").expect("writing to a Vec");
    for idx in 0..256 {
        if used[idx] {
            reg[idx] = nreg;
            let pct = |v: u8| (f64::from(u32::from(v) * 100) / 255.0).round_ties_even() as u32;
            let [r, g, b] = img.palette[idx];
            write!(out, "#{nreg};2;{};{};{}", pct(r), pct(g), pct(b)).expect("writing to a Vec");
            nreg += 1;
        }
    }
    // per register: the runs (start, length, character) of the band, in x order
    let mut per: Vec<Vec<(usize, usize, u8)>> = vec![Vec::new(); nreg];
    for top in (0..h).step_by(6) {
        let nk = 6.min(h - top);
        for runs in &mut per {
            runs.clear();
        }
        let same = |a: usize, b: usize| (0..nk).all(|k| buf[(top + k) * w + a] == buf[(top + k) * w + b]);
        let mut x = 0;
        while x < w {
            let mut n = 1;
            while x + n < w && same(x + n, x) {
                n += 1;
            }
            // each colour of the column and the rows it covers, in order of first appearance
            let mut masks: [(u8, u8); 6] = [(0, 0); 6];
            let mut nm = 0;
            for k in 0..nk {
                let p = buf[(top + k) * w + x];
                if let Some(m) = masks[..nm].iter_mut().find(|m| m.0 == p) {
                    m.1 |= 1 << k;
                } else {
                    masks[nm] = (p, 1 << k);
                    nm += 1;
                }
            }
            for &(p, bits) in &masks[..nm] {
                let ch = 63 + bits;
                let runs = &mut per[reg[p as usize]];
                if let Some(last) = runs.last_mut()
                    && last.2 == ch
                    && last.0 + last.1 == x
                {
                    last.1 += n;
                } else {
                    runs.push((x, n, ch));
                }
            }
            x += n;
        }
        let mut first = true;
        for (rg, runs) in per.iter().enumerate() {
            if runs.is_empty() {
                continue;
            }
            if !first {
                out.push(b'$');
            }
            first = false;
            write!(out, "#{rg}").expect("writing to a Vec");
            let mut pos = 0;
            for &(x0, n, ch) in runs {
                if x0 > pos {
                    rle(&mut out, b'?', x0 - pos);
                }
                rle(&mut out, ch, n);
                pos = x0 + n;
            }
        }
        out.push(b'-');
    }
    out.extend_from_slice(b"\x1b\\");
    out
}
