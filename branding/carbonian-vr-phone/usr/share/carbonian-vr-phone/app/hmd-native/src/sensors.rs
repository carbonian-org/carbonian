//! Head tracking: the gyroscope integrated at its own rate (500 Hz), pulled towards the game rotation vector (100 Hz, already
//! fused with the accelerometer by the phone) so yaw does not drift. One 32-byte packet per gyroscope event to the Dell:
//! 'QHMD', the sensor's time (ns, i64), x y z w (f32), a sequence (u32), all big endian.
use crate::ffi::*;
use crate::state::{self, Shared};
use std::io::Write;
use std::os::raw::c_int;

const PULL: f64 = 0.08;

fn mul(a: [f64; 4], b: [f64; 4]) -> [f64; 4] {
    [
        a[3] * b[0] + a[0] * b[3] + a[1] * b[2] - a[2] * b[1],
        a[3] * b[1] - a[0] * b[2] + a[1] * b[3] + a[2] * b[0],
        a[3] * b[2] + a[0] * b[1] - a[1] * b[0] + a[2] * b[3],
        a[3] * b[3] - a[0] * b[0] - a[1] * b[1] - a[2] * b[2],
    ]
}

pub fn spawn() {
    std::thread::Builder::new().name("hmd-sensor".into()).spawn(|| unsafe { run(state::get()) }).ok();
}

unsafe fn run(sh: &'static Shared) {
    unsafe {
        let looper = ALooper_prepare(1);
        let mgr = ASensorManager_getInstance();
        let gyro = ASensorManager_getDefaultSensor(mgr, ASENSOR_TYPE_GYROSCOPE);
        let rv = ASensorManager_getDefaultSensor(mgr, ASENSOR_TYPE_GAME_ROTATION_VECTOR);
        if gyro.is_null() || rv.is_null() {
            state::log("no gyroscope or game rotation vector");
            return;
        }
        let q = ASensorManager_createEventQueue(mgr, looper, 1, std::ptr::null(), std::ptr::null_mut());
        ASensorEventQueue_enableSensor(q, gyro);
        ASensorEventQueue_setEventRate(q, gyro, 2000); // 500 Hz asked; the phone gives what it can
        ASensorEventQueue_enableSensor(q, rv);
        ASensorEventQueue_setEventRate(q, rv, 5000);

        let mut f = [0.0f64, 0.0, 0.0, 1.0];
        let mut fused = false;
        let mut last_gyro = 0i64;
        let mut seq = 0u32;
        let mut ev: [ASensorEvent; 16] = std::mem::zeroed();
        loop {
            let mut fd: c_int = 0;
            let mut events: c_int = 0;
            let mut data = std::ptr::null_mut();
            ALooper_pollOnce(-1, &mut fd, &mut events, &mut data);
            loop {
                let n = ASensorEventQueue_getEvents(q, ev.as_mut_ptr(), ev.len());
                if n <= 0 {
                    break;
                }
                for e in &ev[..n as usize] {
                    if e.type_ == ASENSOR_TYPE_GAME_ROTATION_VECTOR {
                        let (x, y, z) = (e.data[0] as f64, e.data[1] as f64, e.data[2] as f64);
                        let w = (1.0 - x * x - y * y - z * z).max(0.0).sqrt();
                        if !fused {
                            f = [x, y, z, w];
                            fused = true;
                        } else {
                            let s = if f[0] * x + f[1] * y + f[2] * z + f[3] * w < 0.0 { -1.0 } else { 1.0 };
                            let m = [s * x, s * y, s * z, s * w];
                            for i in 0..4 {
                                f[i] += PULL * (m[i] - f[i]);
                            }
                            let nn = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2] + f[3] * f[3]).sqrt();
                            for v in f.iter_mut() {
                                *v /= nn;
                            }
                        }
                    } else if e.type_ == ASENSOR_TYPE_GYROSCOPE && fused {
                        let dt = (e.timestamp - last_gyro) as f64 / 1e9;
                        last_gyro = e.timestamp;
                        if dt <= 0.0 || dt > 0.05 {
                            continue;
                        }
                        let (wx, wy, wz) = (e.data[0] as f64, e.data[1] as f64, e.data[2] as f64);
                        let mag = (wx * wx + wy * wy + wz * wz).sqrt();
                        if mag > 1e-9 {
                            let half = mag * dt / 2.0;
                            let sn = half.sin() / mag;
                            let dq = [wx * sn, wy * sn, wz * sn, half.cos()];
                            f = mul(f, dq);
                            let nn = (f[0] * f[0] + f[1] * f[1] + f[2] * f[2] + f[3] * f[3]).sqrt();
                            for v in f.iter_mut() {
                                *v /= nn;
                            }
                        }
                        *sh.qa.lock().unwrap() = f;
                        state::LAST_GYRO_NS.store(e.timestamp, std::sync::atomic::Ordering::Relaxed);
                        let mut p = [0u8; 32];
                        p[0..4].copy_from_slice(&0x51484d44u32.to_be_bytes());
                        p[4..12].copy_from_slice(&e.timestamp.to_be_bytes());
                        for i in 0..4 {
                            p[12 + i * 4..16 + i * 4].copy_from_slice(&(f[i] as f32).to_be_bytes());
                        }
                        p[28..32].copy_from_slice(&seq.to_be_bytes());
                        seq = seq.wrapping_add(1);
                        let mut g = sh.tracking.lock().unwrap();
                        if let Some(s) = g.as_mut() {
                            if s.write_all(&p).is_err() {
                                *g = None;
                            }
                        }
                    }
                }
            }
        }
    }
}
