//! Figures in the home: plots from matplotlib, R and Julia (carbonian-notebook) as panels with transparency, the
//! plot floating where it matters. A program connects to $XDG_RUNTIME_DIR/carbonian-vr-figures.sock and sends
//! frames; a 3D plot keeps its connection and gets the user's turns and zooms back, and answers with a new frame.
//!
//! A frame: "CVRF", then five little-endian u32 (version 1, width, height, flags: 1 it can be turned, the title's
//! length), the title (UTF-8), and width x height x 4 bytes of RGBA (straight alpha, the top row first).
//! Back to the program, 16 bytes each: four little-endian i32, kind and three values: 1 turn (azimuth and
//! elevation, hundredths of a degree), 2 zoom (the factor, thousandths), 3 reset, 4 closed (the panel went).

use std::io::{ErrorKind, Read, Write};
use std::os::unix::net::{UnixListener, UnixStream};

const MAGIC: &[u8; 4] = b"CVRF";
const HEADER: usize = 24;
const MAX_SIDE: u32 = 8192;

pub struct Frame {
    pub client: usize,
    pub width: u32,
    pub height: u32,
    pub turnable: bool,
    pub title: String,
    pub rgba: Vec<u8>,
}

struct Client {
    id: usize,
    stream: UnixStream,
    buf: Vec<u8>,
}

pub struct Figures {
    listener: Option<UnixListener>,
    path: std::path::PathBuf,
    clients: Vec<Client>,
    next_id: usize,
}

pub enum Event {
    Frame(Frame),
    /// The program went (its panel stays: a 2D plot is sent once and the program ends).
    Gone(usize),
}

impl Figures {
    pub fn new() -> Figures {
        let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(|| std::path::PathBuf::from("/tmp"), Into::into);
        let path = dir.join("carbonian-vr-figures.sock");
        std::fs::remove_file(&path).ok();
        let listener = UnixListener::bind(&path).ok().filter(|l| l.set_nonblocking(true).is_ok());
        if listener.is_none() {
            eprintln!("carbonian-vr-home: no figures socket at {}", path.display());
        }
        Figures { listener, path, clients: Vec::new(), next_id: 1 }
    }

    /// New programs, and the frames that have come in full.
    pub fn poll(&mut self) -> Vec<Event> {
        let mut out = Vec::new();
        if let Some(l) = self.listener.as_ref() {
            while let Ok((stream, _)) = l.accept() {
                if stream.set_nonblocking(true).is_ok() {
                    self.clients.push(Client { id: self.next_id, stream, buf: Vec::new() });
                    self.next_id += 1;
                }
            }
        }
        let mut gone = Vec::new();
        for c in &mut self.clients {
            let mut chunk = [0u8; 65536];
            loop {
                match c.stream.read(&mut chunk) {
                    Ok(0) => {
                        gone.push(c.id);
                        break;
                    }
                    Ok(n) => c.buf.extend_from_slice(&chunk[..n]),
                    Err(e) if e.kind() == ErrorKind::WouldBlock => break,
                    Err(_) => {
                        gone.push(c.id);
                        break;
                    }
                }
            }
            // every whole frame in the buffer (a 3D plot may send several before we look)
            loop {
                if c.buf.len() < HEADER {
                    break;
                }
                if &c.buf[..4] != MAGIC {
                    gone.push(c.id); // not ours: dropped
                    break;
                }
                let u = |i: usize| u32::from_le_bytes([c.buf[i], c.buf[i + 1], c.buf[i + 2], c.buf[i + 3]]);
                let (w, h, flags, tlen) = (u(8), u(12), u(16), u(20) as usize);
                if w == 0 || h == 0 || w > MAX_SIDE || h > MAX_SIDE || tlen > 1024 {
                    gone.push(c.id);
                    break;
                }
                let len = HEADER + tlen + (w * h * 4) as usize;
                if c.buf.len() < len {
                    break;
                }
                let title = String::from_utf8_lossy(&c.buf[HEADER..HEADER + tlen]).into_owned();
                let rgba = c.buf[HEADER + tlen..len].to_vec();
                c.buf.drain(..len);
                out.push(Event::Frame(Frame { client: c.id, width: w, height: h, turnable: flags & 1 != 0, title, rgba }));
            }
        }
        for id in gone {
            self.clients.retain(|c| c.id != id);
            out.push(Event::Gone(id));
        }
        out
    }

    /// A command to a figure's program (dropped if it is gone or not reading).
    pub fn send(&mut self, client: usize, kind: i32, a: i32, b: i32) {
        if let Some(c) = self.clients.iter_mut().find(|c| c.id == client) {
            let mut w = [0u8; 16];
            for (i, v) in [kind, a, b, 0].iter().enumerate() {
                w[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
            }
            c.stream.write_all(&w).ok();
        }
    }
}

impl Drop for Figures {
    fn drop(&mut self) {
        std::fs::remove_file(&self.path).ok();
    }
}
