//! The NDK's C API, declared by hand: what this app uses and nothing else (no bindgen, no crates).
#![allow(non_camel_case_types, non_snake_case, dead_code)]
use std::os::raw::{c_char, c_int, c_void};

pub enum ANativeWindow {}
pub enum ALooper {}
pub enum ASensorManager {}
pub enum ASensor {}
pub enum ASensorEventQueue {}
pub enum AMediaCodec {}
pub enum AMediaFormat {}
pub enum AImageReader {}
pub enum AImage {}
pub enum AHardwareBuffer {}
pub enum AInputQueue {}
pub enum AInputEvent {}

#[repr(C)]
pub struct ANativeActivity {
    pub callbacks: *mut ANativeActivityCallbacks,
    pub vm: *mut c_void,
    pub env: *mut c_void,
    pub clazz: *mut c_void,
    pub internalDataPath: *const c_char,
    pub externalDataPath: *const c_char,
    pub sdkVersion: i32,
    pub instance: *mut c_void,
    pub assetManager: *mut c_void,
    pub obbPath: *const c_char,
}

type Cb = Option<unsafe extern "C" fn(*mut ANativeActivity)>;
type CbWin = Option<unsafe extern "C" fn(*mut ANativeActivity, *mut ANativeWindow)>;

#[repr(C)]
pub struct ANativeActivityCallbacks {
    pub onStart: Cb,
    pub onResume: Cb,
    pub onSaveInstanceState: Option<unsafe extern "C" fn(*mut ANativeActivity, *mut usize) -> *mut c_void>,
    pub onPause: Cb,
    pub onStop: Cb,
    pub onDestroy: Cb,
    pub onWindowFocusChanged: Option<unsafe extern "C" fn(*mut ANativeActivity, c_int)>,
    pub onNativeWindowCreated: CbWin,
    pub onNativeWindowResized: CbWin,
    pub onNativeWindowRedrawNeeded: CbWin,
    pub onNativeWindowDestroyed: CbWin,
    pub onInputQueueCreated: Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    pub onInputQueueDestroyed: Option<unsafe extern "C" fn(*mut ANativeActivity, *mut AInputQueue)>,
    pub onContentRectChanged: Option<unsafe extern "C" fn(*mut ANativeActivity, *const c_void)>,
    pub onConfigurationChanged: Cb,
    pub onLowMemory: Cb,
}

pub const AWINDOW_FLAG_KEEP_SCREEN_ON: u32 = 0x80;
pub const AWINDOW_FLAG_FULLSCREEN: u32 = 0x400;

#[repr(C)]
pub struct ASensorEvent {
    pub version: i32,
    pub sensor: i32,
    pub type_: i32,
    pub reserved0: i32,
    pub timestamp: i64,
    pub data: [f32; 16],
    pub flags: u32,
    pub reserved1: [i32; 3],
}
pub const ASENSOR_TYPE_GYROSCOPE: i32 = 4;
pub const ASENSOR_TYPE_GAME_ROTATION_VECTOR: i32 = 15;

#[repr(C)]
pub struct AMediaCodecBufferInfo {
    pub offset: i32,
    pub size: i32,
    pub presentationTimeUs: i64,
    pub flags: u32,
}

pub const AIMAGE_FORMAT_PRIVATE: i32 = 0x22;
pub const AHARDWAREBUFFER_USAGE_GPU_SAMPLED_IMAGE: u64 = 1 << 8;
pub const AMEDIA_OK: i32 = 0;
pub const AINPUT_EVENT_TYPE_KEY: i32 = 1;
pub const AINPUT_EVENT_TYPE_MOTION: i32 = 2;

unsafe extern "C" {
    pub fn __system_property_get(name: *const c_char, value: *mut c_char) -> c_int;
}

#[repr(C)]
pub struct Timespec {
    pub tv_sec: i64,
    pub tv_nsec: i64,
}
pub const CLOCK_BOOTTIME: i32 = 7;
pub const CLOCK_MONOTONIC: i32 = 1;

unsafe extern "C" {
    pub fn clock_gettime(clk: i32, ts: *mut Timespec) -> i32;
}

/// The sensors' clock (and the display timestamps'): nanoseconds since boot, suspend included.
pub fn boottime_ns() -> i64 {
    let mut t = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { clock_gettime(CLOCK_BOOTTIME, &mut t) };
    t.tv_sec * 1_000_000_000 + t.tv_nsec
}

#[link(name = "android")]
unsafe extern "C" {
    pub fn ANativeActivity_setWindowFlags(a: *mut ANativeActivity, add: u32, remove: u32);
    pub fn AInputQueue_attachLooper(q: *mut AInputQueue, l: *mut ALooper, ident: c_int, cb: *const c_void, data: *mut c_void);
    pub fn AInputQueue_detachLooper(q: *mut AInputQueue);
    pub fn AInputQueue_getEvent(q: *mut AInputQueue, ev: *mut *mut AInputEvent) -> i32;
    pub fn AInputQueue_preDispatchEvent(q: *mut AInputQueue, ev: *mut AInputEvent) -> i32;
    pub fn AInputQueue_finishEvent(q: *mut AInputQueue, ev: *mut AInputEvent, handled: c_int);
    pub fn ALooper_prepare(opts: c_int) -> *mut ALooper;
    pub fn ALooper_pollOnce(timeout: c_int, fd: *mut c_int, events: *mut c_int, data: *mut *mut c_void) -> c_int;
    pub fn AInputEvent_getType(e: *const AInputEvent) -> i32;
    pub fn AKeyEvent_getKeyCode(e: *const AInputEvent) -> i32;
    pub fn AKeyEvent_getAction(e: *const AInputEvent) -> i32;
    pub fn AMotionEvent_getAction(e: *const AInputEvent) -> i32;
    pub fn AMotionEvent_getPointerCount(e: *const AInputEvent) -> usize;
    pub fn AMotionEvent_getPointerId(e: *const AInputEvent, idx: usize) -> i32;
    pub fn AMotionEvent_getX(e: *const AInputEvent, idx: usize) -> f32;
    pub fn AMotionEvent_getY(e: *const AInputEvent, idx: usize) -> f32;
    pub fn ASensorManager_getInstance() -> *mut ASensorManager;
    pub fn ASensorManager_getDefaultSensor(m: *mut ASensorManager, t: c_int) -> *const ASensor;
    pub fn ASensorManager_createEventQueue(m: *mut ASensorManager, l: *mut ALooper, ident: c_int, cb: *const c_void, data: *mut c_void) -> *mut ASensorEventQueue;
    pub fn ASensorEventQueue_enableSensor(q: *mut ASensorEventQueue, s: *const ASensor) -> c_int;
    pub fn ASensorEventQueue_setEventRate(q: *mut ASensorEventQueue, s: *const ASensor, usec: i32) -> c_int;
    pub fn ASensorEventQueue_getEvents(q: *mut ASensorEventQueue, ev: *mut ASensorEvent, count: usize) -> isize;
}

#[link(name = "nativewindow")]
unsafe extern "C" {
    pub fn ANativeWindow_getWidth(w: *mut ANativeWindow) -> i32;
    pub fn ANativeWindow_getHeight(w: *mut ANativeWindow) -> i32;
    pub fn ANativeWindow_setFrameRate(w: *mut ANativeWindow, rate: f32, compat: i8) -> i32;
    pub fn AHardwareBuffer_release(b: *mut AHardwareBuffer);
}

#[link(name = "log")]
unsafe extern "C" {
    pub fn __android_log_write(prio: c_int, tag: *const c_char, text: *const c_char) -> c_int;
}

#[link(name = "mediandk")]
unsafe extern "C" {
    pub fn AMediaCodec_createDecoderByType(mime: *const c_char) -> *mut AMediaCodec;
    pub fn AMediaCodec_configure(c: *mut AMediaCodec, f: *const AMediaFormat, surface: *mut ANativeWindow, crypto: *mut c_void, flags: u32) -> i32;
    pub fn AMediaCodec_start(c: *mut AMediaCodec) -> i32;
    pub fn AMediaCodec_stop(c: *mut AMediaCodec) -> i32;
    pub fn AMediaCodec_delete(c: *mut AMediaCodec) -> i32;
    pub fn AMediaCodec_dequeueInputBuffer(c: *mut AMediaCodec, timeout_us: i64) -> isize;
    pub fn AMediaCodec_getInputBuffer(c: *mut AMediaCodec, idx: usize, size: *mut usize) -> *mut u8;
    pub fn AMediaCodec_queueInputBuffer(c: *mut AMediaCodec, idx: usize, offset: i64, size: usize, time: u64, flags: u32) -> i32;
    pub fn AMediaCodec_dequeueOutputBuffer(c: *mut AMediaCodec, info: *mut AMediaCodecBufferInfo, timeout_us: i64) -> isize;
    pub fn AMediaCodec_releaseOutputBuffer(c: *mut AMediaCodec, idx: usize, render: bool) -> i32;
    pub fn AMediaFormat_new() -> *mut AMediaFormat;
    pub fn AMediaFormat_delete(f: *mut AMediaFormat) -> i32;
    pub fn AMediaFormat_setString(f: *mut AMediaFormat, name: *const c_char, value: *const c_char);
    pub fn AMediaFormat_setInt32(f: *mut AMediaFormat, name: *const c_char, value: i32);
    pub fn AImageReader_newWithUsage(w: i32, h: i32, format: i32, usage: u64, max_images: i32, out: *mut *mut AImageReader) -> i32;
    pub fn AImageReader_getWindow(r: *mut AImageReader, out: *mut *mut ANativeWindow) -> i32;
    pub fn AImageReader_acquireLatestImage(r: *mut AImageReader, out: *mut *mut AImage) -> i32;
    pub fn AImage_getHardwareBuffer(i: *mut AImage, out: *mut *mut AHardwareBuffer) -> i32;
    pub fn AImage_getTimestamp(i: *mut AImage, out: *mut i64) -> i32;
    pub fn AImage_delete(i: *mut AImage);
}

pub type EGLDisplay = *mut c_void;
pub type EGLSurface = *mut c_void;
pub type EGLContext = *mut c_void;
pub type EGLConfig = *mut c_void;
pub type EGLImageKHR = *mut c_void;
pub type EGLClientBuffer = *mut c_void;

#[link(name = "EGL")]
unsafe extern "C" {
    pub fn eglGetDisplay(d: *mut c_void) -> EGLDisplay;
    pub fn eglInitialize(d: EGLDisplay, major: *mut i32, minor: *mut i32) -> u32;
    pub fn eglChooseConfig(d: EGLDisplay, attrs: *const i32, configs: *mut EGLConfig, size: i32, num: *mut i32) -> u32;
    pub fn eglCreateContext(d: EGLDisplay, c: EGLConfig, share: EGLContext, attrs: *const i32) -> EGLContext;
    pub fn eglCreateWindowSurface(d: EGLDisplay, c: EGLConfig, w: *mut ANativeWindow, attrs: *const i32) -> EGLSurface;
    pub fn eglMakeCurrent(d: EGLDisplay, draw: EGLSurface, read: EGLSurface, ctx: EGLContext) -> u32;
    pub fn eglSwapBuffers(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglSwapInterval(d: EGLDisplay, n: i32) -> u32;
    pub fn eglSurfaceAttrib(d: EGLDisplay, s: EGLSurface, attr: i32, value: i32) -> u32;
    pub fn eglDestroySurface(d: EGLDisplay, s: EGLSurface) -> u32;
    pub fn eglDestroyContext(d: EGLDisplay, c: EGLContext) -> u32;
    pub fn eglGetProcAddress(name: *const c_char) -> *const c_void;
}

pub const EGL_NONE: i32 = 0x3038;
pub const EGL_TIMESTAMPS_ANDROID: i32 = 0x3430;
pub const EGL_DISPLAY_PRESENT_TIME_ANDROID: i32 = 0x343A;
pub const EGL_NATIVE_BUFFER_ANDROID: u32 = 0x3140;
pub const EGL_IMAGE_PRESERVED_KHR: i32 = 0x30D2;

#[link(name = "GLESv2")]
unsafe extern "C" {
    pub fn glCreateShader(t: u32) -> u32;
    pub fn glShaderSource(s: u32, n: i32, src: *const *const c_char, len: *const i32);
    pub fn glCompileShader(s: u32);
    pub fn glGetShaderiv(s: u32, p: u32, out: *mut i32);
    pub fn glGetShaderInfoLog(s: u32, max: i32, len: *mut i32, log: *mut c_char);
    pub fn glCreateProgram() -> u32;
    pub fn glAttachShader(p: u32, s: u32);
    pub fn glBindAttribLocation(p: u32, i: u32, name: *const c_char);
    pub fn glLinkProgram(p: u32);
    pub fn glUseProgram(p: u32);
    pub fn glGetUniformLocation(p: u32, name: *const c_char) -> i32;
    pub fn glUniform1i(l: i32, v: i32);
    pub fn glUniform1f(l: i32, v: f32);
    pub fn glUniform2f(l: i32, a: f32, b: f32);
    pub fn glUniform4f(l: i32, a: f32, b: f32, c: f32, d: f32);
    pub fn glUniformMatrix3fv(l: i32, n: i32, transpose: u8, v: *const f32);
    pub fn glGenTextures(n: i32, out: *mut u32);
    pub fn glBindTexture(t: u32, tex: u32);
    pub fn glActiveTexture(t: u32);
    pub fn glTexParameteri(t: u32, p: u32, v: i32);
    pub fn glEnableVertexAttribArray(i: u32);
    pub fn glVertexAttribPointer(i: u32, size: i32, t: u32, norm: u8, stride: i32, ptr: *const c_void);
    pub fn glDrawArrays(mode: u32, first: i32, count: i32);
    pub fn glViewport(x: i32, y: i32, w: i32, h: i32);
    pub fn glClearColor(r: f32, g: f32, b: f32, a: f32);
    pub fn glClear(mask: u32);
}

pub const GL_VERTEX_SHADER: u32 = 0x8B31;
pub const GL_FRAGMENT_SHADER: u32 = 0x8B30;
pub const GL_COMPILE_STATUS: u32 = 0x8B81;
pub const GL_TEXTURE_EXTERNAL_OES: u32 = 0x8D65;
pub const GL_TEXTURE0: u32 = 0x84C0;
pub const GL_TEXTURE_MIN_FILTER: u32 = 0x2801;
pub const GL_TEXTURE_MAG_FILTER: u32 = 0x2800;
pub const GL_TEXTURE_WRAP_S: u32 = 0x2802;
pub const GL_TEXTURE_WRAP_T: u32 = 0x2803;
pub const GL_LINEAR: i32 = 0x2601;
pub const GL_CLAMP_TO_EDGE: i32 = 0x812F;
pub const GL_FLOAT: u32 = 0x1406;
pub const GL_TRIANGLE_STRIP: u32 = 5;
pub const GL_COLOR_BUFFER_BIT: u32 = 0x4000;

/// The display's presentation times and the Dell's clock (CLOCK_MONOTONIC there too) are this one: no suspend time in it.
pub fn monotonic_ns() -> i64 {
    let mut t = Timespec { tv_sec: 0, tv_nsec: 0 };
    unsafe { clock_gettime(CLOCK_MONOTONIC, &mut t) };
    t.tv_sec * 1_000_000_000 + t.tv_nsec
}
