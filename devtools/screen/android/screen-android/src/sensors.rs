//! The sensors, on demand (docs/link.md): `sensor NAME on HZ` starts one and its samples go to the Dell as lines `s NAME TIMESTAMP_NS V...` until `sensor NAME off` (or the
//! session ends). A thread of its own waits on the NDK's looper with no timeout: with nothing on, it never wakes. Names are those of `info`.
use crate::ffi::*;
use crate::net;
use crate::state;
use std::collections::HashMap;
use std::ffi::{CStr, c_char, c_int};
use std::sync::atomic::{AtomicPtr, Ordering};
use std::sync::mpsc::{Sender, channel};
use std::sync::{Mutex, OnceLock};

#[link(name = "android")]
unsafe extern "C" {
    fn ASensorManager_getSensorList(m: *mut ASensorManager, list: *mut *const *const ASensor) -> c_int;
    fn ASensor_getName(s: *const ASensor) -> *const c_char;
    fn ASensor_getType(s: *const ASensor) -> c_int;
    fn ASensor_getMinDelay(s: *const ASensor) -> c_int;
    fn ASensor_getHandle(s: *const ASensor) -> c_int;
    fn ASensorEventQueue_disableSensor(q: *mut ASensorEventQueue, s: *const ASensor) -> c_int;
    fn ALooper_wake(l: *mut ALooper);
}

enum Cmd {
    On(String, f32),
    Off(String),
    OffAll,
}

struct Handle {
    tx: Sender<Cmd>,
}

static HANDLE: OnceLock<Mutex<Handle>> = OnceLock::new();
static LOOPER: AtomicPtr<ALooper> = AtomicPtr::new(std::ptr::null_mut());

fn name_of(s: *const ASensor) -> String {
    unsafe { CStr::from_ptr(ASensor_getName(s)) }.to_string_lossy().trim().replace(' ', "_")
}

fn all() -> Vec<*const ASensor> {
    unsafe {
        let mgr = ASensorManager_getInstance();
        let mut list: *const *const ASensor = std::ptr::null();
        let n = if mgr.is_null() { 0 } else { ASensorManager_getSensorList(mgr, &mut list) };
        (0..n.max(0) as usize).map(|i| *list.add(i)).collect()
    }
}

/// How many values of an event a sensor of this type carries (the rest of the 16 floats is nothing).
fn values(kind: c_int) -> usize {
    match kind {
        5 | 6 | 8 | 12 | 13 | 18 | 19 | 22 | 25 | 27 => 1, // light, pressure, proximity, humidity, temperature, step detector/counter, tilt, pick up, orientation
        11 | 15 | 20 => 4,                                   // rotation vectors
        _ => 3,
    }
}

fn run(rx: std::sync::mpsc::Receiver<Cmd>) {
    unsafe {
        let looper = ALooper_prepare(1);
        LOOPER.store(looper, Ordering::Release);
        let mgr = ASensorManager_getInstance();
        let queue = ASensorManager_createEventQueue(mgr, looper, 3, std::ptr::null(), std::ptr::null_mut());
        if queue.is_null() {
            state::log("sensors: no event queue");
            return;
        }
        let list = all();
        let by_name: HashMap<String, *const ASensor> = list.iter().map(|&s| (name_of(s), s)).collect();
        let by_handle: HashMap<i32, (String, c_int)> = list.iter().map(|&s| (ASensor_getHandle(s), (name_of(s), ASensor_getType(s)))).collect();
        let mut on: Vec<String> = Vec::new();
        let mut ev: Vec<ASensorEvent> = (0..32).map(|_| std::mem::zeroed::<ASensorEvent>()).collect();
        loop {
            while let Ok(c) = rx.try_recv() {
                match c {
                    Cmd::On(n, hz) => {
                        if let Some(&s) = by_name.get(&n) {
                            let min = ASensor_getMinDelay(s).max(0) as f32;
                            let usec = (1_000_000.0 / hz.max(0.1)).max(min) as i32;
                            ASensorEventQueue_enableSensor(queue, s);
                            ASensorEventQueue_setEventRate(queue, s, usec);
                            if !on.contains(&n) {
                                on.push(n);
                            }
                        }
                    }
                    Cmd::Off(n) => {
                        if let Some(&s) = by_name.get(&n) {
                            ASensorEventQueue_disableSensor(queue, s);
                        }
                        on.retain(|x| *x != n);
                    }
                    Cmd::OffAll => {
                        for n in on.drain(..) {
                            if let Some(&s) = by_name.get(&n) {
                                ASensorEventQueue_disableSensor(queue, s);
                            }
                        }
                    }
                }
            }
            let (mut fd, mut events, mut data) = (0, 0, std::ptr::null_mut());
            let ident = ALooper_pollOnce(-1, &mut fd, &mut events, &mut data); // no timeout: with nothing on, nothing wakes it; the commands are taken first, so one sent before this thread was ready is not lost
            if ident == 3 {
                loop {
                    let n = ASensorEventQueue_getEvents(queue, ev.as_mut_ptr(), ev.len());
                    if n <= 0 {
                        break;
                    }
                    for e in &ev[..n as usize] {
                        let Some((name, kind)) = by_handle.get(&e.sensor) else { continue };
                        let mut line = format!("s {} {}", name, e.timestamp);
                        if *kind == 19 {
                            // the step counter is an unsigned 64-bit count, not a float
                            let bytes = [e.data[0].to_bits().to_le_bytes(), e.data[1].to_bits().to_le_bytes()].concat();
                            line.push_str(&format!(" {}", u64::from_le_bytes(bytes[..8].try_into().unwrap())));
                        } else {
                            for v in &e.data[..values(*kind)] {
                                line.push_str(&format!(" {v:.5}"));
                            }
                        }
                        net::send_event(state::get(), &line);
                    }
                }
            }
        }
    }
}

fn handle() -> &'static Mutex<Handle> {
    HANDLE.get_or_init(|| {
        let (tx, rx) = channel();
        std::thread::Builder::new().name("scr-sensors".into()).spawn(move || run(rx)).ok();
        Mutex::new(Handle { tx })
    })
}

fn send(c: Cmd) {
    let _ = handle().lock().unwrap().tx.send(c);
    let l = LOOPER.load(Ordering::Acquire);
    if !l.is_null() {
        unsafe { ALooper_wake(l) };
    }
}

/// Starts a sensor by the name `info` gives. False if there is none of that name.
pub fn on(name: &str, hz: f32) -> bool {
    if !all().iter().any(|&s| name_of(s) == name) {
        return false;
    }
    send(Cmd::On(name.to_string(), hz));
    true
}

pub fn off(name: &str) {
    send(Cmd::Off(name.to_string()));
}

/// The session ended: everything off (only if the thread was ever started).
pub fn off_all() {
    if HANDLE.get().is_some() {
        send(Cmd::OffAll);
    }
}
