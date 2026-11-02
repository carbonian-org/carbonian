//! carbonian-view3d: a 3D file (OBJ with its textures, STL, PLY: a plot carbonian_vrfig.model wrote) in a window
//! on the desktop, drawn by the home's own solids (solid.rs: the same shaders, lights, textures) into a Vulkan
//! swapchain on a Wayland surface. The same binary as the home, another entry: `carbonian-vr-home --view FILE`, or
//! called carbonian-view3d.
//!
//! The mouse: the left button's drag turns it round, the right's (or Shift + left) moves it, the wheel brings it
//! nearer or farther. Keys: a spins it, r puts the view back, p writes a picture of it ($XDG_RUNTIME_DIR/
//! carbonian-view3d.png; CARBONIAN_VIEW3D_SHOT=FILE: the first frame there), q or Esc closes. The palette's background.

use crate::floor;
use crate::gpu::Gpu;
use crate::models;
use crate::solid::{self, Solid};
use ash::vk;
use openxr as xr;
use std::time::Instant;
use wayland_client::protocol::{wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_surface};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle, WEnum};
use wayland_protocols::xdg::decoration::zv1::client::{zxdg_decoration_manager_v1, zxdg_toplevel_decoration_v1};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

#[derive(Default)]
struct Win {
    compositor: Option<wl_compositor::WlCompositor>,
    wm: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    deco: Option<zxdg_decoration_manager_v1::ZxdgDecorationManagerV1>,
    pointer: Option<wl_pointer::WlPointer>,
    keyboard: Option<wl_keyboard::WlKeyboard>,
    // the window's state: its size (0: the compositor leaves it to us), configured, closed
    size: (i32, i32),
    configured: bool,
    resized: bool,
    closed: bool,
    // the view: turned (yaw, pitch), how far, moved; spinning; a drag under way (which button, where it was)
    yaw: f32,
    pitch: f32,
    dist: f32,
    pan: (f32, f32),
    spin: bool,
    drag: Option<(u32, f64, f64)>,
    at: (f64, f64),
    shift: bool,
    dirty: bool,
    shot: bool,
}

const YAW0: f32 = -0.6;
const PITCH0: f32 = -0.45; // from above, looking down
const DIST0: f32 = 3.2;

impl Win {
    fn reset(&mut self) {
        (self.yaw, self.pitch, self.dist, self.pan, self.spin) = (YAW0, PITCH0, DIST0, (0.0, 0.0), false);
        self.dirty = true;
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for Win {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
                "xdg_wm_base" => s.wm = Some(r.bind(name, version.min(2), qh, ())),
                "wl_seat" => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                "zxdg_decoration_manager_v1" => s.deco = Some(r.bind(name, 1, qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for Win {
    fn event(_: &mut Self, wm: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for Win {
    fn event(s: &mut Self, xs: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            xs.ack_configure(serial);
            s.configured = true;
            s.dirty = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for Win {
    fn event(s: &mut Self, _: &xdg_toplevel::XdgToplevel, e: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            xdg_toplevel::Event::Configure { width, height, .. } if width > 0 && height > 0 => {
                if (width, height) != s.size {
                    s.size = (width, height);
                    s.resized = true;
                }
            }
            xdg_toplevel::Event::Close => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for Win {
    fn event(s: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) && s.pointer.is_none() {
                s.pointer = Some(seat.get_pointer(qh, ()));
            }
            if c.contains(wl_seat::Capability::Keyboard) && s.keyboard.is_none() {
                s.keyboard = Some(seat.get_keyboard(qh, ()));
            }
        }
    }
}

const BTN_LEFT: u32 = 0x110;
const BTN_RIGHT: u32 = 0x111;

impl Dispatch<wl_pointer::WlPointer, ()> for Win {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                if let Some((b, x0, y0)) = s.drag {
                    let (dx, dy) = ((surface_x - x0) as f32, (surface_y - y0) as f32);
                    let h = s.size.1.max(1) as f32;
                    if b == BTN_RIGHT || s.shift {
                        s.pan.0 += dx * s.dist / h;
                        s.pan.1 -= dy * s.dist / h;
                    } else {
                        s.yaw += dx * 0.008;
                        s.pitch = (s.pitch - dy * 0.008).clamp(-1.55, 1.55); // down: from higher
                    }
                    s.drag = Some((b, surface_x, surface_y));
                    s.dirty = true;
                }
                s.at = (surface_x, surface_y);
            }
            wl_pointer::Event::Button { button, state: WEnum::Value(st), .. } => {
                if st == wl_pointer::ButtonState::Pressed && (button == BTN_LEFT || button == BTN_RIGHT) {
                    s.drag = Some((button, s.at.0, s.at.1));
                } else if st == wl_pointer::ButtonState::Released {
                    s.drag = None;
                }
            }
            wl_pointer::Event::Axis { axis: WEnum::Value(wl_pointer::Axis::VerticalScroll), value, .. } => {
                s.dist = (s.dist * (value as f32 * 0.01).exp()).clamp(0.6, 30.0);
                s.dirty = true;
            }
            wl_pointer::Event::Leave { .. } => s.drag = None,
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for Win {
    fn event(s: &mut Self, _: &wl_keyboard::WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            // evdev codes: no keymap needed for these few
            wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } => match key {
                30 => {
                    s.spin = !s.spin; // a
                    s.dirty = true;
                }
                19 => s.reset(),               // r
                25 => {
                    s.shot = true; // p: a picture of the window
                    s.dirty = true;
                }
                16 | 1 => s.closed = true,     // q, Esc
                _ => {}
            },
            wl_keyboard::Event::Modifiers { mods_depressed, .. } => s.shift = mods_depressed & 1 != 0,
            _ => {}
        }
    }
}

macro_rules! ignore {
    ($($t:ty),*) => {$(
        impl Dispatch<$t, ()> for Win {
            fn event(_: &mut Self, _: &$t, _: <$t as Proxy>::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {}
        }
    )*};
}
ignore!(
    wl_compositor::WlCompositor,
    wl_surface::WlSurface,
    zxdg_decoration_manager_v1::ZxdgDecorationManagerV1,
    zxdg_toplevel_decoration_v1::ZxdgToplevelDecorationV1
);

/// The Vulkan side: an instance with the Wayland surface, a device that presents to it, its swapchain.
struct Present {
    entry: ash::Entry,
    surface_fn: ash::khr::surface::Instance,
    surface: vk::SurfaceKHR,
    swap_fn: ash::khr::swapchain::Device,
    swapchain: vk::SwapchainKHR,
    format: vk::Format,
    acquired: vk::Semaphore,
    done: vk::Semaphore,
}

fn vulkan(display: *mut std::ffi::c_void, wl_surf: *mut std::ffi::c_void) -> Result<(Gpu, Present), String> {
    // SAFETY: Vulkan objects of our own, kept for the window's life.
    unsafe {
        let entry = ash::Entry::load().map_err(|e| format!("no Vulkan loader: {e}"))?;
        let app = vk::ApplicationInfo::default().application_name(c"carbonian-view3d").api_version(vk::make_api_version(0, 1, 1, 0));
        let exts = [ash::khr::surface::NAME.as_ptr(), ash::khr::wayland_surface::NAME.as_ptr()];
        let instance = entry
            .create_instance(&vk::InstanceCreateInfo::default().application_info(&app).enabled_extension_names(&exts), None)
            .map_err(|e| format!("Vulkan instance: {e}"))?;
        let surface = ash::khr::wayland_surface::Instance::new(&entry, &instance)
            .create_wayland_surface(&vk::WaylandSurfaceCreateInfoKHR::default().display(display.cast()).surface(wl_surf.cast()), None)
            .map_err(|e| format!("Wayland surface: {e}"))?;
        let surface_fn = ash::khr::surface::Instance::new(&entry, &instance);
        // a GPU (a discrete one first) with a queue that draws and presents to the surface
        let mut best: Option<(vk::PhysicalDevice, u32, bool)> = None;
        for pd in instance.enumerate_physical_devices().map_err(|e| e.to_string())? {
            let discrete = instance.get_physical_device_properties(pd).device_type == vk::PhysicalDeviceType::DISCRETE_GPU;
            for (i, q) in instance.get_physical_device_queue_family_properties(pd).iter().enumerate() {
                let ok = q.queue_flags.contains(vk::QueueFlags::GRAPHICS)
                    && surface_fn.get_physical_device_surface_support(pd, i as u32, surface).unwrap_or(false);
                if ok && best.is_none_or(|b| discrete && !b.2) {
                    best = Some((pd, i as u32, discrete));
                }
            }
        }
        let (physical, queue_family, _) = best.ok_or("no GPU presents to the window")?;
        let prio = [1.0];
        let queues = [vk::DeviceQueueCreateInfo::default().queue_family_index(queue_family).queue_priorities(&prio)];
        let dexts = [ash::khr::swapchain::NAME.as_ptr()];
        let device = instance
            .create_device(physical, &vk::DeviceCreateInfo::default().queue_create_infos(&queues).enabled_extension_names(&dexts), None)
            .map_err(|e| format!("Vulkan device: {e}"))?;
        let queue = device.get_device_queue(queue_family, 0);
        let swap_fn = ash::khr::swapchain::Device::new(&instance, &device);
        let formats = surface_fn.get_physical_device_surface_formats(physical, surface).map_err(|e| e.to_string())?;
        let format = [vk::Format::B8G8R8A8_SRGB, vk::Format::R8G8B8A8_SRGB]
            .into_iter()
            .find(|f| formats.iter().any(|x| x.format == *f))
            .unwrap_or(formats[0].format);
        let acquired = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None).map_err(|e| e.to_string())?;
        let done = device.create_semaphore(&vk::SemaphoreCreateInfo::default(), None).map_err(|e| e.to_string())?;
        let gpu = Gpu::from_device(instance, physical, device, queue_family, queue)?;
        Ok((gpu, Present { entry, surface_fn, surface, swap_fn, swapchain: vk::SwapchainKHR::null(), format, acquired, done }))
    }
}

/// The swapchain for this size (the old one replaced); its images.
fn swapchain(gpu: &Gpu, p: &mut Present, w: u32, h: u32) -> Option<Vec<vk::Image>> {
    // SAFETY: our own swapchain; the device idle before the old one goes.
    unsafe {
        gpu.device.device_wait_idle().ok();
        let caps = p.surface_fn.get_physical_device_surface_capabilities(gpu.physical, p.surface).ok()?;
        let extent = if caps.current_extent.width == u32::MAX { vk::Extent2D { width: w, height: h } } else { caps.current_extent };
        let count = (caps.min_image_count + 1).min(if caps.max_image_count == 0 { u32::MAX } else { caps.max_image_count });
        let old = p.swapchain;
        p.swapchain = p
            .swap_fn
            .create_swapchain(
                &vk::SwapchainCreateInfoKHR::default()
                    .surface(p.surface)
                    .min_image_count(count)
                    .image_format(p.format)
                    .image_color_space(vk::ColorSpaceKHR::SRGB_NONLINEAR)
                    .image_extent(extent)
                    .image_array_layers(1)
                    .image_usage(vk::ImageUsageFlags::COLOR_ATTACHMENT | vk::ImageUsageFlags::TRANSFER_SRC)
                    .image_sharing_mode(vk::SharingMode::EXCLUSIVE)
                    .pre_transform(caps.current_transform)
                    .composite_alpha(vk::CompositeAlphaFlagsKHR::OPAQUE)
                    .present_mode(vk::PresentModeKHR::FIFO)
                    .clipped(true)
                    .old_swapchain(old),
                None,
            )
            .ok()?;
        if old != vk::SwapchainKHR::null() {
            p.swap_fn.destroy_swapchain(old, None);
        }
        p.swap_fn.get_swapchain_images(p.swapchain).ok()
    }
}

fn yaw_pitch(yaw: f32, pitch: f32) -> xr::Quaternionf {
    let (y, p) = (yaw / 2.0, pitch / 2.0);
    // yaw about y, then pitch about x
    let qy = xr::Quaternionf { x: 0.0, y: y.sin(), z: 0.0, w: y.cos() };
    let qp = xr::Quaternionf { x: p.sin(), y: 0.0, z: 0.0, w: p.cos() };
    xr::Quaternionf {
        w: qy.w * qp.w - qy.y * qp.y,
        x: qy.w * qp.x,
        y: qy.y * qp.w,
        z: -qy.y * qp.x,
    }
}

/// The window's entry: shows `path` until closed. The process's exit code.
pub fn run(path: &std::path::Path) -> i32 {
    let mesh = match models::load(path, [0.78, 0.80, 0.86]) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("carbonian-view3d: {e}");
            return 1;
        }
    };
    let conn = match Connection::connect_to_env() {
        Ok(c) => c,
        Err(e) => {
            eprintln!("carbonian-view3d: no Wayland display: {e}");
            return 1;
        }
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    conn.display().get_registry(&qh, ());
    let mut st = Win { size: (1100, 800), ..Win::default() };
    st.reset();
    if queue.roundtrip(&mut st).is_err() {
        return 1;
    }
    let (Some(compositor), Some(wm)) = (st.compositor.clone(), st.wm.clone()) else {
        eprintln!("carbonian-view3d: the compositor has no xdg-shell");
        return 1;
    };
    let surface = compositor.create_surface(&qh, ());
    let xs = wm.get_xdg_surface(&surface, &qh, ());
    let top = xs.get_toplevel(&qh, ());
    let name = path.file_stem().map_or("3D".into(), |n| n.to_string_lossy().into_owned());
    top.set_title(format!("{name} — carbonian-view3d"));
    top.set_app_id("carbonian-view3d".into());
    if let Some(d) = st.deco.as_ref() {
        d.get_toplevel_decoration(&top, &qh, ()).set_mode(zxdg_toplevel_decoration_v1::Mode::ServerSide);
    }
    surface.commit();
    while !st.configured {
        if queue.blocking_dispatch(&mut st).is_err() {
            return 1;
        }
    }
    let display = conn.backend().display_ptr().cast();
    let (gpu, mut pres) = match vulkan(display, surface.id().as_ptr().cast()) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("carbonian-view3d: {e}");
            return 1;
        }
    };
    let colours = floor::palette();
    let bg = colours.background.map(|v| (f32::from(v) / 255.0).powf(2.2));
    // the mesh in a box of 2 about the origin
    let fit = 2.0 / mesh.size().max(1e-9);
    let mut solid: Option<Solid> = None;
    let mut gm: Option<solid::MeshGpu> = None;
    let mut last = Instant::now();
    let mut code = 0;
    let mut shot_once = false;
    while !st.closed {
        if st.resized || solid.is_none() {
            st.resized = false;
            if let Some(m) = gm.take() {
                m.free(&gpu);
            }
            if let Some(mut s) = solid.take() {
                s.destroy(&gpu);
            }
            let (w, h) = (st.size.0.max(1) as u32, st.size.1.max(1) as u32);
            let Some(images) = swapchain(&gpu, &mut pres, w, h) else {
                eprintln!("carbonian-view3d: no swapchain");
                code = 1;
                break;
            };
            solid = Solid::for_window(&gpu, pres.format.as_raw() as u32, w, h, images, &colours);
            if let Some(s) = solid.as_mut() {
                s.clear = [bg[0], bg[1], bg[2], 1.0];
                gm = solid::MeshGpu::upload_mesh(&gpu, s, &mesh);
            }
            if solid.is_none() || gm.is_none() {
                eprintln!("carbonian-view3d: the solids would not start");
                code = 1;
                break;
            }
            st.dirty = true;
        }
        let dt = last.elapsed().as_secs_f32();
        last = Instant::now();
        if st.spin {
            st.yaw += dt * 0.4;
            st.dirty = true;
        }
        if st.dirty {
            st.dirty = false;
            let (w, h) = (st.size.0.max(1) as f32, st.size.1.max(1) as f32);
            let turn = yaw_pitch(st.yaw, st.pitch);
            // the camera: on a sphere round the middle, looking at it, moved sideways and up by the pan
            let back = qrot(turn, xr::Vector3f { x: st.pan.0 * -1.0, y: -st.pan.1, z: st.dist });
            let cam = xr::Posef { orientation: turn, position: back };
            let half_v = 0.5f32;
            let half_h = (half_v.tan() * w / h).atan();
            let fov = xr::Fovf { angle_left: -half_h, angle_right: half_h, angle_up: half_v, angle_down: -half_v };
            let vp = solid::mul(&solid::projection(fov, 0.05, 100.0), &solid::view(cam));
            let item = solid::Item {
                mesh: gm.as_ref().expect("uploaded"),
                matrix: solid::model_matrix(xr::Posef::IDENTITY, fit, mesh.centre()),
                turn: xr::Quaternionf::IDENTITY,
                light: [0.0; 4],
                extra: [0.0; 3],
            };
            let (Some(s), true) = (solid.as_mut(), true) else { break };
            // p (or CARBONIAN_VIEW3D_SHOT=FILE, the first frame): the frame as PNG
            let asked = std::env::var_os("CARBONIAN_VIEW3D_SHOT").filter(|_| !shot_once);
            if st.shot || asked.is_some() {
                let dir = std::env::var_os("XDG_RUNTIME_DIR").map_or_else(std::env::temp_dir, std::path::PathBuf::from);
                s.shot = Some(asked.map_or_else(|| dir.join("carbonian-view3d.png"), std::path::PathBuf::from));
                st.shot = false;
                shot_once = true;
            }
            // SAFETY: our own swapchain and semaphores.
            let index = unsafe { pres.swap_fn.acquire_next_image(pres.swapchain, u64::MAX, pres.acquired, vk::Fence::null()) };
            match index {
                Ok((i, _)) => {
                    s.draw_view(&gpu, i, vp, &[item], pres.acquired, pres.done);
                    let sw = [pres.swapchain];
                    let idx = [i];
                    let waits = [pres.done];
                    // SAFETY: the image drawn, its work signalling `done`.
                    let r = unsafe {
                        pres.swap_fn.queue_present(gpu.queue, &vk::PresentInfoKHR::default().wait_semaphores(&waits).swapchains(&sw).image_indices(&idx))
                    };
                    if matches!(r, Err(vk::Result::ERROR_OUT_OF_DATE_KHR) | Ok(true)) {
                        st.resized = true;
                    }
                }
                Err(_) => st.resized = true,
            }
        }
        // the compositor's news: waited for when nothing moves, taken as they come while it spins
        let ok = if st.spin || st.dirty || st.resized { queue.dispatch_pending(&mut st).and_then(|_| conn.flush().map_err(Into::into)).is_ok() } else { queue.blocking_dispatch(&mut st).is_ok() };
        if !ok {
            break;
        }
    }
    // SAFETY: our own objects, the device idle first.
    unsafe {
        gpu.device.device_wait_idle().ok();
        if let Some(m) = gm.take() {
            m.free(&gpu);
        }
        if let Some(mut s) = solid.take() {
            s.destroy(&gpu);
        }
        pres.swap_fn.destroy_swapchain(pres.swapchain, None);
        pres.surface_fn.destroy_surface(pres.surface, None);
        let _ = &pres.entry;
    }
    code
}

fn qrot(q: xr::Quaternionf, v: xr::Vector3f) -> xr::Vector3f {
    // v + 2w(u x v) + 2u x (u x v)
    let u = [q.x, q.y, q.z];
    let c1 = [u[1] * v.z - u[2] * v.y, u[2] * v.x - u[0] * v.z, u[0] * v.y - u[1] * v.x];
    let c2 = [u[1] * c1[2] - u[2] * c1[1], u[2] * c1[0] - u[0] * c1[2], u[0] * c1[1] - u[1] * c1[0]];
    xr::Vector3f { x: v.x + 2.0 * (q.w * c1[0] + c2[0]), y: v.y + 2.0 * (q.w * c1[1] + c2[1]), z: v.z + 2.0 * (q.w * c1[2] + c2[2]) }
}
