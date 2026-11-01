//! The link with carbonian-shell: a Unix stream socket inherited as `CARBONIAN_VR_FD`. The shell sends 16-byte
//! messages (four native-endian u32: kind, a, b, c); a `BUFFER` carries a memfd (`SCM_RIGHTS`) holding two
//! slots of the terminal's picture (BGRA, `a`×`b`, stride `a`×4), and each `FRAME` says which slot is new.

use std::os::fd::RawFd;

const BUFFER: u32 = 1;
const FRAME: u32 = 2;
const RECENTER: u32 = 3;
const SCALE: u32 = 4;
const QUIT: u32 = 5;

#[derive(Debug)]
pub enum Message {
    /// A new picture is in this slot.
    Frame(usize),
    Recenter,
    /// The panel's width, millimetres.
    Scale(u32),
    Quit,
}

#[derive(Debug)]
pub struct Link {
    fd: RawFd,
    map: *mut u8,
    map_len: usize,
    pub width: usize,
    pub height: usize,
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
        Some(Link { fd, map: std::ptr::null_mut(), map_len: 0, width: 0, height: 0 })
    }

    /// The picture in a slot, as mapped from the shell's memfd.
    pub fn slot(&self, slot: usize) -> Option<&[u8]> {
        if self.map.is_null() || slot > 1 {
            return None;
        }
        let len = self.width * self.height * 4;
        // SAFETY: the mapping holds two slots of `len` bytes; the shell writes the other slot meanwhile.
        Some(unsafe { std::slice::from_raw_parts(self.map.add(slot * len), len) })
    }

    fn remap(&mut self, memfd: RawFd, width: usize, height: usize) {
        self.unmap();
        let len = width * height * 4 * 2;
        // SAFETY: the memfd is at least `len` long (the shell sized it); read only.
        let p = unsafe { libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, memfd, 0) };
        // SAFETY: the mapping keeps its own reference.
        unsafe { libc::close(memfd) };
        if p == libc::MAP_FAILED {
            return;
        }
        self.map = p.cast();
        self.map_len = len;
        self.width = width;
        self.height = height;
    }

    fn unmap(&mut self) {
        if !self.map.is_null() {
            // SAFETY: our own mapping.
            unsafe { libc::munmap(self.map.cast(), self.map_len) };
            self.map = std::ptr::null_mut();
        }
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
                        self.remap(fd, words[1] as usize, words[2] as usize);
                    }
                }
                FRAME => out.push(Message::Frame(words[1] as usize)),
                RECENTER => out.push(Message::Recenter),
                SCALE => out.push(Message::Scale(words[1])),
                QUIT => out.push(Message::Quit),
                _ => {}
            }
        }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        self.unmap();
    }
}
