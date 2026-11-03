//! What the screen shows: the newest decoded picture over the whole window, in the shape `fit` says (contain: all of it, bars if the shapes differ;
//! cover: fills, cuts; stretch). No lens, no timewarp: a screen. The same EGLImage route as the headset app (AImageReader -> hardware buffer ->
//! EGLImage -> an external texture).
use crate::ffi::*;
use crate::state::{self, Shared};
use std::ffi::{CStr, CString, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Win(pub *mut ANativeWindow);
unsafe impl Send for Win {}

const VS: &str = "attribute vec2 a; attribute vec2 t; varying vec2 uv; void main() { gl_Position = vec4(a, 0.0, 1.0); uv = t; }";
const FS: &str = "#extension GL_OES_EGL_image_external : require
precision mediump float;
uniform samplerExternalOES tex; varying vec2 uv;
void main() { gl_FragColor = vec4(texture2D(tex, uv).rgb, 1.0); }";

type GetNativeClientBuffer = unsafe extern "C" fn(*mut AHardwareBuffer) -> EGLClientBuffer;
type CreateImage = unsafe extern "C" fn(EGLDisplay, EGLContext, u32, EGLClientBuffer, *const i32) -> EGLImageKHR;
type DestroyImage = unsafe extern "C" fn(EGLDisplay, EGLImageKHR) -> u32;
type ImageTarget = unsafe extern "C" fn(u32, *mut c_void);

unsafe fn proc_addr<T: Copy>(name: &CStr) -> Option<T> {
    unsafe {
        let p = eglGetProcAddress(name.as_ptr());
        if p.is_null() { None } else { Some(std::mem::transmute_copy::<*const c_void, T>(&p)) }
    }
}

unsafe fn shader(kind: u32, src: &str) -> u32 {
    unsafe {
        let s = glCreateShader(kind);
        let c = CString::new(src).unwrap();
        glShaderSource(s, 1, &c.as_ptr(), std::ptr::null());
        glCompileShader(s);
        let mut ok = 0;
        glGetShaderiv(s, GL_COMPILE_STATUS, &mut ok);
        if ok == 0 {
            let mut buf = [0u8; 1024];
            let mut n = 0;
            glGetShaderInfoLog(s, 1024, &mut n, buf.as_mut_ptr());
            state::log(&format!("shader: {}", String::from_utf8_lossy(&buf[..n.max(0) as usize])));
        }
        s
    }
}

pub fn run(sh: &'static Shared, win: Win, stop: Arc<AtomicBool>) {
    unsafe {
        let win = win.0;
        let (mut w, mut h) = (ANativeWindow_getWidth(win), ANativeWindow_getHeight(win));
        sh.win_w.store(w, Ordering::Relaxed);
        sh.win_h.store(h, Ordering::Relaxed);
        ANativeWindow_setFrameRate(win, 60.0, 0);
        state::log(&format!("window {}x{}", w, h));

        let dpy = eglGetDisplay(std::ptr::null_mut());
        let (mut maj, mut min) = (0, 0);
        eglInitialize(dpy, &mut maj, &mut min);
        let cfg_attrs = [0x3040, 4, 0x3033, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, EGL_NONE];
        let mut cfg: EGLConfig = std::ptr::null_mut();
        let mut n = 0;
        eglChooseConfig(dpy, cfg_attrs.as_ptr(), &mut cfg, 1, &mut n);
        let ctx_attrs = [0x3098, 2, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, std::ptr::null_mut(), ctx_attrs.as_ptr());
        let surf = eglCreateWindowSurface(dpy, cfg, win, std::ptr::null());
        eglMakeCurrent(dpy, surf, surf, ctx);
        eglSwapInterval(dpy, 1);

        let (Some(get_cb), Some(create_img), Some(destroy_img), Some(target)) = (
            proc_addr::<GetNativeClientBuffer>(c"eglGetNativeClientBufferANDROID"),
            proc_addr::<CreateImage>(c"eglCreateImageKHR"),
            proc_addr::<DestroyImage>(c"eglDestroyImageKHR"),
            proc_addr::<ImageTarget>(c"glEGLImageTargetTexture2DOES"),
        ) else {
            state::log("EGL image extensions missing");
            return;
        };

        let prog = glCreateProgram();
        glAttachShader(prog, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(prog, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(prog, 0, c"a".as_ptr());
        glBindAttribLocation(prog, 1, c"t".as_ptr());
        glLinkProgram(prog);
        glUseProgram(prog);
        let u_tex = glGetUniformLocation(prog, c"tex".as_ptr());

        let mut tex = 0u32;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_EXTERNAL_OES, tex);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);
        glEnableVertexAttribArray(0);
        glEnableVertexAttribArray(1);

        let mut cur_img: *mut AImage = std::ptr::null_mut();
        let mut cur_egl: EGLImageKHR = std::ptr::null_mut();
        let mut have = false;

        while !stop.load(Ordering::Relaxed) {
            let reader = sh.reader.load(Ordering::Acquire);
            if !reader.is_null() {
                let mut img: *mut AImage = std::ptr::null_mut();
                if AImageReader_acquireLatestImage(reader, &mut img) == AMEDIA_OK && !img.is_null() {
                    let mut hb: *mut AHardwareBuffer = std::ptr::null_mut();
                    AImage_getHardwareBuffer(img, &mut hb);
                    let attrs = [EGL_IMAGE_PRESERVED_KHR, 1, EGL_NONE];
                    let egl = if hb.is_null() {
                        std::ptr::null_mut()
                    } else {
                        create_img(dpy, std::ptr::null_mut(), EGL_NATIVE_BUFFER_ANDROID, get_cb(hb), attrs.as_ptr())
                    };
                    if egl.is_null() {
                        AImage_delete(img);
                    } else {
                        glBindTexture(GL_TEXTURE_EXTERNAL_OES, tex);
                        target(GL_TEXTURE_EXTERNAL_OES, egl);
                        if !cur_egl.is_null() {
                            destroy_img(dpy, cur_egl);
                        }
                        if !cur_img.is_null() {
                            AImage_delete(cur_img);
                        }
                        cur_img = img;
                        cur_egl = egl;
                        have = true;
                    }
                }
            }

            // the window's size changes with the device's turn
            let (nw, nh) = (ANativeWindow_getWidth(win), ANativeWindow_getHeight(win));
            if (nw, nh) != (w, h) {
                (w, h) = (nw, nh);
                sh.win_w.store(w, Ordering::Relaxed);
                sh.win_h.store(h, Ordering::Relaxed);
                state::log(&format!("window {}x{}", w, h));
            }
            glViewport(0, 0, w, h);
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            if have {
                let (vw, vh) = (sh.vid_w.load(Ordering::Relaxed).max(1) as f32, sh.vid_h.load(Ordering::Relaxed).max(1) as f32);
                let (vw, vh) = if sh.vid_w.load(Ordering::Relaxed) <= 0 { (w as f32, h as f32) } else { (vw, vh) };
                let (wa, va) = (w as f32 / h as f32, vw / vh);
                let (sx, sy) = match sh.fit.load(Ordering::Relaxed) {
                    1 => if va > wa { (va / wa, 1.0) } else { (1.0, wa / va) },
                    2 => (1.0, 1.0),
                    _ => if va > wa { (1.0, wa / va) } else { (va / wa, 1.0) },
                };
                let pos: [f32; 8] = [-sx, -sy, sx, -sy, -sx, sy, sx, sy];
                let uvs: [f32; 8] = [0.0, 1.0, 1.0, 1.0, 0.0, 0.0, 1.0, 0.0];
                glUseProgram(prog);
                glActiveTexture(GL_TEXTURE0);
                glBindTexture(GL_TEXTURE_EXTERNAL_OES, tex);
                glUniform1i(u_tex, 0);
                glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, pos.as_ptr() as *const c_void);
                glVertexAttribPointer(1, 2, GL_FLOAT, 0, 0, uvs.as_ptr() as *const c_void);
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            }
            eglSwapBuffers(dpy, surf);
        }

        eglMakeCurrent(dpy, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        eglDestroySurface(dpy, surf);
        eglDestroyContext(dpy, ctx);
    }
}
