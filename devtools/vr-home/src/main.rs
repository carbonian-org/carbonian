//! carbonian-vr-home: Carbonian's VR home (docs/vr.md, "The shell moves into VR"). carbonian-shell starts it on
//! `carbonian-ctl vr home on` and feeds it the terminal's picture (link.rs); it opens an OpenXR session and shows a
//! floor in the palette with a ruler, and the terminal as a panel in front of the head, both as quad layers the
//! runtime composites. The shell keeps its seat: typing goes to the same tmux. Controllers: grip holds the panel
//! (it follows the hand, upright), the stick while holding pushes it away or brings it near (forward/back) and
//! sizes it (sideways), the left menu button recenters. The trigger clicks where a ray meets a panel (and gives
//! it the keyboard), the stick scrolls. The right B pointing at no panel opens a VR terminal there, a panel of its
//! own; a window started from it gets its own panel beside it. The right A puts the panel it points at away, the
//! left X brings them all back. A stick's click on a panel brings it close (zoom); a click again puts it back.
//! The left Y shows the keyboard (the shell draws it and types its keys); the trigger types the key pointed at. When another VR app takes the focus the home steps aside.
//!
//! A process of its own on purpose: Vulkan inside the compositor took the desktop's EGL down on NVIDIA; here a
//! failure ends the home, never the desktop.

mod floor;
mod gpu;
mod layout;
mod link;
mod marks;
mod solid;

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

fn sub(a: xr::Vector3f, b: xr::Vector3f) -> xr::Vector3f {
    xr::Vector3f { x: a.x - b.x, y: a.y - b.y, z: a.z - b.z }
}

fn add_scaled(a: xr::Vector3f, b: xr::Vector3f, k: f32) -> xr::Vector3f {
    xr::Vector3f { x: a.x + b.x * k, y: a.y + b.y * k, z: a.z + b.z * k }
}

fn cross(a: xr::Vector3f, b: xr::Vector3f) -> xr::Vector3f {
    xr::Vector3f { x: a.y * b.z - a.z * b.y, y: a.z * b.x - a.x * b.z, z: a.x * b.y - a.y * b.x }
}

fn normalized(a: xr::Vector3f) -> xr::Vector3f {
    let n = (a.x * a.x + a.y * a.y + a.z * a.z).sqrt().max(1e-6);
    xr::Vector3f { x: a.x / n, y: a.y / n, z: a.z / n }
}

/// The rotation whose columns are the axes x, y, z (orthonormal).
fn quat_from_axes(x: xr::Vector3f, y: xr::Vector3f, z: xr::Vector3f) -> xr::Quaternionf {
    let (m00, m11, m22) = (x.x, y.y, z.z);
    let tr = m00 + m11 + m22;
    if tr > 0.0 {
        let s = (tr + 1.0).sqrt() * 2.0;
        xr::Quaternionf { w: 0.25 * s, x: (y.z - z.y) / s, y: (z.x - x.z) / s, z: (x.y - y.x) / s }
    } else if m00 > m11 && m00 > m22 {
        let s = (1.0 + m00 - m11 - m22).sqrt() * 2.0;
        xr::Quaternionf { w: (y.z - z.y) / s, x: 0.25 * s, y: (y.x + x.y) / s, z: (z.x + x.z) / s }
    } else if m11 > m22 {
        let s = (1.0 + m11 - m00 - m22).sqrt() * 2.0;
        xr::Quaternionf { w: (z.x - x.z) / s, x: (y.x + x.y) / s, y: 0.25 * s, z: (z.y + y.z) / s }
    } else {
        let s = (1.0 + m22 - m00 - m11).sqrt() * 2.0;
        xr::Quaternionf { w: (x.y - y.x) / s, x: (z.x + x.z) / s, y: (z.y + y.z) / s, z: 0.25 * s }
    }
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
    /// Where a ray (origin, unit direction) meets the panel: (u, v) across and down in 0..1, the point, the
    /// distance. The panel is a cylinder (axis vertical, `radius` behind it) or, without that layer, flat.
    /// The cylinder's centre: its axis behind the main panel (towards the viewer, the quad's +Z), turned by
    /// `theta` about it for the panels beside the main one.
    fn centre(&self, theta: f32) -> xr::Posef {
        let back = qrot(self.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: self.radius });
        xr::Posef {
            orientation: qmul(self.pose.orientation, yaw_quat(-theta)),
            position: add_scaled(self.pose.position, back, 1.0),
        }
    }

    fn hit_at(
        &self,
        theta: f32,
        width: f32,
        origin: xr::Vector3f,
        dir: xr::Vector3f,
        aspect: f32,
        curved: bool,
    ) -> Option<(f32, f32, xr::Vector3f, f32)> {
        let height = width / aspect;
        let (frame, o, d) = if curved {
            (self.centre(theta), origin, dir)
        } else {
            (self.pose, origin, dir)
        };
        let qi = qinv(frame.orientation);
        let lo = qrot(qi, sub(o, frame.position));
        let ld = qrot(qi, d);
        let t = if curved {
            let a = ld.x * ld.x + ld.z * ld.z;
            let b = 2.0 * (lo.x * ld.x + lo.z * ld.z);
            let c = lo.x * lo.x + lo.z * lo.z - self.radius * self.radius;
            let disc = b * b - 4.0 * a * c;
            if a < 1e-6 || disc < 0.0 {
                return None;
            }
            (-b + disc.sqrt()) / (2.0 * a) // the far side: from inside, the panel in front
        } else {
            if ld.z.abs() < 1e-6 {
                return None;
            }
            -lo.z / ld.z
        };
        if t <= 0.0 {
            return None;
        }
        let h = add_scaled(lo, ld, t);
        let u = if curved {
            0.5 + h.x.atan2(-h.z) / (width / self.radius)
        } else {
            0.5 + h.x / width
        };
        let v = 0.5 - h.y / height;
        if curved && h.z > 0.0 {
            return None; // behind the axis
        }
        if (0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v) {
            Some((u, v, add_scaled(o, d, t), t))
        } else {
            None
        }
    }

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

/// The panels on the cylinder: (panel, turn about the axis, width in metres, aspect). The main terminal in front;
/// beside it, at its pixel density, the widgets and the hot spot on the left, the monitor and the quick settings on
/// the right.
/// `away`: hidden, or an area the user took off the arc (it is an own panel now).
fn arrangement(
    panel: &Panel,
    scs: &[Option<gpu::Swap>; link::PANELS],
    away: &[bool; link::PANELS],
    curved: bool,
) -> Vec<(usize, f32, f32, f32)> {
    let hidden = away;
    let Some(main) = scs[0].as_ref().filter(|s| s.ready) else { return Vec::new() };
    let mut out = Vec::new();
    if !hidden[0] {
        out.push((0, 0.0, panel.width, main.width as f32 / main.height as f32));
    }
    if !curved {
        return out;
    }
    let per_px = density(scs);
    let gap = 0.035;
    let angle = |w: f32| w / panel.radius;
    let main_half = angle(panel.width) / 2.0;
    let size = |i: usize| scs[i].as_ref().filter(|s| s.ready && !hidden[i]).map(|s| (s.width as f32 * per_px, s.width as f32 / s.height as f32));
    let mut left = main_half + gap;
    for i in [1, 4] {
        // widgets, then the hot spot, left
        if let Some((w, a)) = size(i) {
            out.push((i, -(left + angle(w) / 2.0), w, a));
            left += angle(w) + gap;
        }
    }
    let mut right = main_half + gap;
    for i in [2, 3] {
        // monitor, then quick settings, right
        if let Some((w, a)) = size(i) {
            out.push((i, right + angle(w) / 2.0, w, a));
            right += angle(w) + gap;
        }
    }
    out
}

/// A panel of its own (a VR terminal, a window started from one, or an area taken off the arc), where the user put it.
struct Own {
    /// Where it is; `None` until its first picture (then beside the terminal it came from).
    pose: Option<xr::Posef>,
    from: usize,
    /// Its size against the main panel's pixel density.
    scale: f32,
    /// Its curve, as the main panel's: a cylinder about an axis this far behind it (where the head was).
    radius: f32,
}

/// Metres per pixel for every panel but the main one: the main panel's at its first width, so text reads the same
/// size everywhere, and sizing the main panel sizes only it (each other panel has its own scale).
fn density(scs: &[Option<gpu::Swap>; link::PANELS]) -> f32 {
    scs[0].as_ref().filter(|s| s.ready).map_or(0.0011, |m| PANEL_WIDTH / m.width as f32)
}

/// The own panels that show: (which, pose, width, aspect, radius).
fn own_shown(
    own: &[Option<Own>; link::PANELS],
    scs: &[Option<gpu::Swap>; link::PANELS],
    hidden: &[bool; link::PANELS],
    per_px: f32,
) -> Vec<(usize, xr::Posef, f32, f32, f32)> {
    (1..link::PANELS)
        .filter_map(|i| {
            let o = own[i].as_ref()?;
            let sc = scs[i].as_ref().filter(|s| s.ready && !hidden[i])?;
            Some((i, o.pose?, sc.width as f32 * per_px * o.scale, sc.width as f32 / sc.height as f32, o.radius))
        })
        .collect()
}

/// An area on the arc taken off it, where it is: an own panel from now.
fn detach(i: usize, panel: &Panel, scs: &[Option<gpu::Swap>; link::PANELS], away: &[bool; link::PANELS], cylinder: bool) -> Option<Own> {
    let arc = arrangement(panel, scs, away, cylinder);
    let &(_, theta, _, _) = arc.iter().find(|a| a.0 == i)?;
    let c = panel.centre(theta);
    let at = add_scaled(c.position, qrot(c.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -panel.radius }), 1.0);
    let pose = if cylinder { xr::Posef { orientation: c.orientation, position: at } } else { panel.pose };
    Some(Own { pose: Some(pose), from: i, scale: 1.0, radius: panel.radius })
}

/// The zoom (a stick's click on a panel): it comes in front of the head at a comfortable size; the click again puts
/// it back as it was.
/// The keyboard (the left Y): this far ahead, this far under the eyes, its top tilted away by this many degrees.
const KEYBOARD_DISTANCE: f32 = 0.45;
const KEYBOARD_DROP: f32 = 0.35;
const KEYBOARD_TILT: f32 = 45.0;

const ZOOM_DISTANCE: f32 = 0.7;
const ZOOM_MAX_W: f32 = 1.35; // the box it fills, at that distance (about 88 by 62 degrees)
const ZOOM_MAX_H: f32 = 0.85;
const ZOOM_MAX_GROW: f32 = 2.5; // at most this much bigger than it looked, so a small panel stays a small one

/// The zoomed width: as big as fits the box, but no more than ZOOM_MAX_GROW times the angle it took before
/// (`width` metres, `dist` away), for a panel of this aspect.
fn zoom_width(width: f32, dist: f32, aspect: f32) -> f32 {
    let fit = ZOOM_MAX_W.min(ZOOM_MAX_H * aspect);
    fit.min(ZOOM_MAX_GROW * width / dist.max(0.2) * ZOOM_DISTANCE)
}

enum Zoomed {
    Main { pose: xr::Posef, width: f32, radius: f32 },
    Own { id: usize, pose: Option<xr::Posef>, scale: f32, radius: f32, on_arc: bool },
}

/// In front of where the head looks, `dist` away, a little under the eyes, facing it.
fn in_front(head: xr::Posef, dist: f32) -> xr::Posef {
    let f = qrot(head.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 });
    let n = (f.x * f.x + f.z * f.z).sqrt().max(1e-3);
    let (fx, fz) = (f.x / n, f.z / n);
    xr::Posef {
        orientation: yaw_quat((-fx).atan2(-fz)),
        position: xr::Vector3f {
            x: head.position.x + fx * dist,
            y: head.position.y - PANEL_DROP * dist / PANEL_DISTANCE,
            z: head.position.z + fz * dist,
        },
    }
}

/// Off the arc: hidden, or an area that is an own panel now.
fn away(hidden: &[bool; link::PANELS], own: &[Option<Own>; link::PANELS]) -> [bool; link::PANELS] {
    std::array::from_fn(|i| hidden[i] || (i > 0 && i < link::FIRST_OWN && own[i].is_some()))
}

/// Facing the head from `at`, upright.
fn facing(head: xr::Vector3f, at: xr::Vector3f) -> xr::Quaternionf {
    let (fx, fz) = (at.x - head.x, at.z - head.z);
    let n = (fx * fx + fz * fz).sqrt().max(1e-3);
    yaw_quat((-fx / n).atan2(-fz / n))
}

/// A mark (a controller's bar, its ring): a quad with alpha, its pixels w x h.
fn mark_quad<'a>(
    base: &'a xr::Space,
    alpha: xr::CompositionLayerFlags,
    sc: &'a gpu::Swap,
    w: i32,
    h: i32,
    pose: xr::Posef,
    size: xr::Extent2Df,
) -> xr::CompositionLayerQuad<'a, xr::Vulkan> {
    xr::CompositionLayerQuad::new()
        .layer_flags(alpha)
        .space(base)
        .eye_visibility(xr::EyeVisibility::BOTH)
        .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
            offset: xr::Offset2Di { x: 0, y: 0 },
            extent: xr::Extent2Di { width: w, height: h },
        }))
        .pose(pose)
        .size(size)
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
    let aim = set.create_action::<xr::Posef>("aim", "Pointing", &hands).expect("action");
    let trigger = set.create_action::<f32>("click", "Click", &hands).expect("action");
    let new_term = set.create_action::<bool>("new_terminal", "A terminal where it points", &hands).expect("action");
    let hide = set.create_action::<bool>("hide", "Put the panel away", &hands).expect("action");
    let unhide = set.create_action::<bool>("unhide", "Every panel back", &hands).expect("action");
    let zoom = set.create_action::<bool>("zoom", "The panel close, or back", &hands).expect("action");
    let keys = set.create_action::<bool>("keyboard", "The keyboard", &hands).expect("action");
    let touch = [
        xr::Binding::new(&grab, path(&instance, "/user/hand/left/input/squeeze/value")),
        xr::Binding::new(&grab, path(&instance, "/user/hand/right/input/squeeze/value")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/left/input/grip/pose")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/right/input/grip/pose")),
        xr::Binding::new(&stick, path(&instance, "/user/hand/left/input/thumbstick")),
        xr::Binding::new(&stick, path(&instance, "/user/hand/right/input/thumbstick")),
        xr::Binding::new(&menu, path(&instance, "/user/hand/left/input/menu/click")),
        xr::Binding::new(&aim, path(&instance, "/user/hand/left/input/aim/pose")),
        xr::Binding::new(&aim, path(&instance, "/user/hand/right/input/aim/pose")),
        xr::Binding::new(&trigger, path(&instance, "/user/hand/left/input/trigger/value")),
        xr::Binding::new(&trigger, path(&instance, "/user/hand/right/input/trigger/value")),
        xr::Binding::new(&new_term, path(&instance, "/user/hand/right/input/b/click")),
        xr::Binding::new(&hide, path(&instance, "/user/hand/right/input/a/click")),
        xr::Binding::new(&unhide, path(&instance, "/user/hand/left/input/x/click")),
        xr::Binding::new(&zoom, path(&instance, "/user/hand/left/input/thumbstick/click")),
        xr::Binding::new(&keys, path(&instance, "/user/hand/left/input/y/click")),
        xr::Binding::new(&zoom, path(&instance, "/user/hand/right/input/thumbstick/click")),
    ];
    let simple = [
        xr::Binding::new(&grab, path(&instance, "/user/hand/left/input/select/click")),
        xr::Binding::new(&grab, path(&instance, "/user/hand/right/input/select/click")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/left/input/grip/pose")),
        xr::Binding::new(&hand_pose, path(&instance, "/user/hand/right/input/grip/pose")),
        xr::Binding::new(&menu, path(&instance, "/user/hand/left/input/menu/click")),
        xr::Binding::new(&aim, path(&instance, "/user/hand/left/input/aim/pose")),
        xr::Binding::new(&aim, path(&instance, "/user/hand/right/input/aim/pose")),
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
    let aim_spaces = [
        aim.create_space(&session, hands[0], xr::Posef::IDENTITY).expect("space"),
        aim.create_space(&session, hands[1], xr::Posef::IDENTITY).expect("space"),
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
    let mut ray_sc = gpu::Gpu::swapchain(&session, format, marks::RAY_W as u32, marks::RAY_H as u32);
    let mut dot_sc = gpu::Gpu::swapchain(&session, format, marks::DOT as u32, marks::DOT as u32);
    let mut hand_sc = gpu::Gpu::swapchain(&session, format, marks::HAND_W as u32, marks::HAND_H as u32);
    let mut ring_sc = gpu::Gpu::swapchain(&session, format, marks::RING as u32, marks::RING as u32);
    // the controllers as solids (made with the first palette); without them, the flat marks
    let eye = instance
        .enumerate_view_configuration_views(system, xr::ViewConfigurationType::PRIMARY_STEREO)
        .ok()
        .and_then(|v| v.first().copied())
        .map(|v| {
            let k = solid::SCALE;
            ((v.recommended_image_rect_width as f32 * k) as u32, (v.recommended_image_rect_height as f32 * k) as u32)
        });
    let mut solid: Option<solid::Solid> = None;
    let mut solid_failed = false;
    let mut arrow_sc = gpu::Gpu::swapchain(&session, format, marks::ARROW_W as u32, marks::ARROW_H as u32);
    let mut mouse: Option<(f32, f32)> = None; // the mouse's cursor on the panel
    let mut mouse_moved = Instant::now() - Duration::from_secs(60);
    let mut active_hand = 1usize; // the pointer's hand: the right, or the last that clicked
    let mut trigger_was = [false; 2];
    let mut dragging = false;
    let mut pointing = false; // the shell was told the pointer is on the panel
    let mut last_uv = (u32::MAX, u32::MAX);
    let mut scroll_acc = 0.0f32;
    let mut floor_pose = xr::Posef::IDENTITY;
    let mut colours = None;
    let mut palette_checked = Instant::now() - Duration::from_secs(10);
    let mut palette_mtime = None;
    let mut panel_scs: [Option<gpu::Swap>; link::PANELS] = std::array::from_fn(|_| None);
    let mut own: [Option<Own>; link::PANELS] = std::array::from_fn(|_| None);
    let mut hidden = [false; link::PANELS];
    let mut hand_hit: [Option<usize>; 2] = [None; 2]; // the panel each ray met last frame
    let mut buttons_was = [false; 6]; // B, A, X, the sticks' clicks (left, right), Y
    let mut zoomed: Option<Zoomed> = None;
    let mut still: [(Option<xr::Posef>, Instant); 2] = [(None, Instant::now()); 2]; // each controller's last move
    let mut grab_own: Option<usize> = None;
    let mut moved_from: Option<xr::Posef> = None; // the main panel before a recenter
    let mut last_new = Instant::now() - Duration::from_secs(10); // the last VR terminal asked for // the grip holds this own panel, not the main one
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
    // the arrangement of the last session (stage space only: fixed to the room)
    let mut kept = String::new();
    let mut kept_checked = Instant::now();
    if stage {
        let l = layout::load();
        kept = l.text();
        if let Some((p, w, r)) = l.main {
            panel.pose = p;
            panel.width = w;
            panel.radius = r;
            panel.placed = true;
            floor_pose = l.floor.unwrap_or(floor_pose);
        }
        for &(i, p, scale, r) in &l.areas {
            if i > 0 && i < link::FIRST_OWN {
                own[i] = Some(Own { pose: Some(p), from: i, scale, radius: r });
            }
        }
        for &i in &l.hidden {
            if i < link::FIRST_OWN {
                hidden[i] = true;
                if let Some(lk) = link.as_ref() {
                    lk.send(link::HIDDEN, i as u32, 1);
                }
            }
        }
    }
    'main: loop {
        // the shell: pictures, recenter, scale, quit; gone: the home ends with it
        if let Some(l) = link.as_mut() {
            match l.poll() {
                None => quit = true,
                Some(msgs) => {
                    for m in msgs {
                        match m {
                            link::Message::Frame(id, slot) => {
                                if let (Some(px), Some(pic)) = (l.slot(id, slot), l.pics.get(id)) {
                                    let (w, h) = (pic.width as u32, pic.height as u32);
                                    if panel_scs[id].as_ref().is_none_or(|s| s.width != w || s.height != h) {
                                        panel_scs[id] = gpu::Gpu::swapchain(&session, format, w, h);
                                    }
                                    if let Some(sc) = panel_scs[id].as_mut() {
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
                            link::Message::Recenter => {
                                if panel.placed {
                                    moved_from = Some(panel.pose);
                                }
                                panel.placed = false;
                            }
                            link::Message::Scale(mm) => panel.width = (mm as f32 / 1000.0).clamp(0.3, 8.0),
                            link::Message::Quit => quit = true,
                            link::Message::Cursor(c) => {
                                mouse = c;
                                mouse_moved = Instant::now();
                            }
                            link::Message::Panel(id, from) => {
                                if id < link::PANELS && own[id].is_none() {
                                    own[id] = Some(Own { pose: None, from, scale: 1.0, radius: PANEL_DISTANCE });
                                }
                            }
                            link::Message::PanelGone(id) => {
                                if id < link::PANELS {
                                    own[id] = None;
                                    panel_scs[id] = None;
                                    if matches!(zoomed, Some(Zoomed::Own { id: z, .. }) if z == id) {
                                        zoomed = None;
                                    }
                                    hidden[id] = false;
                                    if grab_own == Some(id) {
                                        grab_own = None;
                                        grabbing = None;
                                    }
                                }
                            }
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
                    if let Some(sc) = ray_sc.as_mut() {
                        gpu.upload(sc, &marks::ray(&c, bgra));
                    }
                    if let Some(sc) = dot_sc.as_mut() {
                        gpu.upload(sc, &marks::dot(&c, bgra));
                    }
                    if let Some(sc) = hand_sc.as_mut() {
                        gpu.upload(sc, &marks::hand(&c, bgra));
                    }
                    if let Some(sc) = ring_sc.as_mut() {
                        gpu.upload(sc, &marks::ring(&c, bgra));
                    }
                    match solid.as_mut() {
                        Some(sd) => sd.colours(&gpu, &c),
                        None if !solid_failed => {
                            solid = eye.and_then(|(w, h)| solid::Solid::new(&gpu, &session, format, w, h, &c));
                            solid_failed = solid.is_none();
                            if solid_failed {
                                eprintln!("carbonian-vr-home: no solid controllers (Vulkan), flat marks instead");
                            }
                        }
                        None => {}
                    }
                    if let Some(sc) = arrow_sc.as_mut() {
                        gpu.upload(sc, &marks::arrow(&c, bgra));
                    }
                }
            }
        }

        // the arrangement kept, when it changed (checked once a second; not while a panel is zoomed in)
        if stage && panel.placed && zoomed.is_none() && kept_checked.elapsed() > Duration::from_secs(1) {
            kept_checked = Instant::now();
            let now = layout::Layout {
                main: Some((panel.pose, panel.width, panel.radius)),
                floor: Some(floor_pose),
                areas: (1..link::FIRST_OWN)
                    .filter_map(|i| own[i].as_ref().and_then(|o| Some((i, o.pose?, o.scale, o.radius))))
                    .collect(),
                hidden: (0..link::FIRST_OWN).filter(|&i| hidden[i]).collect(),
            }
            .text();
            if now != kept {
                layout::save(&now);
                kept = now;
            }
        }

        if !panel.placed {
            if let Ok(loc) = view.locate(&base, t) {
                let f = loc.location_flags;
                if f.contains(xr::SpaceLocationFlags::POSITION_VALID) && f.contains(xr::SpaceLocationFlags::ORIENTATION_VALID) {
                    panel.place(loc.pose);
                    // recentered: every panel of its own moves with the main one, the arrangement kept
                    if let Some(old) = moved_from.take() {
                        let delta = pose_mul(panel.pose, pose_inv(old));
                        for o in own.iter_mut().flatten() {
                            if let Some(p) = o.pose {
                                o.pose = Some(pose_mul(delta, p));
                            }
                        }
                    }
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

        // an own panel's first picture: beside the terminal it came from (its right), or in front of the head
        let per_px = density(&panel_scs);
        for i in link::FIRST_OWN..link::PANELS {
            let Some(sc) = panel_scs[i].as_ref().filter(|s| s.ready) else { continue };
            let w = sc.width as f32 * per_px;
            let Some(o) = own[i].as_ref().filter(|o| o.pose.is_none()) else { continue };
            let from = own.get(o.from).and_then(|f| f.as_ref()).and_then(|f| f.pose.map(|p| (p, f.scale, f.radius, o.from)));
            let mut radius = o.radius;
            let pose = if let Some((fp, fs, fr, fi)) = from.filter(|f| f.3 != i) {
                // turned about the terminal's axis, to its right, on the same cylinder
                let fw = panel_scs[fi].as_ref().map_or(0.5, |s| s.width as f32 * per_px * fs);
                radius = fr;
                let theta = (fw / 2.0 + w / 2.0 + 0.04) / fr;
                let c = Panel { pose: fp, width: fw, radius: fr, placed: true }.centre(theta);
                xr::Posef { orientation: c.orientation, position: add_scaled(c.position, qrot(c.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -fr }), 1.0) }
            } else if let Ok(l) = view.locate(&base, t) {
                let mut p = Panel { pose: xr::Posef::IDENTITY, width: w, radius: 1.0, placed: false };
                p.place(l.pose);
                p.pose
            } else {
                continue;
            };
            if let Some(o) = own[i].as_mut() {
                o.pose = Some(pose);
                o.radius = radius;
            }
        }

        // the controllers (only with the focus)
        if focused && session.sync_actions(&[xr::ActiveActionSet::new(&set)]).is_ok() {
            if let Ok(m) = menu.state(&session, hands[0]) {
                if m.current_state && !menu_was {
                    if panel.placed {
                        moved_from = Some(panel.pose); // the other panels come along, where they are around it
                    }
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
                        // the own panel its ray is on, else the main one (and its areas)
                        // an area on the arc comes off it, where it is, and moves on its own from now (recenter: back)
                        if let Some(i) = hand_hit[h].filter(|&i| i > 0 && i < link::FIRST_OWN && own[i].is_none()) {
                            own[i] = detach(i, &panel, &panel_scs, &away(&hidden, &own), cylinder);
                        }
                        grab_own = hand_hit[h].filter(|&i| i > 0 && own[i].as_ref().is_some_and(|o| o.pose.is_some()));
                        let held = grab_own.and_then(|i| own[i].as_ref()?.pose).unwrap_or(panel.pose);
                        grabbing = Some(h);
                        grab_offset = pose_mul(pose_inv(l.pose), held);
                    }
                } else if (squeeze < 0.4 || loc.is_none()) && grabbing == Some(h) {
                    grabbing = None;
                }
                if grabbing != Some(h) {
                    continue;
                }
                let Some(l) = loc else { continue };
                let mut p = pose_mul(l.pose, grab_offset);
                if grab_own != Some(link::KEYBOARD) {
                    p.orientation = upright(p.orientation); // the keyboard keeps the tilt the hand gives it
                }
                if let Ok(s) = stick.state(&session, hands[h]) {
                    let x = if s.current_state.x.abs() > 0.2 { s.current_state.x } else { 0.0 };
                    let y = if s.current_state.y.abs() > 0.2 { s.current_state.y } else { 0.0 };
                    if x != 0.0 {
                        let k = (x * dt * 0.8).exp();
                        match grab_own.and_then(|i| own[i].as_mut()) {
                            Some(o) => o.scale = (o.scale * k).clamp(0.3, 4.0),
                            None => panel.width = (panel.width * k).clamp(0.4, 6.0),
                        }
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
                match grab_own.and_then(|i| own[i].as_mut()) {
                    // a panel of its own turns to face the head and curves about it, wherever it is taken
                    Some(o) => {
                        if let (Ok(v), false) = (view.locate(&base, t), grab_own == Some(link::KEYBOARD)) {
                            let hd = v.pose.position;
                            p.orientation = facing(hd, p.position);
                            let (dx, dz) = (p.position.x - hd.x, p.position.z - hd.z);
                            o.radius = (dx * dx + dz * dz).sqrt().clamp(0.4, 4.0);
                            grab_offset = pose_mul(pose_inv(l.pose), p);
                        }
                        o.pose = Some(p);
                    }
                    None => panel.pose = p,
                }
            }
        }

        // the hands and the pointer: where each controller is, its ray, where the active one meets the panel
        let head = view.locate(&base, t).ok().map(|l| l.pose.position);
        let mut grips: Vec<xr::Posef> = Vec::new();
        let mut rays: Vec<(xr::Vector3f, xr::Vector3f, f32, bool)> = Vec::new(); // origin, dir, length, active
        let mut dot_at: Option<xr::Vector3f> = None;
        if focused && panel.placed {
            let arranged = arrangement(&panel, &panel_scs, &away(&hidden, &own), cylinder);
            let owns = own_shown(&own, &panel_scs, &hidden, per_px);
            for h in 0..2 {
                let tracked = |l: &xr::SpaceLocation| {
                    l.location_flags.contains(xr::SpaceLocationFlags::POSITION_VALID)
                        && l.location_flags.contains(xr::SpaceLocationFlags::ORIENTATION_VALID)
                };
                // a controller still for 5 s (put down, or held without use) is not drawn and does not point; it
                // comes back at the first move or touch
                let grip = hand_spaces[h].locate(&base, t).ok().filter(tracked).map(|g| g.pose);
                let touched = trigger.state(&session, hands[h]).is_ok_and(|s| s.is_active && s.current_state > 0.05)
                    || grab.state(&session, hands[h]).is_ok_and(|s| s.is_active && s.current_state > 0.05)
                    || stick.state(&session, hands[h]).is_ok_and(|s| s.is_active && s.current_state.x.hypot(s.current_state.y) > 0.2);
                if let Some(g) = grip {
                    let moved = still[h].0.is_none_or(|p: xr::Posef| {
                        let d = sub(g.position, p.position);
                        let q = g.orientation;
                        let o = p.orientation;
                        let dot = (q.x * o.x + q.y * o.y + q.z * o.z + q.w * o.w).abs();
                        d.x * d.x + d.y * d.y + d.z * d.z > 0.005 * 0.005 || dot < 0.99985 // 5 mm, 2 degrees
                    });
                    if moved || touched || grabbing == Some(h) {
                        still[h] = (Some(g), Instant::now());
                    }
                }
                if still[h].1.elapsed() > Duration::from_secs(5) {
                    continue;
                }
                if let Some(g) = grip {
                    grips.push(g);
                }
                let Some(a) = aim_spaces[h].locate(&base, t).ok().filter(tracked) else { continue };
                let dir = normalized(qrot(a.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 }));
                let pressed = trigger.state(&session, hands[h]).is_ok_and(|s| s.is_active && s.current_state > 0.6);
                let released = trigger.state(&session, hands[h]).is_ok_and(|s| !s.is_active || s.current_state < 0.4);
                // the nearest panel the ray meets: (u, v, point, distance, which)
                let hit = arranged
                    .iter()
                    .filter_map(|&(id, theta, w, asp)| {
                        panel.hit_at(theta, w, a.pose.position, dir, asp, cylinder).map(|(u, v, p, d)| (u, v, p, d, id))
                    })
                    .chain(owns.iter().filter_map(|&(id, pose, w, asp, r)| {
                        let p = Panel { pose, width: w, radius: r, placed: true };
                        p.hit_at(0.0, w, a.pose.position, dir, asp, cylinder).map(|(u, v, p, d)| (u, v, p, d, id))
                    }))
                    .min_by(|x, y| x.3.total_cmp(&y.3));
                hand_hit[h] = hit.map(|x| x.4);
                // the right B where no panel is: a terminal there; A on a panel puts it away; the left X: all back
                let edge = |act: &xr::Action<bool>, hand: usize, k: usize, was: &mut [bool; 6]| -> bool {
                    let now = act.state(&session, hands[hand]).is_ok_and(|s| s.is_active && s.current_state);
                    let e = now && !was[k];
                    was[k] = now;
                    e
                };
                if let Some(l) = link.as_ref() {
                    // once per press: the radio may repeat a press, so a second within a second is the same one
                    if h == 1 && edge(&new_term, 1, 0, &mut buttons_was) && hit.is_none() && last_new.elapsed() > Duration::from_secs(1) {
                        if let (Some(id), Some(head)) = ((link::FIRST_OWN..link::KEYBOARD).find(|&i| own[i].is_none()), head) {
                            last_new = Instant::now();
                            let at = add_scaled(a.pose.position, dir, 1.0);
                            let (dx, dz) = (at.x - head.x, at.z - head.z);
                            own[id] = Some(Own {
                                pose: Some(xr::Posef { orientation: facing(head, at), position: at }),
                                from: id,
                                scale: 1.0,
                                radius: (dx * dx + dz * dz).sqrt().clamp(0.5, 4.0),
                            });
                            l.send(link::NEW_TERMINAL, id as u32, 0);
                        }
                    }
                    if h == 1 && edge(&hide, 1, 1, &mut buttons_was) {
                        if let Some(id) = hit.map(|x| x.4) {
                            hidden[id] = true;
                            l.send(link::HIDDEN, id as u32, 1);
                        }
                    }
                    // a stick's click: the panel it points at comes close (zoom), or the zoomed one goes back
                    if edge(&zoom, h, 3 + h, &mut buttons_was) {
                        match zoomed.take() {
                            Some(Zoomed::Main { pose, width, radius }) => {
                                panel.pose = pose;
                                panel.width = width;
                                panel.radius = radius;
                            }
                            Some(Zoomed::Own { id, pose, scale, radius, on_arc }) => {
                                if on_arc {
                                    own[id] = None;
                                } else if let Some(o) = own[id].as_mut() {
                                    o.pose = pose;
                                    o.scale = scale;
                                    o.radius = radius;
                                }
                            }
                            None => {
                                if let (Some(id), Ok(v)) = (hit.map(|x| x.4), view.locate(&base, t)) {
                                    let front = in_front(v.pose, ZOOM_DISTANCE);
                                    let aspect = panel_scs[id].as_ref().map_or(1.6, |s| s.width as f32 / s.height.max(1) as f32);
                                    if id == 0 {
                                        zoomed = Some(Zoomed::Main { pose: panel.pose, width: panel.width, radius: panel.radius });
                                        panel.width = zoom_width(panel.width, panel.radius, aspect);
                                        panel.pose = front;
                                        panel.radius = ZOOM_DISTANCE;
                                    } else {
                                        let on_arc = id < link::FIRST_OWN && own[id].is_none();
                                        if on_arc {
                                            own[id] = detach(id, &panel, &panel_scs, &away(&hidden, &own), cylinder);
                                        }
                                        let px = panel_scs[id].as_ref().map_or(1000.0, |s| s.width as f32) * per_px;
                                        if let Some(o) = own[id].as_mut() {
                                            zoomed = Some(Zoomed::Own { id, pose: o.pose, scale: o.scale, radius: o.radius, on_arc });
                                            let dist = o.pose.map_or(o.radius, |p| {
                                                let d = sub(p.position, v.pose.position);
                                                (d.x * d.x + d.y * d.y + d.z * d.z).sqrt()
                                            });
                                            o.scale = zoom_width(px * o.scale, dist, aspect) / px.max(1e-3);
                                            o.pose = Some(front);
                                            o.radius = ZOOM_DISTANCE;
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // the left Y: the keyboard, under the eyes and ahead, tilted as one on a desk; again: away
                    if h == 0 && edge(&keys, 0, 5, &mut buttons_was) {
                        if own[link::KEYBOARD].is_some() {
                            own[link::KEYBOARD] = None;
                            hidden[link::KEYBOARD] = false;
                            l.send(link::KEYBOARD_SHOWN, 0, 0);
                        } else if let Ok(v) = view.locate(&base, t) {
                            let mut pose = in_front(v.pose, KEYBOARD_DISTANCE);
                            pose.position.y = v.pose.position.y - KEYBOARD_DROP;
                            let half = -KEYBOARD_TILT.to_radians() / 2.0;
                            pose.orientation = qmul(pose.orientation, xr::Quaternionf { x: half.sin(), y: 0.0, z: 0.0, w: half.cos() });
                            own[link::KEYBOARD] = Some(Own { pose: Some(pose), from: link::KEYBOARD, scale: 1.0, radius: 3.0 });
                            l.send(link::KEYBOARD_SHOWN, 1, 0);
                        }
                    }
                    if h == 0 && edge(&unhide, 0, 2, &mut buttons_was) {
                        for (id, was_hidden) in hidden.iter_mut().enumerate() {
                            if *was_hidden {
                                *was_hidden = false;
                                l.send(link::HIDDEN, id as u32, 0);
                            }
                        }
                    }
                }
                if pressed && !trigger_was[h] && hit.is_some() {
                    active_hand = h;
                }
                if h == active_hand {
                    if let (Some((u, v, p, dist, id)), Some(l)) = (hit, link.as_ref()) {
                        let uv = ((u * 65535.0) as u32, (v * 65535.0) as u32);
                        if uv != last_uv {
                            l.send4(link::POINTER, uv.0, uv.1, id as u32);
                            last_uv = uv;
                        }
                        pointing = true;
                        dot_at = Some(p);
                        rays.push((a.pose.position, dir, dist, true));
                    } else {
                        if pointing && !dragging {
                            if let Some(l) = link.as_ref() {
                                l.send(link::LEAVE, 0, 0);
                            }
                            pointing = false;
                            last_uv = (u32::MAX, u32::MAX);
                        }
                        rays.push((a.pose.position, dir, 3.0, true));
                    }
                    // the trigger clicks (and drags while held)
                    if let Some(l) = link.as_ref() {
                        if pressed && !trigger_was[h] && pointing {
                            l.send(link::BUTTON, 1, 1);
                            dragging = true;
                        } else if released && dragging {
                            l.send(link::BUTTON, 1, 0);
                            dragging = false;
                        }
                        // the stick scrolls, unless it is holding the panel
                        if grabbing != Some(h) && pointing {
                            let y = stick.state(&session, hands[h]).map_or(0.0, |s| s.current_state.y);
                            if y.abs() > 0.2 {
                                scroll_acc += -y * dt * 14.0;
                                let steps = scroll_acc.trunc();
                                if steps != 0.0 {
                                    l.send(link::SCROLL, steps as i32 as u32, 0);
                                    scroll_acc -= steps;
                                }
                            } else {
                                scroll_acc = 0.0;
                            }
                        }
                    }
                } else {
                    rays.push((a.pose.position, dir, hit.map_or(3.0, |x| x.3), false));
                }
                if pressed {
                    trigger_was[h] = true;
                } else if released {
                    trigger_was[h] = false;
                }
            }
        }
        let alpha = xr::CompositionLayerFlags::BLEND_TEXTURE_SOURCE_ALPHA | xr::CompositionLayerFlags::UNPREMULTIPLIED_ALPHA;
        let mut marks_layers: Vec<xr::CompositionLayerQuad<xr::Vulkan>> = Vec::new();
        if state.should_render && focused {
            // each controller: two shaded bars crossed along it (volume from any side) and a ring ahead of the
            // hand, around where it points
            let s2 = 0.5f32.sqrt();
            let flat = xr::Quaternionf { x: -s2, y: 0.0, z: 0.0, w: s2 }; // the quad along the grip, tip forward
            let edge_on = qmul(flat, xr::Quaternionf { x: 0.0, y: s2, z: 0.0, w: s2 }); // the same, turned on its side
            for g in grips.iter().filter(|_| solid.is_none()) {
                if let Some(sc) = hand_sc.as_ref().filter(|s| s.ready) {
                    let size = xr::Extent2Df { width: 0.034, height: 0.085 };
                    for turn in [flat, edge_on] {
                        let pose = xr::Posef { orientation: qmul(g.orientation, turn), position: g.position };
                        marks_layers.push(mark_quad(&base, alpha, sc, marks::HAND_W as i32, marks::HAND_H as i32, pose, size));
                    }
                }
                if let Some(sc) = ring_sc.as_ref().filter(|s| s.ready) {
                    let ahead = qrot(g.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -0.05 });
                    let pose = xr::Posef { orientation: g.orientation, position: add_scaled(g.position, ahead, 1.0) };
                    let size = xr::Extent2Df { width: 0.06, height: 0.06 };
                    marks_layers.push(mark_quad(&base, alpha, sc, marks::RING as i32, marks::RING as i32, pose, size));
                }
            }
            if let (Some(sc), Some(head)) = (ray_sc.as_ref().filter(|s| s.ready), head) {
                for &(o, d, len, active) in &rays {
                    let mid = add_scaled(o, d, len / 2.0);
                    // a beam: its length along the ray, its face turned to the eyes
                    let y = d;
                    let x = normalized(cross(y, sub(head, mid)));
                    let z = cross(x, y);
                    marks_layers.push(
                        xr::CompositionLayerQuad::new()
                            .layer_flags(alpha)
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                                offset: xr::Offset2Di { x: 0, y: 0 },
                                extent: xr::Extent2Di { width: marks::RAY_W as i32, height: marks::RAY_H as i32 },
                            }))
                            .pose(xr::Posef { orientation: quat_from_axes(x, y, z), position: mid })
                            .size(xr::Extent2Df { width: if active { 0.006 } else { 0.003 }, height: len }),
                    );
                }
            }
            if let (Some(sc), Some(p), Some(head)) = (dot_sc.as_ref().filter(|s| s.ready), dot_at, head) {
                // facing the eyes, a hair in front of the panel
                let to_eye = normalized(sub(head, p));
                let pos = add_scaled(p, to_eye, 0.004);
                let z = to_eye;
                let x = normalized(cross(xr::Vector3f { x: 0.0, y: 1.0, z: 0.0 }, z));
                let y = cross(z, x);
                let size = 0.012 * (sub(head, p).x.powi(2) + sub(head, p).y.powi(2) + sub(head, p).z.powi(2)).sqrt().max(0.3);
                marks_layers.push(
                    xr::CompositionLayerQuad::new()
                        .layer_flags(alpha)
                        .space(&base)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                            offset: xr::Offset2Di { x: 0, y: 0 },
                            extent: xr::Extent2Di { width: marks::DOT as i32, height: marks::DOT as i32 },
                        }))
                        .pose(xr::Posef { orientation: quat_from_axes(x, y, z), position: pos })
                        .size(xr::Extent2Df { width: size, height: size }),
                );
            }
        }

        // the mouse's arrow on the panel, while it moves and 3 s after
        if let (true, true, Some((u, v)), Some(sc), Some(psc)) = (
            state.should_render && focused && panel.placed && !hidden[0],
            mouse_moved.elapsed() < Duration::from_secs(3),
            mouse,
            arrow_sc.as_ref().filter(|s| s.ready),
            panel_scs[0].as_ref().filter(|s| s.ready),
        ) {
            let height = panel.width * psc.height as f32 / psc.width as f32;
            let size_h = 0.026 * panel.radius / PANEL_DISTANCE;
            let size_w = size_h * marks::ARROW_W as f32 / marks::ARROW_H as f32;
            // the point on the panel and its turn (facing the cylinder's axis), the tip at the arrow's corner
            let (point, turn) = if cylinder {
                let theta = (u - 0.5) * panel.width / panel.radius;
                let back = qrot(panel.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: panel.radius });
                let centre = add_scaled(panel.pose.position, back, 1.0);
                let r = panel.radius - 0.004;
                let local = xr::Vector3f { x: r * theta.sin(), y: (0.5 - v) * height, z: -r * theta.cos() };
                (add_scaled(centre, qrot(panel.pose.orientation, local), 1.0), qmul(panel.pose.orientation, yaw_quat(-theta)))
            } else {
                let local = xr::Vector3f { x: (u - 0.5) * panel.width, y: (0.5 - v) * height, z: 0.004 };
                (add_scaled(panel.pose.position, qrot(panel.pose.orientation, local), 1.0), panel.pose.orientation)
            };
            let offset = qrot(turn, xr::Vector3f { x: size_w / 2.0, y: -size_h / 2.0, z: 0.0 });
            marks_layers.push(
                xr::CompositionLayerQuad::new()
                    .layer_flags(alpha)
                    .space(&base)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                        offset: xr::Offset2Di { x: 0, y: 0 },
                        extent: xr::Extent2Di { width: marks::ARROW_W as i32, height: marks::ARROW_H as i32 },
                    }))
                    .pose(xr::Posef { orientation: turn, position: add_scaled(point, offset, 1.0) })
                    .size(xr::Extent2Df { width: size_w, height: size_h }),
            );
        }

        // the layers: the floor and the panel; none while another VR app has the focus (it steps aside)
        let mut floor_layer: Vec<xr::CompositionLayerQuad<xr::Vulkan>> = Vec::new();
        let mut layers: Vec<xr::CompositionLayerQuad<xr::Vulkan>> = Vec::new();
        let mut curved: Vec<xr::CompositionLayerCylinderKHR<xr::Vulkan>> = Vec::new();
        // how far each panel is from the head (layers_d for `layers`, ...): they are composited far to near
        let eye_at = head.unwrap_or(xr::Vector3f { x: 0.0, y: 0.0, z: 0.0 });
        let far = |p: xr::Vector3f| {
            let d = sub(p, eye_at);
            d.x * d.x + d.y * d.y + d.z * d.z
        };
        let (mut layers_d, mut curved_d, mut own_curved_d, mut own_flat_d) = (Vec::new(), Vec::new(), Vec::new(), Vec::new());
        // the keyboard over everything, then the zoomed panel, near or not
        let zoom_id = match zoomed {
            Some(Zoomed::Main { .. }) => Some(0),
            Some(Zoomed::Own { id, .. }) => Some(id),
            None => None,
        };
        let depth = |id: usize, d: f32| {
            if id == link::KEYBOARD {
                -2.0
            } else if zoom_id == Some(id) {
                -1.0
            } else {
                d
            }
        };
        if state.should_render && focused && panel.placed {
            if let Some(sc) = floor_sc.as_ref().filter(|s| s.ready) {
                floor_layer.push(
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
            for (id, theta, w, asp) in arrangement(&panel, &panel_scs, &away(&hidden, &own), cylinder) {
                let Some(sc) = panel_scs[id].as_ref() else { continue };
                let rect = xr::Rect2Di {
                    offset: xr::Offset2Di { x: 0, y: 0 },
                    extent: xr::Extent2Di { width: sc.width as i32, height: sc.height as i32 },
                };
                if cylinder {
                    let c = panel.centre(theta);
                    curved_d.push(depth(id, far(add_scaled(c.position, qrot(c.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -panel.radius }), 1.0))));
                    curved.push(
                        xr::CompositionLayerCylinderKHR::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect))
                            .pose(panel.centre(theta))
                            .radius(panel.radius)
                            .central_angle(w / panel.radius)
                            .aspect_ratio(asp),
                    );
                } else {
                    layers_d.push(depth(id, far(panel.pose.position)));
                    layers.push(
                        xr::CompositionLayerQuad::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect))
                            .pose(panel.pose)
                            .size(xr::Extent2Df { width: w, height: w / asp }),
                    );
                }
            }
        }
        // the panels of their own over the main one and its areas
        let mut own_flat: Vec<xr::CompositionLayerQuad<xr::Vulkan>> = Vec::new();
        let mut own_curved: Vec<xr::CompositionLayerCylinderKHR<xr::Vulkan>> = Vec::new();
        if state.should_render && focused && panel.placed {
            for (id, pose, w, asp, r) in own_shown(&own, &panel_scs, &hidden, per_px) {
                let Some(sc) = panel_scs[id].as_ref() else { continue };
                let rect = xr::Rect2Di {
                    offset: xr::Offset2Di { x: 0, y: 0 },
                    extent: xr::Extent2Di { width: sc.width as i32, height: sc.height as i32 },
                };
                let sub = xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect);
                if cylinder {
                    let centre = Panel { pose, width: w, radius: r, placed: true }.centre(0.0);
                    own_curved_d.push(depth(id, far(pose.position)));
                    own_curved.push(
                        xr::CompositionLayerCylinderKHR::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(sub)
                            .pose(centre)
                            .radius(r)
                            .central_angle(w / r)
                            .aspect_ratio(asp),
                    );
                } else {
                    own_flat_d.push(depth(id, far(pose.position)));
                    own_flat.push(
                        xr::CompositionLayerQuad::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(sub)
                            .pose(pose)
                            .size(xr::Extent2Df { width: w, height: w / asp }),
                    );
                }
            }
        }
        // the controllers' solids, from each eye, over the panels
        let mut proj_views: Vec<xr::CompositionLayerProjectionView<xr::Vulkan>> = Vec::new();
        if let (true, Some(sd)) = (state.should_render && focused && !grips.is_empty(), solid.as_mut()) {
            if let Ok((_, views)) = session.locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, t, &base) {
                if sd.draw(&gpu, &views, &grips) {
                    let (w, h) = (sd.eye_w as i32, sd.eye_h as i32);
                    for (i, v) in views.iter().take(2).enumerate() {
                        proj_views.push(
                            xr::CompositionLayerProjectionView::new().pose(v.pose).fov(v.fov).sub_image(
                                xr::SwapchainSubImage::new().swapchain(&sd.swap.sc).image_rect(xr::Rect2Di {
                                    offset: xr::Offset2Di { x: i as i32 * w, y: 0 },
                                    extent: xr::Extent2Di { width: w, height: h },
                                }),
                            ),
                        );
                    }
                }
            }
        }
        let projection = (proj_views.len() == 2)
            .then(|| xr::CompositionLayerProjection::new().layer_flags(alpha).space(&base).views(&proj_views));
        // the floor, then the panels far to near (one in front of another covers it, wherever they were put)
        let mut refs: Vec<&xr::CompositionLayerBase<xr::Vulkan>> = floor_layer.iter().map(|l| &**l).collect();
        let mut panels: Vec<(f32, &xr::CompositionLayerBase<xr::Vulkan>)> = Vec::new();
        panels.extend(layers_d.iter().copied().zip(layers.iter().map(|l| &**l)));
        panels.extend(curved_d.iter().copied().zip(curved.iter().map(|c| &**c)));
        panels.extend(own_curved_d.iter().copied().zip(own_curved.iter().map(|c| &**c)));
        panels.extend(own_flat_d.iter().copied().zip(own_flat.iter().map(|l| &**l)));
        panels.sort_by(|a, b| b.0.total_cmp(&a.0));
        refs.extend(panels.into_iter().map(|p| p.1));
        if let Some(p) = projection.as_ref() {
            refs.push(p);
        }
        refs.extend(marks_layers.iter().map(|l| &**l));
        if frame_stream.end(t, blend, &refs).is_err() {
            break;
        }
    }
    if let Some(mut sd) = solid.take() {
        sd.destroy(&gpu);
    }
    eprintln!("carbonian-vr-home: ended");
}
