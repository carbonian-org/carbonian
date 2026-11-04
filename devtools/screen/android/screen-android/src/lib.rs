//! Carbonian Screen for Android: a phone or tablet as another screen of the desktop (docs/screen.md). A NativeActivity against the NDK's C API (no Java,
//! no crates): the Dell's picture (H.264 on :7710) decoded in hardware and shown over the whole window, the touches sent back on :7711.
mod aoa;
mod camera;
mod decoder;
mod info;
mod ffi;
mod jni;
mod net;
mod render;
mod sensors;
mod state;

use ffi::*;
use std::ffi::{CStr, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, Once};
use std::thread::JoinHandle;

static START: Once = Once::new();
static RENDER: Mutex<Option<(Arc<AtomicBool>, JoinHandle<()>)>> = Mutex::new(None);
static INPUT: Mutex<Option<(Arc<AtomicBool>, JoinHandle<()>)>> = Mutex::new(None);

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ANativeActivity_onCreate(a: *mut ANativeActivity, _saved: *mut c_void, _size: usize) {
    unsafe {
        let path = CStr::from_ptr((*a).internalDataPath).to_string_lossy().into_owned();
        state::init(path);
        // a panic aborts the app (panic = abort): say where first, or the log shows nothing
        std::panic::set_hook(Box::new(|info| state::log(&format!("PANIC: {info}"))));
        ANativeActivity_setWindowFlags(a, AWINDOW_FLAG_KEEP_SCREEN_ON | AWINDOW_FLAG_FULLSCREEN, 0);
        let cb = &mut *(*a).callbacks;
        cb.onNativeWindowCreated = Some(window_created);
        cb.onNativeWindowDestroyed = Some(window_destroyed);
        cb.onWindowFocusChanged = Some(focus_changed);
        cb.onInputQueueCreated = Some(input_created);
        cb.onInputQueueDestroyed = Some(input_destroyed);
        START.call_once(|| {
            net::spawn();
            aoa::spawn(a);
        });
        state::log(&format!("Carbonian Screen started, id {}", state::get().id));
    }
}

struct Queue(*mut AInputQueue);
unsafe impl Send for Queue {}

/// The touches: every motion event off the queue (a NativeActivity must take its input or Android says the app is not responding), the pointers' positions
/// to the Dell as 0..1 of the window: `t down|move|up|cancel ID X Y`.
unsafe extern "C" fn input_created(_a: *mut ANativeActivity, q: *mut AInputQueue) {
    let stop = Arc::new(AtomicBool::new(false));
    let s2 = stop.clone();
    let q = Queue(q);
    let h = std::thread::Builder::new().name("scr-input".into()).spawn(move || unsafe {
        let q = q;
        let sh = state::get();
        let looper = ALooper_prepare(1);
        AInputQueue_attachLooper(q.0, looper, 2, std::ptr::null(), std::ptr::null_mut());
        while !s2.load(Ordering::Relaxed) {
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
                if AInputEvent_getType(e) == AINPUT_EVENT_TYPE_MOTION {
                    let act = AMotionEvent_getAction(e);
                    let kind = act & 0xff;
                    let idx = ((act & 0xff00) >> 8) as usize;
                    let (w, h) = (sh.win_w.load(Ordering::Relaxed).max(1) as f32, sh.win_h.load(Ordering::Relaxed).max(1) as f32);
                    let pos = |i: usize| (AMotionEvent_getPointerId(e, i), AMotionEvent_getX(e, i) / w, AMotionEvent_getY(e, i) / h);
                    match kind {
                        0 | 5 => {
                            let i = if kind == 0 { 0 } else { idx };
                            let (id, x, y) = pos(i);
                            net::send_touch(sh, "down", id, x, y);
                        }
                        1 | 6 => {
                            let i = if kind == 1 { 0 } else { idx };
                            let (id, x, y) = pos(i);
                            net::send_touch(sh, "up", id, x, y);
                        }
                        2 => {
                            for i in 0..AMotionEvent_getPointerCount(e) {
                                let (id, x, y) = pos(i);
                                net::send_touch(sh, "move", id, x, y);
                            }
                        }
                        3 => net::send_touch(sh, "cancel", 0, 0.0, 0.0),
                        _ => {}
                    }
                }
                // a button: told to the Dell if it asked (`keys on`), and left to the system too (not handled): the volume still changes the volume
                let mut handled = 1;
                if AInputEvent_getType(e) == AINPUT_EVENT_TYPE_KEY {
                    handled = 0;
                    if sh.keys_on.load(Ordering::Relaxed) {
                        let name = match AKeyEvent_getKeyCode(e) {
                            24 => "volume_up".to_string(),
                            25 => "volume_down".to_string(),
                            4 => "back".to_string(),
                            3 => "home".to_string(),
                            82 => "menu".to_string(),
                            187 => "app_switch".to_string(),
                            26 => "power".to_string(),
                            c => format!("code{c}"),
                        };
                        net::send_event(sh, &format!("k {} {}", name, if AKeyEvent_getAction(e) == 0 { "down" } else { "up" }));
                    }
                }
                AInputQueue_finishEvent(q.0, e, handled);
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
        stop.store(true, Ordering::Relaxed);
        let _ = h.join();
    }
}

// the system bars are hidden again whenever the window gets the focus
unsafe extern "C" fn focus_changed(a: *mut ANativeActivity, has_focus: std::os::raw::c_int) {
    if has_focus != 0 {
        unsafe { jni::immersive(a) };
    }
}

unsafe extern "C" fn window_created(_a: *mut ANativeActivity, w: *mut ANativeWindow) {
    let stop = Arc::new(AtomicBool::new(false));
    let win = render::Win(w);
    let s2 = stop.clone();
    let h = std::thread::Builder::new().name("scr-render".into()).spawn(move || render::run(state::get(), win, s2));
    if let Ok(h) = h {
        *RENDER.lock().unwrap() = Some((stop, h));
    }
}

unsafe extern "C" fn window_destroyed(_a: *mut ANativeActivity, _w: *mut ANativeWindow) {
    if let Some((stop, h)) = RENDER.lock().unwrap().take() {
        stop.store(true, Ordering::Relaxed);
        let _ = h.join();
    }
}
