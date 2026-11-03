//! The phone's side of devtools/usb-aoa/aoa-test, in Rust and the NDK only: a NativeActivity whose one worker thread waits for the Dell's accessory, asks the
//! user once for the permission, opens it and answers. The NDK has no C API for accessories, so the few calls of UsbManager go through JNI by hand (the
//! function table's indices are those of jni.h); no Java code, no crates.
//!
//! Packets from the Dell: 'E...' is echoed at once (latency); 'T' + 4 bytes big endian (seconds) makes the phone write 64 KB chunks for that long (phone to
//! host throughput); anything else is counted (host to phone throughput). Results go to logcat, tag aoa-test: `adb logcat -s aoa-test`.
#![allow(non_camel_case_types, non_snake_case)]
use std::ffi::{CStr, c_char, c_int, c_void};
use std::sync::Once;

type Env = *mut *const *const c_void;
type Obj = *mut c_void;

#[repr(C)]
pub struct ANativeActivity {
    callbacks: *mut Callbacks,
    vm: *mut *const *const c_void,
    env: *mut c_void,
    clazz: *mut c_void,
    internalDataPath: *const c_char,
    externalDataPath: *const c_char,
    sdkVersion: i32,
    instance: *mut c_void,
    assetManager: *mut c_void,
    obbPath: *const c_char,
}

#[repr(C)]
struct Callbacks {
    onStart: *const c_void,
    onResume: *const c_void,
    onSaveInstanceState: *const c_void,
    onPause: *const c_void,
    onStop: *const c_void,
    onDestroy: *const c_void,
    onWindowFocusChanged: *const c_void,
    onNativeWindowCreated: *const c_void,
    onNativeWindowResized: *const c_void,
    onNativeWindowRedrawNeeded: *const c_void,
    onNativeWindowDestroyed: *const c_void,
    onInputQueueCreated: *const c_void,
    onInputQueueDestroyed: *const c_void,
    onContentRectChanged: *const c_void,
    onConfigurationChanged: *const c_void,
    onLowMemory: *const c_void,
}

#[link(name = "log")]
unsafe extern "C" {
    fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}
#[link(name = "android")]
unsafe extern "C" {
    fn ANativeActivity_setWindowFlags(a: *mut ANativeActivity, add: u32, remove: u32);
}
unsafe extern "C" {
    fn read(fd: c_int, buf: *mut c_void, n: usize) -> isize;
    fn write(fd: c_int, buf: *const c_void, n: usize) -> isize;
    fn close(fd: c_int) -> c_int;
    fn clock_gettime(clk: i32, ts: *mut [i64; 2]) -> i32;
}

fn log(msg: &str) {
    let c = std::ffi::CString::new(msg.replace('\0', " ")).unwrap();
    unsafe { __android_log_write(4, c"aoa-test".as_ptr(), c.as_ptr()) };
}

fn now_ns() -> i64 {
    let mut t = [0i64; 2];
    unsafe { clock_gettime(1, &mut t) };
    t[0] * 1_000_000_000 + t[1]
}

// ---- JNI: the calls of UsbManager, by hand ----

const FIND_CLASS: usize = 6;
const EXCEPTION_CLEAR: usize = 17;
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
const GET_OBJECT_ARRAY_ELEMENT: usize = 173;
const EXCEPTION_CHECK: usize = 228;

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
                log(&format!("jni: {what}: a Java exception"));
                return true;
            }
            false
        }
    }
}

const PKG: &CStr = c"org.carbonian.aoatest";
const FLAG_MUTABLE: i32 = 0x0200_0000;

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

/// The system's dialog "let this app use the accessory?": answered by the user once (they can tick "always"). The answer comes as a broadcast this app
/// does not listen to; the worker asks hasPermission again instead.
unsafe fn request_permission(j: &Jni, usb: Obj, acc: Obj) {
    unsafe {
        let intent_cls = j.find_class(c"android/content/Intent");
        let init = j.method(intent_cls, c"<init>", c"(Ljava/lang/String;)V");
        let action = j.string(c"org.carbonian.aoatest.PERMISSION");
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

// ---- the worker ----

struct Ctx(*mut ANativeActivity);
unsafe impl Send for Ctx {}

fn worker(c: Ctx) {
    unsafe {
        let a = c.0;
        let vm = (*a).vm;
        let mut envp: *mut c_void = std::ptr::null_mut();
        let attach: unsafe extern "C" fn(*mut *const *const c_void, *mut *mut c_void, *mut c_void) -> i32 = std::mem::transmute(*(*vm).add(4));
        if attach(vm, &mut envp, std::ptr::null_mut()) != 0 {
            log("could not attach the worker to the JVM");
            return;
        }
        let j = Jni { env: envp as Env, activity: (*a).clazz };
        let get_service = j.method(j.class_of(j.activity), c"getSystemService", c"(Ljava/lang/String;)Ljava/lang/Object;");
        let usb = jfn!(j, CALL_OBJECT_METHOD, unsafe extern "C" fn(Env, Obj, Obj, ...) -> Obj)(j.env, j.activity, get_service, j.string(c"usb"));
        if usb.is_null() {
            log("no UsbManager");
            return;
        }
        log("waiting for the Dell's accessory (run aoa-test on it)");
        let mut asked = false;
        loop {
            let acc = accessory(&j, usb);
            if acc.is_null() {
                asked = false;
                std::thread::sleep(std::time::Duration::from_millis(500));
                continue;
            }
            if !has_permission(&j, usb, acc) {
                if !asked {
                    log("asking the user's permission");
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
            log(&format!("accessory open, fd {fd}"));
            serve(fd);
            close(fd);
            log("accessory closed");
            asked = false;
        }
    }
}

fn serve(fd: c_int) {
    let mut buf = vec![0u8; 262_144];
    let (mut bytes, mut t0, mut reads) = (0u64, now_ns(), 0u64);
    loop {
        let n = unsafe { read(fd, buf.as_mut_ptr().cast(), buf.len()) };
        if n <= 0 {
            return;
        }
        let n = n as usize;
        if buf[0] == b'E' {
            if unsafe { write(fd, buf.as_ptr().cast(), n) } < 0 {
                return;
            }
            continue;
        }
        if buf[0] == b'T' && n == 5 {
            let secs = u32::from_be_bytes([buf[1], buf[2], buf[3], buf[4]]);
            let wfd = fd;
            std::thread::spawn(move || send(wfd, secs));
            continue;
        }
        bytes += n as u64;
        reads += 1;
        let now = now_ns();
        if now - t0 > 1_000_000_000 {
            log(&format!("host to phone: {:.1} MB/s ({} bytes per read)", bytes as f64 / ((now - t0) as f64 / 1e3), bytes / reads.max(1)));
            t0 = now;
            bytes = 0;
            reads = 0;
        }
    }
}

fn send(fd: c_int, secs: u32) {
    let chunk = vec![0u8; 65_536];
    let (t0, mut bytes) = (now_ns(), 0u64);
    while now_ns() - t0 < secs as i64 * 1_000_000_000 {
        if unsafe { write(fd, chunk.as_ptr().cast(), chunk.len()) } < 0 {
            log("send: write failed");
            break;
        }
        bytes += chunk.len() as u64;
    }
    let dt = (now_ns() - t0) as f64 / 1e9;
    log(&format!("phone to host: {:.1} MB/s ({} MB in {:.1} s)", bytes as f64 / dt / 1e6, bytes >> 20, dt));
}

static START: Once = Once::new();

#[unsafe(no_mangle)]
pub unsafe extern "C" fn ANativeActivity_onCreate(a: *mut ANativeActivity, _saved: *mut c_void, _size: usize) {
    unsafe {
        ANativeActivity_setWindowFlags(a, 0x80, 0); // keep the screen on while it is tested
        let ctx = Ctx(a);
        START.call_once(move || {
            let _ = std::thread::Builder::new().name("aoa".into()).spawn(move || worker(ctx));
        });
    }
}
