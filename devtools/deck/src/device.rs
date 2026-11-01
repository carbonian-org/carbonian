//! The Stream Deck over /dev/hidraw: the protocol of the second generation of Elgato's firmware (the
//! XL, the Original v2 and the MK.2), images as JPEG in 1024-byte output reports. Found by its HID id
//! in /sys/class/hidraw; the user's access to the node comes from the uaccess tag (systemd's udev rules
//! for the Stream Deck, or carbonian-deck's own 70-carbonian-deck.rules).

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, RawFd};
use std::path::PathBuf;

use crate::sys;

const VENDOR: u32 = 0x0fd9;
const IMAGE_REPORT: usize = 1024;
const IMAGE_HEADER: usize = 8;
const FEATURE_REPORT: usize = 32;

/// A model this program drives.
#[derive(Debug, Clone, Copy)]
pub struct Model {
    pub product: u32,
    pub name: &'static str,
    pub keys: usize,
    pub cols: usize,
    /// The key images' side, in pixels.
    pub px: usize,
}

/// Every model of the second-generation protocol. Only the XL (0x008f) has been tried.
pub const MODELS: &[Model] = &[
    Model {
        product: 0x006c,
        name: "Stream Deck XL",
        keys: 32,
        cols: 8,
        px: 96,
    },
    Model {
        product: 0x008f,
        name: "Stream Deck XL",
        keys: 32,
        cols: 8,
        px: 96,
    },
    Model {
        product: 0x006d,
        name: "Stream Deck Original (v2)",
        keys: 15,
        cols: 5,
        px: 72,
    },
    Model {
        product: 0x0080,
        name: "Stream Deck MK.2",
        keys: 15,
        cols: 5,
        px: 72,
    },
    Model {
        product: 0x00a5,
        name: "Stream Deck MK.2",
        keys: 15,
        cols: 5,
        px: 72,
    },
];

/// An open Stream Deck.
#[derive(Debug)]
pub struct Deck {
    file: File,
    pub model: Model,
    pub node: PathBuf,
}

/// The Stream Decks plugged in: (their /dev node, their model).
pub fn find() -> Vec<(PathBuf, Model)> {
    let mut found = Vec::new();
    let Ok(dir) = fs::read_dir("/sys/class/hidraw") else {
        return found;
    };
    for entry in dir.flatten() {
        let uevent = entry.path().join("device/uevent");
        let Ok(text) = fs::read_to_string(&uevent) else {
            continue;
        };
        // HID_ID=0003:00000FD9:0000008F (bus, vendor, product)
        let Some(id) = text.lines().find_map(|l| l.strip_prefix("HID_ID=")) else {
            continue;
        };
        let mut parts = id
            .split(':')
            .skip(1)
            .map(|p| u32::from_str_radix(p, 16).unwrap_or(0));
        let (vendor, product) = (parts.next().unwrap_or(0), parts.next().unwrap_or(0));
        if vendor != VENDOR {
            continue;
        }
        if let Some(m) = MODELS.iter().find(|m| m.product == product) {
            found.push((PathBuf::from("/dev").join(entry.file_name()), *m));
        }
    }
    found.sort_by(|a, b| a.0.cmp(&b.0));
    found
}

impl Deck {
    /// Opens the first Stream Deck plugged in.
    pub fn open_first() -> io::Result<Deck> {
        let (node, model) = find()
            .into_iter()
            .next()
            .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "no Stream Deck plugged in"))?;
        let file = OpenOptions::new().read(true).write(true).open(&node)?;
        Ok(Deck { file, model, node })
    }

    pub fn fd(&self) -> RawFd {
        self.file.as_raw_fd()
    }

    fn feature(&self, bytes: &[u8]) -> io::Result<()> {
        let mut report = [0u8; FEATURE_REPORT];
        report[..bytes.len()].copy_from_slice(bytes);
        sys::send_feature(self.fd(), &report)
    }

    /// Blanks every key and shows the logo until the first image.
    pub fn reset(&self) -> io::Result<()> {
        self.feature(&[0x03, 0x02])
    }

    pub fn set_brightness(&self, percent: u8) -> io::Result<()> {
        self.feature(&[0x03, 0x08, percent.min(100)])
    }

    /// Sends one key's image (a JPEG of `model.px` square, already flipped as the device wants).
    pub fn set_image(&mut self, key: usize, jpeg: &[u8]) -> io::Result<()> {
        let mut report = [0u8; IMAGE_REPORT];
        let room = IMAGE_REPORT - IMAGE_HEADER;
        let pages = jpeg.chunks(room).count().max(1);
        for (page, chunk) in jpeg.chunks(room).enumerate() {
            let last = u8::from(page + 1 == pages);
            let len = chunk.len();
            report[..IMAGE_HEADER].copy_from_slice(&[
                0x02,
                0x07,
                key as u8,
                last,
                (len & 0xff) as u8,
                (len >> 8) as u8,
                (page & 0xff) as u8,
                (page >> 8) as u8,
            ]);
            report[IMAGE_HEADER..IMAGE_HEADER + len].copy_from_slice(chunk);
            report[IMAGE_HEADER + len..].fill(0);
            self.file.write_all(&report)?;
        }
        Ok(())
    }

    /// Reads one input report: the keys held down now, or None for a report of another kind.
    pub fn read_keys(&mut self) -> io::Result<Option<Vec<bool>>> {
        let mut buf = [0u8; 512];
        let n = self.file.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the Stream Deck went away",
            ));
        }
        // [0x01, 0x00, count (2 bytes, little endian), a byte per key]
        if buf[0] != 0x01 || n < 4 + self.model.keys {
            return Ok(None);
        }
        Ok(Some(
            buf[4..4 + self.model.keys]
                .iter()
                .map(|&b| b != 0)
                .collect(),
        ))
    }
}
