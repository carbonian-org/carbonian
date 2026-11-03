//! carbonian-linkd: the daemon that owns the USB cable to Android devices (docs/link.md). The devices are up when their app answers; the clients (carbonian-screend,
//! carbonian-device, ...) talk to it on $XDG_RUNTIME_DIR/carbonian/link.sock.
//!
//!   carbonian-linkd [--socket PATH] [--no-usb]
mod dev;
mod reg;
mod server;
mod usb;

use std::os::unix::fs::PermissionsExt;
use std::os::unix::net::{UnixListener, UnixStream};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;

unsafe extern "C" {
    fn signal(sig: i32, handler: usize) -> usize;
    fn pipe(fds: *mut i32) -> i32;
    fn write(fd: i32, buf: *const std::ffi::c_void, n: usize) -> isize;
    fn read(fd: i32, buf: *mut std::ffi::c_void, n: usize) -> isize;
}

static SIG_FD: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(-1);

extern "C" fn on_signal(_: i32) {
    let fd = SIG_FD.load(Ordering::Relaxed);
    if fd >= 0 {
        unsafe { write(fd, [1u8].as_ptr().cast(), 1) };
    }
}

fn socket_path(args: &[String]) -> std::path::PathBuf {
    if let Some(i) = args.iter().position(|a| a == "--socket") {
        if let Some(p) = args.get(i + 1) {
            return p.into();
        }
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(std::path::PathBuf::from).unwrap_or_else(|| std::env::temp_dir());
    dir.join("carbonian").join("link.sock")
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--version") {
        println!("carbonian-linkd {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let path = socket_path(&args);
    if let Some(dir) = path.parent() {
        let _ = std::fs::create_dir_all(dir);
        let _ = std::fs::set_permissions(dir, std::fs::Permissions::from_mode(0o700));
    }
    if path.exists() {
        if UnixStream::connect(&path).is_ok() {
            eprintln!("carbonian-linkd: already running ({})", path.display());
            std::process::exit(1);
        }
        let _ = std::fs::remove_file(&path); // a socket of a daemon that died
    }
    let Ok(listener) = UnixListener::bind(&path) else {
        eprintln!("carbonian-linkd: cannot listen on {}", path.display());
        std::process::exit(1);
    };
    let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o600));
    let reg = reg::Registry::new();
    {
        let reg = reg.clone();
        std::thread::Builder::new().name("link-server".into()).spawn(move || server::serve(reg, listener)).ok();
    }
    let stop = Arc::new(AtomicBool::new(false));
    let (wake_tx, wake_rx) = channel();
    // SIGTERM and SIGINT: a handler that writes to a pipe, a thread that reads it
    let mut fds = [0i32; 2];
    if unsafe { pipe(fds.as_mut_ptr()) } == 0 {
        SIG_FD.store(fds[1], Ordering::Relaxed);
        unsafe {
            signal(15, on_signal as *const () as usize);
            signal(2, on_signal as *const () as usize);
        }
        let (stop2, wake2, rfd) = (stop.clone(), wake_tx.clone(), fds[0]);
        std::thread::Builder::new()
            .name("link-signals".into())
            .spawn(move || {
                let mut b = [0u8; 1];
                unsafe { read(rfd, b.as_mut_ptr().cast(), 1) };
                stop2.store(true, Ordering::Relaxed);
                let _ = wake2.send(());
            })
            .ok();
    }
    eprintln!("carbonian-linkd: listening on {}", path.display());
    if args.iter().any(|a| a == "--no-usb") {
        let _ = wake_rx.recv(); // the server only (tests)
    } else {
        usb::run(reg, stop, wake_rx, wake_tx);
    }
    let _ = std::fs::remove_file(&path);
}
