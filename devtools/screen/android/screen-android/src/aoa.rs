//! The USB accessory transport (Android Open Accessory; devtools/usb-aoa): no adb, no tethering, no network. The NDK has no C API for accessories, so
//! the few calls of UsbManager go through JNI by hand (the function table's indices are those of jni.h); no Java code. One worker thread waits for the
//! Dell's accessory, asks the user once for the permission, opens it, and serves one stream of frames: 1 byte of channel, 4 bytes (big endian) of
//! length, the payload. Channel 0 is the control protocol (lines, both ways, touches included), channel 1 the picture (from the Dell: the message of
//! the TCP transport, 4-byte length first). The manifest's accessory filter (Carbonian / Screen / 1) opens the app by itself when the cable is plugged.
use crate::ffi::ANativeActivity;
use crate::net;
use crate::state::{self, Shared};
use std::ffi::{CStr, c_char, c_int, c_void};
use std::io::Write;
use std::sync::mpsc::{SyncSender, sync_channel};
use std::sync::{Arc, Mutex};

type Env = *mut *const *const c_void;
type Obj = *mut c_void;

unsafe extern "C" {
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn dup(fd: c_int) -> c_int;
    fn poll(fds: *mut PollFd, n: u64, timeout: c_int) -> c_int;
    fn close(fd: c_int) -> c_int;
}

const FIND_CLASS: usize = 6;
const EXCEPTION_CLEAR: usize = 17;
const PUSH_LOCAL_FRAME: usize = 19;
const POP_LOCAL_FRAME: usize = 20;
const NEW_OBJECT: usize = 28;
const GET_OBJECT_CLASS: usize = 31;
const GET_METHOD_ID: usize = 33;
const CALL_OBJECT_METHOD: usize = 34;
const CALL_BOOLEAN_METHOD: usize = 37;
const CALL_INT_METHOD: usize = 49;
const GET_STATIC_METHOD_ID: usize = 113;
const CALL_STATIC_OBJECT_METHOD: usize = 114;
const NEW_STRING_UTF: usize = 167;
const GET_ARRAY_LENGTH: usize = 171;
const NEW_OBJECT_ARRAY: usize = 172;
const GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const SET_OBJECT_ARRAY_ELEMENT: usize = 174;
const EXCEPTION_CHECK: usize = 228;

#[repr(C)]
struct PollFd {
    fd: c_int,
    events: i16,
    revents: i16,
}

const PKG: &CStr = c"org.carbonian.screen";
const PERMISSION_ACTION: &CStr = c"org.carbonian.screen.PERMISSION";
const FLAG_MUTABLE: i32 = 0x0200_0000;

struct Jni {
    env: Env,
    activity: Obj,
}

macro_rules! jfn {
    ($self:expr, $idx:expr, $ty:ty) => {
        std::mem::transmute::<*const c_void, $ty>(*(*$self.env).add($idx))
    };
}

impl Jni {
    unsafe fn class_of(&self, o: Obj) -> Obj {
        unsafe { jfn!(self, GET_OBJECT_CLASS, unsafe extern "C" fn(Env, Obj) -> Obj)(self.env, o) }
    }
    unsafe fn find_class(&self, name: &CStr) -> Obj {
        unsafe { jfn!(self, FIND_CLASS, unsafe extern "C" fn(Env, *const c_char) -> Obj)(self.env, name.as_ptr()) }
    }
    unsafe fn method(&self, cls: Obj, name: &CStr, sig: &CStr) -> Obj {
        unsafe { jfn!(self, GET_METHOD_ID, unsafe extern "C" fn(Env, Obj, *const c_char, *const c_char) -> Obj)(self.env, cls, name.as_ptr(), sig.as_ptr()) }
    }
    unsafe fn string(&self, s: &CStr) -> Obj {
        unsafe { jfn!(self, NEW_STRING_UTF, unsafe extern "C" fn(Env, *const c_char) -> Obj)(self.env, s.as_ptr()) }
    }
    /// A pending Java exception is a lost call: cleared, and said.
    unsafe fn failed(&self, what: &str) -> bool {
        unsafe {
            if jfn!(self, EXCEPTION_CHECK, unsafe extern "C" fn(Env) -> u8)(self.env) != 0 {
                jfn!(self, EXCEPTION_CLEAR, unsafe extern "C" fn(Env))(self.env);
                state::log(&format!("jni: {what}: a Java exception"));
                return true;
            }
            false
        }
    }
}

/// A frame of JNI local references: an attached native thread never returns to Java, so what a call makes (strings, classes, arrays) stays until the frame
/// is popped; without one, a call every second runs into the 512 references a thread may hold.
struct Frame<'a>(&'a Jni);

impl<'a> Frame<'a> {
    fn new(j: &'a Jni) -> Frame<'a> {
        unsafe { jfn!(j, PUSH_LOCAL_FRAME, unsafe extern "C" fn(Env, i32) -> i32)(j.env, 64) };
        Frame(j)
    }
}

impl Drop for Frame<'_> {
    fn drop(&mut self) {
        unsafe { jfn!(self.0, POP_LOCAL_FRAME, unsafe extern "C" fn(Env, Obj) -> Obj)(self.0.env, std::ptr::null_mut()) };
    }
}

thread_local! {
    /// The JNI environment and the activity of the worker thread (attached to the JVM): what the battery is read with.
    static JENV: std::cell::Cell<(Env, Obj)> = const { std::cell::Cell::new((std::ptr::null_mut(), std::ptr::null_mut())) };
}

/// The battery as `[level %, status, temperature in tenths of a degree, plugged]` (BatteryManager's codes), from the sticky broadcast: no receiver needed.
/// Only on the worker thread (the one attached).
pub fn battery() -> Option<[i32; 4]> {
    let (env, activity) = JENV.with(|c| c.get());
    if env.is_null() || activity.is_null() {
        return None;
    }
    let j = Jni { env, activity };
    let _f = Frame::new(&j);
    unsafe {
        let fc = j.find_class(c"android/content/IntentFilter");
        let init = j.method(fc, c"<init>", c"(Ljava/lang/String;)V");
        let filter = jfn!(j, NEW_OBJECT, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, fc, init, j.string(c"android.intent.action.BATTERY_CHANGED"));
        let reg = j.method(j.class_of(j.activity), c"registerReceiver", c"(Landroid/content/BroadcastReceiver;Landroid/content/IntentFilter;)Landroid/content/Intent;");
        let intent = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, j.activity, reg, std::ptr::null_mut::<c_void>(), filter);
        if j.failed("registerReceiver") || intent.is_null() {
            return None;
        }
        let get = j.method(j.class_of(intent), c"getIntExtra", c"(Ljava/lang/String;I)I");
        let ex = |k: &CStr| jfn!(j, CALL_INT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> i32)(j.env, intent, get, j.string(k), -1i32);
        let (level, scale) = (ex(c"level"), ex(c"scale"));
        if j.failed("getIntExtra") || level < 0 || scale <= 0 {
            return None;
        }
        Some([level * 100 / scale, ex(c"status"), ex(c"temperature"), ex(c"plugged")])
    }
}

/// The flash of a camera, on or off (CameraManager.setTorchMode through JNI: the NDK has no torch API, and the system asks for no permission for it). Only on the worker
/// thread. Err: what went wrong (no such camera, no flash, the camera busy).
pub fn torch(camera: &str, on: bool) -> Result<(), String> {
    let (env, activity) = JENV.with(|c| c.get());
    if env.is_null() || activity.is_null() {
        return Err("no JNI here".into());
    }
    let j = Jni { env, activity };
    let _f = Frame::new(&j);
    let id = std::ffi::CString::new(camera).map_err(|_| "bad camera id".to_string())?;
    unsafe {
        let get = j.method(j.class_of(j.activity), c"getSystemService", c"(Ljava/lang/String;)Ljava/lang/Object;");
        let mgr = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, j.activity, get, j.string(c"camera"));
        if mgr.is_null() {
            return Err("no camera service".into());
        }
        let set = j.method(j.class_of(mgr), c"setTorchMode", c"(Ljava/lang/String;Z)V");
        jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, mgr, set, j.string(&id), on as i32);
        if j.failed("setTorchMode") {
            return Err("that camera has no flash, or it is busy".into());
        }
    }
    Ok(())
}

/// The camera permission: true if granted. If not and `ask`, the system's dialog is raised (Activity.requestPermissions: the answer comes as a callback this app does not have,
/// so the caller says "allow it, then ask again"). Only on the worker thread.
pub fn camera_permission(ask: bool) -> bool {
    let (env, activity) = JENV.with(|c| c.get());
    if env.is_null() || activity.is_null() {
        return false;
    }
    let j = Jni { env, activity };
    let _f = Frame::new(&j);
    unsafe {
        let check = j.method(j.class_of(j.activity), c"checkSelfPermission", c"(Ljava/lang/String;)I");
        let granted = jfn!(j, CALL_INT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> i32)(j.env, j.activity, check, j.string(c"android.permission.CAMERA")) == 0;
        if j.failed("checkSelfPermission") || granted || !ask {
            return granted;
        }
        let sc = j.find_class(c"java/lang/String");
        let arr = jfn!(j, NEW_OBJECT_ARRAY, unsafe extern "C" fn(Env, i32, Obj, Obj) -> Obj)(j.env, 1, sc, std::ptr::null_mut());
        jfn!(j, SET_OBJECT_ARRAY_ELEMENT, unsafe extern "C" fn(Env, Obj, i32, Obj))(j.env, arr, 0, j.string(c"android.permission.CAMERA"));
        let req = j.method(j.class_of(j.activity), c"requestPermissions", c"([Ljava/lang/String;I)V");
        jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, j.activity, req, arr, 7i32);
        j.failed("requestPermissions");
        false
    }
}

static LAST_BATTERY: std::sync::Mutex<[i32; 4]> = std::sync::Mutex::new([-1; 4]);

/// `b LEVEL STATUS TEMP PLUGGED` to the Dell when it changed (or `force`d).
pub fn battery_event(force: bool) {
    if let Some(b) = battery() {
        let mut last = LAST_BATTERY.lock().unwrap();
        if force || *last != b {
            *last = b;
            net::send_event(state::get(), &format!("b {} {} {} {}", b[0], b[1], b[2], b[3]));
        }
    }
}

/// The first accessory the Dell attached, or null.
unsafe fn accessory(j: &Jni, usb: Obj) -> Obj {
    unsafe {
        let m = j.method(j.class_of(usb), c"getAccessoryList", c"()[Landroid/hardware/usb/UsbAccessory;");
        let list = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, usb, m);
        if j.failed("getAccessoryList") || list.is_null() {
            return std::ptr::null_mut();
        }
        if jfn!(j, GET_ARRAY_LENGTH, unsafe extern "C" fn(Env, Obj) -> i32)(j.env, list) < 1 {
            return std::ptr::null_mut();
        }
        jfn!(j, GET_OBJECT_ARRAY_ELEMENT, unsafe extern "C" fn(Env, Obj, i32) -> Obj)(j.env, list, 0)
    }
}

unsafe fn has_permission(j: &Jni, usb: Obj, acc: Obj) -> bool {
    unsafe {
        let m = j.method(j.class_of(usb), c"hasPermission", c"(Landroid/hardware/usb/UsbAccessory;)Z");
        let r = jfn!(j, CALL_BOOLEAN_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> u8)(j.env, usb, m, acc);
        !j.failed("hasPermission") && r != 0
    }
}

/// The system's dialog "let this app use the accessory?": answered by the user once. The answer comes as a broadcast this app does not listen to;
/// the worker asks hasPermission again instead.
unsafe fn request_permission(j: &Jni, usb: Obj, acc: Obj) {
    unsafe {
        let intent_cls = j.find_class(c"android/content/Intent");
        let init = j.method(intent_cls, c"<init>", c"(Ljava/lang/String;)V");
        let action = j.string(PERMISSION_ACTION);
        let intent = jfn!(j, NEW_OBJECT, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, intent_cls, init, action);
        // targetSdk 34 wants an explicit intent for a mutable PendingIntent
        let m = j.method(intent_cls, c"setPackage", c"(Ljava/lang/String;)Landroid/content/Intent;");
        jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, intent, m, j.string(PKG));
        let pi_cls = j.find_class(c"android/app/PendingIntent");
        let get = jfn!(j, GET_STATIC_METHOD_ID, unsafe extern "C" fn(Env, Obj, *const c_char, *const c_char) -> Obj)(
            j.env,
            pi_cls,
            c"getBroadcast".as_ptr(),
            c"(Landroid/content/Context;ILandroid/content/Intent;I)Landroid/app/PendingIntent;".as_ptr(),
        );
        let pi = jfn!(j, CALL_STATIC_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, pi_cls, get, j.activity, 0i32, intent, FLAG_MUTABLE);
        if j.failed("PendingIntent.getBroadcast") {
            return;
        }
        let m = j.method(j.class_of(usb), c"requestPermission", c"(Landroid/hardware/usb/UsbAccessory;Landroid/app/PendingIntent;)V");
        jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, usb, m, acc, pi);
        j.failed("requestPermission");
    }
}

/// openAccessory(), then ParcelFileDescriptor.detachFd(): the fd is ours to close.
unsafe fn open_fd(j: &Jni, usb: Obj, acc: Obj) -> c_int {
    unsafe {
        let m = j.method(j.class_of(usb), c"openAccessory", c"(Landroid/hardware/usb/UsbAccessory;)Landroid/os/ParcelFileDescriptor;");
        let pfd = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, usb, m, acc);
        if j.failed("openAccessory") || pfd.is_null() {
            return -1;
        }
        let m = j.method(j.class_of(pfd), c"detachFd", c"()I");
        let fd = jfn!(j, CALL_INT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> i32)(j.env, pfd, m);
        if j.failed("detachFd") { -1 } else { fd }
    }
}

// ---- the stream ----

/// What goes out to the Dell. Nothing that calls this may ever wait for the USB: the touches are written on the thread that takes the system's input,
/// and Android kills an app whose input thread stays still for 10 s (a Dell that stopped reading made a write block for ever). So a frame goes into a
/// short queue, dropped when it is full, and a writer thread of its own does the writing, on a copy of the fd (a blocked write must never end up on
/// another accessory's descriptor of the same number).
struct Out {
    tx: SyncSender<Vec<u8>>,
}

impl Out {
    fn new(fd: c_int) -> Arc<Out> {
        let (tx, rx) = sync_channel::<Vec<u8>>(64);
        let wfd = unsafe { dup(fd) };
        let _ = std::thread::Builder::new().name("scr-aoa-out".into()).spawn(move || {
            while let Ok(m) = rx.recv() {
                let mut off = 0;
                while off < m.len() {
                    let w = unsafe { write(wfd, m.as_ptr().add(off).cast(), m.len() - off) };
                    if w <= 0 {
                        unsafe { close(wfd) };
                        return;
                    }
                    off += w as usize;
                }
            }
            unsafe { close(wfd) };
        });
        Arc::new(Out { tx })
    }

    fn frame(&self, ch: u8, payload: &[u8]) -> bool {
        let mut m = Vec::with_capacity(5 + payload.len());
        m.push(ch);
        m.extend_from_slice(&(payload.len() as u32).to_be_bytes());
        m.extend_from_slice(payload);
        let _ = self.tx.try_send(m);   // full: the Dell is not reading, and what is lost is a touch or an answer it no longer waits for
        true
    }
}

static CUR_OUT: Mutex<Option<Arc<Out>>> = Mutex::new(None);

/// A frame on a channel other than the control one (the camera's video, channel 2), if there is a session; dropped when the Dell is not reading.
pub fn send_frame(ch: u8, payload: &[u8]) {
    if let Some(o) = CUR_OUT.lock().unwrap().as_ref() {
        o.frame(ch, payload);
    }
}

/// What the touches go through: channel 0 frames.
struct Ch0(Arc<Out>);

impl Write for Ch0 {
    fn write(&mut self, b: &[u8]) -> std::io::Result<usize> {
        if self.0.frame(0, b) { Ok(b.len()) } else { Err(std::io::ErrorKind::BrokenPipe.into()) }
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

/// `alive`: is the accessory still plugged in (asked every second: a cable pulled out leaves a stream that never says so)
fn serve(sh: &'static Shared, fd: c_int, alive: &dyn Fn() -> bool) {
    let out = Out::new(fd);
    let (tx, rx) = sync_channel::<Vec<u8>>(8);
    // the decoder: it waits for the first picture, then lives as long as this stream
    let dec = std::thread::Builder::new().name("scr-decode".into()).spawn(move || {
        crate::decoder::run_with(sh, move |buf: &mut [u8]| {
            let m = rx.recv().ok()?;
            let n = m.len().min(buf.len());
            buf[..n].copy_from_slice(&m[..n]);
            Some(n)
        });
    });
    let mut acc: Vec<u8> = Vec::with_capacity(1 << 20);
    let mut rb = vec![0u8; 1 << 18];
    let mut lines: Vec<u8> = Vec::new();
    *sh.out.lock().unwrap() = Some(Box::new(Ch0(out.clone())) as Box<dyn Write + Send>);
    *CUR_OUT.lock().unwrap() = Some(out.clone());
    let mut last_battery = std::time::Instant::now();
    'stream: loop {
        let mut pf = PollFd { fd, events: 1, revents: 0 };
        let ready = unsafe { poll(&mut pf, 1, 1000) };
        if ready == 0 {
            if !alive() {
                state::log("accessory: unplugged");
                break;
            }
            if sh.battery_on.load(std::sync::atomic::Ordering::Relaxed) && last_battery.elapsed() >= std::time::Duration::from_secs(20) {
                last_battery = std::time::Instant::now();
                battery_event(false);
            }
            continue;
        }
        if ready < 0 || pf.revents & 0x18 != 0 && pf.revents & 1 == 0 {
            break; // an error or a hang up with nothing left to read
        }
        let n = unsafe { read(fd, rb.as_mut_ptr().cast(), rb.len()) };
        if n <= 0 {
            break;
        }
        acc.extend_from_slice(&rb[..n as usize]);
        let mut pos = 0;
        while acc.len() - pos >= 5 {
            let len = u32::from_be_bytes([acc[pos + 1], acc[pos + 2], acc[pos + 3], acc[pos + 4]]) as usize;
            if len > 8 << 20 {
                state::log("accessory: a frame too long, the stream is lost");
                break 'stream;
            }
            if acc.len() - pos < 5 + len {
                break;
            }
            let ch = acc[pos];
            let payload = &acc[pos + 5..pos + 5 + len];
            match ch {
                0 => {
                    lines.extend_from_slice(payload);
                    while let Some(nl) = lines.iter().position(|&b| b == b'\n') {
                        let line = String::from_utf8_lossy(&lines[..nl]).trim().to_string();
                        lines.drain(..=nl);
                        let (reply, quit) = crate::net::handle_line(sh, &line);
                        if quit {
                            break 'stream;
                        }
                        if !reply.is_empty() && !out.frame(0, reply.as_bytes()) {
                            break 'stream;
                        }
                    }
                }
                1 if len > 4 => {
                    // the picture: the TCP message without nothing cut but its length; behind is behind, the next key frame repairs it
                    let _ = tx.try_send(payload[4..].to_vec());
                }
                _ => {}
            }
            pos += 5 + len;
        }
        acc.drain(..pos);
    }
    *sh.out.lock().unwrap() = None;
    *CUR_OUT.lock().unwrap() = None;
    net::session_over(sh);
    drop(tx);
    if let Ok(d) = dec {
        let _ = d.join();
    }
}

struct Ctx(*mut ANativeActivity);
unsafe impl Send for Ctx {}

fn worker(c: Ctx) {
    let sh = state::get();
    unsafe {
        let a = c.0;
        let vm = (*a).vm as *mut *const *const c_void;
        let mut envp: *mut c_void = std::ptr::null_mut();
        let attach: unsafe extern "C" fn(*mut *const *const c_void, *mut *mut c_void, *mut c_void) -> i32 = std::mem::transmute(*(*vm).add(4));
        if attach(vm, &mut envp, std::ptr::null_mut()) != 0 {
            state::log("accessory: could not attach the worker to the JVM");
            return;
        }
        let j = Jni { env: envp as Env, activity: (*a).clazz };
        JENV.with(|c| c.set((j.env, j.activity)));
        let get_service = j.method(j.class_of(j.activity), c"getSystemService", c"(Ljava/lang/String;)Ljava/lang/Object;");
        let usb = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, j.activity, get_service, j.string(c"usb"));
        if usb.is_null() {
            state::log("accessory: no UsbManager");
            return;
        }
        state::log("accessory: waiting for the Dell");
        let mut asked = false;
        loop {
            let _frame = Frame::new(&j);   // popped at the end of each turn, `continue` included
            let acc = accessory(&j, usb);
            if acc.is_null() {
                asked = false;
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
            if !has_permission(&j, usb, acc) {
                if !asked {
                    state::log("accessory: asking the user's permission");
                    request_permission(&j, usb, acc);
                    asked = true;
                }
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
            let fd = open_fd(&j, usb, acc);
            if fd < 0 {
                std::thread::sleep(std::time::Duration::from_millis(1000));
                continue;
            }
            state::log(&format!("accessory: open, fd {fd}"));
            serve(sh, fd, &|| {
                let _f = Frame::new(&j);
                !accessory(&j, usb).is_null()
            });
            close(fd);
            state::log("accessory: closed");
            asked = false;
        }
    }
}

pub fn spawn(a: *mut ANativeActivity) {
    let c = Ctx(a);
    let _ = std::thread::Builder::new().name("scr-aoa".into()).spawn(move || worker(c));
}
