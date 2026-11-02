//! OpenGL for libmpv's renderer (video.rs): an EGL context with no window (the GPU's EGL device, or the default
//! display; surfaceless), libEGL loaded at run time. A Vulkan image's memory (gpu.rs, an opaque fd) comes in as a
//! texture with GL_EXT_memory_object_fd and a framebuffer on it, which mpv draws each frame into; we copy it on to
//! the OpenXR swapchain on the GPU. No pixel crosses the CPU.

use std::ffi::{c_char, c_int, c_uint, c_void, CStr};

type EglDisplay = *mut c_void;
type EglContext = *mut c_void;
type EglConfig = *mut c_void;

const EGL_NONE: c_int = 0x3038;
const EGL_SURFACE_TYPE: c_int = 0x3033;
const EGL_PBUFFER_BIT: c_int = 0x0001;
const EGL_RENDERABLE_TYPE: c_int = 0x3040;
const EGL_OPENGL_BIT: c_int = 0x0008;
const EGL_OPENGL_API: c_uint = 0x30A2;
const EGL_CONTEXT_MAJOR_VERSION: c_int = 0x3098;
const EGL_CONTEXT_MINOR_VERSION: c_int = 0x30FB;
const EGL_CONTEXT_OPENGL_PROFILE_MASK: c_int = 0x30FD;
const EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT: c_int = 0x0001;
const EGL_PLATFORM_DEVICE_EXT: c_uint = 0x313F;

const GL_TEXTURE_2D: c_uint = 0x0DE1;
const GL_FRAMEBUFFER: c_uint = 0x8D40;
const GL_COLOR_ATTACHMENT0: c_uint = 0x8CE0;
const GL_FRAMEBUFFER_COMPLETE: c_uint = 0x8CD5;
const GL_HANDLE_TYPE_OPAQUE_FD_EXT: c_uint = 0x9586;
const GL_DEDICATED_MEMORY_OBJECT_EXT: c_uint = 0x9581;
pub const GL_SRGB8_ALPHA8: c_uint = 0x8C43;

#[allow(clippy::struct_field_names)]
struct Fns {
    get_proc_address: unsafe extern "C" fn(*const c_char) -> *mut c_void,
    make_current: unsafe extern "C" fn(EglDisplay, *mut c_void, *mut c_void, EglContext) -> c_uint,
    destroy_context: unsafe extern "C" fn(EglDisplay, EglContext) -> c_uint,
    terminate: unsafe extern "C" fn(EglDisplay) -> c_uint,
    create_memory_objects: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_memory_objects: unsafe extern "C" fn(c_int, *const c_uint),
    memory_object_parameteriv: unsafe extern "C" fn(c_uint, c_uint, *const c_int),
    import_memory_fd: unsafe extern "C" fn(c_uint, u64, c_uint, c_int),
    gen_textures: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_textures: unsafe extern "C" fn(c_int, *const c_uint),
    bind_texture: unsafe extern "C" fn(c_uint, c_uint),
    tex_storage_mem_2d: unsafe extern "C" fn(c_uint, c_int, c_uint, c_int, c_int, c_uint, u64),
    gen_framebuffers: unsafe extern "C" fn(c_int, *mut c_uint),
    delete_framebuffers: unsafe extern "C" fn(c_int, *const c_uint),
    bind_framebuffer: unsafe extern "C" fn(c_uint, c_uint),
    framebuffer_texture_2d: unsafe extern "C" fn(c_uint, c_uint, c_uint, c_uint, c_int),
    check_framebuffer_status: unsafe extern "C" fn(c_uint) -> c_uint,
    finish: unsafe extern "C" fn(),
}

pub struct Gl {
    fns: Fns,
    display: EglDisplay,
    context: EglContext,
}

/// A Vulkan image as GL sees it: its memory object, the texture on it, the framebuffer mpv draws into.
pub struct Target {
    memory: c_uint,
    texture: c_uint,
    pub fbo: c_uint,
}

static GET_PROC: std::sync::OnceLock<usize> = std::sync::OnceLock::new();

/// For libmpv (mpv_opengl_init_params.get_proc_address).
pub unsafe extern "C" fn proc_address(_ctx: *mut c_void, name: *const c_char) -> *mut c_void {
    match GET_PROC.get() {
        // SAFETY: eglGetProcAddress, looked up once below.
        Some(&f) => unsafe { std::mem::transmute::<usize, unsafe extern "C" fn(*const c_char) -> *mut c_void>(f)(name) },
        None => std::ptr::null_mut(),
    }
}

impl Gl {
    /// The context, current on this thread from now on; None (with why): no EGL, no GL 3.3, no memory objects.
    pub fn new() -> Result<Gl, String> {
        // SAFETY: libEGL's C API as documented; the context is destroyed in Drop. setenv before the driver loads:
        // this process has no other thread reading the environment yet.
        unsafe {
            // NVIDIA's GL waits (glFinish) by spinning a core; sleeping costs a little latency and no CPU
            if std::env::var_os("__GL_YIELD").is_none() {
                libc::setenv(c"__GL_YIELD".as_ptr(), c"USLEEP".as_ptr(), 1);
            }
            let lib = libc::dlopen(c"libEGL.so.1".as_ptr(), libc::RTLD_NOW | libc::RTLD_LOCAL);
            if lib.is_null() {
                return Err("no libEGL".into());
            }
            let egl = |name: &CStr| libc::dlsym(lib, name.as_ptr());
            let gpa = egl(c"eglGetProcAddress");
            if gpa.is_null() {
                return Err("no eglGetProcAddress".into());
            }
            GET_PROC.get_or_init(|| gpa as usize);
            let gpa: unsafe extern "C" fn(*const c_char) -> *mut c_void = std::mem::transmute(gpa);
            macro_rules! f {
                ($name:literal) => {{
                    let p = gpa(concat!($name, "\0").as_ptr().cast());
                    if p.is_null() {
                        return Err(concat!("no ", $name).into());
                    }
                    std::mem::transmute::<*mut c_void, _>(p)
                }};
            }
            let initialize: unsafe extern "C" fn(EglDisplay, *mut c_int, *mut c_int) -> c_uint = f!("eglInitialize");
            let bind_api: unsafe extern "C" fn(c_uint) -> c_uint = f!("eglBindAPI");
            let choose_config: unsafe extern "C" fn(EglDisplay, *const c_int, *mut EglConfig, c_int, *mut c_int) -> c_uint =
                f!("eglChooseConfig");
            let create_context: unsafe extern "C" fn(EglDisplay, EglConfig, EglContext, *const c_int) -> EglContext =
                f!("eglCreateContext");
            // the GPU's own EGL device (no window system), else the default display
            let mut display: EglDisplay = std::ptr::null_mut();
            let query_devices = gpa(c"eglQueryDevicesEXT".as_ptr());
            let platform_display = gpa(c"eglGetPlatformDisplayEXT".as_ptr());
            if !query_devices.is_null() && !platform_display.is_null() {
                let query: unsafe extern "C" fn(c_int, *mut *mut c_void, *mut c_int) -> c_uint = std::mem::transmute(query_devices);
                let get: unsafe extern "C" fn(c_uint, *mut c_void, *const c_int) -> EglDisplay = std::mem::transmute(platform_display);
                let mut devices = [std::ptr::null_mut(); 8];
                let mut n = 0;
                if query(8, devices.as_mut_ptr(), &raw mut n) != 0 && n > 0 {
                    display = get(EGL_PLATFORM_DEVICE_EXT, devices[0], std::ptr::null());
                }
            }
            if display.is_null() {
                let get_display: unsafe extern "C" fn(*mut c_void) -> EglDisplay = f!("eglGetDisplay");
                display = get_display(std::ptr::null_mut());
            }
            if display.is_null() || initialize(display, std::ptr::null_mut(), std::ptr::null_mut()) == 0 {
                return Err("no EGL display".into());
            }
            bind_api(EGL_OPENGL_API);
            let attrs = [EGL_SURFACE_TYPE, EGL_PBUFFER_BIT, EGL_RENDERABLE_TYPE, EGL_OPENGL_BIT, EGL_NONE];
            let mut config: EglConfig = std::ptr::null_mut();
            let mut n = 0;
            if choose_config(display, attrs.as_ptr(), &raw mut config, 1, &raw mut n) == 0 || n < 1 {
                return Err("no EGL config for OpenGL".into());
            }
            let ctx_attrs = [
                EGL_CONTEXT_MAJOR_VERSION, 3, EGL_CONTEXT_MINOR_VERSION, 3,
                EGL_CONTEXT_OPENGL_PROFILE_MASK, EGL_CONTEXT_OPENGL_CORE_PROFILE_BIT, EGL_NONE,
            ];
            let context = create_context(display, config, std::ptr::null_mut(), ctx_attrs.as_ptr());
            if context.is_null() {
                return Err("no OpenGL 3.3 context".into());
            }
            let fns = Fns {
                get_proc_address: gpa,
                make_current: f!("eglMakeCurrent"),
                destroy_context: f!("eglDestroyContext"),
                terminate: f!("eglTerminate"),
                create_memory_objects: f!("glCreateMemoryObjectsEXT"),
                delete_memory_objects: f!("glDeleteMemoryObjectsEXT"),
                memory_object_parameteriv: f!("glMemoryObjectParameterivEXT"),
                import_memory_fd: f!("glImportMemoryFdEXT"),
                gen_textures: f!("glGenTextures"),
                delete_textures: f!("glDeleteTextures"),
                bind_texture: f!("glBindTexture"),
                tex_storage_mem_2d: f!("glTexStorageMem2DEXT"),
                gen_framebuffers: f!("glGenFramebuffers"),
                delete_framebuffers: f!("glDeleteFramebuffers"),
                bind_framebuffer: f!("glBindFramebuffer"),
                framebuffer_texture_2d: f!("glFramebufferTexture2D"),
                check_framebuffer_status: f!("glCheckFramebufferStatus"),
                finish: f!("glFinish"),
            };
            if (fns.make_current)(display, std::ptr::null_mut(), std::ptr::null_mut(), context) == 0 {
                (fns.destroy_context)(display, context);
                return Err("no surfaceless context".into());
            }
            let _ = fns.get_proc_address;
            Ok(Gl { fns, display, context })
        }
    }

    /// A Vulkan image's memory (its fd, now GL's) as a texture of w x h and a framebuffer.
    pub fn import(&self, fd: i32, size: u64, width: u32, height: u32, internal_format: c_uint) -> Option<Target> {
        let f = &self.fns;
        // SAFETY: GL objects of our own, on our current context.
        unsafe {
            let mut memory = 0;
            (f.create_memory_objects)(1, &raw mut memory);
            let dedicated: c_int = 1;
            (f.memory_object_parameteriv)(memory, GL_DEDICATED_MEMORY_OBJECT_EXT, &raw const dedicated);
            (f.import_memory_fd)(memory, size, GL_HANDLE_TYPE_OPAQUE_FD_EXT, fd);
            let mut texture = 0;
            (f.gen_textures)(1, &raw mut texture);
            (f.bind_texture)(GL_TEXTURE_2D, texture);
            (f.tex_storage_mem_2d)(GL_TEXTURE_2D, 1, internal_format, width as c_int, height as c_int, memory, 0);
            let mut fbo = 0;
            (f.gen_framebuffers)(1, &raw mut fbo);
            (f.bind_framebuffer)(GL_FRAMEBUFFER, fbo);
            (f.framebuffer_texture_2d)(GL_FRAMEBUFFER, GL_COLOR_ATTACHMENT0, GL_TEXTURE_2D, texture, 0);
            let ok = (f.check_framebuffer_status)(GL_FRAMEBUFFER) == GL_FRAMEBUFFER_COMPLETE;
            (f.bind_framebuffer)(GL_FRAMEBUFFER, 0);
            let t = Target { memory, texture, fbo };
            if !ok {
                self.free(t);
                return None;
            }
            Some(t)
        }
    }

    pub fn free(&self, t: Target) {
        let f = &self.fns;
        // SAFETY: GL objects of our own.
        unsafe {
            (f.delete_framebuffers)(1, &raw const t.fbo);
            (f.delete_textures)(1, &raw const t.texture);
            (f.delete_memory_objects)(1, &raw const t.memory);
        }
    }

    /// GL's work done (before Vulkan reads what it drew).
    pub fn finish(&self) {
        // SAFETY: a plain GL call on our context.
        unsafe { (self.fns.finish)() };
    }
}

impl Drop for Gl {
    fn drop(&mut self) {
        // SAFETY: our own context and display.
        unsafe {
            (self.fns.make_current)(self.display, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
            (self.fns.destroy_context)(self.display, self.context);
            (self.fns.terminate)(self.display);
        }
    }
}
