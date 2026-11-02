//! Carbonian HMD for Android, native: a NativeActivity written against the NDK's C API (no Java, no crates).
//! Head tracking from the phone's sensors to the Dell, the Dell's picture decoded in hardware and redrawn at every refresh
//! with the lens's pre-distortion and a timewarp, settings live from the Dell. See carbonian-vr-phone(1).
mod decoder;
mod ffi;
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
        START.call_once(|| {
            sensors::spawn();
            net::spawn();
        });
        state::log("Carbonian HMD native: started");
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
