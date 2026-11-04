//! A camera of the device as H.264 (docs/link.md), through the NDK only: the camera writes straight into the hardware encoder's input surface (no copy of pixels,
//! no Java), and each unit the encoder gives goes to the Dell on channel 2 as `[flags][pts us, 8 bytes LE][the unit]` (flags: 1 key frame, 2 codec config, the parameter sets).
//! Switched on by `camera ID on WxH FPS` and off by `camera ID off` or the end of the session; nothing runs otherwise. The system shows its own camera-in-use indicator.
use crate::aoa;
use crate::ffi::*;
use crate::state;
use std::ffi::{CString, c_char, c_int, c_void};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

enum ACameraManager {}
enum ACameraDevice {}
enum ACaptureRequest {}
enum ACameraOutputTarget {}
enum ACaptureSessionOutput {}
enum ACaptureSessionOutputContainer {}
enum ACameraCaptureSession {}

#[repr(C)]
struct DeviceCallbacks {
    context: *mut c_void,
    on_disconnected: extern "C" fn(*mut c_void, *mut ACameraDevice),
    on_error: extern "C" fn(*mut c_void, *mut ACameraDevice, c_int),
}

#[repr(C)]
struct SessionCallbacks {
    context: *mut c_void,
    on_closed: extern "C" fn(*mut c_void, *mut ACameraCaptureSession),
    on_ready: extern "C" fn(*mut c_void, *mut ACameraCaptureSession),
    on_active: extern "C" fn(*mut c_void, *mut ACameraCaptureSession),
}

#[link(name = "camera2ndk")]
unsafe extern "C" {
    fn ACameraManager_create() -> *mut ACameraManager;
    fn ACameraManager_delete(m: *mut ACameraManager);
    fn ACameraManager_openCamera(m: *mut ACameraManager, id: *const c_char, cb: *mut DeviceCallbacks, dev: *mut *mut ACameraDevice) -> c_int;
    fn ACameraDevice_close(d: *mut ACameraDevice) -> c_int;
    fn ACameraDevice_createCaptureRequest(d: *const ACameraDevice, template: c_int, r: *mut *mut ACaptureRequest) -> c_int;
    fn ACameraDevice_createCaptureSession(d: *mut ACameraDevice, c: *const ACaptureSessionOutputContainer, cb: *const SessionCallbacks, s: *mut *mut ACameraCaptureSession) -> c_int;
    fn ACaptureSessionOutputContainer_create(c: *mut *mut ACaptureSessionOutputContainer) -> c_int;
    fn ACaptureSessionOutputContainer_add(c: *mut ACaptureSessionOutputContainer, o: *const ACaptureSessionOutput) -> c_int;
    fn ACaptureSessionOutputContainer_free(c: *mut ACaptureSessionOutputContainer);
    fn ACaptureSessionOutput_create(w: *mut ANativeWindow, o: *mut *mut ACaptureSessionOutput) -> c_int;
    fn ACaptureSessionOutput_free(o: *mut ACaptureSessionOutput);
    fn ACameraOutputTarget_create(w: *mut ANativeWindow, t: *mut *mut ACameraOutputTarget) -> c_int;
    fn ACameraOutputTarget_free(t: *mut ACameraOutputTarget);
    fn ACaptureRequest_addTarget(r: *mut ACaptureRequest, t: *const ACameraOutputTarget) -> c_int;
    fn ACaptureRequest_setEntry_i32(r: *mut ACaptureRequest, tag: u32, count: u32, data: *const i32) -> c_int;
    fn ACaptureRequest_free(r: *mut ACaptureRequest);
    fn ACameraCaptureSession_setRepeatingRequest(s: *mut ACameraCaptureSession, cb: *mut c_void, n: c_int, r: *mut *mut ACaptureRequest, id: *mut c_int) -> c_int;
    fn ACameraCaptureSession_stopRepeating(s: *mut ACameraCaptureSession) -> c_int;
    fn ACameraCaptureSession_close(s: *mut ACameraCaptureSession);
}

#[link(name = "mediandk")]
unsafe extern "C" {
    fn AMediaCodec_createEncoderByType(mime: *const c_char) -> *mut AMediaCodec;
    fn AMediaCodec_createInputSurface(c: *mut AMediaCodec, s: *mut *mut ANativeWindow) -> c_int;
    fn AMediaCodec_getOutputBuffer(c: *mut AMediaCodec, idx: usize, size: *mut usize) -> *mut u8;
}

#[link(name = "android")]
unsafe extern "C" {
    fn ANativeWindow_release(w: *mut ANativeWindow);
}

extern "C" fn dev_disconnected(_: *mut c_void, _: *mut ACameraDevice) {
    state::log("camera: disconnected");
}
extern "C" fn dev_error(_: *mut c_void, _: *mut ACameraDevice, e: c_int) {
    state::log(&format!("camera: error {e}"));
}
extern "C" fn sess_nop(_: *mut c_void, _: *mut ACameraCaptureSession) {}

const TEMPLATE_RECORD: c_int = 3;
const COLOR_FORMAT_SURFACE: i32 = 0x7F00_0789;
const CONFIGURE_FLAG_ENCODE: u32 = 1;
const ACAMERA_CONTROL_AE_TARGET_FPS_RANGE: u32 = 0x1_0005;

struct Running {
    mgr: *mut ACameraManager,
    device: *mut ACameraDevice,
    request: *mut ACaptureRequest,
    target: *mut ACameraOutputTarget,
    output: *mut ACaptureSessionOutput,
    container: *mut ACaptureSessionOutputContainer,
    session: *mut ACameraCaptureSession,
    codec: *mut AMediaCodec,
    window: *mut ANativeWindow,
    stop: Arc<AtomicBool>,
    drain: Option<JoinHandle<()>>,
    camera: String,
}
unsafe impl Send for Running {}

static RUN: Mutex<Option<Running>> = Mutex::new(None);

struct CodecPtr(*mut AMediaCodec);
unsafe impl Send for CodecPtr {}

/// Starts a camera: the encoder first (its input surface is the camera's target), then the camera. Err: what the system said.
pub fn start(camera: &str, w: i32, h: i32, fps: i32) -> Result<(), String> {
    let mut guard = RUN.lock().unwrap();
    if let Some(r) = guard.as_ref() {
        return Err(format!("camera {} is on already (one at a time)", r.camera));
    }
    let id = CString::new(camera).map_err(|_| "bad camera id".to_string())?;
    unsafe {
        let codec = AMediaCodec_createEncoderByType(c"video/avc".as_ptr());
        if codec.is_null() {
            return Err("no H.264 encoder".into());
        }
        let fmt = AMediaFormat_new();
        AMediaFormat_setString(fmt, c"mime".as_ptr(), c"video/avc".as_ptr());
        AMediaFormat_setInt32(fmt, c"width".as_ptr(), w);
        AMediaFormat_setInt32(fmt, c"height".as_ptr(), h);
        AMediaFormat_setInt32(fmt, c"color-format".as_ptr(), COLOR_FORMAT_SURFACE);
        AMediaFormat_setInt32(fmt, c"bitrate".as_ptr(), (w * h * fps / 10).clamp(500_000, 12_000_000)); // about 0.1 bit a pixel
        AMediaFormat_setInt32(fmt, c"frame-rate".as_ptr(), fps);
        AMediaFormat_setInt32(fmt, c"i-frame-interval".as_ptr(), 1); // a key frame a second: a viewer that comes late waits that long
        let st = AMediaCodec_configure(codec, fmt, std::ptr::null_mut(), std::ptr::null_mut(), CONFIGURE_FLAG_ENCODE);
        AMediaFormat_delete(fmt);
        if st != AMEDIA_OK {
            AMediaCodec_delete(codec);
            return Err(format!("the encoder would not take {w}x{h} at {fps} (error {st})"));
        }
        let mut window: *mut ANativeWindow = std::ptr::null_mut();
        if AMediaCodec_createInputSurface(codec, &mut window) != AMEDIA_OK || window.is_null() || AMediaCodec_start(codec) != AMEDIA_OK {
            AMediaCodec_delete(codec);
            return Err("the encoder has no input surface".into());
        }
        let mut r = Running {
            mgr: ACameraManager_create(),
            device: std::ptr::null_mut(),
            request: std::ptr::null_mut(),
            target: std::ptr::null_mut(),
            output: std::ptr::null_mut(),
            container: std::ptr::null_mut(),
            session: std::ptr::null_mut(),
            codec,
            window,
            stop: Arc::new(AtomicBool::new(false)),
            drain: None,
            camera: camera.to_string(),
        };
        let mut dcb = DeviceCallbacks { context: std::ptr::null_mut(), on_disconnected: dev_disconnected, on_error: dev_error };
        let mut fail: Option<String> = None;
        let st = ACameraManager_openCamera(r.mgr, id.as_ptr(), &mut dcb, &mut r.device);
        if st != 0 {
            fail = Some(format!("the camera would not open (error {st}: no permission, or busy)"));
        } else if ACameraDevice_createCaptureRequest(r.device, TEMPLATE_RECORD, &mut r.request) != 0 || ACameraOutputTarget_create(window, &mut r.target) != 0 || ACaptureRequest_addTarget(r.request, r.target) != 0 {
            fail = Some("no capture request for this camera".into());
        } else {
            let range = [fps, fps];
            ACaptureRequest_setEntry_i32(r.request, ACAMERA_CONTROL_AE_TARGET_FPS_RANGE, 2, range.as_ptr());
            if ACaptureSessionOutputContainer_create(&mut r.container) != 0 || ACaptureSessionOutput_create(window, &mut r.output) != 0 || ACaptureSessionOutputContainer_add(r.container, r.output) != 0 {
                fail = Some("no output for the camera".into());
            } else {
                let scb = SessionCallbacks { context: std::ptr::null_mut(), on_closed: sess_nop, on_ready: sess_nop, on_active: sess_nop };
                let st = ACameraDevice_createCaptureSession(r.device, r.container, &scb, &mut r.session);
                if st != 0 {
                    fail = Some(format!("the camera has no stream of {w}x{h} (error {st})"));
                } else {
                    let mut reqs = [r.request];
                    let st = ACameraCaptureSession_setRepeatingRequest(r.session, std::ptr::null_mut(), 1, reqs.as_mut_ptr(), std::ptr::null_mut());
                    if st != 0 {
                        fail = Some(format!("the camera would not start (error {st})"));
                    }
                }
            }
        }
        if let Some(e) = fail {
            teardown(&mut r);
            return Err(e);
        }
        // the units: out of the encoder as they come, to the Dell
        let (stop, cp) = (r.stop.clone(), CodecPtr(codec));
        r.drain = std::thread::Builder::new()
            .name("scr-camera".into())
            .spawn(move || {
                let cp = cp;
                let mut info = AMediaCodecBufferInfo { offset: 0, size: 0, presentationTimeUs: 0, flags: 0 };
                while !stop.load(Ordering::Relaxed) {
                    let i = AMediaCodec_dequeueOutputBuffer(cp.0, &mut info, 500_000);
                    if i >= 0 {
                        let mut cap = 0usize;
                        let p = AMediaCodec_getOutputBuffer(cp.0, i as usize, &mut cap);
                        if !p.is_null() && info.size > 0 {
                            let mut m = Vec::with_capacity(9 + info.size as usize);
                            m.push(((info.flags & 1) as u8) | (((info.flags >> 1) & 1) as u8) << 1);
                            m.extend_from_slice(&info.presentationTimeUs.to_le_bytes());
                            m.extend_from_slice(std::slice::from_raw_parts(p.add(info.offset as usize), info.size as usize));
                            aoa::send_frame(2, &m);
                        }
                        AMediaCodec_releaseOutputBuffer(cp.0, i as usize, false);
                    }
                }
            })
            .ok();
        state::log(&format!("camera {camera} on: {w}x{h} at {fps}"));
        *guard = Some(r);
    }
    Ok(())
}

unsafe fn teardown(r: &mut Running) {
    unsafe {
        r.stop.store(true, Ordering::Relaxed);
        if let Some(d) = r.drain.take() {
            let _ = d.join();
        }
        if !r.session.is_null() {
            ACameraCaptureSession_stopRepeating(r.session);
            ACameraCaptureSession_close(r.session);
        }
        if !r.device.is_null() {
            ACameraDevice_close(r.device);
        }
        if !r.request.is_null() {
            ACaptureRequest_free(r.request);
        }
        if !r.target.is_null() {
            ACameraOutputTarget_free(r.target);
        }
        if !r.output.is_null() {
            ACaptureSessionOutput_free(r.output);
        }
        if !r.container.is_null() {
            ACaptureSessionOutputContainer_free(r.container);
        }
        if !r.mgr.is_null() {
            ACameraManager_delete(r.mgr);
        }
        AMediaCodec_stop(r.codec);
        AMediaCodec_delete(r.codec);
        ANativeWindow_release(r.window);
    }
}

/// Switches the camera off (nothing happens if none is on).
pub fn stop() {
    if let Some(mut r) = RUN.lock().unwrap().take() {
        unsafe { teardown(&mut r) };
        state::log(&format!("camera {} off", r.camera));
    }
}
