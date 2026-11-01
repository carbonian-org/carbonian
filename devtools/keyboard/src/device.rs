//! The Corsair K68 RGB over /dev/hidraw (reports/k68-rgb-protocol.md in the control repository). Two USB
//! interfaces: 0 carries the keys (report 3 is a bitmap of every key, one bit per key id), 1 is the control
//! interface (vendor page 0xFFC2, 64-byte reports without an ID), which answers **feature reports only**.
//! Everything here is volatile: nothing is written to the keyboard's flash (never 07 13), and unplugging it
//! undoes it all.

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read};
use std::os::fd::{AsRawFd, RawFd};
use std::path::{Path, PathBuf};

use crate::sys;

const VENDOR: u32 = 0x1b1c;
const REPORT: usize = 65;

/// The models this program drives. Only the K68 RGB has been tried.
pub const MODELS: &[(u32, &str)] = &[(0x1b4f, "Corsair K68 RGB")];

/// The Windows key, and the two keys the keyboard leaves to the software in software mode.
pub const KEY_WINDOWS: usize = 0x3d;
pub const KEY_BRIGHTNESS: usize = 0x47;
pub const KEY_LOCK: usize = 0x60;
/// The Windows key's place in the colour arrays: the LEDs are numbered by columns (0 Escape, 1 the back tick,
/// 2 Tab...), not by the key ids above (`OpenRGB`'s `keys` table, checked on the `K68`).
pub const LED_WINDOWS: usize = 17;
/// The colour arrays hold this many keys.
pub const KEYS: usize = 144;
/// The highest key id the key map covers (the volume keys are 0x82 and 0x83).
const LAST_ID: u8 = 0x83;

/// A key's mode in the key map: also sent through the normal HID interface, or to the bitmap alone.
const MODE_TYPES: u8 = 0xc0;
const MODE_SILENT: u8 = 0x40;

/// The physical layout, from the firmware info: which key ids exist.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Layout {
    Ansi,
    Iso,
    Abnt,
    Other(u8),
}

impl Layout {
    /// The ids the key map leaves out (`OpenRGB`'s lists; `ABNT` is the `ANSI` one less the two keys `ABNT2`
    /// adds, `0x31` (backslash) and `0x53` (slash), found on the `K68`: left out, they go dead).
    fn skipped(self) -> &'static [u8] {
        match self {
            Layout::Iso => &[
                0x3f, 0x41, 0x42, 0x50, 0x53, 0x55, 0x6f, 0x78, 0x7e, 0x7f, 0x80, 0x81,
            ],
            Layout::Abnt => &[0x3f, 0x41, 0x42, 0x51, 0x55, 0x6f, 0x7e, 0x7f, 0x80, 0x81],
            Layout::Ansi | Layout::Other(_) => &[
                0x31, 0x3f, 0x41, 0x42, 0x51, 0x53, 0x55, 0x6f, 0x7e, 0x7f, 0x80, 0x81,
            ],
        }
    }

    pub fn name(self) -> String {
        match self {
            Layout::Ansi => "ANSI".into(),
            Layout::Iso => "ISO".into(),
            Layout::Abnt => "ABNT".into(),
            Layout::Other(n) => format!("layout {n:#04x}"),
        }
    }
}

/// An open K68.
#[derive(Debug)]
pub struct Keyboard {
    control: File,
    keys: File,
    pub name: &'static str,
    pub layout: Layout,
    pub control_node: PathBuf,
}

/// A hidraw node's (vendor, product, USB interface number, USB device directory).
fn identify(entry: &Path) -> Option<(u32, u32, u32, PathBuf)> {
    let text = fs::read_to_string(entry.join("device/uevent")).ok()?;
    let id = text.lines().find_map(|l| l.strip_prefix("HID_ID="))?;
    let mut parts = id
        .split(':')
        .skip(1)
        .map(|p| u32::from_str_radix(p, 16).unwrap_or(0));
    let (vendor, product) = (parts.next()?, parts.next()?);
    // device -> the HID device; its parent is the USB interface, whose parent is the USB device
    let hid = fs::canonicalize(entry.join("device")).ok()?;
    let interface = hid.parent()?;
    let number = fs::read_to_string(interface.join("bInterfaceNumber")).ok()?;
    let number = u32::from_str_radix(number.trim(), 16).ok()?;
    Some((vendor, product, number, interface.parent()?.to_path_buf()))
}

/// The K68s plugged in: (control node, keys node, model name), one per keyboard.
pub fn find() -> Vec<(PathBuf, PathBuf, &'static str)> {
    let mut nodes = Vec::new();
    let Ok(dir) = fs::read_dir("/sys/class/hidraw") else {
        return Vec::new();
    };
    for entry in dir.flatten() {
        if let Some((v, p, n, usb)) = identify(&entry.path())
            && v == VENDOR
            && let Some((_, name)) = MODELS.iter().find(|(m, _)| *m == p)
        {
            nodes.push((usb, n, PathBuf::from("/dev").join(entry.file_name()), *name));
        }
    }
    nodes.sort();
    let mut found = Vec::new();
    for (usb, n, node, name) in &nodes {
        if *n != 1 {
            continue;
        }
        if let Some((_, _, keys, _)) = nodes.iter().find(|(u, i, _, _)| u == usb && *i == 0) {
            found.push((node.clone(), keys.clone(), *name));
        }
    }
    found
}

impl Keyboard {
    /// Opens the first K68 plugged in and reads its layout.
    pub fn open_first() -> io::Result<Keyboard> {
        let (control_node, keys_node, name) = find().into_iter().next().ok_or_else(|| {
            io::Error::new(io::ErrorKind::NotFound, "no Corsair K68 RGB plugged in")
        })?;
        let control = OpenOptions::new()
            .read(true)
            .write(true)
            .open(&control_node)?;
        let keys = OpenOptions::new().read(true).open(&keys_node)?;
        let mut k = Keyboard {
            control,
            keys,
            name,
            layout: Layout::Other(0xff),
            control_node,
        };
        k.layout = k.read_layout()?;
        Ok(k)
    }

    pub fn keys_fd(&self) -> RawFd {
        self.keys.as_raw_fd()
    }

    fn send(&self, bytes: &[u8]) -> io::Result<()> {
        let mut report = [0u8; REPORT];
        report[1..=bytes.len()].copy_from_slice(bytes);
        sys::set_feature(self.control.as_raw_fd(), &report)
    }

    /// The firmware info (0E 01, read-only): byte 0x15 is the device type (C0, a keyboard), 0x18 the layout.
    fn read_layout(&self) -> io::Result<Layout> {
        self.send(&[0x0e, 0x01])?;
        let mut info = [0u8; REPORT];
        sys::get_feature(self.control.as_raw_fd(), &mut info)?;
        if info[1] != 0x0e || info[0x15] != 0xc0 {
            return Err(io::Error::other(
                "the keyboard's firmware info is not a keyboard's",
            ));
        }
        Ok(match info[0x18] {
            0 => Layout::Ansi,
            1 => Layout::Iso,
            2 => Layout::Abnt,
            n => Layout::Other(n),
        })
    }

    /// Software mode, in the order that works on the K68: special function (without it no colour shows),
    /// lighting control, the K68's setup step, then the key map.
    pub fn take_over(&self, windows_locked: bool) -> io::Result<()> {
        self.send(&[0x07, 0x04, 0x02])?;
        self.send(&[0x07, 0x05, 0x02, 0x00, 0x03])?;
        self.send(&[0x07, 0x05, 0x08, 0x00, 0x01])?;
        self.key_map(windows_locked)
    }

    /// Back to the keyboard's own lighting and keys (hardware mode): what unplugging it does.
    pub fn release(&self) -> io::Result<()> {
        self.send(&[0x07, 0x04, 0x01])?;
        self.send(&[0x07, 0x05, 0x01, 0x00, 0x03])
    }

    /// Every key id of the layout at "types", the Windows key at "silent" while it is locked; 30 a packet.
    fn key_map(&self, windows_locked: bool) -> io::Result<()> {
        let skipped = self.layout.skipped();
        let ids: Vec<u8> = (0..=LAST_ID).filter(|i| !skipped.contains(i)).collect();
        for chunk in ids.chunks(30) {
            let mut packet = vec![0x07, 0x40, chunk.len() as u8, 0x00];
            for &id in chunk {
                let silent = windows_locked && usize::from(id) == KEY_WINDOWS;
                packet.extend([id, if silent { MODE_SILENT } else { MODE_TYPES }]);
            }
            self.send(&packet)?;
        }
        Ok(())
    }

    /// The Windows key alone: locked (the system no longer sees it) or not.
    pub fn lock_windows(&self, locked: bool) -> io::Result<()> {
        self.send(&[
            0x07,
            0x40,
            0x01,
            0x00,
            KEY_WINDOWS as u8,
            if locked { MODE_SILENT } else { MODE_TYPES },
        ])
    }

    /// Paints every key: `colors[n]` for LED position `n` (not the key id: see `LED_WINDOWS`). One channel at a time, 60 + 60 + 24 bytes, submitted.
    pub fn paint(&self, colors: &[[u8; 3]; KEYS]) -> io::Result<()> {
        for channel in 0..3 {
            let values: Vec<u8> = colors.iter().map(|c| c[channel]).collect();
            for (packet, (start, len)) in [(0usize, 60usize), (60, 60), (120, 24)]
                .into_iter()
                .enumerate()
            {
                let mut bytes = vec![0x7f, packet as u8 + 1, len as u8, 0x00];
                bytes.extend_from_slice(&values[start..start + len]);
                self.send(&bytes)?;
            }
            let last = channel == 2;
            self.send(&[
                0x07,
                0x28,
                channel as u8 + 1,
                0x03,
                if last { 0x02 } else { 0x01 },
            ])?;
        }
        Ok(())
    }

    /// One report from the keys interface: the key ids held now, when it is the bitmap (report 3).
    pub fn read_keys(&mut self) -> io::Result<Option<Vec<usize>>> {
        let mut buf = [0u8; REPORT];
        let n = self.keys.read(&mut buf)?;
        if n == 0 {
            return Err(io::Error::new(
                io::ErrorKind::UnexpectedEof,
                "the keyboard went away",
            ));
        }
        if buf[0] != 3 {
            return Ok(None);
        }
        let held = buf[1..n]
            .iter()
            .enumerate()
            .flat_map(|(i, byte)| {
                (0..8)
                    .filter(move |bit| byte >> bit & 1 == 1)
                    .map(move |bit| i * 8 + bit)
            })
            .collect();
        Ok(Some(held))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn abnt_keeps_its_two_keys() {
        assert!(!Layout::Abnt.skipped().contains(&0x31));
        assert!(!Layout::Abnt.skipped().contains(&0x53));
        assert!(Layout::Ansi.skipped().contains(&0x53));
    }

    #[test]
    fn the_map_reaches_the_volume_keys() {
        for layout in [Layout::Ansi, Layout::Iso, Layout::Abnt] {
            let ids: Vec<u8> = (0..=LAST_ID)
                .filter(|i| !layout.skipped().contains(i))
                .collect();
            assert!(ids.contains(&0x82) && ids.contains(&0x83));
            assert!(ids.contains(&(KEY_WINDOWS as u8)));
        }
    }
}
