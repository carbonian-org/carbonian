//! What the screen shows: the newest decoded picture (two eyes side by side, 2400x1080, drawn by the Dell's compositor for
//! the head's pose at the display time) redrawn at every refresh with the lens's barrel pre-distortion and the timewarp:
//! a ray d in the head's frame now is d' = (Qf^-1 Qc) d in the frame the picture was drawn for, where it is read.
//! Qc = R * W * qa * Dinv (qa the sensors' orientation, device to ENU world; W and Dinv the fixed turns of Monado's phone
//! driver; R the yaw it took off). Rotation only; the eyes' offsets stay as drawn.
use crate::ffi::*;
use crate::state::{self, Shared};
use std::ffi::{CStr, CString, c_void};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Win(pub *mut ANativeWindow);
unsafe impl Send for Win {}

const VS: &str = "attribute vec2 a; void main() { gl_Position = vec4(a, 0.0, 1.0); }";
const FS: &str = "#extension GL_OES_EGL_image_external : require
precision highp float;
uniform samplerExternalOES tex; uniform mat3 rd; uniform vec2 res;
uniform float k1, k2, fs, warp, lens, voff, aspect, bright, gamma, shiftx, shifty, lensl, lensr, voffl, voffr, rot, crop, maskr, soft, wrap, view, flatfov;
uniform vec4 fovL, fovR;
void main() {
  vec2 fc = gl_FragCoord.xy;
  if (view > 0.5) {
    // one flat view over the whole screen: the Dell drew a single view of the whole picture (a field of view flatfov wide, the screen's shape)
    float tr = tan(radians(flatfov * 0.5));
    float tu = tr * 0.4516;
    vec2 t = vec2(mix(-tr, tr, fc.x / res.x), mix(-tu, tu, fc.y / res.y));
    vec3 d = vec3(t, -1.0);
    vec3 df = warp > 0.5 ? rd * d : d;
    if (df.z > -0.01) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }
    vec2 t2 = df.xy / -df.z;
    float u = (t2.x + tr) / (2.0 * tr);
    float v = (t2.y + tu) / (2.0 * tu);
    if (wrap < 0.5) {
      if (u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }
    } else if (wrap < 1.5) { u = clamp(u, 0.0, 1.0); v = clamp(v, 0.0, 1.0); }
    else if (wrap < 2.5) { u = 1.0 - abs(1.0 - mod(u, 2.0)); v = 1.0 - abs(1.0 - mod(v, 2.0)); }
    else { u = fract(u); v = fract(v); }
    vec3 colf = texture2D(tex, vec2(u, 1.0 - v)).rgb * bright;
    gl_FragColor = vec4(pow(colf, vec3(1.0 / gamma)), 1.0);
    return;
  }
  float eye = step(res.x * 0.5, fc.x);
  vec2 c = vec2(res.x * (0.5 + (eye < 0.5 ? -lens + lensl : lens + lensr) + shiftx), res.y * (0.5 + voff + shifty + (eye < 0.5 ? voffl : voffr)));
  vec2 vc = vec2(res.x * (eye < 0.5 ? 0.25 : 0.75), res.y * 0.5);
  vec2 q = (fc - vc) / (res.y * 0.5);
  vec2 e = vec2((fc.x - vc.x) / (res.x * 0.25), (fc.y - vc.y) / (res.y * 0.5));
  if (abs(e.x) > 1.0 - crop || abs(e.y) > 1.0 - crop) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }
  float edge = maskr > 0.0 ? 1.0 - smoothstep(maskr - soft, maskr, length(q)) : 1.0;
  vec2 p = (fc - c) / (res.y * 0.5);
  float cr = cos(rot), sr = sin(rot);
  p = vec2(cr * p.x - sr * p.y, sr * p.x + cr * p.y);
  float r2 = dot(p, p);
  float s = 1.0 + k1 * r2 + k2 * r2 * r2;
  vec3 d = vec3(p.x * s * fs, p.y * s * fs * aspect, -1.0);
  vec3 df = warp > 0.5 ? rd * d : d;
  vec4 fov = eye < 0.5 ? fovL : fovR;
  if (df.z > -0.01) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }
  vec2 t = df.xy / -df.z;
  float u = (t.x - fov.x) / (fov.y - fov.x);
  float v = (t.y - fov.z) / (fov.w - fov.z);
  if (wrap < 0.5) {
    if (u < 0.0 || u > 1.0 || v < 0.0 || v > 1.0) { gl_FragColor = vec4(0.0, 0.0, 0.0, 1.0); return; }
  } else if (wrap < 1.5) { u = clamp(u, 0.0, 1.0); v = clamp(v, 0.0, 1.0); }
  else if (wrap < 2.5) { u = 1.0 - abs(1.0 - mod(u, 2.0)); v = 1.0 - abs(1.0 - mod(v, 2.0)); }
  else { u = fract(u); v = fract(v); }
  vec3 col = texture2D(tex, vec2(eye * 0.5 + u * 0.5, 1.0 - v)).rgb * bright;
  gl_FragColor = vec4(pow(col, vec3(1.0 / gamma)) * edge, 1.0);
}";

// the eyes' field of view in the runtime, degrees (the Dell logs it: eye 0 left -50.8 right 39.2 up/down 42.7)
const FL: f64 = 50.8;
const FR: f64 = 39.2;
const FV: f64 = 42.7;
const H: f64 = std::f64::consts::FRAC_1_SQRT_2;
const W: [f64; 4] = [-H, 0.0, 0.0, H]; // ENU world to OpenXR's: -90 degrees about x
const DINV: [f64; 4] = [0.0, 0.0, -H, H]; // head to the landscape phone: -90 degrees about z

fn mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

fn conj(a: [f64; 4]) -> [f64; 4] {
    [-a[0], -a[1], -a[2], a[3]]
}

type GetNativeClientBuffer = unsafe extern "C" fn(*mut AHardwareBuffer) -> EGLClientBuffer;
type CreateImage = unsafe extern "C" fn(EGLDisplay, EGLContext, u32, EGLClientBuffer, *const i32) -> EGLImageKHR;
type DestroyImage = unsafe extern "C" fn(EGLDisplay, EGLImageKHR) -> u32;
type ImageTarget = unsafe extern "C" fn(u32, *mut c_void);
type GetNextFrameId = unsafe extern "C" fn(EGLDisplay, EGLSurface, *mut u64) -> u32;
type GetFrameTimestamps = unsafe extern "C" fn(EGLDisplay, EGLSurface, u64, i32, *const i32, *mut i64) -> u32;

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
            let m = &buf[..n.max(0) as usize];
            state::log(&format!("shader: {}", String::from_utf8_lossy(m)));
        }
        s
    }
}

fn stat(v: &mut Vec<f64>) -> (f64, f64, f64, usize) {
    if v.is_empty() {
        return (0.0, 0.0, 0.0, 0);
    }
    v.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let n = v.len();
    let mean = v.iter().sum::<f64>() / n as f64;
    let out = (mean, v[n / 2], v[(n * 99 / 100).min(n - 1)], n);
    v.clear();
    out
}

/// One line: the gyroscope's age when the pose is read, the pose read to the display (the swap and the scan-out), their sum (head
/// rotation to photon: what the timewarp gives), and the video's age on the display from the end of its encoding on the Dell.
fn latency_report(gyro: &mut Vec<f64>, p2p: &mut Vec<f64>, video: &mut Vec<f64>) -> String {
    let (ga, g50, g99, gn) = stat(gyro);
    let (pa, p50, p99, pn) = stat(p2p);
    let (va, v50, v99, vn) = stat(video);
    format!(
        "latency ms (mean/p50/p99): gyro age {:.2}/{:.2}/{:.2} (n {})  pose->display {:.2}/{:.2}/{:.2} (n {})  rotation->photon ~{:.2}  video age {:.1}/{:.1}/{:.1} (n {})",
        ga, g50, g99, gn, pa, p50, p99, pn, ga + pa, va, v50, v99, vn
    )
}

/// The frames the display has shown by now: how long each took from the swap, and the video's age on the display.
unsafe fn resolve(dpy: EGLDisplay, surf: EGLSurface, frame_ts: Option<GetFrameTimestamps>, pending: &mut std::collections::VecDeque<(u64, i64, i64)>,
                  p2p: &mut Vec<f64>, video_age: &mut Vec<f64>) {
    unsafe {
        let Some(ft) = frame_ts else { return };
        let which = [EGL_DISPLAY_PRESENT_TIME_ANDROID];
        while let Some(&(id, t_swap, t_dell)) = pending.front() {
            let mut v = [0i64; 1];
            let ok = ft(dpy, surf, id, 1, which.as_ptr(), v.as_mut_ptr());
            if ok == 0 || v[0] == -1 || (v[0] == -2 && pending.len() > 8) {
                pending.pop_front(); // not reported, or too old to wait for
                continue;
            }
            if v[0] == -2 {
                break; // not shown yet
            }
            pending.pop_front();
            p2p.push((v[0] - t_swap) as f64 / 1e6);
            if state::OFFSET_SET.load(Ordering::Relaxed) && t_dell > 0 {
                let off = state::CLOCK_OFFSET.load(Ordering::Relaxed);
                video_age.push((v[0] - (t_dell + off)) as f64 / 1e6);
            }
        }
    }
}

pub fn run(sh: &'static Shared, win: Win, stop: Arc<AtomicBool>) {
    unsafe {
        let win = win.0;
        let (mut w, mut h) = (ANativeWindow_getWidth(win), ANativeWindow_getHeight(win));
        ANativeWindow_setFrameRate(win, 120.0, 0);
        state::log(&format!("window {}x{}", w, h));

        let dpy = eglGetDisplay(std::ptr::null_mut());
        let (mut maj, mut min) = (0, 0);
        eglInitialize(dpy, &mut maj, &mut min);
        // EGL_RENDERABLE_TYPE ES2, EGL_SURFACE_TYPE window, 8 bits of each colour
        let cfg_attrs = [0x3040, 4, 0x3033, 4, 0x3024, 8, 0x3023, 8, 0x3022, 8, EGL_NONE];
        let mut cfg: EGLConfig = std::ptr::null_mut();
        let mut n = 0;
        eglChooseConfig(dpy, cfg_attrs.as_ptr(), &mut cfg, 1, &mut n);
        let ctx_attrs = [0x3098, 2, EGL_NONE];
        let ctx = eglCreateContext(dpy, cfg, std::ptr::null_mut(), ctx_attrs.as_ptr());
        let surf = eglCreateWindowSurface(dpy, cfg, win, std::ptr::null());
        eglMakeCurrent(dpy, surf, surf, ctx);
        eglSwapInterval(dpy, 1);
        // the display reports when each frame was really shown (EGL_ANDROID_get_frame_timestamps)
        eglSurfaceAttrib(dpy, surf, EGL_TIMESTAMPS_ANDROID, 1);
        let next_id = proc_addr::<GetNextFrameId>(c"eglGetNextFrameIdANDROID");
        let frame_ts = proc_addr::<GetFrameTimestamps>(c"eglGetFrameTimestampsANDROID");

        let get_cb = proc_addr::<GetNativeClientBuffer>(c"eglGetNativeClientBufferANDROID");
        let create_img = proc_addr::<CreateImage>(c"eglCreateImageKHR");
        let destroy_img = proc_addr::<DestroyImage>(c"eglDestroyImageKHR");
        let target = proc_addr::<ImageTarget>(c"glEGLImageTargetTexture2DOES");
        let (Some(get_cb), Some(create_img), Some(destroy_img), Some(target)) = (get_cb, create_img, destroy_img, target) else {
            state::log("EGL image extensions missing");
            return;
        };

        let prog = glCreateProgram();
        glAttachShader(prog, shader(GL_VERTEX_SHADER, VS));
        glAttachShader(prog, shader(GL_FRAGMENT_SHADER, FS));
        glBindAttribLocation(prog, 0, c"a".as_ptr());
        glLinkProgram(prog);
        glUseProgram(prog);
        let loc = |name: &CStr| glGetUniformLocation(prog, name.as_ptr());
        let (u_tex, u_rd, u_res, u_fovl, u_fovr) = (loc(c"tex"), loc(c"rd"), loc(c"res"), loc(c"fovL"), loc(c"fovR"));
        let names: [&CStr; 22] = [c"k1", c"k2", c"fs", c"lens", c"voff", c"aspect", c"bright", c"gamma", c"warp", c"shiftx", c"shifty",
            c"lensl", c"lensr", c"voffl", c"voffr", c"rot", c"crop", c"maskr", c"soft", c"wrap", c"view", c"flatfov"];
        let ulocs: Vec<i32> = names.iter().map(|n| loc(n)).collect();

        let mut tex = 0u32;
        glGenTextures(1, &mut tex);
        glBindTexture(GL_TEXTURE_EXTERNAL_OES, tex);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MIN_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_MAG_FILTER, GL_LINEAR);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_S, GL_CLAMP_TO_EDGE);
        glTexParameteri(GL_TEXTURE_EXTERNAL_OES, GL_TEXTURE_WRAP_T, GL_CLAMP_TO_EDGE);

        let verts: [f32; 8] = [-1.0, -1.0, 1.0, -1.0, -1.0, 1.0, 1.0, 1.0];
        glEnableVertexAttribArray(0);
        glVertexAttribPointer(0, 2, GL_FLOAT, 0, 0, verts.as_ptr() as *const c_void);

        let (tl, tr, tv) = (FL.to_radians().tan() as f32, FR.to_radians().tan() as f32, FV.to_radians().tan() as f32);
        let mut cur_img: *mut AImage = std::ptr::null_mut();
        let mut cur_egl: EGLImageKHR = std::ptr::null_mut();
        let mut qf: Option<[f64; 4]> = None;
        let mut last_ts = 0i64;
        let mut t_log = std::time::Instant::now();
        // the latency report: per second, gyroscope age when the pose is read, pose read -> on the display, the video's age on the display
        let mut pending: std::collections::VecDeque<(u64, i64, i64)> = std::collections::VecDeque::new();   // frame id, pose time, the video frame's Dell time
        let (mut gyro_age, mut p2p, mut video_age): (Vec<f64>, Vec<f64>, Vec<f64>) = (vec![], vec![], vec![]);
        let mut cur_frame_t: i64 = 0;

        while !stop.load(Ordering::Relaxed) {
            // at most MAX_INFLIGHT frames queued for the display: the pose is read as late as it can be, not three vsyncs before it is shown
            if frame_ts.is_some() {
                let max = state::MAX_INFLIGHT.load(Ordering::Relaxed).max(1) as usize;
                let t_wait = std::time::Instant::now();
                loop {
                    resolve(dpy, surf, frame_ts, &mut pending, &mut p2p, &mut video_age);
                    if pending.len() < max || t_wait.elapsed().as_millis() > 40 {
                        break;
                    }
                    std::thread::sleep(std::time::Duration::from_micros(200));
                }
            }
            // the newest decoded picture, as a texture
            let reader = sh.reader.load(Ordering::Acquire);
            if !reader.is_null() {
                let mut img: *mut AImage = std::ptr::null_mut();
                if AImageReader_acquireLatestImage(reader, &mut img) == AMEDIA_OK && !img.is_null() {
                    let mut ts = 0i64;
                    let mut hb: *mut AHardwareBuffer = std::ptr::null_mut();
                    AImage_getTimestamp(img, &mut ts);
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
                        state::count(3);
                        cur_img = img;
                        cur_egl = egl;
                        qf = Some(sh.poses.lock().unwrap()[((ts / 1000) & 255) as usize]);
                        last_ts = ts;
                        cur_frame_t = state::FRAME_T.lock().unwrap()[((ts / 1000) & 255) as usize];
                    }
                }
            }

            // the size changes when the bars go (immersive mode): the viewport and the lens layout follow
            let (nw, nh) = (ANativeWindow_getWidth(win), ANativeWindow_getHeight(win));
            if (nw, nh) != (w, h) {
                (w, h) = (nw, nh);
                state::log(&format!("window {}x{}", w, h));
            }
            glViewport(0, 0, w, h);
            glClearColor(0.0, 0.0, 0.0, 1.0);
            glClear(GL_COLOR_BUFFER_BIT);
            if let Some(qf) = qf {
                // the head now, in the runtime's frame (read right before drawing: the newest the sensors have)
                let t_pose = boottime_ns();
                let last_g = state::LAST_GYRO_NS.load(Ordering::Relaxed);
                if last_g > 0 {
                    gyro_age.push((t_pose - last_g) as f64 / 1e6);
                }
                let qa = *sh.qa.lock().unwrap();
                let r = *sh.r.lock().unwrap();
                let qc = mul(mul(mul(r, W), qa), DINV);
                let d = mul(conj(qf), qc);
                let (x, y, z, ww) = (d[0], d[1], d[2], d[3]);
                let m: [f32; 9] = [
                    (1.0 - 2.0 * (y * y + z * z)) as f32, (2.0 * (x * y + z * ww)) as f32, (2.0 * (x * z - y * ww)) as f32,
                    (2.0 * (x * y - z * ww)) as f32, (1.0 - 2.0 * (x * x + z * z)) as f32, (2.0 * (y * z + x * ww)) as f32,
                    (2.0 * (x * z + y * ww)) as f32, (2.0 * (y * z - x * ww)) as f32, (1.0 - 2.0 * (x * x + y * y)) as f32,
                ];
                glUseProgram(prog);
                glActiveTexture(GL_TEXTURE0);
                glBindTexture(GL_TEXTURE_EXTERNAL_OES, tex);
                glUniform1i(u_tex, 0);
                glUniformMatrix3fv(u_rd, 1, 0, m.as_ptr());
                glUniform2f(u_res, w as f32, h as f32);
                glUniform4f(u_fovl, -tl, tr, -tv, tv);
                glUniform4f(u_fovr, -tr, tl, -tv, tv);
                let p = *sh.params.lock().unwrap();
                for (i, k) in crate::params::KEYS.iter().enumerate() {
                    let mut v = p.get(k).unwrap_or(0.0);
                    if *k == "rot" {
                        v = v.to_radians();
                    }
                    glUniform1f(ulocs[i], v);
                }
                glDrawArrays(GL_TRIANGLE_STRIP, 0, 4);
            }
            let mut fid = 0u64;
            if let Some(f) = next_id {
                f(dpy, surf, &mut fid);
            }
            eglSwapBuffers(dpy, surf);
            state::count(4);
            if fid != 0 && qf.is_some() {
                pending.push_back((fid, monotonic_ns(), cur_frame_t));   // the pose time is right before the draw; the swap is its end
            }
            resolve(dpy, surf, frame_ts, &mut pending, &mut p2p, &mut video_age);
            if t_log.elapsed().as_secs() >= 1 {
                t_log = std::time::Instant::now();
                let rep = latency_report(&mut gyro_age, &mut p2p, &mut video_age);
                state::log(&rep);
                *state::LAST_REPORT.lock().unwrap() = format!("{}\n", rep);
                use std::sync::atomic::Ordering::Relaxed;
                let c: Vec<u64> = state::STATS.iter().map(|a| a.swap(0, Relaxed)).collect();
                state::log(&format!("rx {} dropped {} decoded {} shown {} drawn {} ts {} qf {:?} qa {:?} r {:?}", c[0], c[1], c[2], c[3], c[4], last_ts, qf, *sh.qa.lock().unwrap(), *sh.r.lock().unwrap()));
            }
        }

        eglMakeCurrent(dpy, std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut());
        eglDestroySurface(dpy, surf);
        eglDestroyContext(dpy, ctx);
    }
}
