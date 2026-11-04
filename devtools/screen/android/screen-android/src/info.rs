//! What the device says about itself (the control line `info`, docs/link.md): identity, memory, display, battery, every sensor, every camera. Read through the NDK's C
//! API and /proc and /sys (no Java); a thing that cannot be read is left out, not guessed. One `key value...` per line.
use crate::ffi::*;
use crate::state::Shared;
use std::ffi::{CStr, c_char, c_int};
use std::fmt::Write;
use std::sync::atomic::Ordering;

#[link(name = "android")]
unsafe extern "C" {
    fn ASensorManager_getSensorList(m: *mut ASensorManager, list: *mut *const *const ASensor) -> c_int;
    fn ASensor_getName(s: *const ASensor) -> *const c_char;
    fn ASensor_getVendor(s: *const ASensor) -> *const c_char;
    fn ASensor_getType(s: *const ASensor) -> c_int;
    fn ASensor_getMinDelay(s: *const ASensor) -> c_int;
    fn ASensor_getResolution(s: *const ASensor) -> f32;
}

enum ACameraManager {}
enum ACameraMetadata {}

#[repr(C)]
struct ACameraIdList {
    num_cameras: c_int,
    camera_ids: *const *const c_char,
}

#[repr(C)]
struct ConstEntry {
    tag: u32,
    kind: u8,
    count: u32,
    data: *const u8,
}

#[link(name = "camera2ndk")]
unsafe extern "C" {
    fn ACameraManager_create() -> *mut ACameraManager;
    fn ACameraManager_delete(m: *mut ACameraManager);
    fn ACameraManager_getCameraIdList(m: *mut ACameraManager, list: *mut *mut ACameraIdList) -> c_int;
    fn ACameraManager_deleteCameraIdList(list: *mut ACameraIdList);
    fn ACameraManager_getCameraCharacteristics(m: *mut ACameraManager, id: *const c_char, out: *mut *mut ACameraMetadata) -> c_int;
    fn ACameraMetadata_getConstEntry(m: *const ACameraMetadata, tag: u32, entry: *mut ConstEntry) -> c_int;
    fn ACameraMetadata_free(m: *mut ACameraMetadata);
}

const ACAMERA_LENS_FACING: u32 = 0x8_0005;
const ACAMERA_FLASH_INFO_AVAILABLE: u32 = 0x5_0000; // the section FLASH_INFO is the 5th of the NDK's enum, LENS the 8th (facing 0x80005)

fn prop(name: &CStr) -> String {
    let mut buf = [0u8; 92];
    let n = unsafe { __system_property_get(name.as_ptr(), buf.as_mut_ptr().cast()) };
    String::from_utf8_lossy(&buf[..n.max(0) as usize]).trim().to_string()
}

fn cstr(p: *const c_char) -> String {
    if p.is_null() { String::new() } else { unsafe { CStr::from_ptr(p) }.to_string_lossy().trim().replace(' ', "_") }
}

fn sys(path: &str) -> Option<String> {
    std::fs::read_to_string(path).ok().map(|s| s.trim().to_string()).filter(|s| !s.is_empty())
}

fn ram_mb() -> Option<u64> {
    let m = std::fs::read_to_string("/proc/meminfo").ok()?;
    let kb: u64 = m.lines().find(|l| l.starts_with("MemTotal:"))?.split_whitespace().nth(1)?.parse().ok()?;
    Some(kb / 1024)
}

/// Does any camera have a flash? (the `torch` capability)
pub fn has_flash() -> bool {
    unsafe {
        let cm = ACameraManager_create();
        if cm.is_null() {
            return false;
        }
        let mut ids: *mut ACameraIdList = std::ptr::null_mut();
        let mut found = false;
        if ACameraManager_getCameraIdList(cm, &mut ids) == 0 && !ids.is_null() {
            for i in 0..(*ids).num_cameras.max(0) as usize {
                let id = *(*ids).camera_ids.add(i);
                let mut meta: *mut ACameraMetadata = std::ptr::null_mut();
                if ACameraManager_getCameraCharacteristics(cm, id, &mut meta) == 0 && !meta.is_null() {
                    let mut f = ConstEntry { tag: 0, kind: 0, count: 0, data: std::ptr::null() };
                    if ACameraMetadata_getConstEntry(meta, ACAMERA_FLASH_INFO_AVAILABLE, &mut f) == 0 && f.count > 0 && !f.data.is_null() && *f.data != 0 {
                        found = true;
                    }
                    ACameraMetadata_free(meta);
                }
            }
            ACameraManager_deleteCameraIdList(ids);
        }
        ACameraManager_delete(cm);
        found
    }
}

pub fn lines(sh: &Shared) -> String {
    let mut o = String::new();
    for (k, p) in [
        ("manufacturer", c"ro.product.manufacturer"),
        ("model", c"ro.product.model"),
        ("device", c"ro.product.device"),
        ("android", c"ro.build.version.release"),
        ("sdk", c"ro.build.version.sdk"),
        ("abi", c"ro.product.cpu.abi"),
        ("hardware", c"ro.hardware"),
    ] {
        let v = prop(p);
        if !v.is_empty() {
            let _ = writeln!(o, "{k} {}", v.replace(' ', "_"));
        }
    }
    if let Some(r) = ram_mb() {
        let _ = writeln!(o, "ram_mb {r}");
    }
    let (w, h) = (sh.win_w.load(Ordering::Relaxed), sh.win_h.load(Ordering::Relaxed));
    let dpi = prop(c"ro.sf.lcd_density");
    let _ = writeln!(o, "display {w}x{h} {}", if dpi.is_empty() { "0" } else { &dpi });
    // the battery: level %, status, temperature in tenths of a degree
    if let Some(b) = crate::aoa::battery() {
        let _ = writeln!(o, "battery {} {} {} {}", b[0], b[1], b[2], b[3]); // level %, status (2 charging, 3 discharging, 4 not charging, 5 full), tenths of a degree, plugged (0 none, 1 AC, 2 USB, 4 wireless)
    } else if let Some(level) = sys("/sys/class/power_supply/battery/capacity") {
        let status = sys("/sys/class/power_supply/battery/status").unwrap_or_else(|| "unknown".into()).replace(' ', "_");
        let temp = sys("/sys/class/power_supply/battery/temp").unwrap_or_else(|| "0".into());
        let _ = writeln!(o, "battery {level} {status} {temp}");
    }
    unsafe {
        let mgr = ASensorManager_getInstance();
        let mut list: *const *const ASensor = std::ptr::null();
        let n = if mgr.is_null() { 0 } else { ASensorManager_getSensorList(mgr, &mut list) };
        for i in 0..n.max(0) as usize {
            let s = *list.add(i);
            let _ = writeln!(o, "sensor {} {} {} {} {:.6}", cstr(ASensor_getName(s)), cstr(ASensor_getVendor(s)), ASensor_getType(s), ASensor_getMinDelay(s), ASensor_getResolution(s));
        }
        let cm = ACameraManager_create();
        if !cm.is_null() {
            let mut ids: *mut ACameraIdList = std::ptr::null_mut();
            if ACameraManager_getCameraIdList(cm, &mut ids) == 0 && !ids.is_null() {
                for i in 0..(*ids).num_cameras.max(0) as usize {
                    let id = *(*ids).camera_ids.add(i);
                    let mut meta: *mut ACameraMetadata = std::ptr::null_mut();
                    let (mut facing, mut flash) = ("unknown", "no");
                    if ACameraManager_getCameraCharacteristics(cm, id, &mut meta) == 0 && !meta.is_null() {
                        let mut e = ConstEntry { tag: 0, kind: 0, count: 0, data: std::ptr::null() };
                        if ACameraMetadata_getConstEntry(meta, ACAMERA_LENS_FACING, &mut e) == 0 && e.count > 0 && !e.data.is_null() {
                            facing = match *e.data { 0 => "front", 1 => "back", 2 => "external", _ => "unknown" };
                        }
                        let mut f = ConstEntry { tag: 0, kind: 0, count: 0, data: std::ptr::null() };
                        if ACameraMetadata_getConstEntry(meta, ACAMERA_FLASH_INFO_AVAILABLE, &mut f) == 0 && f.count > 0 && !f.data.is_null() && *f.data != 0 {
                            flash = "yes";
                        }
                        ACameraMetadata_free(meta);
                    }
                    let _ = writeln!(o, "camera {} {facing} flash={flash}", cstr(id));
                }
                ACameraManager_deleteCameraIdList(ids);
            }
            ACameraManager_delete(cm);
        }
    }
    o
}
