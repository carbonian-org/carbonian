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

mod figures;
mod floor;
mod gl;
mod gpu;
mod layout;
mod link;
mod models;
mod scene;
mod settings;
mod marks;
mod solid;
mod video;
mod videobar;
mod window;

use openxr as xr;
use settings::cfg;
use std::time::{Duration, Instant};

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

/// The video bar's width in the space (metres); its height follows its pixels.
const BAR_W: f32 = 0.9;

/// Where a ray meets the video bar (placed at `pose`): across and down it (0..1), the point, the distance.
fn bar_hit(pose: xr::Posef, o: xr::Vector3f, d: xr::Vector3f) -> Option<(f32, f32, xr::Vector3f, f32)> {
    let bh = BAR_W * videobar::H as f32 / videobar::W as f32;
    let qi = qinv(pose.orientation);
    let lo = qrot(qi, sub(o, pose.position));
    let ld = qrot(qi, d);
    if ld.z.abs() < 1e-6 {
        return None;
    }
    let t = -lo.z / ld.z;
    if t <= 0.0 {
        return None;
    }
    let (x, y) = (lo.x + ld.x * t, lo.y + ld.y * t);
    let (u, v) = (x / BAR_W + 0.5, 0.5 - y / bh);
    ((0.0..=1.0).contains(&u) && (0.0..=1.0).contains(&v)).then(|| (u, v, add_scaled(o, d, t), t))
}

/// A video's depth at most (radians between the eyes' pictures, either way): more and the eyes cannot fuse them.
const VIDEO_DEPTH_MAX: f32 = 0.026;

/// A turn about the x axis (up when positive).
fn pitch_quat(pitch: f32) -> xr::Quaternionf {
    let h = pitch / 2.0;
    xr::Quaternionf { x: h.sin(), y: 0.0, z: 0.0, w: h.cos() }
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
                x: head.position.x + fx * cfg().panel_distance,
                y: head.position.y - cfg().panel_drop,
                z: head.position.z + fz * cfg().panel_distance,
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
    scs[0].as_ref().filter(|s| s.ready).map_or(0.0011, |m| cfg().panel_width / m.width as f32)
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

/// A video's progress bar, pixels (how long it shows is a setting: video_bar_hide).
const OSD_W: usize = 512;
const OSD_H: usize = 12;

/// A video's sphere (or half of one) about the head, infinitely far: no parallax, as the camera saw it.
fn sphere<'a>(
    base: &'a xr::Space,
    front: xr::Posef,
    eye: xr::EyeVisibility,
    img: xr::SwapchainSubImage<'a, xr::Vulkan>,
    angle: f32,
    zoom: f32,
) -> xr::CompositionLayerEquirect2KHR<'a, xr::Vulkan> {
    // zoom: the angles it takes scaled (bigger, or smaller and farther); up and down at most to the poles
    let half_v = (std::f32::consts::FRAC_PI_2 * zoom).min(std::f32::consts::FRAC_PI_2);
    xr::CompositionLayerEquirect2KHR::new()
        .space(base)
        .eye_visibility(eye)
        .sub_image(img)
        .pose(front)
        .radius(0.0)
        .central_horizontal_angle((angle * zoom).min(std::f32::consts::TAU))
        .upper_vertical_angle(half_v)
        .lower_vertical_angle(-half_v)
}

/// The progress bar: the accent up to `frac`, the line colour after, a dark rim.
fn osd_pixels(c: &floor::Colours, frac: f32, bgra: bool) -> Vec<u8> {
    let mut px = vec![0u8; OSD_W * OSD_H * 4];
    let upto = (frac * OSD_W as f32) as usize;
    for y in 0..OSD_H {
        for x in 0..OSD_W {
            let rim = y < 2 || y >= OSD_H - 2 || x < 2 || x >= OSD_W - 2;
            let col = if rim { c.background } else if x < upto { c.accent } else { c.line };
            let i = (y * OSD_W + x) * 4;
            let (r, b) = if bgra { (col[2], col[0]) } else { (col[0], col[2]) };
            px[i] = r;
            px[i + 1] = col[1];
            px[i + 2] = b;
            px[i + 3] = 230;
        }
    }
    px
}

/// The start: the longest the first fade waits for the head's position (the fades themselves are settings).
const FADE_WAIT_S: f32 = 4.0;
/// At the start, the main panel locked to the view: in from black after this hold and this fade; the dip to black
/// once the head is found; the world's fade in; the longest it waits for the head.
const LOCKED_HOLD_S: f32 = 0.2;
const LOCKED_FADE_S: f32 = 0.8;
const DIP_S: f32 = 0.25;
const FADE_WORLD_S: f32 = 0.8;
const LOCKED_MAX_S: f32 = 10.0;

/// The zoomed width: as big as fits the box, but no more than cfg().zoom_grow times the angle it took before
/// (`width` metres, `dist` away), for a panel of this aspect.
fn zoom_width(width: f32, dist: f32, aspect: f32) -> f32 {
    let fit = cfg().zoom_width.min(cfg().zoom_height * aspect);
    fit.min(cfg().zoom_grow * width / dist.max(0.2) * cfg().zoom_distance)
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
            y: head.position.y - cfg().panel_drop * dist / cfg().panel_distance,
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

/// A 3D model in the home (models.rs; kept in the scene, scene.rs): its file, its mesh on the GPU once read, its box's
/// centre and size (the file's units), where it is, its scale (metres a unit), pinned (a decoration).
struct Model3d {
    path: std::path::PathBuf,
    mesh: solid::MeshGpu,
    centre: [f32; 3],
    min: [f32; 3],
    max: [f32; 3],
    pose: xr::Posef,
    scale: f32,
    pinned: bool,
    anim: scene::Anim,
    name: Option<String>,
    light: scene::Light,
    /// Only scenery: no interaction, behind the panels.
    scenery: bool,
    /// A thin air seen at its limb (lit by its sun).
    atmosphere: bool,
    /// Where it is drawn now (its animations applied) and how big.
    shown: (xr::Posef, f32),
}

/// Every model's pose and scale now: its animations at `clock` (seconds since 1970, the animations' own: sped up or
/// slowed), those orbiting another after it (by name; one round another round another, a few deep).
fn animate(models: &mut [Model3d], clock: f64, start: f64) {
    let mut done = vec![false; models.len()];
    for _ in 0..6 {
        let mut progress = false;
        for i in 0..models.len() {
            if done[i] {
                continue;
            }
            let centre = match models[i].anim.around() {
                None => None,
                Some(n) => match models.iter().position(|m| m.name.as_deref() == Some(n)) {
                    Some(j) if j != i && done[j] => Some(models[j].shown.0.position),
                    Some(j) if j != i => continue,
                    _ => None, // no such model: round its own place
                },
            };
            let m = &models[i];
            let t = clock - if m.anim.since > 0.0 { m.anim.since } else { start };
            models[i].shown = m.anim.apply(m.pose, m.scale, t, centre);
            done[i] = true;
            progress = true;
        }
        if !progress {
            break;
        }
    }
    for i in 0..models.len() {
        if !done[i] {
            let m = &models[i];
            models[i].shown = m.anim.apply(m.pose, m.scale, clock - start, None); // a loop of names: round its place
        }
    }
}

/// A star's halo: a shell this many times as big as the star.
const HALO_SIZE: f32 = 4.0;

/// A planet's air: a shell this many times as big as the planet.
const AIR_SIZE: f32 = 1.025;

/// Models farther than this from the eyes are drawn this far, as much smaller (the solids' depth reaches 1 km).
const FAR_DRAWN: f32 = 200.0;

/// The light a model is drawn with (solid::Item's).
fn light_of(models: &[Model3d], m: &Model3d) -> [f32; 4] {
    match &m.light {
        scene::Light::Room => [0.0; 4],
        scene::Light::Glow => [0.0, 0.0, 0.0, 1.0],
        scene::Light::Star => [0.0, 0.0, -1.0, 3.0], // its view's way set where it is drawn
        scene::Light::Sun(name, from) => match models.iter().find(|s| s.name.as_deref() == Some(name)) {
            Some(s) => {
                let to = s.shown.0.position;
                let at = from.map_or(m.shown.0.position, |f| xr::Vector3f { x: f[0], y: f[1], z: f[2] });
                [to.x - at.x, to.y - at.y, to.z - at.z, 2.0]
            }
            None => [0.0; 4],
        },
    }
}

/// Where a ray (origin, unit direction) meets a model's box: the distance.
fn model_hit(m: &Model3d, o: xr::Vector3f, d: xr::Vector3f) -> Option<f32> {
    if m.scenery {
        return None; // only scenery: nothing takes it
    }
    let (pose, scale) = m.shown; // where it is seen
    let qi = qinv(pose.orientation);
    let lo = qrot(qi, sub(o, pose.position));
    let ld = qrot(qi, d);
    let (lo, ld) = ([lo.x, lo.y, lo.z].map(|v| v / scale), [ld.x, ld.y, ld.z].map(|v| v / scale));
    // a ray from inside its box (the ground underfoot, a sky around the head): not taken by the mouse or a hand
    if (0..3).all(|i| (m.min[i]..=m.max[i]).contains(&(lo[i] + m.centre[i]))) {
        return None;
    }
    let (mut t0, mut t1) = (0.0f32, f32::MAX);
    for i in 0..3 {
        let o = lo[i] + m.centre[i];
        if ld[i].abs() < 1e-9 {
            if o < m.min[i] || o > m.max[i] {
                return None;
            }
            continue;
        }
        let (a, b) = ((m.min[i] - o) / ld[i], (m.max[i] - o) / ld[i]);
        t0 = t0.max(a.min(b));
        t1 = t1.min(a.max(b));
        if t0 > t1 {
            return None;
        }
    }
    Some(t0)
}

/// The model turned by the mouse's drag: round the vertical (dx) and round the view's sideways axis (dy).
fn model_turn(m: &mut Model3d, head: xr::Vector3f, dx: f32, dy: f32) {
    let to = normalized(sub(m.pose.position, head));
    let side = normalized(cross(to, xr::Vector3f { x: 0.0, y: 1.0, z: 0.0 }));
    let about = |axis: xr::Vector3f, a: f32| {
        let h = a / 2.0;
        xr::Quaternionf { x: axis.x * h.sin(), y: axis.y * h.sin(), z: axis.z * h.sin(), w: h.cos() }
    };
    let q = qmul(about(xr::Vector3f { x: 0.0, y: 1.0, z: 0.0 }, dx * cfg().model_turn_speed), about(side, dy * cfg().model_turn_speed));
    m.pose.orientation = qmul(q, m.pose.orientation);
}

/// A file's inode as u64 on every port: `ino_t` is 32 bits on armv7 (the Pi 2), 64 elsewhere.
#[allow(clippy::useless_conversion)]
fn st_ino(st: &libc::stat) -> u64 {
    u64::from(st.st_ino)
}

/// A client's shm pool mapped (zero copy), kept while the pool is the same file and as big.
struct ShmMap {
    ptr: *mut u8,
    len: usize,
    dev: u64,
    ino: u64,
}

impl ShmMap {
    /// The pool behind `fd` mapped (the cached mapping when it is the same file, at least as long), or None.
    fn get(cache: &mut Option<ShmMap>, fd: i32) -> Option<&ShmMap> {
        // SAFETY: fstat and mmap of a descriptor the shell passed; read only.
        unsafe {
            let mut st: libc::stat = std::mem::zeroed();
            if libc::fstat(fd, &raw mut st) != 0 || st.st_size <= 0 {
                return None;
            }
            let len = st.st_size as usize;
            let same = cache.as_ref().is_some_and(|m| m.dev == st.st_dev && m.ino == st_ino(&st) && m.len == len);
            if !same {
                if let Some(old) = cache.take() {
                    libc::munmap(old.ptr.cast(), old.len);
                }
                let p = libc::mmap(std::ptr::null_mut(), len, libc::PROT_READ, libc::MAP_SHARED, fd, 0);
                if p == libc::MAP_FAILED {
                    return None;
                }
                *cache = Some(ShmMap { ptr: p.cast(), len, dev: st.st_dev, ino: st_ino(&st) });
            }
            cache.as_ref()
        }
    }
}

/// Waits (at most 30 ms) for what a program still draws into a dmabuf: its implicit fence, as a sync file
/// (DMA_BUF_IOCTL_EXPORT_SYNC_FILE, for reading). A kernel or driver without it: no wait.
fn wait_dmabuf(fd: i32) {
    #[repr(C)]
    struct Export {
        flags: u32,
        fd: i32,
    }
    const DMA_BUF_IOCTL_EXPORT_SYNC_FILE: libc::c_ulong = 0xC008_6202;
    const DMA_BUF_SYNC_READ: u32 = 1;
    let mut e = Export { flags: DMA_BUF_SYNC_READ, fd: -1 };
    // SAFETY: an ioctl on a dmabuf the shell passed; the sync file is ours to close.
    unsafe {
        if libc::ioctl(fd, DMA_BUF_IOCTL_EXPORT_SYNC_FILE, &raw mut e) == 0 && e.fd >= 0 {
            let mut p = libc::pollfd { fd: e.fd, events: libc::POLLIN, revents: 0 };
            libc::poll(&raw mut p, 1, 30);
            libc::close(e.fd);
        }
    }
}

/// A Touch lying on the floor: its grip pose this far over the floor (its ring and handle under the hand).
const CONTROLLER_ON_FLOOR: f32 = 0.04;

/// vr.conf's eye_height set to this (metres): the user's file's line changed, or one added.
fn write_eye_height(eye: f32) {
    let Some(home) = std::env::var_os("HOME") else { return };
    let path = std::path::PathBuf::from(home).join(".config/carbonian/vr.conf");
    let text = std::fs::read_to_string(&path).unwrap_or_default();
    let line = format!("eye_height {:.0}cm", eye * 100.0);
    let mut found = false;
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            if l.split_whitespace().next() == Some("eye_height") {
                found = true;
                line.clone()
            } else {
                l.to_string()
            }
        })
        .collect();
    if !found {
        out.push(String::new());
        out.push("# the eyes over the floor, seated: measured with a controller on the floor (carbonian-ctl vr home floor)".into());
        out.push(line);
    }
    std::fs::write(&path, out.join("\n") + "\n").ok();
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
    // another entry: a 3D file in a window on the desktop (window.rs), the home's own solids drawing it
    let args: Vec<std::ffi::OsString> = std::env::args_os().collect();
    if args.get(1).is_some_and(|a| a == "--version") {
        println!("carbonian-vr-home {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    let called_view = args.first().and_then(|a| std::path::Path::new(a).file_name()).is_some_and(|n| n == "carbonian-view3d");
    let view_at = args.iter().position(|a| a == "--view");
    if called_view || view_at.is_some() {
        let file = view_at.map_or(1, |i| i + 1);
        let Some(path) = args.get(file) else {
            eprintln!("usage: carbonian-view3d FILE (OBJ, STL, PLY)   or   carbonian-vr-home --view FILE");
            std::process::exit(2);
        };
        std::process::exit(window::run(std::path::Path::new(path)));
    }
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
    // 360 and 180 videos as spheres the runtime draws (video.rs)
    exts.khr_composition_layer_equirect2 = available.khr_composition_layer_equirect2;
    let equirect = available.khr_composition_layer_equirect2;
    eprintln!(
        "carbonian-vr-home: layers: equirect2 {}, cylinder {}",
        available.khr_composition_layer_equirect2, available.khr_composition_layer_cylinder
    );
    // the headset's presence sensor (worn or not): the shell's auto mode follows it
    exts.ext_user_presence = available.ext_user_presence;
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
    // GPU apps' buffers can come as they are (zero copy): the shell sends them from now on
    if gpu.dmabuf {
        if let Some(l) = link.as_ref() {
            l.send(link::DMABUF_OK, 0, 0);
        }
    }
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
    // the fade in from black (at the start, and when the focus comes back from another VR app): a black veil before
    // the eyes, its alpha uploaded each frame of the fade only (4 x 4 pixels)
    let mut veil_sc = gpu::Gpu::swapchain(&session, format, 4, 4);
    let mut fade_from: Option<Instant> = None;
    let mut fade = (0.0f32, cfg().fade_in); // (black first, then the fade), seconds
    let mut faded_once = false;
    // the first fade waits, black, for the head's position (the cameras find it a moment after the session starts)
    // and the terminal's first picture, at most FADE_WAIT_S: the world then shows where it stays
    let started = Instant::now();
    let mut ready_at: Option<Instant> = None;
    let mut head_tracked_at: Option<Duration> = None;
    let mut picture_at: Option<Duration> = None;
    // until then the main panel is locked to the view, where it would be seen from where the head last was (seated:
    // nearly always where it is now); found, a short dip to black and the world opens around it
    let mut locked = true;
    let mut dip_from: Option<Instant> = None;
    let mut saved_head: Option<xr::Posef> = None;
    let mut last_head: Option<xr::Posef> = None; // tracked, this session
    let mut mouse: Option<(f32, f32)> = None; // the mouse's cursor on the panel
    let mut mouse_moved = Instant::now() - Duration::from_secs(60);
    let mut active_hand = 1usize; // the pointer's hand: the right, or the last that clicked
    let mut trigger_was = [false; 2];
    let mut dragging = false;
    let mut pointing = false; // the shell was told the pointer is on the panel
    let mut last_uv = (u32::MAX, u32::MAX);
    let mut scroll_acc = 0.0f32;
    let mut floor_pose = xr::Posef::IDENTITY;
    let mut refloor = false;
    let mut fov_logged = false;
    let mut floor_measure = false;
    let mut menu_down: Option<Instant> = None; // the left menu pressed since (a short press, or held for the floor) // carbonian-ctl vr home floor: the floor where the lower controller lies // the floor to be put eye_height under the head at the next tracked pose
    // the settings (vr-home.conf, vr.conf's eye_height): read now, again when a file changes
    for said in settings::load() {
        eprintln!("carbonian-vr-home: {said}");
    }
    let mut surface_was = cfg().measure_surface; // a change of measure_surface measures the floor
    let mut colours = None;
    let mut palette_checked = Instant::now() - Duration::from_secs(10);
    let mut palette_mtime = None;
    let mut panel_scs: [Option<gpu::Swap>; link::PANELS] = std::array::from_fn(|_| None);
    let mut own: [Option<Own>; link::PANELS] = std::array::from_fn(|_| None);
    // zero copy: each panel's picture kept on the GPU (only what changed is written), its client's pool mapped
    let mut canvases: Vec<Option<gpu::Shared>> = (0..link::PANELS).map(|_| None).collect();
    let mut shm_maps: Vec<Option<ShmMap>> = (0..link::PANELS).map(|_| None).collect();
    // ... a GPU app's buffers imported, a few a panel (an app turns between two to four): (the dmabuf's inode, image)
    let mut imported: Vec<Vec<(u64, gpu::Imported)>> = (0..link::PANELS).map(|_| Vec::new()).collect();
    let mut hidden = [false; link::PANELS];
    let mut hand_hit: [Option<usize>; 2] = [None; 2]; // the panel each ray met last frame
    let mut buttons_was = [false; 6]; // B, A, X, the sticks' clicks (left, right), Y
    let mut zoomed: Option<Zoomed> = None;
    let mut still: [(Option<xr::Posef>, Instant); 2] = [(None, Instant::now()); 2]; // each controller's last move
    let mut grab_own: Option<usize> = None;
    let mut moved_from: Option<xr::Posef> = None; // the main panel before a recenter
    // the mouse in the space: a direction around the head (yaw, pitch), aimed at the main panel at first and on
    // a recenter; the ray from the head along it points like a controller's, shown while the mouse moves
    let mut mouse_dir = (0.0f32, 0.0f32);
    let mut mouse_aimed = false;
    let mut mouse_at = Instant::now() - Duration::from_secs(60);
    let mut mouse_uv = (u32::MAX, u32::MAX, usize::MAX);
    let mut mouse_ray: Option<(xr::Vector3f, xr::Vector3f)> = None;
    let mut zoom_req: Option<Option<usize>> = None; // a zoom asked for: on this panel (None: none pointed at)
    let mut panel_drag: Option<(usize, f32, xr::Vector3f)> = None;
    let mut model_move: Option<(usize, f32, xr::Vector3f)> = None; // Super + drag on a model: it, its distance, offset // Super + drag: the panel, its distance, its offset // the mouse's ray now (from the head), while it shows
    // the video (video.rs): its frames' swapchain; shown immersive (the home out of sight) after a dip to black, and
    // back the same way; where it was started facing (the head's yaw, where it is); the progress bar's last showing
    // OpenGL for libmpv (gl.rs), made at the first video; the image it draws into, shared with Vulkan
    let mut gl_ctx: Option<gl::Gl> = None;
    let mut gl_failed = false;
    let mut shared: Option<(gpu::Shared, gl::Target)> = None;
    // the video's swapchain in the shared image's own format where the runtime has it (a plain copy), else a blit
    const R8G8B8A8_SRGB_FMT: u32 = 43;
    let video_same_format = formats.contains(&R8G8B8A8_SRGB_FMT);
    let video_format = if video_same_format { R8G8B8A8_SRGB_FMT } else { format };
    let mut dumped = false;
    // the figures (figures.rs): plots sent to the home, panels from FIRST_FIG on; which program each came from, whether
    // it can be turned; the one the mouse is on, the one it drags; the focus (one panel lit, the others dimmed)
    // the 3D models: those shown, those being read (their file, where they go when known: from the scene; at their
    // real size), the one the mouse drags, the one each hand holds (and how), the last touched (pin / unpin)
    let mut models3d: Vec<Model3d> = Vec::new();
    let mut loading: Vec<(std::sync::mpsc::Receiver<(std::path::PathBuf, Result<models::Mesh, String>)>, Option<scene::Placed>, bool)> = Vec::new();
    let mut model_pointed: Option<usize> = None; // nearest under the mouse, not pinned (it takes the mouse)
    let mut model_under: Option<usize> = None; // nearest under the mouse, pinned or not (the middle button pins it)
    let mut model_drag: Option<usize> = None;
    let mut model_grab: [Option<(usize, xr::Posef)>; 2] = [None, None];
    let mut model_scale0: Option<(f32, f32)> = None;
    let mut pin_hold: [Option<(usize, Instant)>; 2] = [None, None]; // a grip held on a pinned model since // both hands on one model: (their distance then, its scale then)
    let mut last_model: Option<usize> = None;
    let mut scene_kept = String::new();
    let mut missing: Vec<scene::Placed> = Vec::new(); // in the scene, their files not read
    let mut scene_checked = Instant::now();
    let mut shot_checked = Instant::now();
    let mut scene_mtime = scene::mtime();
    // the animations' clock: seconds since 1970, run at animation_speed; the home's start on it
    let unix_now = || std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64());
    let anim_start = unix_now();
    let mut anim_clock = anim_start;
    let mut anim_frame: Option<Instant> = None;
    let default_colour = [0.78, 0.80, 0.86];
    if stage {
        for p in scene::load() {
            loading.push((models::load_in_background(p.path.clone(), default_colour), Some(p), false));
        }
    }
    let mut figs = figures::Figures::new();
    let mut fig_client: [Option<usize>; link::PANELS] = [None; link::PANELS];
    let mut fig_turnable = [false; link::PANELS];
    let mut fig_last: Vec<Option<(u32, u32, Vec<u8>)>> = vec![None; link::PANELS];
    let mut last_fig: Option<usize> = None;
    let mut fig_pointed: Option<usize> = None;
    let mut fig_drag: Option<usize> = None;
    let mut mouse_pointed: Option<usize> = None;
    let mut focus: Option<usize> = None;
    let mut focus_last: Option<usize> = None;
    let mut focus_level = 0.0f32;
    let mut dim_sc = gpu::Gpu::swapchain(&session, format, 4, 4);
    let mut dim_alpha = 0u8;
    let mut focus_logged: Option<usize> = None;
    let mut video: Option<video::Video> = None;
    let mut video_sc: Option<gpu::Swap> = None;
    let mut video_shown = false;
    let mut video_trans: Option<(Instant, bool)> = None;
    let mut video_front = xr::Posef::IDENTITY;
    // a video around the head as the user set it: its size (the angles it takes, 1 as filmed) and its depth (each eye's
    // picture turned toward the other's, radians: nearer when more)
    let mut video_zoom = 1.0f32;
    // the headset just put on: a video around the head turned to where it looks, a moment later (the head settled)
    let mut video_refront: Option<Instant> = None;
    // the bar over a video around the head: its swapchain, where it is, until when it shows, the button pointed at,
    // what its picture last showed; a click asked of it (from the mouse: handled where the rays are)
    let mut bar_sc = gpu::Gpu::swapchain(&session, format, videobar::W as u32, videobar::H as u32);
    let mut bar_pose = xr::Posef::IDENTITY;
    let mut bar_until: Option<Instant> = None;
    let mut bar_hover: Option<usize> = None;
    let mut bar_drawn: Option<(Option<usize>, bool, u32, u32)> = None;
    let mut bar_click = false;
    let mut video_depth = 0.0f32;
    let mut video_swap = false; // the eyes' pictures exchanged (a file made right eye first)
    let mut video_routed = false; // the shell was told the mouse's buttons are the player's
    let mut osd_until = Instant::now();
    let mut osd_sc = gpu::Gpu::swapchain(&session, format, OSD_W as u32, OSD_H as u32);
    let mut osd_frac = -1.0f32;
    let mut video_frames = 0u32;
    let mut video_counted = Instant::now();
    let mut last_new = Instant::now() - Duration::from_secs(10); // the last VR terminal asked for // the grip holds this own panel, not the main one
    let mut panel = Panel { pose: xr::Posef::IDENTITY, width: cfg().panel_width, radius: cfg().panel_distance, placed: false };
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
        saved_head = l.head;
        kept = layout::Layout { head: None, areas: l.areas.clone(), hidden: l.hidden.clone(), ..l }.text();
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
                        if matches!(m, link::Message::MouseButton(0x110, false) | link::Message::PanelButton(0x110, false)) {
                            panel_drag = None; // the left button let go (Super may have gone first)
                            model_move = None;
                        }
                        match m {
                            link::Message::Frame(id, slot) => {
                                if let (Some(px), Some(pic)) = (l.slot(id, slot), l.pics.get(id)) {
                                    let (w, h) = (pic.width as u32, pic.height as u32);
                                    if panel_scs[id].as_ref().is_none_or(|s| s.width != w || s.height != h) {
                                        panel_scs[id] = gpu::Gpu::swapchain(&session, format, w, h);
                                        if id >= link::FIRST_OWN {
                                            eprintln!("carbonian-vr-home: panel {id}: a picture {w}x{h}");
                                        }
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
                            link::Message::Play(path, mode) => {
                                video_zoom = 1.0;
                                video_depth = 0.0;
                                video_swap = false;
                                video = None;
                                video_sc = None;
                                video_shown = false;
                                video_trans = None;
                                if gl_ctx.is_none() && !gl_failed && gpu.mem_fd.is_some() {
                                    match gl::Gl::new() {
                                        Ok(g) => gl_ctx = Some(g),
                                        Err(e) => {
                                            eprintln!("carbonian-vr-home: no OpenGL for the video ({e}): drawn in software");
                                            gl_failed = true;
                                        }
                                    }
                                }
                                match video::Video::open(&path, video::Mode::from_shell(mode), bgra, gl_ctx.is_some()) {
                                    Ok(v) => {
                                        eprintln!("carbonian-vr-home: playing {path}");
                                        video = Some(v);
                                        osd_until = Instant::now() + Duration::from_secs_f32(cfg().video_bar_hide);
                                    }
                                    Err(e) => eprintln!("carbonian-vr-home: {path}: {e}"),
                                }
                            }
                            link::Message::View(path, real) => {
                                eprintln!("carbonian-vr-home: reading {path}");
                                loading.push((models::load_in_background(path.into(), default_colour), None, real));
                            }
                            link::Message::Floor => floor_measure = true,
                            link::Message::Animate(text) => {
                                let words: Vec<String> = text.split_whitespace().map(String::from).collect();
                                match last_model.and_then(|i| models3d.get_mut(i)) {
                                    Some(m) => {
                                        let bad = m.anim.read(&words);
                                        if !bad.is_empty() {
                                            eprintln!("carbonian-vr-home: animate: not understood: {}", bad.join(" "));
                                        }
                                        eprintln!("carbonian-vr-home: {} animated:{}", m.path.display(), m.anim.text());
                                    }
                                    None => eprintln!("carbonian-vr-home: animate: no model touched yet"),
                                }
                            }
                            link::Message::Reload => {
                                for said in settings::load() {
                                    eprintln!("carbonian-vr-home: {said}");
                                }
                                eprintln!("carbonian-vr-home: settings read again");
                                colours = None; // the floor drawn again
                                refloor = true;
                            }
                            link::Message::Pin(on) => {
                                if let Some(m) = last_model.and_then(|i| models3d.get_mut(i)) {
                                    m.pinned = on;
                                }
                            }
                            link::Message::Stop => {
                                if video.is_some() && video_trans.is_none() {
                                    video_trans = Some((Instant::now(), false));
                                }
                            }
                            // the middle button on a model: pinned (a decoration) or loose again
                            link::Message::MouseButton(0x112, true) if model_under.is_some() => {
                                if let Some(i) = model_under {
                                    models3d[i].pinned = !models3d[i].pinned;
                                    last_model = Some(i);
                                }
                            }
                            // on a model: the left button turns it, the right takes it away
                            link::Message::MouseButton(code, pressed) if model_pointed.or(model_drag).is_some() => {
                                let i = model_drag.or(model_pointed).unwrap_or(0);
                                match (code, pressed) {
                                    (0x110, true) => {
                                        model_drag = Some(i);
                                        last_model = Some(i);
                                    }
                                    (0x110, false) => model_drag = None,
                                    (0x111, true) if i < models3d.len() => {
                                        let m = models3d.remove(i);
                                        eprintln!("carbonian-vr-home: model {} taken away", m.path.display());
                                        m.mesh.free(&gpu);
                                        model_pointed = None;
                                        model_under = None;
                                        model_drag = None;
                                        model_move = None;
                                        model_grab = [None, None];
                                        last_model = None;
                                    }
                                    _ => {}
                                }
                            }
                            // the middle button, the mouse's B: a video around the head ends; on a panel, the focus (again:
                            // off); where no panel is, a VR terminal there
                            link::Message::MouseButton(0x112, pressed) => {
                                let around = video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive());
                                if !pressed {
                                } else if around {
                                    bar_click = true; // the bar shows (or what it points at is done); it no longer ends the video
                                } else if focus.is_some() {
                                    focus = None;
                                } else if let Some(id) = mouse_pointed {
                                    focus = Some(id);
                                    focus_last = Some(id);
                                } else if let (Some((o, d)), Some(id)) =
                                    (mouse_ray, (link::FIRST_OWN..link::KEYBOARD).find(|&i| own[i].is_none()))
                                {
                                    if last_new.elapsed() > Duration::from_secs(1) {
                                        last_new = Instant::now();
                                        let at = add_scaled(o, d, cfg().terminal_distance);
                                        let (dx, dz) = (at.x - o.x, at.z - o.z);
                                        own[id] = Some(Own {
                                            pose: Some(xr::Posef { orientation: facing(o, at), position: at }),
                                            from: id,
                                            scale: 1.0,
                                            radius: (dx * dx + dz * dz).sqrt().clamp(0.5, 4.0),
                                        });
                                        l.send(link::NEW_TERMINAL, id as u32, 0);
                                    }
                                }
                            }
                            // on a figure: the left button drags it round (a 3D plot), the right closes it
                            link::Message::MouseButton(code, pressed) if fig_pointed.or(fig_drag).is_some() => {
                                let id = fig_drag.or(fig_pointed).unwrap_or(0);
                                match (code, pressed) {
                                    (0x110, true) if fig_turnable[id] => fig_drag = Some(id),
                                    (0x110, false) => fig_drag = None,
                                    (0x111, true) => {
                                        if let Some(c) = fig_client[id] {
                                            figs.send(c, 4, 0, 0);
                                        }
                                        own[id] = None;
                                        panel_scs[id] = None;
                                        fig_client[id] = None;
                                        fig_turnable[id] = false;
                                        fig_pointed = None;
                                        fig_drag = None;
                                        if focus == Some(id) {
                                            focus = None;
                                        }
                                    }
                                    _ => {}
                                }
                            }
                            link::Message::MouseButton(0x110 | 0x111, true)
                                if video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive()) =>
                            {
                                bar_click = true; // the bar: shows, or does what the mouse points at
                            }
                            link::Message::MouseButton(code, true) => {
                                if let Some(v) = video.as_ref() {
                                    match code {
                                        0x110 => v.toggle_pause(), // left: pause, play
                                        0x111 => {
                                            // right: back to the home
                                            if video_trans.is_none() {
                                                video_trans = Some((Instant::now(), false));
                                            }
                                        }
                                        _ => {}
                                    }
                                    osd_until = Instant::now() + Duration::from_secs_f32(cfg().video_bar_hide);
                                }
                            }
                            link::Message::MouseButton(_, false) => {}
                            // Super + the mouse in a video around the head: the wheel its size, with Shift its depth, with Ctrl
                            // its tilt; the middle button puts its front where the head looks
                            link::Message::PanelAxis(steps, mods) if video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive()) => {
                                if mods & 2 != 0 {
                                    video_depth = (video_depth - steps as f32 * 0.1f32.to_radians()).clamp(-VIDEO_DEPTH_MAX, VIDEO_DEPTH_MAX);
                                } else if mods & 4 != 0 {
                                    video_front.orientation = qmul(video_front.orientation, pitch_quat(-steps as f32 * 2f32.to_radians()));
                                } else {
                                    video_zoom = (video_zoom * 1.05f32.powi(-steps)).clamp(0.5, 1.4);
                                }
                            }
                            link::Message::PanelButton(0x112, true) if video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive()) => {
                                if let Some(l) = last_time.and_then(|lt| view.locate(&base, lt).ok()) {
                                    video_front = xr::Posef { orientation: upright(l.pose.orientation), position: l.pose.position };
                    video_depth = 0.0; // a recentre: as filmed again (depth, size, tilt)
                    video_zoom = 1.0;
                                }
                            }
                            // Super + the mouse on a panel: the left button drags it, the middle zooms it
                            // Super + the left button on a loose model: it follows the mouse's point, its distance kept
                            link::Message::PanelButton(0x110, true) if model_pointed.is_some() => {
                                if let (Some(i), Some((o, d))) = (model_pointed, mouse_ray) {
                                    let p = models3d[i].pose.position;
                                    let v = sub(p, o);
                                    let dist = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
                                    model_move = Some((i, dist, sub(p, add_scaled(o, d, dist))));
                                    last_model = Some(i);
                                }
                            }
                            // Super + the wheel on a model: its size; with Shift its distance (up: farther), as a panel's
                            link::Message::PanelAxis(steps, mods) if model_move.map(|m| m.0).or(model_pointed).is_some() => {
                                let i = model_move.map(|m| m.0).or(model_pointed).unwrap_or(0);
                                if let (Some(m), Some((o, _))) = (models3d.get_mut(i), mouse_ray) {
                                    if mods & 2 != 0 {
                                        let step = -steps as f32 * cfg().panel_push_step;
                                        let v = sub(m.pose.position, o);
                                        let n = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt().max(1e-3);
                                        let to = (n + step).clamp(0.2, 8.0);
                                        m.pose.position = add_scaled(o, v, to / n);
                                        if let Some(g) = model_move.as_mut() {
                                            g.1 = (g.1 + step).clamp(0.2, 8.0);
                                        }
                                    } else {
                                        m.scale = (m.scale * cfg().panel_size_step.powi(-steps)).clamp(1e-6, 1e6);
                                    }
                                }
                            }
                            link::Message::PanelButton(code, pressed) => match (code, pressed) {
                                (0x110, true) => {
                                    if let (Some(id), Some((o, d))) = (mouse_pointed, mouse_ray) {
                                        if id > 0 && id < link::FIRST_OWN && own[id].is_none() {
                                            own[id] = detach(id, &panel, &panel_scs, &away(&hidden, &own), cylinder);
                                        }
                                        let at = if id == 0 { Some(panel.pose.position) } else { own[id].as_ref().and_then(|w| w.pose).map(|p| p.position) };
                                        if let Some(p) = at {
                                            let v = sub(p, o);
                                            let dist = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
                                            panel_drag = Some((id, dist, sub(p, add_scaled(o, d, dist))));
                                        }
                                    }
                                }
                                (0x112, true) => zoom_req = Some(mouse_pointed),
                                _ => {}
                            },
                            // Super + the wheel on a panel: its size (up: bigger); with Shift its distance (up: farther)
                            link::Message::PanelAxis(steps, mods) => {
                                if let (Some(id), Some((o, _))) = (panel_drag.map(|g| g.0).or(mouse_pointed), mouse_ray) {
                                    if mods & 2 != 0 {
                                        let step = -steps as f32 * cfg().panel_push_step;
                                        let push = |p: xr::Vector3f| {
                                            let v = sub(p, o);
                                            let n = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt().max(1e-3);
                                            let to = (n + step).clamp(0.4, 6.0);
                                            add_scaled(o, v, to / n)
                                        };
                                        if id == 0 {
                                            panel.pose.position = push(panel.pose.position);
                                            panel.radius = (panel.radius + step).clamp(0.4, 6.0);
                                        } else if let Some(w) = own[id].as_mut() {
                                            if let Some(p) = w.pose.as_mut() {
                                                p.position = push(p.position);
                                                w.radius = (w.radius + step).clamp(0.4, 6.0);
                                            }
                                        }
                                        if let Some(g) = panel_drag.as_mut() {
                                            g.1 = (g.1 + step).clamp(0.4, 6.0);
                                        }
                                    } else {
                                        let k = cfg().panel_size_step.powi(-steps);
                                        if id == 0 {
                                            panel.width = (panel.width * k).clamp(0.4, 6.0);
                                        } else if let Some(w) = own[id].as_mut() {
                                            w.scale = (w.scale * k).clamp(0.2, 6.0);
                                        }
                                    }
                                }
                            }
                            link::Message::MouseAxis(steps) if model_pointed.is_some() => {
                                // the wheel on a model: bigger (up) or smaller
                                if let Some(m) = model_pointed.and_then(|i| models3d.get_mut(i)) {
                                    m.scale = (m.scale * 1.1f32.powi(-steps)).clamp(1e-6, 1e6);
                                }
                            }
                            link::Message::MouseAxis(steps) if fig_pointed.is_some_and(|id| fig_turnable[id]) => {
                                // the wheel on a 3D plot: zoom (up: nearer)
                                let id = fig_pointed.unwrap_or(0);
                                if let Some(c) = fig_client[id] {
                                    figs.send(c, 2, (1.1f32.powi(-steps) * 1000.0) as i32, 0);
                                }
                            }
                            link::Message::MouseAxis(steps) => {
                                if let Some(v) = video.as_ref() {
                                    v.seek(-steps * 10); // up: ahead 10 s
                                    osd_until = Instant::now() + Duration::from_secs_f32(cfg().video_bar_hide);
                                }
                            }
                            link::Message::Mouse(dx, dy) if model_drag.is_some() => {
                                // dragging a model: it turns; the pointer stays on it
                                let head_now = last_time.and_then(|lt| view.locate(&base, lt).ok()).map(|v| v.pose.position);
                                if let (Some(m), Some(hp)) = (model_drag.and_then(|i| models3d.get_mut(i)), head_now) {
                                    model_turn(m, hp, dx, dy);
                                }
                                mouse_at = Instant::now();
                            }
                            link::Message::Mouse(dx, dy) if fig_drag.is_some() => {
                                // dragging a 3D plot: it turns (a third of a degree a pixel); the pointer stays on it
                                if let Some(c) = fig_drag.and_then(|id| fig_client[id]) {
                                    figs.send(c, 1, (-dx * 33.0) as i32, (dy * 33.0) as i32);
                                }
                                mouse_at = Instant::now();
                            }
                            link::Message::Mouse(dx, dy) => {
                                mouse_dir.0 -= dx * cfg().mouse_speed;
                                mouse_dir.1 = (mouse_dir.1 - dy * cfg().mouse_speed).clamp(-cfg().mouse_pitch, cfg().mouse_pitch);
                                mouse_at = Instant::now();
                            }
                            link::Message::DmabufFrame(f) => {
                                let id = f.panel;
                                // DRM's ARGB8888 / XRGB8888 are B, G, R, A in memory; ABGR / XBGR are R, G, B, A
                                let vkf = match f.format {
                                    0x3432_5241 | 0x3432_5258 => Some(ash::vk::Format::B8G8R8A8_SRGB),
                                    0x3432_4241 | 0x3432_4258 => Some(ash::vk::Format::R8G8B8A8_SRGB),
                                    _ => None,
                                };
                                if let (true, Some(vkf), Some(&(fd0, _, _))) = (id < link::PANELS, vkf, f.planes.first()) {
                                    let (w, h) = (f.width, f.height);
                                    if panel_scs[id].as_ref().is_none_or(|s| s.width != w || s.height != h) {
                                        panel_scs[id] = gpu::Gpu::swapchain(&session, format, w, h);
                                        if id >= link::FIRST_OWN {
                                            eprintln!("carbonian-vr-home: panel {id}: a picture {w}x{h}");
                                        }
                                    }
                                    wait_dmabuf(fd0);
                                    // SAFETY: fstat of a descriptor the shell passed
                                    let ino: u64 = unsafe {
                                        let mut st: libc::stat = std::mem::zeroed();
                                        if libc::fstat(fd0, &raw mut st) == 0 { st_ino(&st) } else { 0 }
                                    };
                                    let cache = &mut imported[id];
                                    // another size: the old ones go
                                    if cache.iter().any(|(_, i)| i.width != w || i.height != h || i.format != vkf) {
                                        for (_, i) in cache.drain(..) {
                                            gpu.free_imported(i);
                                        }
                                    }
                                    if !cache.iter().any(|(k, _)| *k == ino) {
                                        match gpu.import_dmabuf(w, h, vkf, f.modifier, &f.planes) {
                                            Some(img) => {
                                                if cache.len() >= 6 {
                                                    let (_, old) = cache.remove(0);
                                                    gpu.free_imported(old);
                                                }
                                                cache.push((ino, img));
                                            }
                                            None => eprintln!("carbonian-vr-home: a dmabuf of panel {id} would not import (format {:#x}, modifier {:#x})", f.format, f.modifier),
                                        }
                                    }
                                    if let (Some((_, img)), Some(sc)) = (cache.iter().find(|(k, _)| *k == ino), panel_scs[id].as_mut()) {
                                        gpu.copy_imported(img, sc, vkf.as_raw() as u32 == format);
                                    }
                                }
                                for &(fd, _, _) in &f.planes {
                                    // SAFETY: our copies of the descriptors (an import duplicated its own)
                                    unsafe { libc::close(fd) };
                                }
                                l.send(link::SHM_DONE, f.panel as u32, f.id);
                            }
                            link::Message::ShmFrame(f) => {
                                let id = f.panel;
                                if id < link::PANELS && f.fd >= 0 && f.width > 0 && f.height > 0 {
                                    let (w, h) = (f.width, f.height);
                                    if panel_scs[id].as_ref().is_none_or(|s| s.width != w || s.height != h) {
                                        panel_scs[id] = gpu::Gpu::swapchain(&session, format, w, h);
                                        if id >= link::FIRST_OWN {
                                            eprintln!("carbonian-vr-home: panel {id}: a picture {w}x{h}");
                                        }
                                    }
                                    if canvases[id].as_ref().is_none_or(|c| c.width != w || c.height != h) {
                                        if let Some(old) = canvases[id].take() {
                                            gpu.free_shared(old);
                                        }
                                        canvases[id] = gpu.local_image(w, h, ash::vk::Format::from_raw(format as i32));
                                    }
                                    let need = u64::from(f.offset) + u64::from(f.y + f.h).saturating_sub(1) * u64::from(f.stride)
                                        + u64::from(f.x + f.w) * 4;
                                    let map = ShmMap::get(&mut shm_maps[id], f.fd).filter(|m| need <= m.len as u64).map(|m| m.ptr);
                                    if let (Some(base), Some(c), Some(sc)) = (map, canvases[id].as_ref(), panel_scs[id].as_mut()) {
                                        let swap_rb = !bgra; // the pool is BGRA (ARGB8888 / XRGB8888 in memory)
                                        gpu.local_update(c, sc, (f.x, f.y, f.w, f.h), |dst| {
                                            let row = (f.w * 4) as usize;
                                            for r in 0..f.h as usize {
                                                let src = f.offset as usize + (f.y as usize + r) * f.stride as usize + f.x as usize * 4;
                                                // SAFETY: within the mapping (checked against its length above)
                                                let from = unsafe { std::slice::from_raw_parts(base.add(src), row) };
                                                let to = &mut dst[r * row..(r + 1) * row];
                                                to.copy_from_slice(from);
                                                if swap_rb {
                                                    for p in to.chunks_exact_mut(4) {
                                                        p.swap(0, 2);
                                                    }
                                                }
                                            }
                                        });
                                    }
                                }
                                if f.fd >= 0 {
                                    // SAFETY: our copy of the descriptor (the mapping keeps the pool)
                                    unsafe { libc::close(f.fd) };
                                }
                                l.send(link::SHM_DONE, f.panel as u32, f.id);
                            }
                            link::Message::Recenter if video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive()) => {
                                if let Some(l) = last_time.and_then(|lt| view.locate(&base, lt).ok()) {
                                    video_front = xr::Posef { orientation: upright(l.pose.orientation), position: l.pose.position };
                    video_depth = 0.0; // a recentre: as filmed again (depth, size, tilt)
                    video_zoom = 1.0;
                                }
                            }
                            link::Message::Recenter => {
                                mouse_aimed = false;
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
                                    own[id] = Some(Own { pose: None, from, scale: 1.0, radius: cfg().panel_distance });
                                    eprintln!("carbonian-vr-home: panel {id} (beside {from})");
                                }
                            }
                            link::Message::PanelGone(id) => {
                                if id < link::PANELS {
                                    own[id] = None;
                                    panel_scs[id] = None;
                                    for (_, i) in imported[id].drain(..) {
                                        gpu.free_imported(i);
                                    }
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
        // the figures' programs: new frames (a new figure gets a panel, beside the last one), programs gone
        for e in figs.poll() {
            match e {
                figures::Event::Frame(f) => {
                    let id = fig_client.iter().position(|c| *c == Some(f.client)).or_else(|| {
                        (link::FIRST_FIG..link::PANELS).find(|&i| own[i].is_none() && fig_client[i].is_none())
                    });
                    let Some(id) = id else { continue };
                    if own[id].is_none() {
                        let from = last_fig.filter(|&l| own[l].is_some()).unwrap_or(id);
                        own[id] = Some(Own { pose: None, from, scale: 1.0, radius: cfg().panel_distance });
                        last_fig = Some(id);
                        eprintln!("carbonian-vr-home: figure \"{}\" ({}x{}{})", f.title, f.width, f.height,
                            if f.turnable { ", turnable" } else { "" });
                    }
                    fig_client[id] = Some(f.client);
                    fig_turnable[id] = f.turnable;
                    fig_last[id] = Some((f.width, f.height, f.rgba.clone())); // for a picture of it (carbonian-vr-shot)
                    if panel_scs[id].as_ref().is_none_or(|s| s.width != f.width || s.height != f.height) {
                        panel_scs[id] = gpu::Gpu::swapchain(&session, format, f.width, f.height);
                    }
                    let mut px = f.rgba;
                    if bgra {
                        for p in px.chunks_exact_mut(4) {
                            p.swap(0, 2);
                        }
                    }
                    if let Some(sc) = panel_scs[id].as_mut() {
                        gpu.upload(sc, &px);
                    }
                }
                figures::Event::Gone(client) => {
                    if let Some(id) = fig_client.iter().position(|c| *c == Some(client)) {
                        fig_client[id] = None;
                        fig_turnable[id] = false;
                    }
                }
            }
        }

        if quit && running {
            session.request_exit().ok();
        }

        while let Some(event) = instance.poll_event(&mut events).ok().flatten() {
            if let xr::Event::UserPresenceChangedEXT(e) = event {
                eprintln!("carbonian-vr-home: the headset {}", if e.is_user_present() { "on" } else { "off" });
                if e.is_user_present() {
                    video_refront = Some(Instant::now() + Duration::from_millis(600));
                }
                if let Some(l) = link.as_ref() {
                    l.send(link::PRESENCE, u32::from(e.is_user_present()), 0);
                }
            }
            if let xr::Event::SessionStateChanged(e) = event {
                match e.state() {
                    xr::SessionState::READY => {
                        if session.begin(xr::ViewConfigurationType::PRIMARY_STEREO).is_ok() {
                            running = true;
                        }
                    }
                    xr::SessionState::FOCUSED => {
                        focused = true;
                        fade_from = Some(Instant::now());
                        fade = if faded_once { (0.0, cfg().fade_in) } else { (cfg().fade_start_hold, cfg().fade_start) };
                        if faded_once {
                            ready_at = Some(Instant::now());
                        } else {
                            eprintln!("carbonian-vr-home: focused after {} ms", started.elapsed().as_millis());
                        }
                        faded_once = true;
                        if let Some(l) = link.as_ref() {
                            l.send(link::MOUSE_CAPTURE, 1, 0); // the mouse is the pointer in the space
                        }
                    }
                    xr::SessionState::VISIBLE => {
                        focused = false;
                        if let Some(l) = link.as_ref() {
                            l.send(link::MOUSE_CAPTURE, 0, 0); // the desktop's mouse again, while another app has it
                        }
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
            // the settings changed on disk: read again, the floor drawn again (its colours are settings too)
            if let Some(said) = settings::reload_if_changed() {
                for s in said {
                    eprintln!("carbonian-vr-home: {s}");
                }
                eprintln!("carbonian-vr-home: settings read again");
                colours = None;
                refloor = true; // eye_height may have changed: the floor under the head again
                // measure_surface changed: a controller lies on that surface now, the floor measured from it
                if cfg().measure_surface != surface_was {
                    surface_was = cfg().measure_surface;
                    floor_measure = true;
                }
            }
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
                head: None,
            };
            let text = now.text();
            if text != kept {
                layout::save(&layout::Layout { head: last_head.or(saved_head), ..now }.text());
                kept = text;
            }
        }

        if !panel.placed {
            if let Ok(loc) = view.locate(&base, t) {
                let f = loc.location_flags;
                // where the cameras have the head (a valid position comes earlier, from the IMU alone: placed there,
                // the panel would jump when the tracking takes over), or, without them, after FADE_WAIT_S
                let tracked = f.contains(xr::SpaceLocationFlags::POSITION_TRACKED) || started.elapsed().as_secs_f32() > FADE_WAIT_S;
                if tracked && f.contains(xr::SpaceLocationFlags::POSITION_VALID) && f.contains(xr::SpaceLocationFlags::ORIENTATION_VALID) {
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
                    // the floor eye_height under the head (seated), not the runtime's floor: where the user sits
                    let floor_y = loc.pose.position.y - cfg().eye_height;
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
            } else if let (Ok(l), true) = (view.locate(&base, t), i >= link::FIRST_FIG) {
                // a first figure: ahead and to the right, nearer than the terminal (not over it), facing the head
                let turned = xr::Posef { orientation: qmul(upright(l.pose.orientation), yaw_quat(-cfg().figure_turn)), position: l.pose.position };
                radius = cfg().figure_distance;
                in_front(turned, cfg().figure_distance)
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

        // the controllers (only with the focus; none when switched off: vr-home.conf controllers off, the quick
        // settings' tile; what a hand held is let go)
        let controllers_on = cfg().controllers > 0.5;
        if !controllers_on {
            grabbing = None;
            model_grab = [None, None];
            model_scale0 = None;
        }
        if focused && controllers_on && session.sync_actions(&[xr::ActiveActionSet::new(&set)]).is_ok() {
            // the left menu: a short press recenters (on its release); held 1.5 s, the floor is measured where the lower
            // controller lies (the other one, put on the floor)
            if let Ok(m) = menu.state(&session, hands[0]) {
                if m.current_state && !menu_was {
                    menu_down = Some(Instant::now());
                }
                if let Some(since) = menu_down {
                    if m.current_state && since.elapsed() > Duration::from_millis(1500) {
                        floor_measure = true;
                        menu_down = None; // done: its release recenters nothing
                    } else if !m.current_state && video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive()) {
                        // a video around the head: its front where the head looks (the panels stay)
                        if let Ok(l) = view.locate(&base, t) {
                            video_front = xr::Posef { orientation: upright(l.pose.orientation), position: l.pose.position };
                    video_depth = 0.0; // a recentre: as filmed again (depth, size, tilt)
                    video_zoom = 1.0;
                        }
                        menu_down = None;
                    } else if !m.current_state {
                        if panel.placed {
                            moved_from = Some(panel.pose); // the other panels come along, where they are around it
                        }
                        mouse_aimed = false;
                        panel.placed = false;
                        menu_down = None;
                    }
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
                // a model: the grip with the hand's ray on it holds it (both hands: they size it); a pinned one is let
                // loose by holding the grip a second
                if let Some((i, off)) = model_grab[h] {
                    match loc {
                        Some(l) if squeeze >= 0.4 && i < models3d.len() => {
                            let both = model_grab[1 - h].is_some_and(|g| g.0 == i);
                            if both && h == 1 {
                                let other = hand_spaces[0].locate(&base, t).ok().map(|o| o.pose.position);
                                if let Some(op) = other {
                                    let dd = sub(l.pose.position, op);
                                    let dist = (dd.x * dd.x + dd.y * dd.y + dd.z * dd.z).sqrt().max(0.01);
                                    let (d0, s0) = *model_scale0.get_or_insert((dist, models3d[i].scale));
                                    models3d[i].scale = (s0 * dist / d0).clamp(1e-6, 1e6);
                                }
                            } else if !both || h == 0 {
                                // the stick while holding: forward and back push it away and bring it near, sideways sizes
                                // it (as a panel)
                                let mut p = pose_mul(l.pose, off);
                                if let Ok(st) = stick.state(&session, hands[h]) {
                                    let x = if st.current_state.x.abs() > 0.2 { st.current_state.x } else { 0.0 };
                                    let y = if st.current_state.y.abs() > 0.2 { st.current_state.y } else { 0.0 };
                                    if y != 0.0 {
                                        let v = sub(p.position, l.pose.position);
                                        let n = (v.x * v.x + v.y * v.y + v.z * v.z).sqrt();
                                        let step = y * dt * 1.2;
                                        if n > 1e-3 && n + step > 0.05 && n + step < 8.0 {
                                            p.position = add_scaled(p.position, v, step / n);
                                        }
                                    }
                                    if x != 0.0 {
                                        models3d[i].scale = (models3d[i].scale * (x * dt * 0.8).exp()).clamp(1e-6, 1e6);
                                    }
                                    if x != 0.0 || y != 0.0 {
                                        model_grab[h] = Some((i, pose_mul(pose_inv(l.pose), p)));
                                    }
                                }
                                models3d[i].pose = p;
                            }
                        }
                        _ => {
                            model_grab[h] = None;
                            model_scale0 = None;
                            // the other hand, if it holds the same model, holds it from where it is now
                            if let (Some((j, _)), Some(l)) = (model_grab[1 - h], hand_spaces[1 - h].locate(&base, t).ok()) {
                                if j < models3d.len() {
                                    model_grab[1 - h] = Some((j, pose_mul(pose_inv(l.pose), models3d[j].pose)));
                                }
                            }
                        }
                    }
                    continue;
                }
                if squeeze < 0.4 {
                    pin_hold[h] = None;
                }
                if squeeze > 0.6 && grabbing != Some(h) {
                    if let (Some(l), Ok(a)) = (loc, aim_spaces[h].locate(&base, t)) {
                        let dir = normalized(qrot(a.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 }));
                        let near = models3d
                            .iter()
                            .enumerate()
                            .filter_map(|(i, m)| model_hit(m, a.pose.position, dir).map(|d| (d, i)))
                            .min_by(|x, y| x.0.total_cmp(&y.0))
                            .filter(|(d, _)| *d < 3.0);
                        let take = match near {
                            Some((_, i)) if models3d[i].pinned => {
                                // a pinned one: a second's hold lets it loose
                                let (j, since) = *pin_hold[h].get_or_insert((i, Instant::now()));
                                if j == i && since.elapsed() > Duration::from_secs(1) {
                                    models3d[i].pinned = false;
                                    pin_hold[h] = None;
                                    Some(i)
                                } else {
                                    None
                                }
                            }
                            Some((_, i)) if grabbing.is_none() => Some(i),
                            _ => None,
                        };
                        if let Some(i) = take {
                            model_grab[h] = Some((i, pose_mul(pose_inv(l.pose), models3d[i].pose)));
                            model_scale0 = None;
                            last_model = Some(i);
                            continue;
                        }
                        if near.is_some() {
                            continue; // on a pinned model, waiting: not the panels
                        }
                    }
                }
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

        // the floor measured: a controller lies on the real floor (the lower one; a still one too); the floor put there,
        // the head's height over it written to vr.conf's eye_height (the lab reads it too)
        if floor_measure {
            floor_measure = false;
            let lowest = hand_spaces
                .iter()
                .filter_map(|s| s.locate(&base, t).ok())
                .filter(|l| l.location_flags.contains(xr::SpaceLocationFlags::POSITION_TRACKED))
                .map(|l| l.pose.position.y)
                .min_by(f32::total_cmp);
            match (lowest, last_head) {
                (Some(y), Some(h)) => {
                    let floor_y = y - CONTROLLER_ON_FLOOR - cfg().measure_surface; // on a desk: its height too
                    floor_pose.position.y = floor_y;
                    let eye = h.position.y - floor_y;
                    eprintln!("carbonian-vr-home: the floor measured (the controller at {:.3} m, on a surface {:.0} cm high): the eyes {:.0} cm over it",
                        y, cfg().measure_surface * 100.0, eye * 100.0);
                    write_eye_height(eye);
                }
                _ => eprintln!("carbonian-vr-home: the floor not measured: no tracked controller (or head)"),
            }
        }

        // the hands and the pointer: where each controller is, its ray, where the active one meets the panel
        let head = view.locate(&base, t).ok().map(|l| l.pose.position);
        let mut grips: Vec<xr::Posef> = Vec::new();
        let mut rays: Vec<(xr::Vector3f, xr::Vector3f, f32, bool)> = Vec::new(); // origin, dir, length, active
        let mut dots: Vec<xr::Vector3f> = Vec::new(); // where the active ray, and the mouse's, meet a panel
        let mut bar_click_at: Option<(xr::Vector3f, xr::Vector3f)> = None; // a trigger pressed on a video: its ray
        if focused && panel.placed {
            let arranged = arrangement(&panel, &panel_scs, &away(&hidden, &own), cylinder);
            let owns = own_shown(&own, &panel_scs, &hidden, per_px);
            for h in (0..2).filter(|_| controllers_on) {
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
                if still[h].1.elapsed().as_secs_f32() > cfg().controllers_hide {
                    continue;
                }
                if let Some(g) = grip {
                    grips.push(g);
                }
                let Some(a) = aim_spaces[h].locate(&base, t).ok().filter(tracked) else { continue };
                let dir = normalized(qrot(a.pose.orientation, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 }));
                let pressed = trigger.state(&session, hands[h]).is_ok_and(|s| s.is_active && s.current_state > 0.6);
                let released = trigger.state(&session, hands[h]).is_ok_and(|s| !s.is_active || s.current_state < 0.4);
                // a video around the head: its bar does it all (the trigger on a button; elsewhere it shows or hides the bar)
                if video_shown && video.as_ref().is_some_and(|v| v.mode.is_some_and(|m| m.immersive())) {
                    let on_bar = bar_until.filter(|u| Instant::now() < *u).and_then(|_| bar_hit(bar_pose, a.pose.position, dir));
                    if let Some((u, v, p, _)) = on_bar {
                        bar_hover = videobar::hit(u, v).map(|x| x.1);
                        dots.push(p);
                        bar_until = Some(Instant::now() + Duration::from_secs(5));
                    }
                    if pressed && !trigger_was[h] {
                        bar_click_at = Some((a.pose.position, dir));
                    }
                    if pressed {
                        trigger_was[h] = true;
                    } else if released {
                        trigger_was[h] = false;
                    }
                    rays.push((a.pose.position, dir, on_bar.map_or(3.0, |x| x.3), true));
                    continue;
                }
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
                            let at = add_scaled(a.pose.position, dir, cfg().terminal_distance);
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
                    // the right A: a loose 3D model nearer than the panel its ray meets is taken out of the scene; else
                    // the panel is put away
                    if h == 1 && edge(&hide, 1, 1, &mut buttons_was) {
                        let model = models3d
                            .iter()
                            .enumerate()
                            .filter(|(_, m)| !m.pinned)
                            .filter_map(|(i, m)| model_hit(m, a.pose.position, dir).map(|d| (d, i)))
                            .min_by(|x, y| x.0.total_cmp(&y.0))
                            .filter(|(d, _)| hit.is_none_or(|x| *d < x.3));
                        if let Some((_, i)) = model {
                            let m = models3d.remove(i);
                            eprintln!("carbonian-vr-home: model {} taken away", m.path.display());
                            m.mesh.free(&gpu);
                            model_pointed = None;
                            model_under = None;
                            model_drag = None;
                            model_move = None;
                            model_grab = [None, None];
                            last_model = None;
                        } else if let Some(id) = hit.map(|x| x.4) {
                            hidden[id] = true;
                            l.send(link::HIDDEN, id as u32, 1);
                        }
                    }
                    // a stick's click: the panel it points at comes close (zoom), or the zoomed one goes back
                    // the left stick's click: the focus on the panel its ray is on (again: off); the right's: the zoom
                    let stick_click = edge(&zoom, h, 3 + h, &mut buttons_was);
                    if stick_click && h == 0 {
                        if focus.is_some() {
                            focus = None;
                        } else if let Some(id) = hit.map(|x| x.4) {
                            focus = Some(id);
                            focus_last = Some(id);
                        }
                    }
                    if stick_click && h == 1 {
                        zoom_req = Some(hit.map(|x| x.4)); // done below, with the mouse's
                    }
                    // the left Y: the keyboard, under the eyes and ahead, tilted as one on a desk; again: away
                    if h == 0 && edge(&keys, 0, 5, &mut buttons_was) {
                        if own[link::KEYBOARD].is_some() {
                            own[link::KEYBOARD] = None;
                            hidden[link::KEYBOARD] = false;
                            l.send(link::KEYBOARD_SHOWN, 0, 0);
                        } else if let Ok(v) = view.locate(&base, t) {
                            let mut pose = in_front(v.pose, cfg().keyboard_distance);
                            pose.position.y = v.pose.position.y - cfg().keyboard_drop;
                            let half = -cfg().keyboard_tilt.to_radians() / 2.0;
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
                        dots.push(p);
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
        // the models read meanwhile: on the GPU, where the scene had them, or ahead of the head (fitted, unless real)
        let mut still = Vec::new();
        for (rx, placed, real) in loading.drain(..) {
            if solid.is_none() && !solid_failed {
                still.push((rx, placed, real)); // the GPU's side not ready: next time
                continue;
            }
            match rx.try_recv() {
                Ok((path, Ok(mesh))) => {
                    let Some(gm) = solid.as_ref().and_then(|sd| solid::MeshGpu::upload_mesh(&gpu, sd, &mesh)) else { continue };
                    let anim = placed.as_ref().map(|p| p.anim.clone()).unwrap_or_default();
                    let name = placed.as_ref().and_then(|p| p.name.clone());
                    let light = placed.as_ref().map(|p| p.light.clone()).unwrap_or_default();
                    let scenery = placed.as_ref().is_some_and(|p| p.scenery);
                    let atmosphere = placed.as_ref().is_some_and(|p| p.atmosphere);
                    let (pose, scale, pinned) = match placed {
                        Some(p) => (p.pose, p.scale, p.pinned),
                        None => {
                            let Ok(l) = view.locate(&base, t) else {
                                gm.free(&gpu);
                                continue;
                            };
                            let mut p = in_front(l.pose, cfg().model_distance);
                            p.position.y = l.pose.position.y - cfg().model_drop;
                            // a place taken by another model: the next one to the right
                            let right = qrot(p.orientation, xr::Vector3f { x: 1.0, y: 0.0, z: 0.0 });
                            for _ in 0..8 {
                                let taken = models3d.iter().any(|m| {
                                    let d = sub(m.pose.position, p.position);
                                    d.x * d.x + d.y * d.y + d.z * d.z < cfg().model_gap * cfg().model_gap * 0.4
                                });
                                if !taken {
                                    break;
                                }
                                p.position = add_scaled(p.position, right, cfg().model_gap);
                            }
                            let scale = if real { 1.0 } else { cfg().model_fit / mesh.size().max(1e-9) };
                            (p, scale, false)
                        }
                    };
                    eprintln!("carbonian-vr-home: model {} ({} triangles, {} pictures){}", path.display(), mesh.indices.len() / 3,
                        mesh.images.len(), if pinned { ", pinned" } else { "" });
                    models3d.push(Model3d {
                        path,
                        mesh: gm,
                        centre: mesh.centre(),
                        min: mesh.min,
                        max: mesh.max,
                        pose,
                        scale,
                        pinned,
                        anim,
                        name,
                        light,
                        scenery,
                        atmosphere,
                        shown: (pose, scale),
                    });
                    if !scenery {
                        last_model = Some(models3d.len() - 1);
                    }
                }
                Ok((_, Err(e))) => {
                    eprintln!("carbonian-vr-home: {e}");
                    if let Some(p) = placed {
                        missing.push(p); // kept in the scene: its file may come back
                    }
                }
                Err(std::sync::mpsc::TryRecvError::Empty) => still.push((rx, placed, real)),
                Err(std::sync::mpsc::TryRecvError::Disconnected) => {}
            }
        }
        loading = still;
        // a picture of the scene asked for (carbonian-vr-shot in the runtime directory: the PNG next to it)
        if shot_checked.elapsed() > Duration::from_millis(500) {
            shot_checked = Instant::now();
            if let (Some(dir), Some(sd)) = (std::env::var_os("XDG_RUNTIME_DIR"), solid.as_mut()) {
                let ask = std::path::Path::new(&dir).join("carbonian-vr-shot");
                if std::fs::remove_file(&ask).is_ok() {
                    sd.shot = Some(ask.with_extension("png"));
                    // the figures too, as they came (RGBA, clear where the plot is): carbonian-vr-shot-figN.png
                    for (i, f) in fig_last.iter().enumerate() {
                        let Some((w, h, px)) = f.clone().filter(|_| own[i].is_some()) else { continue };
                        let path = std::path::Path::new(&dir).join(format!("carbonian-vr-shot-fig{i}.png"));
                        std::thread::spawn(move || {
                            let ok = std::fs::File::create(&path).ok().and_then(|file| {
                                let mut e = png::Encoder::new(std::io::BufWriter::new(file), w, h);
                                e.set_color(png::ColorType::Rgba);
                                e.write_header().ok()?.write_image_data(&px).ok()
                            });
                            eprintln!("carbonian-vr-home: picture {}{}", path.display(), if ok.is_some() { "" } else { ": not written" });
                        });
                    }
                }
            }
        }
        // the animations' clock (sped up, slowed or stopped by animation_speed), every model where it is now
        if let Some(prev) = anim_frame.replace(Instant::now()) {
            anim_clock += prev.elapsed().as_secs_f64() * f64::from(cfg().animation_speed);
        }
        animate(&mut models3d, anim_clock, anim_start);
        // the scene changed by someone else (carbonian-vr-solar, an editor): read again, every model anew
        if stage && scene_checked.elapsed() > Duration::from_secs(1) && scene::mtime() != scene_mtime && loading.is_empty() {
            scene_mtime = scene::mtime();
            eprintln!("carbonian-vr-home: the scene changed, read again");
            model_drag = None;
            model_move = None;
            model_grab = [None, None];
            model_pointed = None;
            model_under = None;
            last_model = None;
            for m in models3d.drain(..) {
                m.mesh.free(&gpu);
            }
            missing.clear();
            for p in scene::load() {
                loading.push((models::load_in_background(p.path.clone(), default_colour), Some(p), false));
            }
            scene_kept = String::new();
        }
        // the scene kept when it changed (checked once a second), in the stage space; not while the scene's models
        // are still being read (they would be left out)
        if stage
            && scene_checked.elapsed() > Duration::from_secs(1)
            && model_drag.is_none()
            && model_grab.iter().all(Option::is_none)
            && loading.iter().all(|l| l.1.is_none())
        {
            scene_checked = Instant::now();
            let now = scene::text(
                &models3d
                    .iter()
                    .map(|m| scene::Placed {
                        path: m.path.clone(),
                        pose: m.pose,
                        scale: m.scale,
                        pinned: m.pinned,
                        anim: m.anim.clone(),
                        name: m.name.clone(),
                        light: m.light.clone(),
                        scenery: m.scenery,
                        atmosphere: m.atmosphere,
                    })
                    .chain(missing.iter().cloned())
                    .collect::<Vec<_>>(),
            );
            if now != scene_kept {
                if !scene_kept.is_empty() || !models3d.is_empty() {
                    scene::save(&now);
                    scene_mtime = scene::mtime(); // ours: not read again
                }
                scene_kept = now;
            }
        }

        // the video: mpv's news, its new frame, the dip into it once it has a picture
        if video.is_none() {
            if let (Some((s, t)), Some(g)) = (shared.take(), gl_ctx.as_ref()) {
                g.free(t);
                gpu.free_shared(s);
            }
        }
        if let Some(v) = video.as_mut() {
            v.poll();
            if v.ended && video_trans.is_none() {
                video_trans = Some((Instant::now(), false));
            }
            if let Some(mode) = v.mode {
                let fmt = if v.gl { video_format } else { format };
                if video_sc.as_ref().is_none_or(|s| s.width != v.width || s.height != v.height) {
                    video_sc = gpu::Gpu::swapchain(&session, fmt, v.width, v.height);
                }
                if v.gl {
                    // the shared image at the video's size (made again when it changes)
                    if shared.as_ref().is_none_or(|(s, _)| s.width != v.width || s.height != v.height) {
                        if let (Some((s, t)), Some(g)) = (shared.take(), gl_ctx.as_ref()) {
                            g.free(t);
                            gpu.free_shared(s);
                        }
                        if let (Some((s, fd)), Some(g)) = (gpu.shared_image(v.width, v.height, ash::vk::Format::R8G8B8A8_SRGB), gl_ctx.as_ref()) {
                            match g.import(fd, s.size, s.width, s.height, gl::GL_SRGB8_ALPHA8) {
                                Some(t) => shared = Some((s, t)),
                                None => {
                                    eprintln!("carbonian-vr-home: OpenGL would not take the video's image");
                                    gpu.free_shared(s);
                                }
                            }
                        }
                    }
                    if let (Some((s, t)), Some(g), Some(sc)) = (shared.as_ref(), gl_ctx.as_ref(), video_sc.as_mut()) {
                        if v.frame_gl(t.fbo) {
                            g.finish();
                            gpu.copy_shared(s, sc, video_same_format);
                            video_frames += 1;
                            // a frame for a look, once (CARBONIAN_VR_HOME_DUMP: raw RGBA with its size in the name)
                            if !dumped && video_frames == 30 {
                                if let Some(path) = std::env::var_os("CARBONIAN_VR_HOME_DUMP") {
                                    if let Some(px) = gpu.read_shared(s) {
                                        let p = format!("{}-{}x{}.rgba", path.to_string_lossy(), s.width, s.height);
                                        std::fs::write(&p, px).ok();
                                        eprintln!("carbonian-vr-home: a frame in {p}");
                                    }
                                }
                                dumped = true;
                            }
                        }
                    }
                } else if let (Some(px), Some(sc)) = (v.frame(), video_sc.as_mut()) {
                    gpu.upload(sc, px);
                    video_frames += 1;
                }
                if video_counted.elapsed() > Duration::from_secs(5) {
                    eprintln!("carbonian-vr-home: video {}x{} {:?}, {:.1} frames a second, decoder {}, {}", v.width, v.height, mode,
                        video_frames as f32 / video_counted.elapsed().as_secs_f32(), v.hwdec(), if v.gl { "OpenGL" } else { "software" });
                    video_frames = 0;
                    video_counted = Instant::now();
                }
                let ready = video_sc.as_ref().is_some_and(|s| s.ready);
                if ready && !video_shown && video_trans.is_none() {
                    if let Ok(l) = view.locate(&base, t) {
                        if mode.immersive() {
                            // around the head, its front where the head looks now
                            // the space's front (the main panel's way from the head), not where the head happens to look (a terminal
                            // to the side, the headset just put on); recentring (the bar, the left menu) takes the gaze
                            let front = if panel.placed { facing(l.pose.position, panel.pose.position) } else { upright(l.pose.orientation) };
                            video_front = xr::Posef { orientation: front, position: l.pose.position };
                    video_depth = 0.0; // a recentre: as filmed again (depth, size, tilt)
                    video_zoom = 1.0;
                            video_trans = Some((Instant::now(), true));
                        } else {
                            video_front = in_front(l.pose, cfg().video_panel_distance);
                            video_shown = true;
                        }
                    }
                }
            }
        }

        // the mouse's ray, from the head (a figure dragged round keeps it where it is)
        // the mouse's buttons and wheel are the home's (a video, a figure, a model)
        let mut mouse_mine = fig_drag.is_some() || model_drag.is_some();
        if fig_drag.is_none() && model_drag.is_none() && mouse_at.elapsed() >= Duration::from_secs_f32(cfg().mouse_hide) {
            fig_pointed = None;
            mouse_pointed = None;
            model_pointed = None;
            model_under = None;
            mouse_ray = None;
        }
        if let (true, true, Some(hd)) = (focused && panel.placed && fig_drag.is_none() && model_drag.is_none(), mouse_at.elapsed() < Duration::from_secs_f32(cfg().mouse_hide), head) {
            if !mouse_aimed {
                let d = normalized(sub(panel.pose.position, hd));
                mouse_dir = ((-d.x).atan2(-d.z), d.y.clamp(-1.0, 1.0).asin());
                mouse_aimed = true;
            }
            let (yaw, pitch) = mouse_dir;
            let dir = xr::Vector3f { x: -yaw.sin() * pitch.cos(), y: pitch.sin(), z: -yaw.cos() * pitch.cos() };
            mouse_ray = Some((hd, dir));
            // Super + drag: the panel follows the mouse's point, its distance kept, facing the head
            if let Some(m) = model_move.and_then(|(i, _, _)| models3d.get_mut(i)) {
                let (_, dist, off) = model_move.unwrap_or((0, 1.0, xr::Vector3f { x: 0.0, y: 0.0, z: 0.0 }));
                m.pose.position = add_scaled(add_scaled(hd, dir, dist), off, 1.0);
            }
            if let Some((id, dist, off)) = panel_drag {
                let np = add_scaled(add_scaled(hd, dir, dist), off, 1.0);
                let pose = xr::Posef { orientation: facing(hd, np), position: np };
                if id == 0 {
                    panel.pose = pose;
                } else if let Some(w) = own[id].as_mut() {
                    w.pose = Some(pose);
                    let (dx, dz) = (np.x - hd.x, np.z - hd.z);
                    w.radius = (dx * dx + dz * dz).sqrt().clamp(0.4, 4.0);
                }
            }
            let arranged = arrangement(&panel, &panel_scs, &away(&hidden, &own), cylinder);
            let owns = own_shown(&own, &panel_scs, &hidden, per_px);
            let hit = arranged
                .iter()
                .filter_map(|&(id, theta, w, asp)| panel.hit_at(theta, w, hd, dir, asp, cylinder).map(|(u, v, p, d)| (u, v, p, d, id)))
                .chain(owns.iter().filter_map(|&(id, pose, w, asp, r)| {
                    let p = Panel { pose, width: w, radius: r, placed: true };
                    p.hit_at(0.0, w, hd, dir, asp, cylinder).map(|(u, v, p, d)| (u, v, p, d, id))
                }))
                .min_by(|x, y| x.3.total_cmp(&y.3));
            // a video panel nearer than any other: the mouse's buttons and wheel are the player's while it points there
            let video_hit = match (video.as_ref().and_then(|v| v.mode), video_sc.as_ref(), video_shown) {
                (Some(video::Mode::Panel), Some(sc), true) => {
                    let p = Panel { pose: video_front, width: cfg().video_panel_width, radius: cfg().video_panel_distance, placed: true };
                    p.hit_at(0.0, cfg().video_panel_width, hd, dir, sc.width as f32 / sc.height as f32, cylinder)
                }
                _ => None,
            };
            let on_video = video_hit.is_some_and(|vh| hit.is_none_or(|x| vh.3 < x.3));
            let hit = if on_video { None } else { hit };
            // a model nearer than the panel: the mouse is its (a pinned one only for the middle button)
            let mut free: Option<(f32, usize)> = None;
            let mut any: Option<(f32, usize)> = None;
            for (i, m) in models3d.iter().enumerate() {
                if let Some(d) = model_hit(m, hd, dir) {
                    if any.is_none_or(|a| d < a.0) {
                        any = Some((d, i));
                    }
                    if !m.pinned && free.is_none_or(|a| d < a.0) {
                        free = Some((d, i));
                    }
                }
            }
            model_under = any.map(|a| a.1);
            let panel_d = hit.map(|x| x.3);
            let on_model = free.filter(|(d, _)| panel_d.is_none_or(|pd| *d < pd));
            model_pointed = on_model.map(|a| a.1);
            if let Some((d, _)) = on_model {
                dots.push(add_scaled(hd, dir, d));
            }
            let hit = if on_model.is_some() { None } else { hit };
            let on_video = on_video || on_model.is_some();
            if let Some(vh) = video_hit.filter(|_| on_video) {
                dots.push(vh.2);
            }
            mouse_pointed = hit.map(|x| x.4);
            // a figure is the home's own: the shell gets no pointer for it, the mouse's buttons and wheel come here
            fig_pointed = hit.map(|x| x.4).filter(|&id| id >= link::FIRST_FIG);
            mouse_mine = on_video || fig_pointed.is_some() || model_pointed.is_some();
            let hit = match hit {
                Some(x) if x.4 >= link::FIRST_FIG => {
                    dots.push(x.2);
                    None
                }
                other => other,
            };
            let on_video = on_video || fig_pointed.is_some();
            match hit {
                Some((u, v, p, _, id)) => {
                    let uv = ((u * 65535.0) as u32, (v * 65535.0) as u32, id);
                    if uv != mouse_uv {
                        if let Some(l) = link.as_ref() {
                            l.send4(link::POINTER, uv.0, uv.1, id as u32);
                        }
                        mouse_uv = uv;
                    }
                    dots.push(p);
                }
                None if !on_video => dots.push(add_scaled(hd, dir, 2.0)),
                None => {}
            }
        }
        // the zoom asked for (the right stick's click, Super + the mouse's middle button): the panel pointed at comes
        // close, or the zoomed one goes back
        if let Some(target) = zoom_req.take() {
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
                                if let (Some(id), Ok(v)) = (target, view.locate(&base, t)) {
                                    let front = in_front(v.pose, cfg().zoom_distance);
                                    let aspect = panel_scs[id].as_ref().map_or(1.6, |s| s.width as f32 / s.height.max(1) as f32);
                                    if id == 0 {
                                        zoomed = Some(Zoomed::Main { pose: panel.pose, width: panel.width, radius: panel.radius });
                                        panel.width = zoom_width(panel.width, panel.radius, aspect);
                                        panel.pose = front;
                                        panel.radius = cfg().zoom_distance;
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
                                            o.radius = cfg().zoom_distance;
                                        }
                                    }
                                }
                            }
                        }
        }
        // the video bar: the mouse's point on it, a click (a trigger's, the mouse's) on a button does it; elsewhere the
        // bar shows (in front of the head, a little under the eyes) or hides
        let around = video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive());
        if around {
            let shown = bar_until.is_some_and(|u| Instant::now() < u);
            if let (Some((o, d)), true) = (mouse_ray, shown) {
                if let Some((u, v, p, _)) = bar_hit(bar_pose, o, d) {
                    bar_hover = videobar::hit(u, v).map(|x| x.1);
                    dots.push(p);
                    bar_until = Some(Instant::now() + Duration::from_secs(5));
                }
            }
            let click = bar_click_at.or(if bar_click { mouse_ray.or_else(|| head.map(|h| (h, xr::Vector3f { x: 0.0, y: 0.0, z: -1.0 }))) } else { None });
            bar_click = false;
            if let Some((o, d)) = click {
                let act = if shown { bar_hit(bar_pose, o, d).and_then(|(u, v, _, _)| videobar::hit(u, v)) } else { None };
                match (act, video.as_ref()) {
                    (Some((act, _)), Some(v)) => {
                        bar_until = Some(Instant::now() + Duration::from_secs(5));
                        match act {
                            videobar::Act::Back => v.seek(-10),
                            videobar::Act::Ahead => v.seek(10),
                            videobar::Act::Play => v.toggle_pause(),
                            videobar::Act::Seek(f) => v.seek_to(f),
                            videobar::Act::Smaller => video_zoom = (video_zoom / 1.08).clamp(0.5, 1.4),
                            videobar::Act::Bigger => video_zoom = (video_zoom * 1.08).clamp(0.5, 1.4),
                            videobar::Act::Flatter => video_depth = (video_depth - 0.003).clamp(-VIDEO_DEPTH_MAX, VIDEO_DEPTH_MAX),
                            videobar::Act::Deeper => video_depth = (video_depth + 0.003).clamp(-VIDEO_DEPTH_MAX, VIDEO_DEPTH_MAX),
                            videobar::Act::Swap => {
                                video_swap = !video_swap;
                                eprintln!("carbonian-vr-home: the video's eyes {}", if video_swap { "exchanged" } else { "as filmed" });
                            }
                            videobar::Act::Recentre => {
                                if let Ok(l) = view.locate(&base, t) {
                                    video_front = xr::Posef { orientation: upright(l.pose.orientation), position: l.pose.position };
                                }
                                video_depth = 0.0;
                                video_zoom = 1.0;
                            }
                            videobar::Act::Close => {
                                if video_trans.is_none() {
                                    video_trans = Some((Instant::now(), false));
                                }
                                bar_until = None;
                            }
                        }
                    }
                    _ if shown => bar_until = None,
                    _ => {
                        if let Ok(l) = view.locate(&base, t) {
                            let yaw = upright(l.pose.orientation);
                            let ahead = qrot(yaw, xr::Vector3f { x: 0.0, y: 0.0, z: -0.85 });
                            bar_pose = xr::Posef {
                                orientation: qmul(yaw, pitch_quat(0.38)), // tilted to face the eyes above it
                                position: xr::Vector3f { x: l.pose.position.x + ahead.x, y: l.pose.position.y - 0.33, z: l.pose.position.z + ahead.z },
                            };
                            bar_until = Some(Instant::now() + Duration::from_secs(5));
                            bar_hover = None;
                        }
                    }
                }
            }
            if video.as_ref().is_some_and(|v| v.paused()) && bar_until.is_some() {
                bar_until = Some(Instant::now() + Duration::from_secs(5)); // paused: it stays
            }
        } else {
            bar_until = None;
            bar_click = false;
        }
        // the mouse's buttons and wheel: the home's while a video fills the headset (or is coming in), or the mouse is on
        // a video panel or a figure; the shell's otherwise
        let immersive_video = video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive())
            && (video_shown || video_trans.is_some_and(|(_, into)| into));
        let routed = immersive_video || mouse_mine;
        if routed != video_routed {
            if let Some(lk) = link.as_ref() {
                lk.send(link::VIDEO, u32::from(routed), 0);
            }
            video_routed = routed;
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
            for (sc, p, head) in dots.iter().filter_map(|&p| Some((dot_sc.as_ref().filter(|s| s.ready)?, p, head?))) {
                // facing the eyes, a hair in front of the panel
                let to_eye = normalized(sub(head, p));
                let pos = add_scaled(p, to_eye, 0.004);
                let z = to_eye;
                let x = normalized(cross(xr::Vector3f { x: 0.0, y: 1.0, z: 0.0 }, z));
                let y = cross(z, x);
                let size = cfg().dot_size * (sub(head, p).x.powi(2) + sub(head, p).y.powi(2) + sub(head, p).z.powi(2)).sqrt().max(0.3);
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
            let size_h = 0.026 * panel.radius / cfg().panel_distance;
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
        // the focus: its panel over the others (and over a zoomed one), with a dark veil between, faded in and out
        if focus != focus_logged {
            eprintln!("carbonian-vr-home: focus {:?}", focus);
            // a panel of the shell's focused: its window gets the keyboard too
            if let (Some(id), Some(l)) = (focus.filter(|&i| i < link::FIRST_FIG && i != link::KEYBOARD), link.as_ref()) {
                l.send(link::KEY_FOCUS, id as u32, 0);
            }
            focus_logged = focus;
        }
        let target = if focus.is_some() { 1.0 } else { 0.0 };
        focus_level += (target - focus_level) * (dt * cfg().focus_speed).min(1.0);
        let focus_lit = focus_last.filter(|_| focus_level > 0.01);
        let depth = |id: usize, d: f32| {
            if id == link::KEYBOARD {
                -2.0
            } else if focus_lit == Some(id) {
                -1.5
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
                // a figure shows through where it is clear: the plot floats
                let flags = if id >= link::FIRST_FIG { alpha } else { xr::CompositionLayerFlags::EMPTY };
                if cylinder {
                    let centre = Panel { pose, width: w, radius: r, placed: true }.centre(0.0);
                    own_curved_d.push(depth(id, far(pose.position)));
                    own_curved.push(
                        xr::CompositionLayerCylinderKHR::new()
                            .layer_flags(flags)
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
                            .layer_flags(flags)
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
        // the models with them (the scene's decorations too)
        let eye_at = view.locate(&base, t).ok().map(|v| v.pose.position);
        let (items, back_items): (Vec<(bool, solid::Item<'_>)>, Vec<(bool, solid::Item<'_>)>) = models3d
            .iter()
            .map(|m| {
                // where its animations have it (animate, above), lit as it says; one far off (a sun at its real
                // distance) drawn nearer and as much smaller: the same in the eyes, inside the depth's reach
                let (mut pose, mut scale) = m.shown;
                if let Some(e) = eye_at {
                    let d = sub(pose.position, e);
                    let dist = (d.x * d.x + d.y * d.y + d.z * d.z).sqrt();
                    // its whole box far (a sphere around the head, a moon underfoot, is not)
                    let half = (0..3).map(|i| (m.max[i] - m.min[i]).powi(2)).sum::<f32>().sqrt() * 0.5 * scale;
                    if dist - half > FAR_DRAWN {
                        let k = FAR_DRAWN / dist;
                        pose.position = add_scaled(e, d, k);
                        scale *= k;
                    }
                }
                let mut light = light_of(&models3d, m);
                let mut halo = None;
                if let (scene::Light::Star, Some(e)) = (&m.light, eye_at) {
                    // seen along the way from the eyes to its middle; its halo a shell this many times as big
                    let v = normalized(sub(pose.position, e));
                    light = [v.x, v.y, v.z, 3.0];
                    let k = HALO_SIZE;
                    halo = Some(solid::Item {
                        mesh: &m.mesh,
                        matrix: solid::model_matrix(pose, scale * k, m.centre),
                        turn: pose.orientation,
                        light: [v.x * k, v.y * k, v.z * k, 4.0],
                        extra: [
                            {
                                let r = scale * (m.max[0] - m.min[0]).max(1e-9) * 0.5;
                                let d = sub(pose.position, e);
                                (d.x * d.x + d.y * d.y + d.z * d.z).sqrt() / r
                            },
                            0.0,
                            0.0,
                        ],
                    });
                }
                if let (true, Some(e), true) = (m.atmosphere, eye_at, light[3] > 1.5 && light[3] < 2.5) {
                    // its air: a shell a little bigger, lit from where its sun is, seen from the eyes
                    let v = normalized(sub(pose.position, e));
                    let l = normalized(xr::Vector3f { x: light[0], y: light[1], z: light[2] });
                    let k = AIR_SIZE;
                    halo = Some(solid::Item {
                        mesh: &m.mesh,
                        matrix: solid::model_matrix(pose, scale * k, m.centre),
                        turn: pose.orientation,
                        light: [l.x * k, l.y * k, l.z * k, 5.0],
                        extra: [v.x, v.y, v.z],
                    });
                }
                let back = m.pinned || m.scenery;
                std::iter::once((back, solid::Item {
                    mesh: &m.mesh,
                    matrix: solid::model_matrix(pose, scale, m.centre),
                    turn: pose.orientation,
                    light,
                    extra: [0.0; 3],
                }))
                .chain(halo.map(|h| (back, h)))
            })
            .flatten()
            .partition(|(pinned, _)| !*pinned);
        // the pinned ones (decorations) under the panels, the others with the controllers over them
        // a video around the head: the controllers only (no models, no scene)
        let around = video_shown && video.as_ref().and_then(|v| v.mode).is_some_and(|m| m.immersive());
        let items: Vec<solid::Item<'_>> = items.into_iter().filter(|_| !around).map(|i| i.1).collect();
        let back_items: Vec<solid::Item<'_>> = back_items.into_iter().filter(|_| !around).map(|i| i.1).collect();
        let mut back_views: Vec<xr::CompositionLayerProjectionView<xr::Vulkan>> = Vec::new();
        if let (true, Some(sd)) =
            (state.should_render && focused && !locked && (!grips.is_empty() || !items.is_empty() || !back_items.is_empty()), solid.as_mut())
        {
            if let Ok((_, views)) = session.locate_views(xr::ViewConfigurationType::PRIMARY_STEREO, t, &base) {
                if !fov_logged && views.len() >= 2 {
                    // the fields of view the runtime gives (degrees), and the eyes' distance: the world's scale hangs on them
                    let d = |f: f32| f.to_degrees();
                    let (a, b) = (views[0].pose.position, views[1].pose.position);
                    let ipd = ((a.x - b.x).powi(2) + (a.y - b.y).powi(2) + (a.z - b.z).powi(2)).sqrt();
                    for (i, v) in views.iter().take(2).enumerate() {
                        eprintln!("carbonian-vr-home: eye {i}: fov left {:.1} right {:.1} up {:.1} down {:.1}", d(v.fov.angle_left), d(v.fov.angle_right), d(v.fov.angle_up), d(v.fov.angle_down));
                    }
                    eprintln!("carbonian-vr-home: the eyes {:.1} mm apart", ipd * 1000.0);
                    fov_logged = true;
                }
                let (w, h) = (sd.eye_w as i32, sd.eye_h as i32);
                let drew_back = sd.draw(&gpu, &views, &[], &back_items, true);
                let drew_front = sd.draw(&gpu, &views, &grips, &items, false);
                if drew_back {
                    for (i, v) in views.iter().take(2).enumerate() {
                        back_views.push(
                            xr::CompositionLayerProjectionView::new().pose(v.pose).fov(v.fov).sub_image(
                                xr::SwapchainSubImage::new().swapchain(&sd.back_swap.as_ref().expect("the headset's").sc).image_rect(xr::Rect2Di {
                                    offset: xr::Offset2Di { x: i as i32 * w, y: 0 },
                                    extent: xr::Extent2Di { width: w, height: h },
                                }),
                            ),
                        );
                    }
                }
                if drew_front {
                    for (i, v) in views.iter().take(2).enumerate() {
                        proj_views.push(
                            xr::CompositionLayerProjectionView::new().pose(v.pose).fov(v.fov).sub_image(
                                xr::SwapchainSubImage::new().swapchain(&sd.swap.as_ref().expect("the headset's").sc).image_rect(xr::Rect2Di {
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
        let back_projection = (back_views.len() == 2)
            .then(|| xr::CompositionLayerProjection::new().layer_flags(alpha).space(&base).views(&back_views));
        // the floor, the scene's decorations, then the panels far to near (one in front of another covers it,
        // wherever they were put)
        let mut refs: Vec<&xr::CompositionLayerBase<xr::Vulkan>> = floor_layer.iter().map(|l| &**l).collect();
        if let Some(p) = back_projection.as_ref() {
            refs.push(p);
        }
        let mut panels: Vec<(f32, &xr::CompositionLayerBase<xr::Vulkan>)> = Vec::new();
        panels.extend(layers_d.iter().copied().zip(layers.iter().map(|l| &**l)));
        panels.extend(curved_d.iter().copied().zip(curved.iter().map(|c| &**c)));
        panels.extend(own_curved_d.iter().copied().zip(own_curved.iter().map(|c| &**c)));
        panels.extend(own_flat_d.iter().copied().zip(own_flat.iter().map(|l| &**l)));
        panels.sort_by(|a, b| b.0.total_cmp(&a.0));
        // the focus's veil: before the focused panel (and the keyboard), after everything else
        let mut dim_layer = None;
        if let (true, Some(sc)) = (focus_lit.is_some() && state.should_render && focused, dim_sc.as_mut()) {
            let a = (255.0 * cfg().focus_dim * focus_level) as u8;
            if a != dim_alpha || !sc.ready {
                gpu.upload(sc, &[0, 0, 0, a].repeat(16));
                dim_alpha = a;
            }
            dim_layer = Some(
                xr::CompositionLayerQuad::new()
                    .layer_flags(alpha)
                    .space(&view)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                        offset: xr::Offset2Di { x: 0, y: 0 },
                        extent: xr::Extent2Di { width: 4, height: 4 },
                    }))
                    .pose(xr::Posef { orientation: xr::Quaternionf::IDENTITY, position: xr::Vector3f { x: 0.0, y: 0.0, z: -0.3 } })
                    .size(xr::Extent2Df { width: 3.0, height: 3.0 }),
            );
        }
        let split = panels.iter().position(|p| p.0 < -1.2).unwrap_or(panels.len());
        let (back, front) = panels.split_at(split);
        refs.extend(back.iter().map(|p| p.1));
        if let Some(d) = dim_layer.as_ref() {
            refs.push(d);
        }
        refs.extend(front.iter().map(|p| p.1));
        if let Some(p) = projection.as_ref() {
            refs.push(p);
        }
        refs.extend(marks_layers.iter().map(|l| &**l));
        // the head: tracked now (the cameras have it)? kept as the last tracked pose
        if let Ok(l) = view.locate(&base, t) {
            let f = l.location_flags;
            if f.contains(xr::SpaceLocationFlags::POSITION_TRACKED) && f.contains(xr::SpaceLocationFlags::ORIENTATION_VALID) {
                last_head = Some(l.pose);
                if refloor {
                    floor_pose.position.y = l.pose.position.y - cfg().eye_height; // the settings read again
                    refloor = false;
                }
                if head_tracked_at.is_none() {
                    head_tracked_at = Some(started.elapsed());
                    // the floor kept with the layout put eye_height under the head as it is now
                    floor_pose.position.y = l.pose.position.y - cfg().eye_height;
                    eprintln!("carbonian-vr-home: head tracked after {} ms", started.elapsed().as_millis());
                }
            }
        }
        if picture_at.is_none() && panel_scs[0].as_ref().is_some_and(|s| s.ready) {
            picture_at = Some(started.elapsed());
            eprintln!("carbonian-vr-home: the terminal's picture after {} ms", started.elapsed().as_millis());
        }
        let smooth = |k: f32| {
            let k = k.clamp(0.0, 1.0);
            k * k * (3.0 - 2.0 * k)
        };
        // how black the veil is (None: no veil)
        let mut black: Option<f32> = None;
        if locked && focused {
            // the locked panel comes in from black as soon as its picture is there
            if ready_at.is_none() && (picture_at.is_some() || started.elapsed() > Duration::from_secs(2)) {
                ready_at = Some(Instant::now());
            }
            let k = ready_at.map_or(0.0, |r| (r.elapsed().as_secs_f32() - LOCKED_HOLD_S) / LOCKED_FADE_S);
            black = Some(1.0 - smooth(k));
            // the cameras have the head (or never will): a dip to black, and the world
            if dip_from.is_none() && (head_tracked_at.is_some() || started.elapsed().as_secs_f32() > LOCKED_MAX_S) {
                if head_tracked_at.is_none() {
                    eprintln!("carbonian-vr-home: no head position after {LOCKED_MAX_S} s: the world anyway");
                }
                dip_from = Some(Instant::now());
            }
            if let Some(d) = dip_from {
                let kd = d.elapsed().as_secs_f32() / DIP_S;
                black = Some(black.unwrap_or(0.0).max(smooth(kd)));
                if kd >= 1.0 && panel.placed {
                    locked = false;
                    fade_from = Some(Instant::now());
                    ready_at = Some(Instant::now());
                    fade = (0.05, FADE_WORLD_S);
                    black = Some(1.0);
                }
            }
        } else if fade_from.is_some() {
            let since = ready_at.map_or(0.0, |r| r.elapsed().as_secs_f32());
            let k = if ready_at.is_none() { 0.0 } else { ((since - fade.0) / fade.1).max(0.0) };
            if k >= 1.0 {
                fade_from = None;
            } else {
                black = Some(1.0 - smooth(k));
            }
        }
        // the locked panel: the main one, in the view's space, as seen from the head kept (level: its yaw only)
        let mut locked_quad = None;
        let mut locked_cyl = None;
        if let (true, true, Some(sc)) = (locked, state.should_render && focused, panel_scs[0].as_ref().filter(|s| s.ready)) {
            let rect = xr::Rect2Di {
                offset: xr::Offset2Di { x: 0, y: 0 },
                extent: xr::Extent2Di { width: sc.width as i32, height: sc.height as i32 },
            };
            let asp = sc.width as f32 / sc.height as f32;
            let from = saved_head.filter(|_| panel.placed).map(|h| pose_inv(xr::Posef { orientation: upright(h.orientation), position: h.position }));
            let (pose, centre) = match from {
                Some(inv) => (pose_mul(inv, panel.pose), pose_mul(inv, panel.centre(0.0))),
                None => {
                    let p = xr::Posef {
                        orientation: xr::Quaternionf::IDENTITY,
                        position: xr::Vector3f { x: 0.0, y: -cfg().panel_drop, z: -cfg().panel_distance },
                    };
                    let c = xr::Posef { orientation: p.orientation, position: xr::Vector3f { x: 0.0, y: -cfg().panel_drop, z: -cfg().panel_distance + panel.radius } };
                    (p, c)
                }
            };
            let sub = xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(rect);
            if cylinder {
                locked_cyl = Some(
                    xr::CompositionLayerCylinderKHR::new()
                        .space(&view)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(sub)
                        .pose(centre)
                        .radius(panel.radius)
                        .central_angle(panel.width / panel.radius)
                        .aspect_ratio(asp),
                );
            } else {
                locked_quad = Some(
                    xr::CompositionLayerQuad::new()
                        .space(&view)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(sub)
                        .pose(pose)
                        .size(xr::Extent2Df { width: panel.width, height: panel.width / asp }),
                );
            }
        }
        if locked {
            refs.clear();
            if let Some(c) = locked_cyl.as_ref() {
                refs.push(c);
            }
            if let Some(q) = locked_quad.as_ref() {
                refs.push(q);
            }
        }
        // the video: the dip to black and back; its layers (around the head: in place of the home's)
        if let Some((at, into)) = video_trans {
            let tt = at.elapsed().as_secs_f32();
            let b = if tt < cfg().video_dip { smooth(tt / cfg().video_dip) } else { 1.0 - smooth((tt - cfg().video_dip) / cfg().video_in) };
            if tt >= cfg().video_dip && into != video_shown {
                video_shown = into;
                if !into {
                    video = None;
                    video_sc = None;

                }
            }
            if tt >= cfg().video_dip + cfg().video_in {
                video_trans = None;
            }
            black = Some(black.unwrap_or(0.0).max(b));
        }
        let mut video_eq: Vec<xr::CompositionLayerEquirect2KHR<xr::Vulkan>> = Vec::new();
        let mut video_cyl: Vec<xr::CompositionLayerCylinderKHR<xr::Vulkan>> = Vec::new();
        let video_mode = video.as_ref().and_then(|v| v.mode);
        if let (Some(mode), Some(sc), true) = (video_mode, video_sc.as_ref().filter(|s| s.ready), video_shown && state.should_render && focused) {
            let (w, h) = (sc.width as i32, sc.height as i32);
            let sub = |x: i32, y: i32, sw: i32, sh: i32| {
                xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                    offset: xr::Offset2Di { x, y },
                    extent: xr::Extent2Di { width: sw, height: sh },
                })
            };
            let tau = std::f32::consts::TAU;
            let pi = std::f32::consts::PI;
            // each eye's picture turned toward the other's by half the depth (nearer when more)
            let eye_front = |d: f32| xr::Posef { orientation: qmul(video_front.orientation, yaw_quat(d)), position: video_front.position };
            let (lf, rf) = (eye_front(-video_depth / 2.0), eye_front(video_depth / 2.0));
            // which half (or third... top, bottom) each eye gets: exchanged when asked
            let (le, re) = if video_swap { (xr::EyeVisibility::RIGHT, xr::EyeVisibility::LEFT) } else { (xr::EyeVisibility::LEFT, xr::EyeVisibility::RIGHT) };
            let (lf, rf) = if video_swap { (rf, lf) } else { (lf, rf) };
            let z = video_zoom;
            match mode {
                video::Mode::Mono360 if equirect => video_eq.push(sphere(&base, video_front, xr::EyeVisibility::BOTH, sub(0, 0, w, h), tau, z)),
                video::Mode::Mono180 if equirect => video_eq.push(sphere(&base, video_front, xr::EyeVisibility::BOTH, sub(0, 0, w, h), pi, z)),
                video::Mode::Tb360 if equirect => {
                    video_eq.push(sphere(&base, lf, le, sub(0, 0, w, h / 2), tau, z));
                    video_eq.push(sphere(&base, rf, re, sub(0, h / 2, w, h / 2), tau, z));
                }
                video::Mode::Sbs180 if equirect => {
                    video_eq.push(sphere(&base, lf, le, sub(0, 0, w / 2, h), pi, z));
                    video_eq.push(sphere(&base, rf, re, sub(w / 2, 0, w / 2, h), pi, z));
                }
                video::Mode::Panel => {
                    let centre = Panel { pose: video_front, width: cfg().video_panel_width, radius: cfg().video_panel_distance, placed: true }.centre(0.0);
                    video_cyl.push(
                        xr::CompositionLayerCylinderKHR::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(sub(0, 0, w, h))
                            .pose(centre)
                            .radius(cfg().video_panel_distance)
                            .central_angle(cfg().video_panel_width / cfg().video_panel_distance)
                            .aspect_ratio(w as f32 / h as f32),
                    );
                }
                _ => {
                    // the cinema (and a sphere where the runtime has no equirect layer): a big curved screen
                    video_cyl.push(
                        xr::CompositionLayerCylinderKHR::new()
                            .space(&base)
                            .eye_visibility(xr::EyeVisibility::BOTH)
                            .sub_image(sub(0, 0, w, h))
                            .pose(video_front)
                            .radius(cfg().cinema_radius)
                            .central_angle(cfg().cinema_angle)
                            .aspect_ratio(w as f32 / h as f32),
                    );
                }
            }
        }
        let immersive_now = video_shown && video_mode.is_some_and(|m| m.immersive());
        // a video started with the headset off (typed at the desktop) or the headset put on again: its front where the
        // head looks now
        if video_refront.is_some_and(|at| Instant::now() >= at) {
            video_refront = None;
            if immersive_now {
                if let Ok(l) = view.locate(&base, t) {
                    // the space's front (the main panel's way from the head), not where the head happens to look (a terminal
                    // to the side, the headset just put on); recentring (the bar, the left menu) takes the gaze
                    let front = if panel.placed { facing(l.pose.position, panel.pose.position) } else { upright(l.pose.orientation) };
                    video_front = xr::Posef { orientation: front, position: l.pose.position };
                    video_depth = 0.0; // a recentre: as filmed again (depth, size, tilt)
                    video_zoom = 1.0;
                    eprintln!("carbonian-vr-home: the video turned to where the head looks");
                }
            }
        }
        if immersive_now {
            refs.clear(); // the home out of sight: only the video
        }
        refs.extend(video_eq.iter().map(|l| &**l));
        refs.extend(video_cyl.iter().map(|l| &**l));
        // the bar over a video around the head, its picture drawn again when what it shows changed
        let mut bar_layer = None;
        if let (true, Some(sc), Some(c), Some(v)) =
            (immersive_now && bar_until.is_some_and(|u| Instant::now() < u), bar_sc.as_mut(), colours, video.as_ref())
        {
            let (at, len) = v.times();
            let now_shows = (bar_hover, v.paused(), at as u32, len as u32);
            if bar_drawn != Some(now_shows) || !sc.ready {
                gpu.upload(sc, &videobar::pixels(&c, bar_hover, v.paused(), at, len, bgra));
                bar_drawn = Some(now_shows);
            }
            bar_layer = Some(
                xr::CompositionLayerQuad::new()
                    .layer_flags(alpha)
                    .space(&base)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                        offset: xr::Offset2Di { x: 0, y: 0 },
                        extent: xr::Extent2Di { width: videobar::W as i32, height: videobar::H as i32 },
                    }))
                    .pose(bar_pose)
                    .size(xr::Extent2Df { width: BAR_W, height: BAR_W * videobar::H as f32 / videobar::W as f32 }),
            );
        }
        if let Some(b) = bar_layer.as_ref() {
            refs.push(b);
        }
        // the controllers over a video around the head (while in hand: still for a while, they go), their rays and
        // dots on the bar
        if let (true, Some(p)) = (immersive_now, projection.as_ref()) {
            refs.push(p);
        }
        if immersive_now {
            refs.extend(marks_layers.iter().map(|l| &**l));
        }
        // the progress bar, a moment after a control and while paused
        let mut osd_layer = None;
        if let (Some(v), Some(sc), Some(c), true) = (video.as_ref(), osd_sc.as_mut(), colours, video_shown && state.should_render && focused) {
            if Instant::now() < osd_until || v.paused() {
                let frac = v.progress();
                if (frac - osd_frac).abs() > 1.0 / OSD_W as f32 || !sc.ready {
                    gpu.upload(sc, &osd_pixels(&c, frac, bgra));
                    osd_frac = frac;
                }
                osd_layer = Some(
                    xr::CompositionLayerQuad::new()
                        .layer_flags(alpha)
                        .space(&view)
                        .eye_visibility(xr::EyeVisibility::BOTH)
                        .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                            offset: xr::Offset2Di { x: 0, y: 0 },
                            extent: xr::Extent2Di { width: OSD_W as i32, height: OSD_H as i32 },
                        }))
                        .pose(xr::Posef { orientation: xr::Quaternionf::IDENTITY, position: xr::Vector3f { x: 0.0, y: -0.3, z: -1.0 } })
                        .size(xr::Extent2Df { width: 0.5, height: 0.5 * OSD_H as f32 / OSD_W as f32 }),
                );
            }
        }
        if let Some(o) = osd_layer.as_ref() {
            refs.push(o);
        }
        let mut veil_layer = None;
        if let (Some(b), Some(sc), true) = (black, veil_sc.as_mut(), state.should_render && focused) {
            gpu.upload(sc, &[0, 0, 0, (255.0 * b) as u8].repeat(16));
            veil_layer = Some(
                xr::CompositionLayerQuad::new()
                    .layer_flags(alpha)
                    .space(&view)
                    .eye_visibility(xr::EyeVisibility::BOTH)
                    .sub_image(xr::SwapchainSubImage::new().swapchain(&sc.sc).image_rect(xr::Rect2Di {
                        offset: xr::Offset2Di { x: 0, y: 0 },
                        extent: xr::Extent2Di { width: 4, height: 4 },
                    }))
                    .pose(xr::Posef {
                        orientation: xr::Quaternionf::IDENTITY,
                        position: xr::Vector3f { x: 0.0, y: 0.0, z: -0.3 },
                    })
                    .size(xr::Extent2Df { width: 3.0, height: 3.0 }),
            );
        }
        if let Some(v) = veil_layer.as_ref() {
            refs.push(v);
        }
        if frame_stream.end(t, blend, &refs).is_err() {
            break;
        }
    }
    // where the head was, for the next start (with the arrangement as it is)
    if stage && panel.placed && last_head.is_some() {
        let mut l = layout::load();
        l.head = last_head;
        layout::save(&l.text());
    }
    for m in models3d.drain(..) {
        m.mesh.free(&gpu);
    }
    for (_, i) in imported.iter_mut().flat_map(|c| c.drain(..)) {
        gpu.free_imported(i);
    }
    if let Some(mut sd) = solid.take() {
        sd.destroy(&gpu);
    }
    eprintln!("carbonian-vr-home: ended");
}
