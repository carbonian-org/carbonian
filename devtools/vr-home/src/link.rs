//! The link with carbonian-shell: a Unix stream socket inherited as `CARBONIAN_VR_FD`. The shell sends 16-byte
//! messages (four native-endian u32: kind, a, b, c); a `BUFFER` carries a memfd (`SCM_RIGHTS`) holding two
//! slots of the terminal's picture (BGRA, `a`×`b`, stride `a`×4), and each `FRAME` says which slot is new.

use std::os::fd::RawFd;

const BUFFER: u32 = 1;
const FRAME: u32 = 2;
const RECENTER: u32 = 3;
const SCALE: u32 = 4;
const QUIT: u32 = 5;
const CURSOR: u32 = 6;
const PANEL: u32 = 7;
const PANEL_GONE: u32 = 8;

// the home to the shell
pub const POINTER: u32 = 101; // a, b: where on the panel, 0..65535 across and down
pub const BUTTON: u32 = 102; // a: 1 left; b: 1 pressed, 0 released
pub const SCROLL: u32 = 103; // a: steps (i32), positive down
pub const LEAVE: u32 = 104; // the pointer left the panel
pub const NEW_TERMINAL: u32 = 105; // a: the panel it gets
pub const HIDDEN: u32 = 106; // a: the panel, b: 1 put away, 0 back
pub const KEYBOARD_SHOWN: u32 = 107; // a: 1 the keyboard shown, 0 put away

#[derive(Debug)]
pub enum Message {
    /// A new picture for this panel, in this slot.
    Frame(usize, usize),
    Recenter,
    /// The panel's width, millimetres.
    Scale(u32),
    Quit,
    /// The mouse's cursor over the terminal (u, v across and down, 0..65535), or off it.
    Cursor(Option<(f32, f32)>),
    /// A panel of its own showed (which, the VR terminal it came from: itself for the terminal).
    Panel(usize, usize),
    /// It went.
    PanelGone(usize),
}

/// The panels the shell sends: 0 the main terminal, then its areas (widgets, monitor, quick settings, hot spot), then
/// (`FIRST_OWN` on) panels of their own: VR terminals and the windows started from them.
pub const PANELS: usize = 16;
pub const FIRST_OWN: usize = 5;
/// The keyboard's panel (the shell draws it): the last one; the own panels stop before it.
pub const KEYBOARD: usize = 15;

/// One panel's picture, mapped from its memfd (two slots).
#[derive(Debug)]
pub struct Pic {
    map: *mut u8,
    map_len: usize,
    pub width: usize,
    pub height: usize,
}

impl Pic {
    const EMPTY: Pic = Pic { map: std::ptr::null_mut(), map_len: 0, width: 0, height: 0 };

    fn unmap(&mut self) {
        if !self.map.is_null() {
            // SAFETY: our own mapping.
            unsafe { libc::munmap(self.map.cast(), self.map_len) };
            self.map = std::ptr::null_mut();
        }
    }
}

#[derive(Debug)]
pub struct Link {
    fd: RawFd,
    pub pics: [Pic; PANELS],
}

impl Link {
    /// The socket the shell passed, made non-blocking.
    pub fn from_env() -> Option<Link> {
        let fd: RawFd = std::env::var("CARBONIAN_VR_FD").ok()?.parse().ok()?;
        // SAFETY: plain fcntl on the inherited descriptor.
        unsafe {
            let flags = libc::fcntl(fd, libc::F_GETFL);
            libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK);
        }
        Some(Link { fd, pics: [Pic::EMPTY; PANELS] })
    }

    /// A message to the shell (dropped if its socket is full: pointer updates are many and the next one follows).
    pub fn send(&self, kind: u32, a: u32, b: u32) {
        self.send4(kind, a, b, 0);
    }

    pub fn send4(&self, kind: u32, a: u32, b: u32, c: u32) {
        let words = [kind, a, b, c];
        // SAFETY: send of 16 bytes from the array.
        unsafe {
            libc::send(self.fd, words.as_ptr().cast(), 16, libc::MSG_DONTWAIT | libc::MSG_NOSIGNAL);
        }
    }

    /// A panel's picture in a slot, as mapped from the shell's memfd.
    pub fn slot(&self, panel: usize, slot: usize) -> Option<&[u8]> {
        let p = self.pics.get(panel)?;
        if p.map.is_null() || slot > 1 {
            return None;
        }
        let len = p.width * p.height * 4;
        // SAFETY: the mapping holds two slots of `len` bytes; the shell writes the other slot meanwhile.
        Some(unsafe { std::slice::from_raw_parts(p.map.add(slot * len), len) })
    }

    fn remap(&mut self, panel: usize, memfd: RawFd, width: usize, height: usize) {
        let Some(p) = self.pics.get_mut(panel) else {
            // SAFETY: not ours to keep.
            unsafe { libc::close(memfd) };
            return;
        };
        p.unmap();
        let len = width * height * 4 * 2;
        // SAFETY: the memfd is at least `len` long (the shell sized it); read only.
        let m = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, memfd, 0) };
        // SAFETY: the mapping keeps its own reference.
        unsafe { libc::close(memfd) };
        if m == libc::MAP_FAILED {
            return;
        }
        p.map = m.cast();
        p.map_len = len;
        p.width = width;
        p.height = height;
    }

    /// Every message waiting; `None` when the shell is gone (the socket closed or failed).
    pub fn poll(&mut self) -> Option<Vec<Message>> {
        let mut out = Vec::new();
        loop {
            let mut words = [0u32; 4];
            let mut iov = libc::iovec { iov_base: words.as_mut_ptr().cast(), iov_len: 16 };
            let mut cbuf = [0u64; 8]; // room for one SCM_RIGHTS descriptor, aligned
            // SAFETY: a zeroed msghdr pointing at our buffers.
            let mut msg: libc::msghdr = unsafe { std::mem::zeroed() };
            msg.msg_iov = &raw mut iov;
            msg.msg_iovlen = 1;
            msg.msg_control = cbuf.as_mut_ptr().cast();
            msg.msg_controllen = std::mem::size_of_val(&cbuf);
            // SAFETY: recvmsg into the buffers described above.
            let n = unsafe { libc::recvmsg(self.fd, &raw mut msg, libc::MSG_CMSG_CLOEXEC) };
            if n == 0 {
                return None; // closed
            }
            if n < 0 {
                let err = std::io::Error::last_os_error();
                return if err.kind() == std::io::ErrorKind::WouldBlock { Some(out) } else { None };
            }
            if n != 16 {
                continue;
            }
            match words[0] {
                BUFFER => {
                    // SAFETY: walking the control messages recvmsg filled in.
                    let fd = unsafe {
                        let c = libc::CMSG_FIRSTHDR(&raw const msg);
                        if !c.is_null() && (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                            Some(std::ptr::read_unaligned(libc::CMSG_DATA(c).cast::<RawFd>()))
                        } else {
                            None
                        }
                    };
                    if let Some(fd) = fd {
                        self.remap(words[3] as usize, fd, words[1] as usize, words[2] as usize);
                    }
                }
                FRAME => out.push(Message::Frame(words[3] as usize, words[1] as usize)),
                RECENTER => out.push(Message::Recenter),
                SCALE => out.push(Message::Scale(words[1])),
                QUIT => out.push(Message::Quit),
                CURSOR => out.push(Message::Cursor(
                    (words[3] != 0).then(|| (words[1] as f32 / 65535.0, words[2] as f32 / 65535.0)),
                )),
                PANEL => out.push(Message::Panel(words[1] as usize, words[2] as usize)),
                PANEL_GONE => {
                    if let Some(p) = self.pics.get_mut(words[1] as usize) {
                        p.unmap();
                    }
                    out.push(Message::PanelGone(words[1] as usize));
                }
                _ => {}
            }
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        for p in &mut self.pics {
            p.unmap();
        }
    }
}
