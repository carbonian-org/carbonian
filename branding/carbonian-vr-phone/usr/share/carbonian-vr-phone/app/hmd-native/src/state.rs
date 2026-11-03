//! What the threads share.
use crate::ffi::*;
use crate::params::Params;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, AtomicI64, AtomicPtr};
use std::sync::{Mutex, OnceLock};

pub struct Shared {
    /// The sensors' fused orientation, device to world (ENU), x y z w.
    pub qa: Mutex<[f64; 4]>,
    /// The yaw the Dell's Monado driver took off ('RCTR'), x y z w.
    pub r: Mutex<[f64; 4]>,
    /// The head's pose of each frame, by frame id.
    pub poses: Mutex<[[f64; 4]; 256]>,
    pub params: Mutex<Params>,
    pub tracking: Mutex<Option<TcpStream>>,
    pub video_on: AtomicBool,
    pub reader: AtomicPtr<AImageReader>,
    pub data_path: String,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

pub fn init(data_path: String) -> &'static Shared {
    SHARED.get_or_init(|| {
        let mut p = Params::default();
        p.load(&format!("{}/params.txt", data_path));
        Shared {
            qa: Mutex::new([0.0, 0.0, 0.0, 1.0]),
            r: Mutex::new([0.0, 0.0, 0.0, 1.0]),
            poses: Mutex::new([[0.0, 0.0, 0.0, 1.0]; 256]),
            params: Mutex::new(p),
            tracking: Mutex::new(None),
            video_on: AtomicBool::new(false),
            reader: AtomicPtr::new(std::ptr::null_mut()),
            data_path,
        }
    })
}

pub fn get() -> &'static Shared {
    SHARED.get().expect("state not initialised")
}

/// Counters, logged once a second by the render thread: units received, dropped for want of a decoder input buffer,
/// pictures out of the decoder, pictures taken by the renderer, frames drawn.
/// The newest gyroscope event's time (boottime ns): how old the pose is when a frame is drawn.
pub static LAST_GYRO_NS: AtomicI64 = AtomicI64::new(0);
/// the phone's CLOCK_MONOTONIC = the Dell's CLOCK_MONOTONIC + this (set by `offset`, from the Dell's own estimate): 0 until then.
pub static CLOCK_OFFSET: AtomicI64 = AtomicI64::new(0);
pub static OFFSET_SET: AtomicBool = AtomicBool::new(false);
/// The Dell's time (monotonic ns) in each frame's header, by frame id.
pub static FRAME_T: Mutex<[i64; 256]> = Mutex::new([0; 256]);
/// The last second's latency report (the control port's `stats`).
pub static LAST_REPORT: Mutex<String> = Mutex::new(String::new());

/// How many frames may be queued for the display at once (the control port's `inflight`, default 2): each one more is a frame more of
/// latency; 1 would halve the drawing to every other vsync (31 frames/s measured), 3 is what the system allows by itself.
pub static MAX_INFLIGHT: std::sync::atomic::AtomicI32 = std::sync::atomic::AtomicI32::new(2);

pub static STATS: [std::sync::atomic::AtomicU64; 5] = [const { std::sync::atomic::AtomicU64::new(0) }; 5];
pub fn count(i: usize) {
    STATS[i].fetch_add(1, std::sync::atomic::Ordering::Relaxed);
}

pub fn log(msg: &str) {
    let c = std::ffi::CString::new(msg.replace('\0', " ")).unwrap();
    unsafe { __android_log_write(4, c"hmd-native".as_ptr(), c.as_ptr()) };
}
