//! The home's video player: libmpv (loaded at run time, libmpv.so.2) decodes (on the GPU where it can:
//! hwdec auto-copy) and its software renderer hands each new frame as pixels in the swapchain's order, at the
//! video's size (at most MAX_W wide). main.rs shows them: a 360 or 180 video as an equirect layer around the head,
//! a flat one as a cinema screen or a panel. Nothing of it reaches the desktop; the sound goes where PipeWire's
//! default sink is.
//!
//! Two ways: mpv's OpenGL renderer drawing into a Vulkan image shared with an EGL context (gl.rs, gpu.rs Shared:
//! decoded and drawn on the GPU, no pixel through the CPU), or, where that cannot be, its software renderer into a
//! buffer we upload (some 2.5 CPU cores for a 4K video).

use std::ffi::{c_char, c_double, c_int, c_void, CStr, CString};
use std::sync::atomic::{AtomicBool, Ordering};

/// The widest frame rendered (a 360 video at 8K is shown at 4K: the headset has fewer pixels per degree).
const MAX_W: u32 = 4096;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// A flat video on a big curved screen ahead, the home out of sight.
    Cinema,
    /// A flat video as a panel among the others.
    Panel,
    /// Equirect, all round: one picture (Mono360) or one per eye, top and bottom (Tb360).
    Mono360,
    Tb360,
    /// Half round, ahead: one picture per eye side by side (Sbs180), or one (Mono180).
    Sbs180,
    Mono180,
}

impl Mode {
    /// From the shell's number (0: auto, decided from the name and the aspect once the video is known).
    pub fn from_shell(n: u32) -> Option<Mode> {
        match n {
            1 => Some(Mode::Cinema),
            2 => Some(Mode::Panel),
            3 => Some(Mode::Mono360),
            4 => Some(Mode::Tb360),
            5 => Some(Mode::Sbs180),
            6 => Some(Mode::Mono180),
            _ => None,
        }
    }

    /// The usual names and shapes: "360" in the name (top and bottom when it says so, or the picture is square),
    /// "180" (side by side unless "mono"), else 2:1 is a 360, anything else a flat video.
    pub fn guess(path: &str, w: u32, h: u32) -> Mode {
        let name = path.rsplit('/').next().unwrap_or(path).to_lowercase();
        let has = |k: &str| name.contains(k);
        let aspect = w as f32 / h.max(1) as f32;
        if has("360") {
            if has("_tb") || has("_ou") || has("overunder") || has("top") || (aspect - 1.0).abs() < 0.1 {
                Mode::Tb360
            } else {
                Mode::Mono360
            }
        } else if has("180") {
            if has("mono") { Mode::Mono180 } else { Mode::Sbs180 }
        } else if (aspect - 2.0).abs() < 0.05 {
            Mode::Mono360
        } else {
            Mode::Cinema
        }
    }

    pub fn immersive(self) -> bool {
        self != Mode::Panel
    }
}

// libmpv's C API, the parts used (client.h, render.h)
type Handle = c_void;
type RenderCtx = c_void;

#[repr(C)]
struct RenderParam {
    kind: c_int,
    data: *mut c_void,
}

#[repr(C)]
struct Event {
    event_id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

const PARAM_INVALID: c_int = 0;
const PARAM_API_TYPE: c_int = 1;
const PARAM_OPENGL_INIT_PARAMS: c_int = 2;
const PARAM_OPENGL_FBO: c_int = 3;
const PARAM_FLIP_Y: c_int = 4;

#[repr(C)]
struct OpenGlInit {
    get_proc_address: Option<unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void>,
    get_proc_address_ctx: *mut c_void,
}

#[repr(C)]
struct OpenGlFbo {
    fbo: c_int,
    w: c_int,
    h: c_int,
    internal_format: c_int,
}
const PARAM_SW_SIZE: c_int = 17;
const PARAM_SW_FORMAT: c_int = 18;
const PARAM_SW_STRIDE: c_int = 19;
const PARAM_SW_POINTER: c_int = 20;
const UPDATE_FRAME: u64 = 1;
const EVENT_NONE: c_int = 0;
const EVENT_SHUTDOWN: c_int = 1;
const EVENT_END_FILE: c_int = 7;
const EVENT_VIDEO_RECONFIG: c_int = 17;

struct Api {
    create: unsafe extern "C" fn() -> *mut Handle,
    initialize: unsafe extern "C" fn(*mut Handle) -> c_int,
    set_option_string: unsafe extern "C" fn(*mut Handle, *const c_char, *const c_char) -> c_int,
    command: unsafe extern "C" fn(*mut Handle, *mut *const c_char) -> c_int,
    get_property_string: unsafe extern "C" fn(*mut Handle, *const c_char) -> *mut c_char,
    free: unsafe extern "C" fn(*mut c_void),
    wait_event: unsafe extern "C" fn(*mut Handle, c_double) -> *mut Event,
    terminate_destroy: unsafe extern "C" fn(*mut Handle),
    render_create: unsafe extern "C" fn(*mut *mut RenderCtx, *mut Handle, *mut RenderParam) -> c_int,
    render_set_update_callback:
        unsafe extern "C" fn(*mut RenderCtx, Option<unsafe extern "C" fn(*mut c_void)>, *mut c_void),
    render_update: unsafe extern "C" fn(*mut RenderCtx) -> u64,
    render: unsafe extern "C" fn(*mut RenderCtx, *mut RenderParam) -> c_int,
    render_free: unsafe extern "C" fn(*mut RenderCtx),
}

fn api() -> Option<&'static Api> {
    static API: std::sync::OnceLock<Option<Api>> = std::sync::OnceLock::new();
    API.get_or_init(|| {
        // SAFETY: dlopen of the system's libmpv; the symbols' types are libmpv's stable C API.
        unsafe {
            let lib = libc::dlopen(c"libmpv.so.2".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return None;
            }
            macro_rules! sym {
                ($name:literal) => {{
                    let p = libc::dlsym(lib, concat!($name, "\0").as_ptr().cast());
                    if p.is_null() {
                        return None;
                    }
                    std::mem::transmute::<*mut c_void, _>(p)
                }};
            }
            Some(Api {
                create: sym!("mpv_create"),
                initialize: sym!("mpv_initialize"),
                set_option_string: sym!("mpv_set_option_string"),
                command: sym!("mpv_command"),
                get_property_string: sym!("mpv_get_property_string"),
                free: sym!("mpv_free"),
                wait_event: sym!("mpv_wait_event"),
                terminate_destroy: sym!("mpv_terminate_destroy"),
                render_create: sym!("mpv_render_context_create"),
                render_set_update_callback: sym!("mpv_render_context_set_update_callback"),
                render_update: sym!("mpv_render_context_update"),
                render: sym!("mpv_render_context_render"),
                render_free: sym!("mpv_render_context_free"),
            })
        }
    })
    .as_ref()
}

unsafe extern "C" fn on_update(flag: *mut c_void) {
    // SAFETY: the flag the Video owns, alive while the render context is.
    unsafe { (*flag.cast::<AtomicBool>()).store(true, Ordering::Release) };
}

pub struct Video {
    api: &'static Api,
    mpv: *mut Handle,
    ctx: *mut RenderCtx,
    update: Box<AtomicBool>,
    pub path: String,
    /// What was asked for (None: guess once the size is known).
    pub asked: Option<Mode>,
    pub mode: Option<Mode>,
    pub width: u32,
    pub height: u32,
    pixels: Vec<u8>,
    format: CString,
    pub ended: bool,
    /// Drawn with OpenGL (into a framebuffer given each frame), not into `pixels`.
    pub gl: bool,
}

impl Video {
    /// The file, playing; `gl`: drawn with OpenGL (the EGL context current on this thread), else in software with
    /// `bgra` the pixels' order (as the swapchain).
    pub fn open(path: &str, asked: Option<Mode>, bgra: bool, gl: bool) -> Result<Video, String> {
        let api = api().ok_or("no libmpv (libmpv2)")?;
        // SAFETY: libmpv's API used as documented; the handle and the context are freed in Drop.
        unsafe {
            let mpv = (api.create)();
            if mpv.is_null() {
                return Err("mpv_create failed".into());
            }
            let opt = |k: &CStr, v: &CStr| (api.set_option_string)(mpv, k.as_ptr(), v.as_ptr());
            opt(c"vo", c"libmpv");
            // the decoder: CARBONIAN_VR_HWDEC (mpv's names) for tests, else the GPU's
            let hwdec = std::env::var("CARBONIAN_VR_HWDEC").ok().and_then(|v| CString::new(v).ok());
            match hwdec.as_deref() {
                Some(h) => opt(c"hwdec", h),
                None => opt(c"hwdec", if gl { c"auto" } else { c"auto-copy" }),
            };
            opt(c"keep-open", c"yes");
            opt(c"terminal", c"no");
            opt(c"input-default-bindings", c"no");
            opt(c"osc", c"no");
            if (api.initialize)(mpv) < 0 {
                (api.terminate_destroy)(mpv);
                return Err("mpv_initialize failed".into());
            }
            let mut sw = *b"sw\0";
            let mut opengl = *b"opengl\0";
            let mut init = OpenGlInit { get_proc_address: Some(crate::gl::proc_address), get_proc_address_ctx: std::ptr::null_mut() };
            let mut params = if gl {
                [
                    RenderParam { kind: PARAM_API_TYPE, data: opengl.as_mut_ptr().cast() },
                    RenderParam { kind: PARAM_OPENGL_INIT_PARAMS, data: (&raw mut init).cast() },
                    RenderParam { kind: PARAM_INVALID, data: std::ptr::null_mut() },
                ]
            } else {
                [
                    RenderParam { kind: PARAM_API_TYPE, data: sw.as_mut_ptr().cast() },
                    RenderParam { kind: PARAM_INVALID, data: std::ptr::null_mut() },
                    RenderParam { kind: PARAM_INVALID, data: std::ptr::null_mut() },
                ]
            };
            let mut ctx = std::ptr::null_mut();
            if (api.render_create)(&raw mut ctx, mpv, params.as_mut_ptr()) < 0 {
                (api.terminate_destroy)(mpv);
                return Err(if gl { "libmpv's OpenGL renderer would not start" } else { "no software renderer in libmpv" }.into());
            }
            let update = Box::new(AtomicBool::new(false));
            (api.render_set_update_callback)(ctx, Some(on_update), std::ptr::from_ref(&*update).cast_mut().cast());
            let file = CString::new(path).map_err(|_| "a NUL in the path")?;
            let mut args = [c"loadfile".as_ptr(), file.as_ptr(), std::ptr::null()];
            if (api.command)(mpv, args.as_mut_ptr()) < 0 {
                (api.render_free)(ctx);
                (api.terminate_destroy)(mpv);
                return Err(format!("mpv could not load {path}"));
            }
            Ok(Video {
                api,
                mpv,
                ctx,
                update,
                path: path.to_string(),
                asked,
                mode: None,
                width: 0,
                height: 0,
                pixels: Vec::new(),
                format: CString::new(if bgra { "bgr0" } else { "rgb0" }).unwrap_or_default(),
                ended: false,
                gl,
            })
        }
    }

    fn property(&self, name: &CStr) -> Option<String> {
        // SAFETY: a string mpv allocated, freed with mpv_free.
        unsafe {
            let p = (self.api.get_property_string)(self.mpv, name.as_ptr());
            if p.is_null() {
                return None;
            }
            let s = CStr::from_ptr(p).to_string_lossy().into_owned();
            (self.api.free)(p.cast());
            Some(s)
        }
    }

    pub fn command(&self, args: &[&CStr]) {
        let mut v: Vec<*const c_char> = args.iter().map(|a| a.as_ptr()).collect();
        v.push(std::ptr::null());
        // SAFETY: NUL-terminated strings, a NULL-terminated array.
        unsafe { (self.api.command)(self.mpv, v.as_mut_ptr()) };
    }

    pub fn toggle_pause(&self) {
        self.command(&[c"cycle", c"pause"]);
    }

    pub fn seek(&self, seconds: i32) {
        let s = CString::new(seconds.to_string()).unwrap_or_default();
        self.command(&[c"seek", &s, c"relative"]);
    }

    /// The decoder mpv uses ("nvdec", "vaapi", "no": the CPU), for the log.
    pub fn hwdec(&self) -> String {
        self.property(c"hwdec-current").unwrap_or_default()
    }

    pub fn paused(&self) -> bool {
        self.property(c"pause").is_some_and(|p| p == "yes")
    }

    /// To this point of it (0..1).
    pub fn seek_to(&self, frac: f32) {
        let s = CString::new(format!("{:.3}", (frac * 100.0).clamp(0.0, 100.0))).unwrap_or_default();
        self.command(&[c"seek", &s, c"absolute-percent"]);
    }

    /// Where it is and how long it is (seconds; 0 when not known).
    pub fn times(&self) -> (f32, f32) {
        let at = self.property(c"time-pos").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let len = self.property(c"duration").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        (at, len)
    }

    /// How far it has played, 0..1.
    pub fn progress(&self) -> f32 {
        let at = self.property(c"time-pos").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        let len = self.property(c"duration").and_then(|s| s.parse::<f32>().ok()).unwrap_or(0.0);
        if len > 0.0 { (at / len).clamp(0.0, 1.0) } else { 0.0 }
    }

    /// mpv's news: the video's size (and so the mode), its end.
    pub fn poll(&mut self) {
        loop {
            // SAFETY: mpv_wait_event returns its own event, valid until the next call.
            let e = unsafe { &*(self.api.wait_event)(self.mpv, 0.0) };
            match e.event_id {
                EVENT_NONE => break,
                EVENT_SHUTDOWN => {
                    self.ended = true;
                    break;
                }
                EVENT_END_FILE => self.ended = true,
                EVENT_VIDEO_RECONFIG => {
                    let w = self.property(c"dwidth").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                    let h = self.property(c"dheight").and_then(|s| s.parse::<u32>().ok()).unwrap_or(0);
                    if w > 0 && h > 0 {
                        let mode = self.asked.unwrap_or_else(|| Mode::guess(&self.path, w, h));
                        // at most MAX_W wide, a multiple of 16 (mpv's renderer wants its rows aligned)
                        let scale = (MAX_W as f32 / w as f32).min(1.0);
                        self.width = (((w as f32 * scale) as u32) / 16 * 16).max(16);
                        self.height = (((h as f32 * scale) as u32) / 2 * 2).max(2);
                        self.mode = Some(mode);
                        if !self.gl {
                            self.pixels = vec![0; (self.width * self.height * 4) as usize];
                        }
                    }
                }
                _ => {}
            }
        }
    }

    /// The new frame drawn into the framebuffer `fbo` (width x height, top row first); false: none since the last.
    pub fn frame_gl(&mut self, fbo: u32) -> bool {
        if !self.gl || self.width == 0 || !self.update.swap(false, Ordering::Acquire) {
            return false;
        }
        // SAFETY: the render context is ours, the GL context current; the parameters point at locals.
        unsafe {
            if (self.api.render_update)(self.ctx) & UPDATE_FRAME == 0 {
                return false;
            }
            let mut target = OpenGlFbo { fbo: fbo as c_int, w: self.width as c_int, h: self.height as c_int, internal_format: 0 };
            let mut flip: c_int = 0; // into a framebuffer mpv puts the top row first, as Vulkan reads it
            let mut params = [
                RenderParam { kind: PARAM_OPENGL_FBO, data: (&raw mut target).cast() },
                RenderParam { kind: PARAM_FLIP_Y, data: (&raw mut flip).cast() },
                RenderParam { kind: PARAM_INVALID, data: std::ptr::null_mut() },
            ];
            (self.api.render)(self.ctx, params.as_mut_ptr()) >= 0
        }
    }

    /// The new frame's pixels (width x height, the swapchain's order), or None: none since the last one.
    pub fn frame(&mut self) -> Option<&[u8]> {
        if self.gl || self.width == 0 || !self.update.swap(false, Ordering::Acquire) {
            return None;
        }
        // SAFETY: the render context is ours; the parameters point at locals and our buffer.
        unsafe {
            if (self.api.render_update)(self.ctx) & UPDATE_FRAME == 0 {
                return None;
            }
            let mut size = [self.width as c_int, self.height as c_int];
            let mut stride: usize = self.width as usize * 4;
            let mut params = [
                RenderParam { kind: PARAM_SW_SIZE, data: size.as_mut_ptr().cast() },
                RenderParam { kind: PARAM_SW_FORMAT, data: self.format.as_ptr().cast_mut().cast() },
                RenderParam { kind: PARAM_SW_STRIDE, data: (&raw mut stride).cast() },
                RenderParam { kind: PARAM_SW_POINTER, data: self.pixels.as_mut_ptr().cast() },
                RenderParam { kind: PARAM_INVALID, data: std::ptr::null_mut() },
            ];
            if (self.api.render)(self.ctx, params.as_mut_ptr()) < 0 {
                return None;
            }
        }
        Some(&self.pixels)
    }
}

impl Drop for Video {
    fn drop(&mut self) {
        // SAFETY: the context first (it holds the handle), then the handle.
        unsafe {
            (self.api.render_free)(self.ctx);
            (self.api.terminate_destroy)(self.mpv);
        }
    }
}
