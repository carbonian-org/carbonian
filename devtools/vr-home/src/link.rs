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
const MOUSE: u32 = 9;
const MOUSE_BUTTON: u32 = 10;
const MOUSE_AXIS: u32 = 11;
const PLAY: u32 = 12; // a: the path's length, b: the mode; the path follows in 16-byte records
const STOP: u32 = 13;
const VIEW: u32 = 14; // a: the path's length, b: 1 at its real size; the path follows as for PLAY
const SHM_FRAME: u32 = 16; // [panel, w, h] with the client's pool fd, then [stride, offset, format, id], [x, y, w, h]
const DMABUF_FRAME: u32 = 17; // [panel, w, h] with the planes' fds, [format, modifier low, high, id], a record a plane
const RELOAD: u32 = 18; // read the settings again
const FLOOR: u32 = 19; // the floor where the lower controller lies
const ANIMATE: u32 = 20; // a: the text's length; the text (as a PLAY's path): the last model's animations
const PIN: u32 = 15; // a: 1 pin the last model touched, 0 unpin it

// the home to the shell
pub const POINTER: u32 = 101; // a, b: where on the panel, 0..65535 across and down
pub const BUTTON: u32 = 102; // a: 1 left; b: 1 pressed, 0 released
pub const SCROLL: u32 = 103; // a: steps (i32), positive down
pub const LEAVE: u32 = 104; // the pointer left the panel
pub const NEW_TERMINAL: u32 = 105; // a: the panel it gets
pub const HIDDEN: u32 = 106; // a: the panel, b: 1 put away, 0 back
pub const KEYBOARD_SHOWN: u32 = 107; // a: 1 the keyboard shown, 0 put away
pub const DMABUF_OK: u32 = 113; // the home imports dmabufs (the shell then sends them)
pub const SHM_DONE: u32 = 112; // a: the panel, b: the frame's id (its buffer goes back to the client)
pub const PRESENCE: u32 = 111; // a: 1 the headset is worn, 0 not (its sensor)
pub const KEY_FOCUS: u32 = 110; // a: the panel focused (the keyboard goes there)
pub const VIDEO: u32 = 109; // a: 1 a video fills the headset (the mouse's buttons and wheel are the player's)
pub const MOUSE_CAPTURE: u32 = 108; // a: 1 the mouse is the home's pointer (it has the focus), 0 the desktop's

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
    /// The mouse moved (pixels), while it is the home's.
    Mouse(f32, f32),
    /// A mouse button (evdev code, pressed) and the wheel (steps, positive down), while a video fills the headset.
    MouseButton(u32, bool),
    MouseAxis(i32),
    /// The same with Super held (the panels': moved, sized, pushed away): a button (code, pressed), the wheel
    /// (steps, the modifiers: 1 Super, 2 Shift, 4 Ctrl).
    PanelButton(u32, bool),
    PanelAxis(i32, u32),
    /// A video to play (the path, the mode: 0 auto), and the end of it.
    Play(String, u32),
    Stop,
    /// A 3D file to show (the path, at its real size), and pin / unpin the last model touched.
    View(String, bool),
    Pin(bool),
    /// The settings read again (carbonian-ctl vr home reload).
    Reload,
    /// The floor measured: a controller lies on it (carbonian-ctl vr home floor).
    Floor,
    /// The last model touched animated (its words: spin 30deg/s, bob 5cm 4s, move ..., pulse 10% 2s, stop).
    Animate(String),
    /// A panel's picture in its client's own memory (zero copy): the box that changed is to be copied out of it, then
    /// SHM_DONE sent with its id.
    ShmFrame(ShmFrame),
    /// A panel's picture as its client's GPU buffer (zero copy): imported, copied, then SHM_DONE sent with its id.
    DmabufFrame(DmabufFrame),
}

#[derive(Debug)]
pub struct DmabufFrame {
    pub panel: usize,
    pub width: u32,
    pub height: u32,
    pub format: u32,
    pub modifier: u64,
    pub id: u32,
    /// Each plane: its fd (ours to close), offset, stride.
    pub planes: Vec<(RawFd, u32, u32)>,
}

#[derive(Debug)]
pub struct ShmFrame {
    pub panel: usize,
    pub width: u32,
    pub height: u32,
    pub fd: RawFd,
    pub stride: u32,
    pub offset: u32,
    pub format: u32,
    pub id: u32,
    pub x: u32,
    pub y: u32,
    pub w: u32,
    pub h: u32,
}

/// The panels the shell sends: 0 the main terminal, then its areas (widgets, monitor, quick settings, hot spot), then
/// (`FIRST_OWN` on) panels of their own: VR terminals and the windows started from them.
pub const PANELS: usize = 32;
/// From here on the panels are the home's own figures (figures.rs), never the shell's (it numbers below 16).
pub const FIRST_FIG: usize = 16;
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
    /// A PLAY's or VIEW's path while its records come: (kind, length, its value, the bytes so far).
    play: Option<(u32, usize, u32, Vec<u8>)>,
    /// A SHM_FRAME while its records come: the frame so far, how many records are still to come.
    shm: Option<(ShmFrame, u8)>,
    /// A DMABUF_FRAME while its records come: the frame so far (its fds), the plane records had (None: the format
    /// record first).
    dmabuf: Option<(DmabufFrame, Option<usize>)>,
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
        Some(Link { fd, pics: [Pic::EMPTY; PANELS], play: None, shm: None, dmabuf: None })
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
            let mut cbuf = [0u64; 8]; // room for an SCM_RIGHTS message of up to four descriptors, aligned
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
            if let Some((mut f, left)) = self.dmabuf.take() {
                // a record of a DMABUF_FRAME: the format and id, then one a plane
                match left {
                    None => {
                        f.format = words[0];
                        f.modifier = u64::from(words[1]) | (u64::from(words[2]) << 32);
                        f.id = words[3];
                        self.dmabuf = Some((f, Some(0)));
                    }
                    Some(got) => {
                        // [offset, stride, the plane, how many planes]
                        let i = words[2] as usize;
                        if let Some(p) = f.planes.get_mut(i) {
                            p.1 = words[0];
                            p.2 = words[1];
                        }
                        if got + 1 >= words[3] as usize {
                            out.push(Message::DmabufFrame(f));
                        } else {
                            self.dmabuf = Some((f, Some(got + 1)));
                        }
                    }
                }
                continue;
            }
            if let Some((mut f, left)) = self.shm.take() {
                // a record of a SHM_FRAME
                if left == 2 {
                    (f.stride, f.offset, f.format, f.id) = (words[0], words[1], words[2], words[3]);
                    self.shm = Some((f, 1));
                } else {
                    (f.x, f.y, f.w, f.h) = (words[0], words[1], words[2], words[3]);
                    out.push(Message::ShmFrame(f));
                }
                continue;
            }
            if let Some((kind, len, value, mut bytes)) = self.play.take() {
                // a record of a PLAY's or VIEW's path
                for w in words {
                    bytes.extend_from_slice(&w.to_ne_bytes());
                }
                if bytes.len() >= len {
                    bytes.truncate(len);
                    let path = String::from_utf8_lossy(&bytes).into_owned();
                    out.push(match kind {
                        VIEW => Message::View(path, value != 0),
                        ANIMATE => Message::Animate(path),
                        _ => Message::Play(path, value),
                    });
                } else {
                    self.play = Some((kind, len, value, bytes));
                }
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
                DMABUF_FRAME => {
                    // SAFETY: walking the control message recvmsg filled in: its fds (up to four)
                    let fds: Vec<RawFd> = unsafe {
                        let c = libc::CMSG_FIRSTHDR(&raw const msg);
                        if !c.is_null() && (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                            let n = (((*c).cmsg_len as usize) - libc::CMSG_LEN(0) as usize) / std::mem::size_of::<RawFd>();
                            let data = libc::CMSG_DATA(c).cast::<RawFd>();
                            (0..n.min(4)).map(|i| std::ptr::read_unaligned(data.add(i))).collect()
                        } else {
                            Vec::new()
                        }
                    };
                    let f = DmabufFrame {
                        panel: words[1] as usize,
                        width: words[2],
                        height: words[3],
                        format: 0,
                        modifier: 0,
                        id: 0,
                        planes: fds.into_iter().map(|fd| (fd, 0, 0)).collect(),
                    };
                    self.dmabuf = Some((f, None));
                }
                SHM_FRAME => {
                    // SAFETY: walking the control messages recvmsg filled in.
                    let fd = unsafe {
                        let c = libc::CMSG_FIRSTHDR(&raw const msg);
                        if !c.is_null() && (*c).cmsg_level == libc::SOL_SOCKET && (*c).cmsg_type == libc::SCM_RIGHTS {
                            std::ptr::read_unaligned(libc::CMSG_DATA(c).cast::<RawFd>())
                        } else {
                            -1
                        }
                    };
                    let f = ShmFrame {
                        panel: words[1] as usize,
                        width: words[2],
                        height: words[3],
                        fd,
                        stride: 0,
                        offset: 0,
                        format: 0,
                        id: 0,
                        x: 0,
                        y: 0,
                        w: 0,
                        h: 0,
                    };
                    self.shm = Some((f, 2));
                }
                FRAME => out.push(Message::Frame(words[3] as usize, words[1] as usize)),
                RECENTER => out.push(Message::Recenter),
                SCALE => out.push(Message::Scale(words[1])),
                QUIT => out.push(Message::Quit),
                CURSOR => out.push(Message::Cursor(
                    (words[3] != 0).then(|| (words[1] as f32 / 65535.0, words[2] as f32 / 65535.0)),
                )),
                PANEL => out.push(Message::Panel(words[1] as usize, words[2] as usize)),
                // a release whose press was with Super stays the panels' (Super may be let go first): the home knows
                MOUSE_BUTTON if words[3] & 1 != 0 => out.push(Message::PanelButton(words[1], words[2] != 0)),
                MOUSE_BUTTON => out.push(Message::MouseButton(words[1], words[2] != 0)),
                MOUSE_AXIS if words[3] & 1 != 0 => out.push(Message::PanelAxis(words[1] as i32, words[3])),
                MOUSE_AXIS => out.push(Message::MouseAxis(words[1] as i32)),
                PLAY | VIEW | ANIMATE if words[1] > 0 && words[1] <= 4000 => self.play = Some((words[0], words[1] as usize, words[2], Vec::new())),
                PIN => out.push(Message::Pin(words[1] != 0)),
                RELOAD => out.push(Message::Reload),
                FLOOR => out.push(Message::Floor),
                STOP => out.push(Message::Stop),
                MOUSE => out.push(Message::Mouse(words[1] as i32 as f32 / 16.0, words[2] as i32 as f32 / 16.0)),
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
