//! 3D files for the home (`carbonian-ctl vr home view FILE`): OBJ (with its MTL's diffuse colours), STL (text or
//! binary) and PLY (text or binary little endian, vertex colours when it has them), read without libraries into
//! one mesh: positions, normals (computed when the file has none: smooth where faces share a vertex), colours
//! (linear, for the sRGB target), triangles. Read on a thread of its own: a big file never stalls a frame.

use std::collections::HashMap;
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug)]
#[repr(C)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub nrm: [f32; 3],
    pub col: [f32; 3],
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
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
    let (mut pos, mut tris, mut cols, mut nrms) = match ext.as_str() {
        "obj" => obj(&data, path, default_colour)?,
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
    let vertices = pos
        .drain(..)
        .zip(nrms)
        .zip(cols)
        .map(|((p, n), c)| Vertex { pos: p, nrm: n, col: c })
        .collect();
    Ok(Mesh { vertices, indices: tris, min, max })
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

/// OBJ: v, vn, f (polygons as fans; v, v/t, v//n, v/t/n; negative indices), usemtl with the MTL's Kd.
fn obj(data: &[u8], path: &Path, default_colour: [f32; 3]) -> Result<Parts, String> {
    let text = String::from_utf8_lossy(data);
    let mut vs: Vec<[f32; 3]> = Vec::new();
    let mut vns: Vec<[f32; 3]> = Vec::new();
    let mut materials: HashMap<String, [f32; 3]> = HashMap::new();
    let mut colour = linear(default_colour);
    // each distinct (position, normal, colour) a vertex of its own
    let mut out_pos = Vec::new();
    let mut out_nrm = Vec::new();
    let mut out_col = Vec::new();
    let mut tris = Vec::new();
    let mut seen: HashMap<(u32, i64, u32), u32> = HashMap::new();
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
                    for l in m.lines() {
                        let mut mw = l.split_whitespace();
                        match mw.next() {
                            Some("newmtl") => name = mw.collect::<Vec<_>>().join(" "),
                            Some("Kd") => {
                                let f = floats(mw);
                                if f.len() >= 3 {
                                    materials.insert(name.clone(), linear([f[0], f[1], f[2]]));
                                }
                            }
                            _ => {}
                        }
                    }
                }
            }
            Some("usemtl") => {
                let name = w.collect::<Vec<_>>().join(" ");
                colour = materials.get(&name).copied().unwrap_or(linear(default_colour));
                colour_id += 1;
            }
            Some("f") => {
                let mut poly = Vec::new();
                for item in w {
                    let mut parts = item.split('/');
                    let vi: i64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
                    let _ = parts.next();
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
                    let key = (v as u32, n.map_or(-1, |n| n as i64), colour_id);
                    let idx = *seen.entry(key).or_insert_with(|| {
                        out_pos.push(vs[v]);
                        out_nrm.push(n.map_or([0.0, 0.0, 0.0], |n| vns[n]));
                        out_col.push(colour);
                        (out_pos.len() - 1) as u32
                    });
                    poly.push(idx);
                }
                for k in 1..poly.len().saturating_sub(1) {
                    tris.extend_from_slice(&[poly[0], poly[k], poly[k + 1]]);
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
