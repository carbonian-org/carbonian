//! The picture: H.264 units from the Dell (a 4-byte big endian length; then 40 bytes of header, little endian: the frame id (u32),
//! the Dell's time (u64), the head's pose qx qy qz qw px py pz at the display time (7 x f32); then the encoded unit) into
//! a hardware decoder whose output goes to an AImageReader: the render thread takes the newest image as a texture. The decoder is
//! given the frame id as its time (microseconds), the image gives it back (nanoseconds), and the pose is found by it.
use crate::ffi::*;
use crate::state::{self, Shared};
use std::io::Read;
use std::net::TcpStream;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

pub const W: i32 = 2400;
pub const H: i32 = 1080;

struct SendPtr<T>(*mut T);
unsafe impl<T> Send for SendPtr<T> {}

/// The reader outlives the connections: one for the process.
unsafe fn ensure_reader(sh: &Shared) -> *mut ANativeWindow {
    unsafe {
        let mut r = sh.reader.load(Ordering::Acquire);
        if r.is_null() {
            let st = AImageReader_newWithUsage(W, H, AIMAGE_FORMAT_PRIVATE, AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE, 4, &mut r);
            if st != AMEDIA_OK {
                state::log(&format!("AImageReader_newWithUsage: {}", st));
                return std::ptr::null_mut();
            }
            sh.reader.store(r, Ordering::Release);
        }
        let mut win = std::ptr::null_mut();
        AImageReader_getWindow(r, &mut win);
        win
    }
}

pub fn run(sh: &'static Shared, mut s: TcpStream) {
    unsafe {
        let win = ensure_reader(sh);
        if win.is_null() {
            return;
        }
        let codec = AMediaCodec_createDecoderByType(c"video/avc".as_ptr());
        if codec.is_null() {
            state::log("no H.264 decoder");
            return;
        }
        let fmt = AMediaFormat_new();
        AMediaFormat_setString(fmt, c"mime".as_ptr(), c"video/avc".as_ptr());
        AMediaFormat_setInt32(fmt, c"width".as_ptr(), W);
        AMediaFormat_setInt32(fmt, c"height".as_ptr(), H);
        AMediaFormat_setInt32(fmt, c"low-latency".as_ptr(), 1);
        AMediaFormat_setInt32(fmt, c"priority".as_ptr(), 0);
        let st = AMediaCodec_configure(codec, fmt, win, std::ptr::null_mut(), 0);
        AMediaFormat_delete(fmt);
        if st != AMEDIA_OK || AMediaCodec_start(codec) != AMEDIA_OK {
            state::log(&format!("decoder configure/start: {}", st));
            AMediaCodec_delete(codec);
            return;
        }
        state::log("decoder started");

        let stop = Arc::new(AtomicBool::new(false));
        let cp = SendPtr(codec);
        let stop2 = stop.clone();
        let drain = std::thread::Builder::new()
            .name("hmd-drain".into())
            .spawn(move || {
                let cp = cp;
                let mut info = AMediaCodecBufferInfo { offset: 0, size: 0, presentationTimeUs: 0, flags: 0 };
                while !stop2.load(Ordering::Relaxed) {
                    let i = AMediaCodec_dequeueOutputBuffer(cp.0, &mut info, 10_000);
                    if i >= 0 {
                        AMediaCodec_releaseOutputBuffer(cp.0, i as usize, true); // render at once
                        state::count(2);
                        sh.video_on.store(true, Ordering::Relaxed);
                    }
                }
            })
            .ok();

        let mut len = [0u8; 4];
        let mut buf = vec![0u8; 1 << 20];
        while s.read_exact(&mut len).is_ok() {
            let n = u32::from_be_bytes(len) as usize;
            if n <= 40 || n > buf.len() || s.read_exact(&mut buf[..n]).is_err() {
                break;
            }
            state::count(0);
            let frame = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            let mut q = [0.0f64; 4];
            for i in 0..4 {
                let o = 12 + i * 4;
                q[i] = f32::from_le_bytes([buf[o], buf[o + 1], buf[o + 2], buf[o + 3]]) as f64;
            }
            let t_dell = i64::from_le_bytes([buf[4], buf[5], buf[6], buf[7], buf[8], buf[9], buf[10], buf[11]]);
            state::FRAME_T.lock().unwrap()[(frame & 255) as usize] = t_dell;
            sh.poses.lock().unwrap()[(frame & 255) as usize] = q;
            let i = AMediaCodec_dequeueInputBuffer(codec, 100_000);
            if i < 0 {
                state::count(1);
                continue; // the decoder is behind: drop this unit (the next key frame repairs it)
            }
            let mut cap = 0usize;
            let p = AMediaCodec_getInputBuffer(codec, i as usize, &mut cap);
            let m = (n - 40).min(cap);
            std::ptr::copy_nonoverlapping(buf.as_ptr().add(40), p, m);
            AMediaCodec_queueInputBuffer(codec, i as usize, 0, m, frame as u64, 0);
        }
        stop.store(true, Ordering::Relaxed);
        if let Some(d) = drain {
            let _ = d.join();
        }
        AMediaCodec_stop(codec);
        AMediaCodec_delete(codec);
        state::log("decoder stopped");
    }
}
