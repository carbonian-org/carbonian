//! xr-pose-probe: records what the XR runtime gives for the head and both controllers (grip and aim poses), with a
//! guided sequence of motions, to judge the tracking on its own: no scene, no engine, no binding guesswork.
//!
//! An `OpenXR` session with Vulkan that submits empty frames (no layer: the headset shows black). A real session is
//! needed: a headless one is never focused (no action poses) and does not wake the runtime's on-demand tracking.
//! Every frame, each pose is located in the stage space (local when there is none) and written to a CSV with the
//! step it belongs to; the terminal shows a live line twice a second and, at the end, a summary per step and
//! device: how much of the time the position was tracked, the jitter while still, the path travelled.
//!
//!     xr-pose-probe [OUT.csv]        (default /var/tmp/carbonian-vr/poses-<unix time>.csv)
//!
//! Steps advance with Enter (the first one, "still", by itself after 15 s); q and Enter ends early.

use std::collections::BTreeMap;
use std::fs::File;
use std::io::{BufRead, BufWriter, Write};
use std::sync::mpsc;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use ash::vk::{self, Handle};
use openxr as xr;

const VIEW_TYPE: xr::ViewConfigurationType = xr::ViewConfigurationType::PRIMARY_STEREO;

/// The guided sequence: (label, instruction, seconds after which it ends by itself, 0 for Enter).
const STEPS: &[(&str, &str, u64)] = &[
    ("setup", "Wake both controllers (Oculus button). Put the headset on the desk where both sensors see it. Enter.", 0),
    ("still", "Do not touch anything: headset and controllers still on the desk (15 s).", 15),
    ("left_line", "LEFT controller: slide it 30 cm in a straight line along the desk edge and back, 3 times. Enter.", 0),
    ("right_line", "RIGHT controller: the same, 30 cm along the edge and back, 3 times. Enter.", 0),
    ("right_rotate", "RIGHT controller: rotate it in place (twist, tilt, turn) without moving it. Enter.", 0),
    ("right_occlude", "RIGHT controller: hide it behind your back 3 s and bring it back, twice. Enter.", 0),
    ("both_together", "Both controllers touching each other, move them together slowly. Enter.", 0),
    ("hmd_still_ctrl_move", "Headset still on the desk; wave both controllers in front of the sensors. Enter.", 0),
    ("walk", "Put the headset on, look around and walk the space for ~20 s. Enter (or ask for it).", 0),
];

/// One located pose (the four flags are `OpenXR`'s location bits).
#[allow(clippy::struct_excessive_bools)]
#[derive(Debug, Clone, Copy)]
struct Sample {
    p: [f32; 3],
    q: [f32; 4],
    pos_valid: bool,
    pos_tracked: bool,
    ori_valid: bool,
    ori_tracked: bool,
}

fn sample_of(loc: &xr::SpaceLocation) -> Sample {
    let f = loc.location_flags;
    let (p, o) = (loc.pose.position, loc.pose.orientation);
    Sample {
        p: [p.x, p.y, p.z],
        q: [o.x, o.y, o.z, o.w],
        pos_valid: f.contains(xr::SpaceLocationFlags::POSITION_VALID),
        pos_tracked: f.contains(xr::SpaceLocationFlags::POSITION_TRACKED),
        ori_valid: f.contains(xr::SpaceLocationFlags::ORIENTATION_VALID),
        ori_tracked: f.contains(xr::SpaceLocationFlags::ORIENTATION_TRACKED),
    }
}

/// Per step and device: counts, positions for jitter and path.
#[derive(Debug, Default)]
struct Stats {
    frames: u64,
    pos_tracked: u64,
    ori_valid: u64,
    path_m: f64,
    last: Option<[f32; 3]>,
    sum: [f64; 3],
    sum_sq: [f64; 3],
    valid_positions: u64,
}

impl Stats {
    fn add(&mut self, s: &Sample) {
        self.frames += 1;
        self.pos_tracked += u64::from(s.pos_tracked);
        self.ori_valid += u64::from(s.ori_valid);
        if s.pos_valid {
            if let Some(l) = self.last {
                let d: f64 = (0..3).map(|i| f64::from(s.p[i] - l[i]).powi(2)).sum::<f64>().sqrt();
                // a jump over 50 cm in one frame is a tracking glitch, not travel
                if d < 0.5 {
                    self.path_m += d;
                }
            }
            self.last = Some(s.p);
            for i in 0..3 {
                self.sum[i] += f64::from(s.p[i]);
                self.sum_sq[i] += f64::from(s.p[i]).powi(2);
            }
            self.valid_positions += 1;
        }
    }

    /// The position's standard deviation (all axes together), in millimetres.
    fn jitter_mm(&self) -> f64 {
        if self.valid_positions < 2 {
            return f64::NAN;
        }
        let n = self.valid_positions as f64;
        let var: f64 = (0..3).map(|i| self.sum_sq[i] / n - (self.sum[i] / n).powi(2)).sum();
        var.max(0.0).sqrt() * 1000.0
    }
}

struct Probe {
    out: BufWriter<File>,
    stats: BTreeMap<(usize, &'static str), Stats>,
    start: Instant,
}

impl Probe {
    fn record(&mut self, step: usize, device: &'static str, s: &Sample) -> std::io::Result<()> {
        writeln!(
            self.out,
            "{:.4},{},{},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{:.5},{},{},{},{}",
            self.start.elapsed().as_secs_f64(),
            STEPS[step].0,
            device,
            s.p[0],
            s.p[1],
            s.p[2],
            s.q[0],
            s.q[1],
            s.q[2],
            s.q[3],
            u8::from(s.pos_valid),
            u8::from(s.pos_tracked),
            u8::from(s.ori_valid),
            u8::from(s.ori_tracked)
        )?;
        self.stats.entry((step, device)).or_default().add(s);
        Ok(())
    }
}

fn path(instance: &xr::Instance, p: &str) -> xr::Path {
    instance.string_to_path(p).unwrap_or_else(|e| panic!("{p}: {e}"))
}

fn live_line(device: &str, s: &Sample) -> String {
    let flag = if s.pos_tracked {
        "6dof"
    } else if s.pos_valid {
        "pos?"
    } else if s.ori_valid {
        "3dof"
    } else {
        "----"
    };
    format!(
        "{device:>10} {flag} {:+7.1} {:+7.1} {:+7.1} cm",
        s.p[0] * 100.0,
        s.p[1] * 100.0,
        s.p[2] * 100.0
    )
}

#[allow(clippy::too_many_lines)]
fn main() {
    let out_path = std::env::args().nth(1).unwrap_or_else(|| {
        let t = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
        format!("/var/tmp/carbonian-vr/poses-{t}.csv")
    });

    // SAFETY: loads the system's OpenXR loader (libopenxr_loader.so), which honours XR_RUNTIME_JSON.
    let entry = unsafe { xr::Entry::load(&()) }.expect("no OpenXR loader (libopenxr-loader1)");
    let available = entry.enumerate_extensions().expect("OpenXR extensions");
    assert!(available.khr_vulkan_enable2, "the runtime has no XR_KHR_vulkan_enable2");
    let mut exts = xr::ExtensionSet::default();
    exts.khr_vulkan_enable2 = true;
    let instance = entry
        .create_instance(
            &xr::ApplicationInfo {
                application_name: "xr-pose-probe",
                application_version: 1,
                engine_name: "carbonian",
                engine_version: 1,
                api_version: xr::Version::new(1, 0, 0),
            },
            &exts,
            &[],
            &(),
        )
        .expect("OpenXR instance (is carbonian-vr running?)");
    let props = instance.properties().expect("runtime properties");
    println!("runtime: {} {}", props.runtime_name, props.runtime_version);
    let system = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY).expect("no headset");
    let blend = instance.enumerate_environment_blend_modes(system, VIEW_TYPE).expect("blend modes")[0];
    let _reqs = instance.graphics_requirements::<xr::Vulkan>(system).expect("Vulkan requirements");

    // A minimal Vulkan device: the session needs one, nothing is drawn with it.
    // SAFETY: Vulkan objects made through the runtime (xrCreateVulkan*KHR), used only to create the session.
    let (vk_instance, vk_physical, vk_device, queue_family) = unsafe {
        let vk_entry = ash::Entry::load().expect("no Vulkan loader");
        let app = vk::ApplicationInfo::default().api_version(vk::make_api_version(0, 1, 1, 0));
        #[allow(clippy::missing_transmute_annotations)]
        let raw_instance = instance
            .create_vulkan_instance(
                system,
                std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                std::ptr::from_ref(&vk::InstanceCreateInfo::default().application_info(&app)).cast(),
            )
            .expect("XR: Vulkan instance")
            .map_err(vk::Result::from_raw)
            .expect("Vulkan instance");
        let vk_instance = ash::Instance::load(vk_entry.static_fn(), vk::Instance::from_raw(raw_instance as _));
        let vk_physical = vk::PhysicalDevice::from_raw(
            instance.vulkan_graphics_device(system, vk_instance.handle().as_raw() as _).expect("XR: Vulkan device") as _,
        );
        let queue_family = vk_instance
            .get_physical_device_queue_family_properties(vk_physical)
            .iter()
            .position(|q| q.queue_flags.contains(vk::QueueFlags::GRAPHICS))
            .expect("no graphics queue") as u32;
        let priorities = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&priorities)];
        #[allow(clippy::missing_transmute_annotations)]
        let raw_device = instance
            .create_vulkan_device(
                system,
                std::mem::transmute(vk_entry.static_fn().get_instance_proc_addr),
                vk_physical.as_raw() as _,
                std::ptr::from_ref(&vk::DeviceCreateInfo::default().queue_create_infos(&queues)).cast(),
            )
            .expect("XR: Vulkan device")
            .map_err(vk::Result::from_raw)
            .expect("Vulkan device");
        (vk_instance, vk_physical, raw_device, queue_family)
    };

    // SAFETY: the handles above belong together and outlive the session.
    let (session, mut frame_wait, mut frame_stream) = unsafe {
        instance.create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: vk_instance.handle().as_raw() as _,
                physical_device: vk_physical.as_raw() as _,
                device: vk_device.cast(),
                queue_family_index: queue_family,
                queue_index: 0,
            },
        )
    }
    .expect("OpenXR session");

    // Grip and aim poses of both hands, suggested for the Touch (and the simple controller as a fallback).
    let hands = [path(&instance, "/user/hand/left"), path(&instance, "/user/hand/right")];
    let set = instance.create_action_set("probe", "pose probe", 0).expect("action set");
    let grip = set.create_action::<xr::Posef>("grip", "Grip pose", &hands).expect("grip action");
    let aim = set.create_action::<xr::Posef>("aim", "Aim pose", &hands).expect("aim action");
    for profile in ["/interaction_profiles/oculus/touch_controller", "/interaction_profiles/khr/simple_controller"] {
        let bindings = [
            xr::Binding::new(&grip, path(&instance, "/user/hand/left/input/grip/pose")),
            xr::Binding::new(&grip, path(&instance, "/user/hand/right/input/grip/pose")),
            xr::Binding::new(&aim, path(&instance, "/user/hand/left/input/aim/pose")),
            xr::Binding::new(&aim, path(&instance, "/user/hand/right/input/aim/pose")),
        ];
        if let Err(e) = instance.suggest_interaction_profile_bindings(path(&instance, profile), &bindings) {
            eprintln!("bindings for {profile}: {e}");
        }
    }
    session.attach_action_sets(&[&set]).expect("attach actions");
    let spaces = [
        ("left_grip", grip.create_space(&session, hands[0], xr::Posef::IDENTITY).expect("space")),
        ("left_aim", aim.create_space(&session, hands[0], xr::Posef::IDENTITY).expect("space")),
        ("right_grip", grip.create_space(&session, hands[1], xr::Posef::IDENTITY).expect("space")),
        ("right_aim", aim.create_space(&session, hands[1], xr::Posef::IDENTITY).expect("space")),
    ];
    let base = session
        .create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY)
        .or_else(|_| session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY))
        .expect("reference space");
    let view = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY).expect("view space");

    let mut probe = Probe {
        out: BufWriter::new(File::create(&out_path).unwrap_or_else(|e| panic!("{out_path}: {e}"))),
        stats: BTreeMap::new(),
        start: Instant::now(),
    };
    writeln!(probe.out, "t_s,step,device,px,py,pz,qx,qy,qz,qw,pos_valid,pos_tracked,ori_valid,ori_tracked").ok();
    println!("recording to {out_path}");

    // Enter on stdin advances a step; "q" ends.
    let (tx, rx) = mpsc::channel::<String>();
    std::thread::spawn(move || {
        for line in std::io::stdin().lock().lines() {
            if tx.send(line.unwrap_or_default()).is_err() {
                break;
            }
        }
    });

    let mut step = 0usize;
    let mut step_started = Instant::now();
    println!("\n[{}/{}] {}", step + 1, STEPS.len(), STEPS[step].1);
    let mut last_live = Instant::now();
    let mut running = false;
    let mut event_buffer = xr::EventDataBuffer::new();

    'main: loop {
        while let Some(event) = instance.poll_event(&mut event_buffer).expect("events") {
            if let xr::Event::SessionStateChanged(e) = event {
                match e.state() {
                    xr::SessionState::READY => {
                        session.begin(VIEW_TYPE).expect("begin session");
                        running = true;
                    }
                    xr::SessionState::STOPPING => {
                        session.end().ok();
                        running = false;
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => break 'main,
                    _ => {}
                }
            }
        }

        // Steps: Enter (or the timer of a timed step) moves on; q ends.
        let mut advance = STEPS[step].2 > 0 && step_started.elapsed() >= Duration::from_secs(STEPS[step].2);
        while let Ok(line) = rx.try_recv() {
            if line.trim() == "q" {
                break 'main;
            }
            advance = true;
        }
        if advance {
            step += 1;
            if step == STEPS.len() {
                break;
            }
            step_started = Instant::now();
            println!("\n[{}/{}] {}", step + 1, STEPS.len(), STEPS[step].1);
        }

        if !running {
            std::thread::sleep(Duration::from_millis(50));
            continue;
        }

        let frame = frame_wait.wait().expect("wait frame");
        frame_stream.begin().expect("begin frame");
        let t = frame.predicted_display_time;
        session.sync_actions(&[(&set).into()]).ok();

        let mut live = Vec::new();
        if let Ok(loc) = view.locate(&base, t) {
            let s = sample_of(&loc);
            probe.record(step, "head", &s).ok();
            live.push(live_line("head", &s));
        }
        for (name, space) in &spaces {
            if let Ok(loc) = space.locate(&base, t) {
                let s = sample_of(&loc);
                probe.record(step, name, &s).ok();
                if name.ends_with("grip") {
                    live.push(live_line(name, &s));
                }
            }
        }
        // empty frame: no layer, the headset shows black
        frame_stream.end(t, blend, &[]).expect("end frame");

        if last_live.elapsed() >= Duration::from_millis(500) {
            last_live = Instant::now();
            print!("\r{}   ", live.join(" | "));
            std::io::stdout().flush().ok();
        }
    }

    probe.out.flush().ok();
    println!("\n\nsummary ({out_path}):");
    println!("{:<20} {:>11} {:>7} {:>9} {:>11} {:>9}", "step", "device", "frames", "6dof %", "jitter mm", "path m");
    for ((s, device), st) in &probe.stats {
        if device.ends_with("aim") {
            continue;
        }
        println!(
            "{:<20} {:>11} {:>7} {:>8.1}% {:>11.2} {:>9.2}",
            STEPS[*s].0,
            device,
            st.frames,
            100.0 * st.pos_tracked as f64 / st.frames.max(1) as f64,
            st.jitter_mm(),
            st.path_m
        );
    }
    drop(session);
}
