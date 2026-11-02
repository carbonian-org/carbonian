//! Carbonian HMD for Android, native: a NativeActivity written against the NDK's C API (no Java, no crates).
//! Head tracking from the phone's sensors to the Dell, the Dell's picture decoded in hardware and redrawn at every refresh
//! with the lens's pre-distortion and a timewarp, settings live from the Dell. See carbonian-vr-phone(1).
mod decoder;
mod ffi;
mod jni;
mod net;
mod params;
mod render;
mod sensors;
mod state;

use ffi::*;
use std::ffi::{CStr, c_void};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, Once};
use std::thread::JoinHandle;

static START: Once = Once::new();
static INPUT: Mutex<Option<(Arc<AtomicBool>, JoinHandle<()>)>> = Mutex::new(None);
static RENDER: Mutex<Option<(Arc<AtomicBool>, JoinHandle<()>)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ANativeActivity_onCreate(a: *mut ANativeActivity, _saved: *mut c_void, _size: usize) {
    unsafe {
        let path = CStr::from_ptr((*a).internalDataPath).to_string_lossy().into_owned();
        state::init(path);
        ANativeActivity_setWindowFlags(a, AWINDOW_FLAG_KEEP_SCREEN_ON | AWINDOW_FLAG_FULLSCREEN, 0);
        let cb = &mut *(*a).callbacks;
        cb.onNativeWindowCreated = Some(window_created);
        cb.onNativeWindowDestroyed = Some(window_destroyed);
        cb.onWindowFocusChanged = Some(focus_changed);
        cb.onInputQueueCreated = Some(input_created);
        cb.onInputQueueDestroyed = Some(input_destroyed);
        START.call_once(|| {
            sensors::spawn();
            net::spawn();
        });
        state::log("Carbonian HMD native: started");
    }
}

struct Queue(*mut AInputQueue);
unsafe impl Send for Queue {}

/// A NativeActivity must take its input events (touches, volume keys) off the queue or Android, after five seconds, tells the
/// user the app is not responding: a thread of its own attaches the queue to a looper and finishes every event.
unsafe extern "C" fn input_created(_a: *mut ANativeActivity, q: *mut AInputQueue) {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let q = Queue(q);
    let h = std::thread::Builder::new().name("hmd-input".into()).spawn(move || unsafe {
        let q = q;
        let looper = ALooper_prepare(1);
        AInputQueue_attachLooper(q.0, looper, 2, std::ptr::null(), std::ptr::null_mut());
        while !s2.load(std::sync::atomic::Ordering::Relaxed) {
            let (mut fd, mut ev, mut data) = (0, 0, std::ptr::null_mut());
            ALooper_pollOnce(100, &mut fd, &mut ev, &mut data);
            loop {
                let mut e: *mut AInputEvent = std::ptr::null_mut();
                if AInputQueue_getEvent(q.0, &mut e) < 0 {
                    break;
                }
                if AInputQueue_preDispatchEvent(q.0, e) != 0 {
                    continue;
                }
                AInputQueue_finishEvent(q.0, e, 1);
            }
        }
        AInputQueue_detachLooper(q.0);
    });
    if let Ok(h) = h {
        *INPUT.lock().unwrap() = Some((stop, h));
    }
}

unsafe extern "C" fn input_destroyed(_a: *mut ANativeActivity, _q: *mut AInputQueue) {
    if let Some((stop, h)) = INPUT.lock().unwrap().take() {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = h.join();
    }
}

// the bars are hidden again whenever the window gets the focus (a swipe brings them back for a moment)
unsafe extern "C" fn focus_changed(a: *mut ANativeActivity, has_focus: std::os::raw::c_int) {
    if has_focus != 0 {
        unsafe { jni::immersive(a) };
    }
}

unsafe extern "C" fn window_created(_a: *mut ANativeActivity, w: *mut ANativeWindow) {
    let stop = Arc::new(AtomicBool::new(false));
    let win = render::Win(w);
    let s2 = stop.clone();
    let h = std::thread::Builder::new().name("hmd-render".into()).spawn(move || render::run(state::get(), win, s2));
    if let Ok(h) = h {
        *RENDER.lock().unwrap() = Some((stop, h));
    }
}

unsafe extern "C" fn window_destroyed(_a: *mut ANativeActivity, _w: *mut ANativeWindow) {
    if let Some((stop, h)) = RENDER.lock().unwrap().take() {
        stop.store(true, std::sync::atomic::Ordering::Relaxed);
        let _ = h.join();
    }
}
