//! carbonian-vr-home: Carbonian's VR home (docs/vr.md, "The shell moves into VR"). carbonian-shell starts it on
//! `carbonian-ctl vr home on` and feeds it the terminal's picture (link.rs); it opens an OpenXR session and shows a
//! floor in the palette with a ruler, and the terminal as a panel in front of the head, both as quad layers the
//! runtime composites. The shell keeps its seat: typing goes to the same tmux. Controllers: grip holds the panel
//! (it follows the hand, upright), the stick while holding pushes it away or brings it near (forward/back) and
//! sizes it (sideways), the left menu button recenters. When another VR app takes the focus the home steps aside.
//!
//! A process of its own on purpose: Vulkan inside the compositor took the desktop's EGL down on NVIDIA; here a
//! failure ends the home, never the desktop.

mod floor;
mod gpu;
mod link;

use openxr as xr;
use std::time::{Duration, Instant};

const PANEL_DISTANCE: f32 = 1.3;
const PANEL_WIDTH: f32 = 1.5;
const PANEL_DROP: f32 = 0.12;

// --- pose math -----------------------------------------------------------------------------------------------------

fn qmul(a: xr::Quaternionf, b: xr::Quaternionf) -> xr::Quaternionf {
    xr::Quaternionf {
        x: a.w * b.x + a.x * b.w + a.y * b.z - a.z * b.y,
        y: a.w * b.y - a.x * b.z + a.y * b.w + a.z * b.x,
        z: a.w * b.z + a.x * b.y - a.y * b.x + a.z * b.w,
        w: a.w * b.w - a.x * b.x - a.y * b.y - a.z * b.z,
    }
}

fn qinv(q: xr::Quaternionf) -> xr::Quaternionf {
    xr::Quaternionf { x: -q.x, y: -q.y, z: -q.z, w: q.w }
}

fn qrot(q: xr::Quaternionf, v: xr::Vector3f) -> xr::Vector3f {
    let p = qmul(qmul(q, xr::Quaternionf { x: v.x, y: v.y, z: v.z, w: 0.0 }), qinv(q));
    xr::Vector3f { x: p.x, y: p.y, z: p.z }
}

fn pose_mul(a: xr::Posef, b: xr::Posef) -> xr::Posef {
    let t = qrot(a.orientation, b.position);
    xr::Posef {
        orientation: qmul(a.orientation, b.orientation),
        position: xr::Vector3f { x: a.position.x + t.x, y: a.position.y + t.y, z: a.position.z + t.z },
    }
}

fn pose_inv(a: xr::Posef) -> xr::Posef {
    let qi = qinv(a.orientation);
    let t = qrot(qi, a.position);
    xr::Posef { orientation: qi, position: xr::Vector3f { x: -t.x, y: -t.y, z: -t.z } }
}

fn yaw_quat(yaw: f32) -> xr::Quaternionf {
    xr::Quaternionf { x: 0.0, y: (yaw / 2.0).sin(), z: 0.0, w: (yaw / 2.0).cos() }
}

/// Only the yaw of an orientation: the panel stands upright, as a screen on a desk.
fn upright(q: xr::Quaternionf) -> xr::Quaternionf {
    let f = qrot(q, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
    yaw_quat((-f.x).atan2(-f.z))
}

fn path(instance: &xr::Instance, p: &str) -> xr::Path {
    instance.string_to_path(p).expect("OpenXR path")
}

// --- the home --------------------------------------------------------------------------------------------------------

struct Panel {
    pose: xr::Posef,
    width: f32,
    /// The curve: the cylinder's radius, its axis this far behind the panel (the head, when placed).
    radius: f32,
    placed: bool,
}

impl Panel {
    /// In front of where the head looks (its yaw), a little under the eyes, facing it.
    fn place(&mut self, head: xr::Posef) {
        let f = qrot(head.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
        let n = (f.x * f.x + f.z * f.z).sqrt().max(1e-3);
        let (fx, fz) = (f.x / n, f.z / n);
        self.pose = xr::Posef {
            orientation: yaw_quat((-fx).atan2(-fz)),
            position: xr::Vector3f {
                x: head.position.x + fx * PANEL_DISTANCE,
                y: head.position.y - PANEL_DROP,
                z: head.position.z + fz * PANEL_DISTANCE,
            },
        };
        self.placed = true;
    }
}

fn main() {
    let mut link = link::Link::from_env();
    if link.is_none() {
        eprintln!("carbonian-vr-home: no CARBONIAN_VR_FD (carbonian-shell starts it: carbonian-ctl vr home on)");
    }

    // SAFETY: the system's OpenXR loader (libopenxr_loader.so), honouring XR_RUNTIME_JSON / active_runtime.json.
    let entry = match unsafe { xr::Entry::load(&()) } {
        Ok(e) => e,
        Err(e) => return eprintln!("carbonian-vr-home: no OpenXR loader: {e}"),
    };
    let available = entry.enumerate_extensions().unwrap_or_default();
    let mut exts = xr::ExtensionSet::default();
    exts.khr_vulkan_enable2 = true;
    // the panel as a cylinder around the head: every column at reading distance (flat where the runtime has none)
    exts.khr_composition_layer_cylinder = available.khr_composition_layer_cylinder;
    let cylinder = available.khr_composition_layer_cylinder;
    let instance = match entry.create_instance(
        &xr::ApplicationInfo {
            application_name: "carbonian-vr-home",
            application_version: 1,
            engine_name: "carbonian",
            engine_version: 1,
            api_version: xr::Version::new(1, 0, 0),
        },
        &exts,
        &[],
        &(),
    ) {
        Ok(i) => i,
        Err(e) => return eprintln!("carbonian-vr-home: no OpenXR instance (is carbonian-vr running?): {e}"),
    };
    let Ok(system) = instance.system(xr::FormFactor::HEAD_MOUNTED_DISPLAY) else {
        return eprintln!("carbonian-vr-home: no headset");
    };
    let mut gpu = match gpu::Gpu::new(&instance, system) {
        Ok(g) => g,
        Err(e) => return eprintln!("carbonian-vr-home: {e}"),
    };
    use ash::vk::Handle;
    // SAFETY: the Vulkan objects belong together and outlive the session.
    let (session, mut frame_wait, mut frame_stream) = match unsafe {
        instance.create_session::<xr::Vulkan>(
            system,
            &xr::vulkan::SessionCreateInfo {
                instance: gpu.instance.handle().as_raw() as _,
                physical_device: gpu.physical.as_raw() as _,
                device: gpu.device.handle().as_raw() as _,
                queue_family_index: gpu.queue_family,
                queue_index: 0,
            },
        )
    } {
        Ok(s) => s,
        Err(e) => return eprintln!("carbonian-vr-home: no session: {e}"),
    };

    // controllers: grip holds the panel, the stick adjusts it while held, the left menu recenters
    let hands = [path(&instance, "/user/hand/left"), path(&instance, "/user/hand/right")];
    let set = instance.create_action_set("home", "Carbonian home", 0).expect("action set");
    let grab = set.create_action::<f32>("grab", "Hold the panel", &hands).expect("action");
    let hand_pose = set.create_action::<xr::Posef>("hand", "Hand", &hands).expect("action");
    let stick = set.create_action::<xr::Vector2f>("adjust", "Distance and size", &hands).expect("action");
    let menu = set.create_action::<bool>("recenter", "Recenter", &hands).expect("action");
    let touch = [
        xr::Binding::new(&grab, path(&instance, "/user/hand/left/input/squeeze/value")),
        xr::Binding::new(&grab, path(&instance, "/user/hand/right/input/squeeze/value")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/left/input/grip/pose")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/right/input/grip/pose")),
        xr::Binding::new(&stick, path(&instance, "/user/hand/left/input/thumbstick")),
        xr::Binding::new(&stick, path(&instance, "/user/hand/right/input/thumbstick")),
        xr::Binding::new(&menu, path(&instance, "/user/hand/left/input/menu/click")),
    ];
    let simple = [
        xr::Binding::new(&grab, path(&instance, "/user/hand/left/input/select/click")),
        xr::Binding::new(&grab, path(&instance, "/user/hand/right/input/select/click")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/left/input/grip/pose")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/right/input/grip/pose")),
        xr::Binding::new(&menu, path(&instance, "/user/hand/left/input/menu/click")),
    ];
    for (profile, b) in [
        ("/interaction_profiles/oculus/touch_controller", &touch[..]),
        ("/interaction_profiles/khr/simple_controller", &simple[..]),
    ] {
        if let Err(e) = instance.suggest_interaction_profile_bindings(path(&instance, profile), b) {
            eprintln!("carbonian-vr-home: bindings for {profile}: {e}");
        }
    }
    session.attach_action_sets(&[&set]).expect("attach actions");
    let hand_spaces = [
        hand_pose.create_space(&session, hands[0], xr::Posef::IDENTITY).expect("space"),
        hand_pose.create_space(&session, hands[1], xr::Posef::IDENTITY).expect("space"),
    ];
    let (base, stage) = match session.create_reference_space(xr::ReferenceSpaceType::STAGE, xr::Posef::IDENTITY) {
        Ok(s) => (s, true),
        Err(_) => (
            session.create_reference_space(xr::ReferenceSpaceType::LOCAL, xr::Posef::IDENTITY).expect("space"),
            false,
        ),
    };
    let view = session.create_reference_space(xr::ReferenceSpaceType::VIEW, xr::Posef::IDENTITY).expect("view");

    // sRGB (the pixels are sRGB already): BGRA as the shell reads them, else RGBA (swapped)
    const B8G8R8A8_SRGB: u32 = 50;
    const R8G8B8A8_SRGB: u32 = 43;
    let formats = session.enumerate_swapchain_formats().unwrap_or_default();
    let bgra = formats.contains(&B8G8R8A8_SRGB);
    let format = if bgra { B8G8R8A8_SRGB } else { R8G8B8A8_SRGB };

    let blend = instance
        .enumerate_environment_blend_modes(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .ok()
        .and_then(|m| m.first().copied())
        .unwrap_or(xr::EnvironmentBlendMode::OPAQUE);

    let mut floor_sc = gpu::Gpu::swapchain(&session, format, floor::PX as u32, floor::PX as u32);
    let mut floor_pose = xr::Posef::IDENTITY;
    let mut colours = None;
    let mut palette_checked = Instant::now() - Duration::from_secs(10);
    let mut palette_mtime = None;
    let mut panel_sc: Option<gpu::Swap> = None;
    let mut panel = Panel { pose: xr::Posef::IDENTITY, width: PANEL_WIDTH, radius: PANEL_DISTANCE, placed: false };
    let mut grabbing: Option<usize> = None;
    let mut grab_offset = xr::Posef::IDENTITY;
    let mut menu_was = false;
    let mut last_time: Option<xr::Time> = None;
    let mut running = false;
    let mut focused = false;
    let mut quit = false;
    let mut events = xr::EventDataBuffer::new();
    let mut rgba_scratch = Vec::new();

    eprintln!("carbonian-vr-home: session ({} space)", if stage { "stage" } else { "local" });
    'main: loop {
        // the shell: pictures, recenter, scale, quit; gone: the home ends with it
        if let Some(l) = link.as_mut() {
            match l.poll() {
                None => quit = true,
                Some(msgs) => {
                    for m in msgs {
                        match m {
                            link::Message::Frame(slot) => {
                                if let Some(px) = l.slot(slot) {
                                    let (w, h) = (l.width as u32, l.height as u32);
                                    if panel_sc.as_ref().is_none_or(|s| s.width != w || s.height != h) {
                                        panel_sc = gpu::Gpu::swapchain(&session, format, w, h);
                                    }
                                    if let Some(sc) = panel_sc.as_mut() {
                                        if bgra {
                                            gpu.upload(sc, px);
                                        } else {
                                            rgba_scratch.clear();
                                            rgba_scratch.extend_from_slice(px);
                                            for p in rgba_scratch.chunks_exact_mut(4) {
                                                p.swap(0, 2);
                                            }
                                            gpu.upload(sc, &rgba_scratch);
                                        }
                                    }
                                }
                            }
                            link::Message::Recenter => panel.placed = false,
                            link::Message::Scale(mm) => panel.width = (mm as f32 / 1000.0).clamp(0.3, 8.0),
                            link::Message::Quit => quit = true,
                        }
                    }
                }
            }
        }
        if quit && running {
            session.request_exit().ok();
        }

        while let Some(event) = instance.poll_event(&mut events).ok().flatten() {
            if let xr::Event::SessionStateChanged(e) = event {
                match e.state() {
                    xr::SessionState::READY => {
                        if session.begin(xr::ViewConfigurationType::PRIMARY_STEREO).is_ok() {
                            running = true;
                        }
                    }
                    xr::SessionState::FOCUSED => focused = true,
                    xr::SessionState::VISIBLE => focused = false,
                    xr::SessionState::STOPPING => {
                        session.end().ok();
                        running = false;
                    }
                    xr::SessionState::EXITING | xr::SessionState::LOSS_PENDING => break 'main,
                    _ => {}
                }
            }
        }
        if !running {
            if quit {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
            continue;
        }

        let Ok(state) = frame_wait.wait() else { break };
        if frame_stream.begin().is_err() {
            break;
        }
        let t = state.predicted_display_time;
        let dt = last_time.map_or(0.0, |l| ((t.as_nanos() - l.as_nanos()) as f32 / 1e9).min(0.1));
        last_time = Some(t);

        // the floor, in the palette (checked once a second)
        if palette_checked.elapsed() > Duration::from_secs(1) {
            palette_checked = Instant::now();
            let m = floor::palette_mtime();
            if m != palette_mtime || colours.is_none() {
                palette_mtime = m;
                let c = floor::palette();
                if colours != Some(c) {
                    colours = Some(c);
                    if let Some(sc) = floor_sc.as_mut() {
                        gpu.upload(sc, &floor::pixels(&c, bgra));
                    }
                }
            }
        }

        if !panel.placed {
            if let Ok(loc) = view.locate(&base, t) {
                let f = loc.location_flags;
                if f.contains(xr::SpaceLocationFlags::POSITION_VALID) && f.contains(xr::SpaceLocationFlags::ORIENTATION_VALID) {
                    panel.place(loc.pose);
                    let floor_y = if stage { 0.0 } else { loc.pose.position.y - 1.2 };
                    // lying flat, turned with the head's yaw: one axis of the ruler runs straight ahead
                    let s = 0.5f32.sqrt();
                    let flat = xr::Quaternionf { x: -s, y: 0.0, z: 0.0, w: s };
                    floor_pose = xr::Posef {
                        orientation: qmul(panel.pose.orientation, flat),
                        position: xr::Vector3f { x: loc.pose.position.x, y: floor_y, z: loc.pose.position.z },
                    };
                }
            }
        }

        // the controllers (only with the focus)
        if focused && session.sync_actions(&[xr::ActiveActionSet::new(&set)]).is_ok() {
            if let Ok(m) = menu.state(&session, hands[0]) {
                if m.current_state && !menu_was {
                    panel.placed = false;
                }
                menu_was = m.current_state;
            }
            for h in 0..2 {
                let Ok(g) = grab.state(&session, hands[h]) else { continue };
                // only a hand the cameras see moves the panel: one out of sight (held still, or drifting) lets go
                let loc = hand_spaces[h].locate(&base, t).ok().filter(|l| {
                    l.location_flags.contains(xr::SpaceLocationFlags::POSITION_TRACKED)
                        && l.location_flags.contains(xr::SpaceLocationFlags::ORIENTATION_VALID)
                });
                // a firm grip takes it (over 0.6), letting go under 0.4: a finger resting on it does nothing
                let squeeze = if g.is_active { g.current_state } else { 0.0 };
                if squeeze > 0.6 && grabbing.is_none() && panel.placed {
                    if let Some(l) = loc {
                        grabbing = Some(h);
                        grab_offset = pose_mul(pose_inv(l.pose), panel.pose);
                    }
                } else if (squeeze < 0.4 || loc.is_none()) && grabbing == Some(h) {
                    grabbing = None;
                }
                if grabbing != Some(h) {
                    continue;
                }
                let Some(l) = loc else { continue };
                let mut p = pose_mul(l.pose, grab_offset);
                p.orientation = upright(p.orientation);
                if let Ok(s) = stick.state(&session, hands[h]) {
                    let x = if s.current_state.x.abs() > 0.2 { s.current_state.x } else { 0.0 };
                    let y = if s.current_state.y.abs() > 0.2 { s.current_state.y } else { 0.0 };
                    if x != 0.0 {
                        panel.width = (panel.width * (x * dt * 0.8).exp()).clamp(0.4, 6.0);
                    }
                    if y != 0.0 {
                        let d = xr::Vector3f {
                            x: p.position.x - l.pose.position.x,
                            y: p.position.y - l.pose.position.y,
                            z: p.position.z - l.pose.position.z,
                        };
                        let n = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
                        let step = y * dt * 1.2;
                        if n > 1e-3 && n + step > 0.2 && n + step < 8.0 {
                            p.position.x += d.x / n * step;
                            p.position.y += d.y / n * step;
                            p.position.z += d.z / n * step;
                        }
                    }
                    grab_offset = pose_mul(pose_inv(l.pose), p);
                }
                panel.pose = p;
            }
        }

        // the layers: the floor and the panel; none while another VR app has the focus (it steps aside)
        let mut layers: Vec<xr::CompositionLayerQuad<xr::Vulkan>> = Vec::new();
        let mut curved: Option<xr::CompositionLayerCylinderKHR<xr::Vulkan>> = None;
        if state.should_render && focused && panel.placed {
            if let Some(sc) = floor_sc.as_ref().filter(|s| s.ready) {
                layers.push(
                    xr::CompositionLayerQuad::new()
                        .space(&base)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(
                            xr::SwapchainSubImage::new()
                                .swapchain(&sc.sc)
                                .image_rect(xr::Rect2Di {
                                    offset: xr::Offset2Di { x: 0, y: 0 },
                                    extent: xr::Extent2Di { width: floor::PX as i32, height: floor::PX as i32 },
                                }),
                        )
                        .pose(floor_pose)
                        .size(xr::Extent2Df { width: floor::METRES, height: floor::METRES }),
                );
            }
            if let Some(sc) = panel_sc.as_ref().filter(|s| s.ready) {
                let rect = xr::Rect2Di {
                    offset: xr::Offset2Di { x: 0, y: 0 },
                    extent: xr::Extent2Di { width: sc.width as i32, height: sc.height as i32 },
                };
                if cylinder {
                    // the cylinder's axis behind the panel (towards the viewer, the quad's +Z), the arc in front
                    let back = qrot(panel.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: panel.radius });
                    let centre = xr::Posef {
                        orientation: panel.pose.orientation,
                        position: xr::Vector3f {
                            x: panel.pose.position.x + back.x,
                            y: panel.pose.position.y + back.y,
                            z: panel.pose.position.z + back.z,
                        },
                    };
                    curved = Some(
                        xr::CompositionLayerCylinderKHR::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect))
                            .pose(centre)
                            .radius(panel.radius)
                            .central_angle(panel.width / panel.radius)
                            .aspect_ratio(sc.width as f32 / sc.height as f32),
                    );
                } else {
                    let height = panel.width * sc.height as f32 / sc.width as f32;
                    layers.push(
                        xr::CompositionLayerQuad::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect))
                            .pose(panel.pose)
                            .size(xr::Extent2Df { width: panel.width, height }),
                    );
                }
            }
        }
        let mut refs: Vec<&xr::CompositionLayerBase<xr::Vulkan>> = layers.iter().map(|l| &**l).collect();
        if let Some(c) = curved.as_ref() {
            refs.push(c);
        }
        if frame_stream.end(t, blend, &refs).is_err() {
            break;
        }
    }
    eprintln!("carbonian-vr-home: ended");
}
