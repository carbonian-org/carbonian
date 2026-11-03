//! The picture: H.264 units from the Dell on :7710 (a 4-byte big endian length; 40 bytes of header, the headset's: frame id, the Dell's time,
//! zeros; the unit) into a hardware decoder whose output goes to an AImageReader the render thread reads. The picture's size is what the Dell said
//! (`size WxH` on the control port), or the window's.
use crate::ffi::*;
use crate::state::{self, Shared};
use std::io::Read;
use std::net::TcpStream;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

struct SendPtr<T>(*mut T);
unsafe impl<T> Send for SendPtr<T> {}

/// The mime type of a codec as the Dell names it.
pub fn mime(codec: i32) -> &'static std::ffi::CStr {
    if codec == 1 { c"video/hevc" } else { c"video/avc" }
}

/// What this device decodes, as the Dell names the codecs (found by making a decoder of each: the NDK has no list).
pub fn probe() -> String {
    let mut out = Vec::new();
    for (name, m) in [("h264", c"video/avc"), ("hevc", c"video/hevc")] {
        unsafe {
            let c = AMediaCodec_createDecoderByType(m.as_ptr());
            if !c.is_null() {
                AMediaCodec_delete(c);
                out.push(name);
            }
        }
    }
    if out.is_empty() { "h264".into() } else { out.join(",") }
}

/// The picture from a TCP connection: messages of a 4-byte big endian length, then the 40-byte header and the unit.
pub fn run(sh: &'static Shared, mut s: TcpStream) {
    run_with(sh, move |buf: &mut [u8]| {
        let mut len = [0u8; 4];
        s.read_exact(&mut len).ok()?;
        let n = u32::from_be_bytes(len) as usize;
        if n <= 40 || n > buf.len() {
            return None;
        }
        s.read_exact(&mut buf[..n]).ok()?;
        Some(n)
    });
}

/// `next` fills the buffer with the next message (40 bytes of header, the unit) and says its length; None ends the picture. It blocks for the first
/// one before the decoder is made, so the size the Dell announced (`size WxH`) is known by then.
pub fn run_with(sh: &'static Shared, mut next: impl FnMut(&mut [u8]) -> Option<usize>) {
    let mut buf = vec![0u8; 4 << 20];
    let mut first = match next(&mut buf) {
        Some(n) => Some(n),
        None => return,
    };
    unsafe {
        let (mut w, mut h) = (sh.vid_w.load(Ordering::Relaxed), sh.vid_h.load(Ordering::Relaxed));
        if w <= 0 || h <= 0 {
            w = sh.win_w.load(Ordering::Relaxed).max(16);
            h = sh.win_h.load(Ordering::Relaxed).max(16);
        }
        // a reader of this picture's size for this connection (the last one is left to the render thread's last frames: a leak of a few buffers a reconnect)
        let mut r: *mut AImageReader = std::ptr::null_mut();
        let st = AImageReader_newWithUsage(w, h, AIMAGE_FORMAT_PRIVATE, AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE, 4, &mut r);
        if st != AMEDIA_OK {
            state::log(&format!("AImageReader_newWithUsage {}x{}: {}", w, h, st));
            return;
        }
        let mut win = std::ptr::null_mut();
        AImageReader_getWindow(r, &mut win);
        let m = mime(sh.codec.load(Ordering::Relaxed));
        let codec = AMediaCodec_createDecoderByType(m.as_ptr());
        if codec.is_null() {
            state::log("no H.264 decoder");
            return;
        }
        let fmt = AMediaFormat_new();
        AMediaFormat_setString(fmt, c"mime".as_ptr(), m.as_ptr());
        AMediaFormat_setInt32(fmt, c"width".as_ptr(), w);
        AMediaFormat_setInt32(fmt, c"height".as_ptr(), h);
        AMediaFormat_setInt32(fmt, c"low-latency".as_ptr(), 1);
        AMediaFormat_setInt32(fmt, c"priority".as_ptr(), 0);
        let st = AMediaCodec_configure(codec, fmt, win, std::ptr::null_mut(), 0);
        AMediaFormat_delete(fmt);
        if st != AMEDIA_OK || AMediaCodec_start(codec) != AMEDIA_OK {
            state::log(&format!("decoder configure/start: {}", st));
            AMediaCodec_delete(codec);
            return;
        }
        sh.reader.store(r, Ordering::Release);
        state::log(&format!("decoder started {}x{}", w, h));

        let stop = Arc::new(AtomicBool::new(false));
        let cp = SendPtr(codec);
        let stop2 = stop.clone();
        let drain = std::thread::Builder::new()
            .name("scr-drain".into())
            .spawn(move || {
                let cp = cp;
                let mut info = AMediaCodecBufferInfo { offset: 0, size: 0, presentationTimeUs: 0, flags: 0 };
                while !stop2.load(Ordering::Relaxed) {
                    let i = AMediaCodec_dequeueOutputBuffer(cp.0, &mut info, 10_000);
                    if i >= 0 {
                        AMediaCodec_releaseOutputBuffer(cp.0, i as usize, true);
                    }
                }
            })
            .ok();

        loop {
            let n = match first.take() {
                Some(n) => n,
                None => match next(&mut buf) {
                    Some(n) => n,
                    None => break,
                },
            };
            if n <= 40 {
                continue;
            }
            let frame = u32::from_le_bytes([buf[0], buf[1], buf[2], buf[3]]);
            let i = AMediaCodec_dequeueInputBuffer(codec, 100_000);
            if i < 0 {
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
