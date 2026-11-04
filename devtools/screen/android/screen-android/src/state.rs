//! What the threads share.
use crate::ffi::*;
use std::io::Write;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicPtr};
use std::sync::{Mutex, OnceLock};

pub struct Shared {
    pub data_path: String,
    /// This device's id: made at the first run, kept (the Dell names the screen by it: the address of a cable says nothing).
    pub id: String,
    /// Where the lines the device says on its own go (touches, keys, sensors, battery): the session with the Dell, while there is one.
    pub out: Mutex<Option<Box<dyn Write + Send>>>,
    /// What the Dell asked for: touches (`touch on`), buttons (`keys on`), the battery (`battery on`).
    pub touch_on: AtomicBool,
    pub keys_on: AtomicBool,
    pub battery_on: AtomicBool,
    pub reader: AtomicPtr<AImageReader>,
    pub win_w: AtomicI32,
    pub win_h: AtomicI32,
    /// The picture's size, as the Dell said it (`size WxH`): 0 until then, then the window's.
    pub vid_w: AtomicI32,
    pub vid_h: AtomicI32,
    /// 0 contain (the whole picture, bars if the shapes differ), 1 cover (fills, cuts), 2 stretch.
    pub fit: AtomicI32,
    /// The codec the Dell says it sends (`codec NAME`): 0 h264, 1 hevc.
    pub codec: AtomicI32,
    /// What this device decodes, found once: `h264,hevc`.
    pub codecs: OnceLock<String>,
    /// What this device can do now: `screen,info,sensors,keys,battery` and `torch` if a camera has a flash.
    pub caps: OnceLock<String>,
}

static SHARED: OnceLock<Shared> = OnceLock::new();

fn make_id(path: &str) -> String {
    let file = format!("{}/id.txt", path);
    if let Ok(t) = std::fs::read_to_string(&file) {
        let t = t.trim();
        if t.len() == 16 {
            return t.to_string();
        }
    }
    let mut b = [0u8; 8];
    if let Ok(mut f) = std::fs::File::open("/dev/urandom") {
        use std::io::Read;
        let _ = f.read_exact(&mut b);
    }
    let id: String = b.iter().map(|x| format!("{:02x}", x)).collect();
    let _ = std::fs::write(&file, &id);
    id
}

pub fn init(data_path: String) -> &'static Shared {
    SHARED.get_or_init(|| Shared {
        id: make_id(&data_path),
        data_path,
        out: Mutex::new(None),
        touch_on: AtomicBool::new(false),
        keys_on: AtomicBool::new(false),
        battery_on: AtomicBool::new(false),
        reader: AtomicPtr::new(std::ptr::null_mut()),
        win_w: AtomicI32::new(0),
        win_h: AtomicI32::new(0),
        vid_w: AtomicI32::new(0),
        vid_h: AtomicI32::new(0),
        fit: AtomicI32::new(0),
        codec: AtomicI32::new(0),
        codecs: OnceLock::new(),
        caps: OnceLock::new(),
    })
}

pub fn get() -> &'static Shared {
    SHARED.get().expect("state not initialised")
}

pub fn log(msg: &str) {
    let c = std::ffi::CString::new(msg.replace('\0', " ")).unwrap();
    unsafe { __android_log_write(4, c"screen-android".as_ptr(), c.as_ptr()) };
}

pub fn model() -> String {
    let mut buf = [0u8; 92];
    let n = unsafe { __system_property_get(c"ro.product.model".as_ptr(), buf.as_mut_ptr()) };
    String::from_utf8_lossy(&buf[..n.max(0) as usize]).replace(' ', "_")
}
