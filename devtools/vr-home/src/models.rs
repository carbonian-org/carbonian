//! 3D files for the home (`carbonian-ctl vr home view FILE`): OBJ (with its MTL's diffuse colours), STL (text or
//! binary) and PLY (text or binary little endian, vertex colours when it has them), read without libraries into
//! one mesh: positions, normals (computed when the file has none: smooth where faces share a vertex), colours
//! (linear, for the sRGB target), triangles. Read on a thread of its own: a big file never stalls a frame.
//! An OBJ's textures too: its `vt` coordinates and its MTL's `map_Kd` (PNG or JPEG, sRGB; an alpha below half cuts the
//! surface away, for rings and leaves), the triangles grouped by the picture they use.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub col: [f32; 3],
    pub uv: [f32; 2],
}

/// A picture, RGBA (sRGB), rows top down.
pub struct Image {
    pub w: u32,
    pub h: u32,
    pub rgba: Vec<u8>,
}

/// A run of the indices drawn with one picture (an index into `images`; none: plain colour).
#[derive(Clone, Copy, Debug)]
pub struct Part {
    pub first: u32,
    pub count: u32,
    pub image: Option<usize>,
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    pub parts: Vec<Part>,
    pub images: Vec<Image>,
    /// The bounding box, in the file's units.
    pub min: [f32; 3],
    pub max: [f32; 3],
}

impl Mesh {
    pub fn centre(&self) -> [f32; 3] {
        [0, 1, 2].map(|i| (self.min[i] + self.max[i]) / 2.0)
    }
    /// The largest side of the box.
    pub fn size(&self) -> f32 {
        (0..3).map(|i| self.max[i] - self.min[i]).fold(0.0, f32::max)
    }
}

/// The most triangles read (a scan of millions is cut, said in the log): the home stays smooth.
const MAX_TRIANGLES: usize = 4_000_000;

fn linear(c: [f32; 3]) -> [f32; 3] {
    c.map(|v| v.clamp(0.0, 1.0).powf(2.2))
}

/// The file read, by its extension.
pub fn load(path: &Path, default_colour: [f32; 3]) -> Result<Mesh, String> {
    let ext = path.extension().and_then(|e| e.to_str()).unwrap_or("").to_lowercase();
    let data = std::fs::read(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut tex = Textures::default();
    let (mut pos, mut tris, mut cols, mut nrms) = match ext.as_str() {
        "obj" => obj(&data, path, default_colour, &mut tex)?,
        "stl" => stl(&data, default_colour)?,
        "ply" => ply(&data, default_colour)?,
        _ => return Err(format!("{}: not OBJ, STL or PLY", path.display())),
    };
    if pos.is_empty() || tris.is_empty() {
        return Err(format!("{}: no triangles", path.display()));
    }
    if tris.len() / 3 > MAX_TRIANGLES {
        eprintln!("carbonian-vr-home: {}: {} triangles, the first {MAX_TRIANGLES} shown", path.display(), tris.len() / 3);
        tris.truncate(MAX_TRIANGLES * 3);
        tex.tri_image.truncate(MAX_TRIANGLES);
    }
    if cols.len() != pos.len() {
        cols = vec![linear(default_colour); pos.len()];
    }
    if nrms.len() != pos.len() {
        nrms = smooth_normals(&pos, &tris);
    }
    let mut min = [f32::MAX; 3];
    let mut max = [f32::MIN; 3];
    for p in &pos {
        for i in 0..3 {
            min[i] = min[i].min(p[i]);
            max[i] = max[i].max(p[i]);
        }
    }
    if tex.uv.len() != pos.len() {
        tex.uv = vec![[0.0, 0.0]; pos.len()];
    }
    let vertices = pos
        .drain(..)
        .zip(nrms)
        .zip(cols)
        .zip(tex.uv)
        .map(|(((p, n), c), uv)| Vertex { pos: p, nrm: n, col: c, uv })
        .collect();
    // the pictures read (a file that would not read: its triangles plain), the triangles grouped by picture
    let mut images = Vec::new();
    let mut slot: Vec<Option<usize>> = Vec::new();
    for f in &tex.files {
        match image(f) {
            Ok(i) => {
                slot.push(Some(images.len()));
                images.push(i);
            }
            Err(e) => {
                eprintln!("carbonian-vr-home: {e}");
                slot.push(None);
            }
        }
    }
    let (indices, parts) = if tex.tri_image.len() == tris.len() / 3 && !images.is_empty() {
        let mut order: Vec<usize> = (0..tris.len() / 3).collect();
        let which = |t: usize| tex.tri_image[t].and_then(|f| slot[f]);
        order.sort_by_key(|&t| which(t).map_or(0, |i| i + 1));
        let mut indices = Vec::with_capacity(tris.len());
        let mut parts: Vec<Part> = Vec::new();
        for t in order {
            let img = which(t);
            match parts.last_mut() {
                Some(p) if p.image == img => p.count += 3,
                _ => parts.push(Part { first: indices.len() as u32, count: 3, image: img }),
            }
            indices.extend_from_slice(&tris[t * 3..t * 3 + 3]);
        }
        (indices, parts)
    } else {
        let n = tris.len() as u32;
        (tris, vec![Part { first: 0, count: n, image: None }])
    };
    Ok(Mesh { vertices, indices, parts, images, min, max })
}

/// An OBJ's texture coordinates (a vertex each), the picture files its materials name, which one each triangle uses.
#[derive(Default)]
struct Textures {
    uv: Vec<[f32; 2]>,
    files: Vec<PathBuf>,
    tri_image: Vec<Option<usize>>,
}

/// The biggest side a picture is kept at (bigger ones halved until they fit).
const MAX_SIDE: u32 = 8192;

/// A PNG or JPEG read into RGBA.
pub fn image(path: &Path) -> Result<Image, String> {
    let err = |e: &dyn std::fmt::Display| format!("{}: {e}", path.display());
    let data = std::fs::read(path).map_err(|e| err(&e))?;
    let mut img = if data.starts_with(b"\x89PNG") {
        let mut dec = png::Decoder::new(std::io::Cursor::new(&data));
        dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
        let mut r = dec.read_info().map_err(|e| err(&e))?;
        let mut buf = vec![0; r.output_buffer_size().ok_or_else(|| err(&"too big"))?];
        let info = r.next_frame(&mut buf).map_err(|e| err(&e))?;
        let (w, h) = (info.width, info.height);
        let px = &buf[..info.buffer_size()];
        let rgba: Vec<u8> = match info.color_type {
            png::ColorType::Rgba => px.to_vec(),
            png::ColorType::Rgb => px.chunks_exact(3).flat_map(|c| [c[0], c[1], c[2], 255]).collect(),
            png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|c| [c[0], c[0], c[0], c[1]]).collect(),
            png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
            png::ColorType::Indexed => return Err(err(&"an indexed PNG not expanded")),
        };
        Image { w, h, rgba }
    } else if data.starts_with(&[0xff, 0xd8]) {
        use zune_jpeg::zune_core::colorspace::ColorSpace;
        use zune_jpeg::zune_core::options::DecoderOptions;
        let opts = DecoderOptions::default().jpeg_set_out_colorspace(ColorSpace::RGBA).set_max_width(1 << 15).set_max_height(1 << 15);
        let mut dec = zune_jpeg::JpegDecoder::new_with_options(std::io::Cursor::new(&data), opts);
        let rgba = dec.decode().map_err(|e| err(&e))?;
        let (w, h) = dec.dimensions().ok_or_else(|| err(&"no size"))?;
        Image { w: w as u32, h: h as u32, rgba }
    } else {
        return Err(err(&"not PNG or JPEG"));
    };
    if img.rgba.len() != (img.w * img.h * 4) as usize || img.w == 0 || img.h == 0 {
        return Err(err(&"a picture of an odd size"));
    }
    while img.w.max(img.h) > MAX_SIDE {
        img = half(&img);
    }
    Ok(img)
}

/// Half as big each way (boxes of four averaged).
fn half(i: &Image) -> Image {
    let (w, h) = ((i.w / 2).max(1), (i.h / 2).max(1));
    let mut rgba = vec![0u8; (w * h * 4) as usize];
    for y in 0..h {
        for x in 0..w {
            for c in 0..4 {
                let at = |xx: u32, yy: u32| u32::from(i.rgba[((yy.min(i.h - 1) * i.w + xx.min(i.w - 1)) * 4 + c) as usize]);
                let s = at(2 * x, 2 * y) + at(2 * x + 1, 2 * y) + at(2 * x, 2 * y + 1) + at(2 * x + 1, 2 * y + 1);
                rgba[((y * w + x) * 4 + c) as usize] = (s / 4) as u8;
            }
        }
    }
    Image { w, h, rgba }
}

type Parts = (Vec<[f32; 3]>, Vec<u32>, Vec<[f32; 3]>, Vec<[f32; 3]>);

fn smooth_normals(pos: &[[f32; 3]], tris: &[u32]) -> Vec<[f32; 3]> {
    let mut n = vec![[0.0f32; 3]; pos.len()];
    for t in tris.chunks_exact(3) {
        let (a, b, c) = (pos[t[0] as usize], pos[t[1] as usize], pos[t[2] as usize]);
        let u = [b[0] - a[0], b[1] - a[1], b[2] - a[2]];
        let v = [c[0] - a[0], c[1] - a[1], c[2] - a[2]];
        let f = [u[1] * v[2] - u[2] * v[1], u[2] * v[0] - u[0] * v[2], u[0] * v[1] - u[1] * v[0]]; // area-weighted
        for &i in t {
            for k in 0..3 {
                n[i as usize][k] += f[k];
            }
        }
    }
    for v in &mut n {
        let l = (v[0] * v[0] + v[1] * v[1] + v[2] * v[2]).sqrt();
        *v = if l > 1e-20 { [v[0] / l, v[1] / l, v[2] / l] } else { [0.0, 1.0, 0.0] };
    }
    n
}

fn floats<'a>(it: impl Iterator<Item = &'a str>) -> Vec<f32> {
    it.filter_map(|s| s.parse::<f32>().ok()).collect()
}

/// OBJ: v, vt, vn, f (polygons as fans; v, v/t, v//n, v/t/n; negative indices), usemtl with the MTL's Kd and map_Kd.
fn obj(data: &[u8], path: &Path, default_colour: [f32; 3], tex: &mut Textures) -> Result<Parts, String> {
    let text = String::from_utf8_lossy(data);
    let mut vs: Vec<[f32; 3]> = Vec::new();
    let mut vts: Vec<[f32; 2]> = Vec::new();
    let mut vns: Vec<[f32; 3]> = Vec::new();
    // a material: its colour, its picture (an index into tex.files)
    let mut materials: HashMap<String, ([f32; 3], Option<usize>)> = HashMap::new();
    let mut colour = linear(default_colour);
    let mut picture: Option<usize> = None;
    // each distinct (position, normal, colour) a vertex of its own
    let mut out_pos = Vec::new();
    let mut out_nrm = Vec::new();
    let mut out_col = Vec::new();
    let mut tris = Vec::new();
    let mut seen: HashMap<(u32, i64, i64, u32), u32> = HashMap::new();
    let mut colour_id = 0u32;
    let mut has_normals = true;
    for line in text.lines() {
        let mut w = line.split_whitespace();
        match w.next() {
            Some("v") => {
                let f = floats(w);
                if f.len() >= 3 {
                    vs.push([f[0], f[1], f[2]]);
                }
            }
            Some("vt") => {
                let f = floats(w);
                if f.len() >= 2 {
                    vts.push([f[0], 1.0 - f[1]]); // OBJ's v up from the bottom; pictures' rows down from the top
                }
            }
            Some("vn") => {
                let f = floats(w);
                if f.len() >= 3 {
                    vns.push([f[0], f[1], f[2]]);
                }
            }
            Some("mtllib") => {
                let rest: Vec<&str> = w.collect();
                let dir = path.parent().unwrap_or(Path::new("."));
                if let Ok(m) = std::fs::read_to_string(dir.join(rest.join(" "))) {
                    let mut name = String::new();
                    let mut kd_given = false;
                    for l in m.lines() {
                        let mut mw = l.split_whitespace();
                        match mw.next() {
                            Some("newmtl") => {
                                name = mw.collect::<Vec<_>>().join(" ");
                                materials.insert(name.clone(), (linear(default_colour), None));
                                kd_given = false;
                            }
                            Some("Kd") => {
                                let f = floats(mw);
                                if f.len() >= 3 {
                                    materials.entry(name.clone()).or_insert((linear(default_colour), None)).0 =
                                        linear([f[0], f[1], f[2]]);
                                    kd_given = true;
                                }
                            }
                            Some("map_Kd") => {
                                // the file is the last word (options before it are not read)
                                if let Some(file) = mw.next_back() {
                                    let f = dir.join(file);
                                    let i = tex.files.iter().position(|g| g == &f).unwrap_or_else(|| {
                                        tex.files.push(f);
                                        tex.files.len() - 1
                                    });
                                    let m = materials.entry(name.clone()).or_insert((linear(default_colour), None));
                                    m.1 = Some(i);
                                    if !kd_given {
                                        m.0 = [1.0; 3];
                                    }
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Some("usemtl") => {
                let name = w.collect::<Vec<_>>().join(" ");
                let (c, p) = materials.get(&name).copied().unwrap_or((linear(default_colour), None));
                // the Kd times the picture (a material with a picture and no Kd: the picture as it is)
                colour = c;
                picture = p;
                colour_id += 1;
            }
            Some("f") => {
                let mut poly = Vec::new();
                for item in w {
                    let mut parts = item.split('/');
                    let vi: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    let ti: Option<i64> = parts.next().and_then(|s| s.parse().ok());
                    let ni: Option<i64> = parts.next().and_then(|s| s.parse().ok());
                    let resolve = |i: i64, len: usize| -> Option<usize> {
                        if i > 0 && (i as usize) <= len {
                            Some(i as usize - 1)
                        } else if i < 0 && ((-i) as usize) <= len {
                            Some(len - (-i) as usize)
                        } else {
                            None
                        }
                    };
                    let Some(v) = resolve(vi, vs.len()) else { continue };
                    let n = ni.and_then(|n| resolve(n, vns.len()));
                    if n.is_none() {
                        has_normals = false;
                    }
                    let t = ti.and_then(|t| resolve(t, vts.len()));
                    let key = (v as u32, n.map_or(-1, |n| n as i64), t.map_or(-1, |t| t as i64), colour_id);
                    let idx = *seen.entry(key).or_insert_with(|| {
                        out_pos.push(vs[v]);
                        out_nrm.push(n.map_or([0.0, 0.0, 0.0], |n| vns[n]));
                        out_col.push(colour);
                        tex.uv.push(t.map_or([0.0, 0.0], |t| vts[t]));
                        (out_pos.len() - 1) as u32
                    });
                    poly.push(idx);
                }
                for k in 1..poly.len().saturating_sub(1) {
                    tris.extend_from_slice(&[poly[0], poly[k], poly[k + 1]]);
                    tex.tri_image.push(picture);
                }
            }
            _ => {}
        }
    }
    if !has_normals {
        out_nrm.clear(); // computed (smooth) from the faces
    }
    Ok((out_pos, tris, out_col, out_nrm))
}

/// STL: binary (80 bytes, a count, 50 bytes a triangle) or text ("solid ... facet ... vertex").
fn stl(data: &[u8], default_colour: [f32; 3]) -> Result<Parts, String> {
    let binary = data.len() >= 84 && {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        84 + n * 50 == data.len()
    };
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    if binary {
        let n = u32::from_le_bytes([data[80], data[81], data[82], data[83]]) as usize;
        let f = |o: usize| f32::from_le_bytes([data[o], data[o + 1], data[o + 2], data[o + 3]]);
        for t in 0..n {
            let o = 84 + t * 50;
            let normal = [f(o), f(o + 4), f(o + 8)];
            for v in 0..3 {
                let p = o + 12 + v * 12;
                pos.push([f(p), f(p + 4), f(p + 8)]);
                nrm.push(normal);
            }
        }
    } else {
        let text = String::from_utf8_lossy(data);
        let mut normal = [0.0; 3];
        for line in text.lines() {
            let mut w = line.split_whitespace();
            match w.next() {
                Some("facet") => {
                    let f = floats(w.skip(1));
                    if f.len() >= 3 {
                        normal = [f[0], f[1], f[2]];
                    }
                }
                Some("vertex") => {
                    let f = floats(w);
                    if f.len() >= 3 {
                        pos.push([f[0], f[1], f[2]]);
                        nrm.push(normal);
                    }
                }
                _ => {}
            }
        }
    }
    // a file whose normals are zeros: computed from the triangles (flat: STL shares no vertex)
    if nrm.iter().all(|n| n == &[0.0, 0.0, 0.0]) {
        nrm.clear();
    }
    let tris = (0..pos.len() as u32).collect();
    let n = pos.len();
    Ok((pos, tris, vec![linear(default_colour); n], nrm))
}

/// PLY: the header, then the vertices (x y z, nx ny nz, red green blue when present) and the faces (polygons as
/// fans), as text or binary little endian.
fn ply(data: &[u8], _default_colour: [f32; 3]) -> Result<Parts, String> {
    let end = data.windows(11).position(|w| w == b"end_header\n").ok_or("PLY: no end_header")? + 11;
    let header = String::from_utf8_lossy(&data[..end]);
    let mut format = "";
    let mut elements: Vec<(String, usize, Vec<(String, String, Option<(String, String)>)>)> = Vec::new();
    for line in header.lines() {
        let w: Vec<&str> = line.split_whitespace().collect();
        match w.as_slice() {
            ["format", f, ..] => format = if *f == "ascii" { "ascii" } else if *f == "binary_little_endian" { "le" } else { "other" },
            ["element", name, count] => elements.push((name.to_string(), count.parse().unwrap_or(0), Vec::new())),
            ["property", "list", count_t, item_t, name] => {
                if let Some(e) = elements.last_mut() {
                    e.2.push((name.to_string(), String::new(), Some((count_t.to_string(), item_t.to_string()))));
                }
            }
            ["property", t, name] => {
                if let Some(e) = elements.last_mut() {
                    e.2.push((name.to_string(), t.to_string(), None));
                }
            }
            _ => {}
        }
    }
    if format == "other" {
        return Err("PLY: big endian is not read".into());
    }
    let size = |t: &str| match t {
        "char" | "uchar" | "int8" | "uint8" => 1,
        "short" | "ushort" | "int16" | "uint16" => 2,
        "int" | "uint" | "float" | "int32" | "uint32" | "float32" => 4,
        "double" | "float64" => 8,
        _ => 4,
    };
    let read = |t: &str, b: &[u8]| -> f64 {
        match t {
            "char" | "int8" => b[0] as i8 as f64,
            "uchar" | "uint8" => b[0] as f64,
            "short" | "int16" => i16::from_le_bytes([b[0], b[1]]) as f64,
            "ushort" | "uint16" => u16::from_le_bytes([b[0], b[1]]) as f64,
            "int" | "int32" => i32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "uint" | "uint32" => u32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
            "double" | "float64" => f64::from_le_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]]),
            _ => f32::from_le_bytes([b[0], b[1], b[2], b[3]]) as f64,
        }
    };
    let mut pos = Vec::new();
    let mut nrm = Vec::new();
    let mut col = Vec::new();
    let mut tris = Vec::new();
    let body = &data[end..];
    let text = String::from_utf8_lossy(body);
    let mut words = text.split_ascii_whitespace();
    let mut at = 0usize; // binary offset
    for (name, count, props) in &elements {
        for _ in 0..*count {
            let mut vals: HashMap<&str, f64> = HashMap::new();
            let mut list: Vec<u32> = Vec::new();
            for (pname, t, lst) in props {
                if let Some((ct, it)) = lst {
                    let n = if format == "ascii" {
                        words.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0) as usize
                    } else {
                        let v = read(ct, &body[at..]);
                        at += size(ct);
                        v as usize
                    };
                    for _ in 0..n {
                        let v = if format == "ascii" {
                            words.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
                        } else {
                            let v = read(it, &body[at..]);
                            at += size(it);
                            v
                        };
                        list.push(v as u32);
                    }
                } else {
                    let v = if format == "ascii" {
                        words.next().and_then(|s| s.parse::<f64>().ok()).unwrap_or(0.0)
                    } else {
                        if at + size(t) > body.len() {
                            return Err("PLY: the file ends early".into());
                        }
                        let v = read(t, &body[at..]);
                        at += size(t);
                        v
                    };
                    vals.insert(pname.as_str(), v);
                }
            }
            if name == "vertex" {
                let g = |k: &str| vals.get(k).copied().unwrap_or(0.0) as f32;
                pos.push([g("x"), g("y"), g("z")]);
                if vals.contains_key("nx") {
                    nrm.push([g("nx"), g("ny"), g("nz")]);
                }
                if vals.contains_key("red") {
                    col.push(linear([g("red") / 255.0, g("green") / 255.0, g("blue") / 255.0]));
                }
            } else if name == "face" {
                for k in 1..list.len().saturating_sub(1) {
                    tris.extend_from_slice(&[list[0], list[k], list[k + 1]]);
                }
            }
        }
    }
    let n = pos.len() as u32;
    tris.retain(|&i| i < n);
    tris.truncate(tris.len() / 3 * 3);
    Ok((pos, tris, col, nrm))
}

/// The loader's thread: a file in, its mesh (or why not) out, once.
pub fn load_in_background(path: PathBuf, default_colour: [f32; 3]) -> std::sync::mpsc::Receiver<(PathBuf, Result<Mesh, String>)> {
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::Builder::new()
        .name("model loader".into())
        .spawn(move || {
            let r = load(&path, default_colour);
            tx.send((path, r)).ok();
        })
        .ok();
    rx
}
