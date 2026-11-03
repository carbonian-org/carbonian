//! The cable: Android devices through the Open Accessory protocol (devtools/usb-aoa). The bus says when a device comes or goes (libusb's hotplug, in one thread
//! that waits for it: no polling); each device gets a thread that switches it into accessory mode if it is not, claims it, reads its frames and registers it
//! once the app on it has answered `hello`. A device that fails is tried again after a wait that grows (a phone without the app must not be asked every few seconds).
use crate::dev::{Dev, FrameBuf, Info, Out};
use crate::reg::Registry;
use rusb::{Context, Device, DeviceHandle, Direction, Hotplug, HotplugBuilder, Recipient, RequestType, TransferType, UsbContext, request_type};
use std::collections::HashMap;
use std::io;
use std::sync::mpsc::{Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Android makers' vendor ids: a phone in "charging only" shows no adb or MTP interface and is still a candidate.
const VENDORS: [u16; 16] = [0x04e8, 0x18d1, 0x22b8, 0x2717, 0x12d1, 0x0bb4, 0x1004, 0x0fce, 0x2a70, 0x22d9, 0x2d95, 0x05c6, 0x0e8d, 0x19d2, 0x0489, 0x1949];

fn is_accessory(vid: u16, pid: u16) -> bool {
    vid == 0x18d1 && (pid & 0xfff0) == 0x2d00
}

fn phone_like<T: UsbContext>(d: &Device<T>) -> bool {
    let Ok(desc) = d.device_descriptor() else { return false };
    if is_accessory(desc.vendor_id(), desc.product_id()) {
        return true;
    }
    if desc.class_code() == 9 {
        return false; // a hub
    }
    if VENDORS.contains(&desc.vendor_id()) {
        return true;
    }
    let Ok(cfg) = d.active_config_descriptor() else { return false };
    cfg.interfaces().any(|i| i.descriptors().any(|x| (x.class_code() == 0xff && x.sub_class_code() == 0x42) || x.class_code() == 6)) // adb, MTP/PTP
}

/// Where it is plugged: usb:BUS-PORT.PORT (the same after the device comes back as an accessory).
fn key_of<T: UsbContext>(d: &Device<T>) -> String {
    let ports: Vec<String> = d.port_numbers().unwrap_or_default().iter().map(u8::to_string).collect();
    format!("usb:{}-{}", d.bus_number(), ports.join("."))
}

fn find<T: UsbContext>(ctx: &T, key: &str, accessory: bool) -> Option<Device<T>> {
    ctx.devices().ok()?.iter().find(|d| {
        d.device_descriptor().is_ok_and(|x| is_accessory(x.vendor_id(), x.product_id()) == accessory) && key_of(d) == key
    })
}

const T1: Duration = Duration::from_secs(1);

/// AOA's three requests: the protocol version, the identification strings (what the app's attach filter matches: Carbonian / Screen / 1), start.
fn switch(h: &DeviceHandle<Context>) -> bool {
    let mut v = [0u8; 2];
    let rt_in = request_type(Direction::In, RequestType::Vendor, Recipient::Device);
    let rt_out = request_type(Direction::Out, RequestType::Vendor, Recipient::Device);
    if h.read_control(rt_in, 51, 0, 0, &mut v, T1).ok() != Some(2) || u16::from_le_bytes(v) < 1 {
        return false;
    }
    for (i, s) in ["Carbonian", "Screen", "Carbonian Link", "1", "https://carbonian.org", "0001"].iter().enumerate() {
        let mut b = s.as_bytes().to_vec();
        b.push(0);
        if h.write_control(rt_out, 52, 0, i as u16, &b, T1).is_err() {
            return false;
        }
    }
    h.write_control(rt_out, 53, 0, 0, &[], T1).is_ok()
}

struct UsbOut {
    h: Arc<DeviceHandle<Context>>,
    ep: u8,
    lock: Mutex<()>,
}

impl Out for UsbOut {
    fn write(&self, data: &[u8]) -> io::Result<()> {
        let _g = self.lock.lock().unwrap();
        let mut off = 0;
        while off < data.len() {
            match self.h.write_bulk(self.ep, &data[off..], Duration::from_secs(3)) {
                Ok(0) => return Err(io::ErrorKind::TimedOut.into()), // a device that takes nothing for 3 s is gone
                Ok(n) => off += n,
                Err(rusb::Error::Timeout) => return Err(io::ErrorKind::TimedOut.into()),
                Err(e) => return Err(io::Error::other(e)),
            }
        }
        Ok(())
    }
}

enum End {
    NotThere,
    NoApp,
    Served(Duration),
}

fn run_device(ctx: &Context, key: &str, reg: &Arc<Registry>) -> End {
    let h = match find(ctx, key, true) {
        Some(d) => d.open(),
        None => {
            let Some(d) = find(ctx, key, false) else { return End::NotThere };
            let Ok(h) = d.open() else { return End::NotThere };
            let ok = switch(&h);
            drop(h);
            if !ok {
                return End::NotThere; // no AOA here
            }
            let mut found = None;
            for _ in 0..60 {
                std::thread::sleep(Duration::from_millis(200));
                if let Some(d) = find(ctx, key, true) {
                    found = Some(d.open());
                    break;
                }
            }
            match found {
                Some(r) => r,
                None => return End::NoApp,
            }
        }
    };
    let Ok(h) = h else { return End::NotThere };
    let dev = h.device();
    let Ok(cfg) = dev.active_config_descriptor() else { return End::NotThere };
    let mut ifn = None;
    for i in cfg.interfaces() {
        for d in i.descriptors() {
            let (mut ein, mut eout) = (None, None);
            for e in d.endpoint_descriptors() {
                if e.transfer_type() == TransferType::Bulk {
                    if e.direction() == Direction::In { ein = Some(e.address()) } else { eout = Some(e.address()) }
                }
            }
            if let (Some(a), Some(b)) = (ein, eout) {
                if d.sub_class_code() != 0x42 && ifn.is_none() {
                    ifn = Some((d.interface_number(), a, b));
                }
            }
        }
    }
    let Some((iface, ep_in, ep_out)) = ifn else { return End::NotThere };
    let _ = h.set_auto_detach_kernel_driver(true);
    if h.claim_interface(iface).is_err() {
        return End::NotThere;
    }
    let h = Arc::new(h);
    let info = Info { key: key.into(), ..Info::default() };
    let device = Dev::new(info, Box::new(UsbOut { h: h.clone(), ep: ep_out, lock: Mutex::new(()) }));
    let started = Instant::now();
    let (done_tx, done_rx) = channel::<()>();
    let (rd, rdev) = (h.clone(), device.clone());
    let reader = std::thread::Builder::new()
        .name("link-usb-rx".into())
        .spawn(move || {
            let mut fb = FrameBuf::default();
            let mut buf = vec![0u8; 65536];
            'read: while !rdev.gone.load(std::sync::atomic::Ordering::Relaxed) {
                match rd.read_bulk(ep_in, &mut buf, Duration::from_secs(2)) {
                    Ok(n) => {
                        fb.push(&buf[..n]);
                        loop {
                            match fb.next() {
                                Ok(Some((ch, p))) => rdev.on_frame(ch, &p),
                                Ok(None) => break,
                                Err(()) => break 'read, // the stream is lost
                            }
                        }
                    }
                    Err(rusb::Error::Timeout) => {}
                    Err(_) => break,
                }
            }
            rdev.mark_gone();
            let _ = done_tx.send(());
        })
        .ok();
    // the app answers when it is open (the attach filter opens it): asked every few seconds for a minute
    let mut hello = None;
    for tries in 0..20 {
        if device.gone.load(std::sync::atomic::Ordering::Relaxed) {
            break;
        }
        if let Ok(lines) = device.request("hello", Duration::from_secs(3)) {
            if let Some(i) = lines.iter().find_map(|l| Info::from_hello(l, key)) {
                // an app that has no window yet says 0x0 (it was just opened): asked again, and taken as it is only when the minute is nearly out
                if i.size.0 > 0 && i.size.1 > 0 || tries >= 15 {
                    hello = Some(i);
                    break;
                }
            }
        }
        std::thread::sleep(Duration::from_secs(2));
    }
    let end = if let Some(i) = hello {
        eprintln!("carbonian-linkd: {} {} ({}), caps {}", key, i.model, i.id, i.caps.join(","));
        *device.info.lock().unwrap() = i;
        reg.add(device.clone());
        let _ = done_rx.recv(); // until the cable goes
        reg.remove(&device);
        eprintln!("carbonian-linkd: {key} left");
        End::Served(started.elapsed())
    } else {
        device.mark_gone();
        End::NoApp
    };
    device.mark_gone();
    if let Some(r) = reader {
        let _ = r.join();
    }
    let _ = h.release_interface(iface);
    end
}

struct Wake(Sender<()>);

impl<T: UsbContext> Hotplug<T> for Wake {
    fn device_arrived(&mut self, _: Device<T>) {
        let _ = self.0.send(());
    }
    fn device_left(&mut self, _: Device<T>) {
        let _ = self.0.send(());
    }
}

struct Slot {
    running: bool,
    fails: u32,
    not_before: Instant,
}

/// The manager: wakes on the bus, starts a thread for each phone-like device that is not served. Never returns until `stop` is set.
pub fn run(reg: Arc<Registry>, stop: Arc<std::sync::atomic::AtomicBool>, wake: std::sync::mpsc::Receiver<()>, wake_tx: Sender<()>) {
    let Ok(ctx) = Context::new() else {
        eprintln!("carbonian-linkd: libusb would not start");
        return;
    };
    let _registration: Option<rusb::Registration<Context>> = if rusb::has_hotplug() {
        HotplugBuilder::new().enumerate(false).register(&ctx, Box::new(Wake(wake_tx.clone()))).ok()
    } else {
        eprintln!("carbonian-linkd: no hotplug here: the bus is looked at every 10 s");
        None
    };
    let polling = _registration.is_none();
    let ev_ctx = ctx.clone();
    let ev_stop = stop.clone();
    let events = std::thread::Builder::new()
        .name("link-usb-events".into())
        .spawn(move || {
            while !ev_stop.load(std::sync::atomic::Ordering::Relaxed) {
                if ev_ctx.handle_events(None).is_err() {
                    break;
                }
            }
        })
        .ok();
    let slots: Arc<Mutex<HashMap<String, Slot>>> = Arc::new(Mutex::new(HashMap::new()));
    while !stop.load(std::sync::atomic::Ordering::Relaxed) {
        let now = Instant::now();
        let mut next = now + if polling { Duration::from_secs(10) } else { Duration::from_secs(60) };
        let keys: Vec<String> = ctx.devices().map(|l| l.iter().filter(phone_like).map(|d| key_of(&d)).collect()).unwrap_or_default();
        {
            let mut s = slots.lock().unwrap();
            s.retain(|k, v| v.running || keys.contains(k)); // a device that is gone is forgotten
            for k in &keys {
                let slot = s.entry(k.clone()).or_insert(Slot { running: false, fails: 0, not_before: now });
                if slot.running {
                    continue;
                }
                if slot.not_before > now {
                    next = next.min(slot.not_before);
                    continue;
                }
                slot.running = true;
                let (key, reg, ctx2, slots2, wake_tx2) = (k.clone(), reg.clone(), ctx.clone(), slots.clone(), wake_tx.clone());
                std::thread::Builder::new()
                    .name("link-device".into())
                    .spawn(move || {
                        let end = run_device(&ctx2, &key, &reg);
                        let mut s = slots2.lock().unwrap();
                        if let Some(slot) = s.get_mut(&key) {
                            // a session that lasted is a success; a device with no AOA or no app waits longer each time
                            slot.fails = match end {
                                End::Served(d) if d > Duration::from_secs(10) => 0,
                                End::NotThere => 6, // not an Android accessory at all: rarely again
                                _ => (slot.fails + 1).min(6),
                            };
                            slot.not_before = Instant::now() + Duration::from_secs(2 << slot.fails).min(Duration::from_secs(300));
                            slot.running = false;
                        }
                        let _ = wake_tx2.send(());
                    })
                    .ok();
            }
        }
        let wait = next.saturating_duration_since(Instant::now());
        let _ = wake.recv_timeout(wait.max(Duration::from_millis(50)));
        while wake.try_recv().is_ok() {} // one pass for however many events
    }
    ctx.interrupt_handle_events();
    if let Some(e) = events {
        let _ = e.join();
    }
}
