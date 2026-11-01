//! Every call into libc, each with its SAFETY note (ADR 0006): hidraw's feature-report ioctls and poll(2).

use std::ffi::{c_int, c_short, c_ulong, c_void};
use std::io;
use std::os::fd::RawFd;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: c_short,
    revents: c_short,
}

const POLLIN: c_short = 0x001;
const POLLERR: c_short = 0x008;
const POLLHUP: c_short = 0x010;

unsafe extern "C" {
    fn ioctl(fd: c_int, request: c_ulong, ...) -> c_int;
    fn poll(fds: *mut PollFd, nfds: c_ulong, timeout: c_int) -> c_int;
}

/// `_IOC(_IOC_WRITE | _IOC_READ, 'H', nr, len)`: HIDIOCSFEATURE is nr 6, HIDIOCGFEATURE nr 7.
fn hidioc(nr: c_ulong, len: usize) -> c_ulong {
    (3 << 30) | ((len as c_ulong) << 16) | (c_ulong::from(b'H') << 8) | nr
}

/// Sends a feature report (its first byte is the report ID, 0 on a device without IDs).
pub fn set_feature(fd: RawFd, report: &[u8]) -> io::Result<()> {
    // SAFETY: `report` is a live, initialised buffer of exactly the length encoded in the request; the
    // kernel only reads from it for HIDIOCSFEATURE.
    let r = unsafe {
        ioctl(
            fd,
            hidioc(6, report.len()),
            report.as_ptr().cast::<c_void>(),
        )
    };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// Reads a feature report into `report` (its first byte, the report ID, set by the caller).
pub fn get_feature(fd: RawFd, report: &mut [u8]) -> io::Result<()> {
    // SAFETY: `report` is a live, writable buffer of exactly the length encoded in the request; the
    // kernel writes at most that many bytes into it for HIDIOCGFEATURE.
    let r = unsafe {
        ioctl(
            fd,
            hidioc(7, report.len()),
            report.as_mut_ptr().cast::<c_void>(),
        )
    };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// What poll(2) saw.
#[derive(Debug, PartialEq, Eq)]
pub enum Ready {
    Input,
    Timeout,
    Gone,
}

/// Waits up to `timeout_ms` for input on `fd`.
pub fn wait(fd: RawFd, timeout_ms: i32) -> io::Result<Ready> {
    let mut p = PollFd {
        fd,
        events: POLLIN,
        revents: 0,
    };
    // SAFETY: one valid PollFd, nfds 1; poll writes only its revents field.
    let r = unsafe { poll(&raw mut p, 1, timeout_ms) };
    if r < 0 {
        let e = io::Error::last_os_error();
        return if e.kind() == io::ErrorKind::Interrupted {
            Ok(Ready::Timeout)
        } else {
            Err(e)
        };
    }
    if r == 0 {
        Ok(Ready::Timeout)
    } else if p.revents & (POLLERR | POLLHUP) != 0 {
        Ok(Ready::Gone)
    } else {
        Ok(Ready::Input)
    }
}
