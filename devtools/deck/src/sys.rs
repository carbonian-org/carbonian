//! Every call into libc, each with its SAFETY note (ADR 0006): hidraw's feature-report ioctl and poll(2).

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

/// HIDIOCSFEATURE(len): `_IOC(_IOC_WRITE | _IOC_READ, 'H', 0x06, len)`.
fn hidiocsfeature(len: usize) -> c_ulong {
    (3 << 30) | ((len as c_ulong) << 16) | (c_ulong::from(b'H') << 8) | 0x06
}

/// Sends a feature report (its first byte is the report ID).
pub fn send_feature(fd: RawFd, report: &[u8]) -> io::Result<()> {
    // SAFETY: `report` is a live, initialised buffer of exactly the length encoded in the request; the
    // kernel only reads from it for HIDIOCSFEATURE.
    let r = unsafe {
        ioctl(
            fd,
            hidiocsfeature(report.len()),
            report.as_ptr().cast::<c_void>(),
        )
    };
    if r < 0 {
        Err(io::Error::last_os_error())
    } else {
        Ok(())
    }
}

/// What poll(2) saw on the device.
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
