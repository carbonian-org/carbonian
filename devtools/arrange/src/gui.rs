//! The window: the screens drawn into a Wayland shared-memory buffer, dragged with the mouse or a finger. The same picture and geometry as the terminal
//! modes (main.rs); `carbonian-ctl display place` applies a drop. Keys (by evdev code, so any layout): q or Esc closes, p makes the selected screen the main
//! one, d gives back its automatic place, r reads the layout again.
use crate::{Canvas, Font, FONT_SMALL, Screen, View, connected, ctl, fit, moved, read_layout, render, settle};
use std::ffi::c_char;
use std::os::fd::{AsFd, FromRawFd, OwnedFd};
use wayland_client::protocol::{wl_buffer, wl_compositor, wl_keyboard, wl_pointer, wl_registry, wl_seat, wl_shm, wl_shm_pool, wl_surface, wl_touch};
use wayland_client::{Connection, Dispatch, QueueHandle, WEnum, delegate_noop};
use wayland_protocols::xdg::shell::client::{xdg_surface, xdg_toplevel, xdg_wm_base};

unsafe extern "C" {
    fn memfd_create(name: *const c_char, flags: u32) -> i32;
    fn ftruncate(fd: i32, len: i64) -> i32;
    fn mmap(addr: *mut u8, len: usize, prot: i32, flags: i32, fd: i32, off: i64) -> *mut u8;
    fn munmap(addr: *mut u8, len: usize) -> i32;
}

/// CARBONIAN_ARRANGE_DEBUG=1: what the window sees and how long it takes, on stderr
fn debug() -> bool {
    static D: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *D.get_or_init(|| std::env::var_os("CARBONIAN_ARRANGE_DEBUG").is_some())
}

macro_rules! dbg_log {
    ($($a:tt)*) => { if debug() { eprintln!("arrange: {:>9.3} {}", crate::since_start(), format!($($a)*)); } };
}

struct Buf {
    buffer: wl_buffer::WlBuffer,
    data: *mut u8,
    len: usize,
    busy: bool,
}

struct State {
    compositor: Option<wl_compositor::WlCompositor>,
    shm: Option<wl_shm::WlShm>,
    wm: Option<xdg_wm_base::XdgWmBase>,
    seat: Option<wl_seat::WlSeat>,
    surface: Option<wl_surface::WlSurface>,
    toplevel: Option<xdg_toplevel::XdgToplevel>,
    w: usize,
    h: usize,
    configured: bool,
    closed: bool,
    bufs: Vec<Buf>,
    buf_size: (usize, usize),
    // the layout and what is done to it
    screens: Vec<Screen>,
    selected: Option<usize>,
    drag: Option<(usize, i32, i32, i32, i32)>, // screen, grab offset, where it is now
    view: Option<View>,
    status: String,
    dirty: bool,
    waiting: bool, // a frame was wanted when both buffers were still the compositor's: draw it at the next release (and only then)
    touch_id: Option<i32>,
}

impl State {
    fn scale(&self) -> i32 {
        if self.w >= 1500 && self.h >= 800 { 2 } else { 1 }
    }
    fn footer(&self) -> usize {
        (2 * 20 * self.scale() as usize) + 14
    }
    fn refit(&mut self) {
        let area = self.h.saturating_sub(self.footer()).max(50);
        self.view = Some(fit(&self.screens, self.w, area, 1.0, 0));
    }
    /// The window's view still holds every screen? (a drop can carry one past the edge)
    fn all_visible(&self) -> bool {
        let Some(v) = &self.view else { return false };
        let area = self.h.saturating_sub(self.footer()) as i32;
        self.screens.iter().all(|s| {
            let (x0, y0) = v.to_cell(s.x, s.y);
            let (x1, y1) = v.to_cell(s.x + s.w, s.y + s.h);
            x0 >= 0 && y0 >= 0 && x1 <= self.w as i32 && y1 <= area
        })
    }
    fn press(&mut self, x: f64, y: f64) {
        let Some(v) = &self.view else { return };
        let (wx, wy) = v.to_world(x as i32, y as i32);
        dbg_log!("press at {x:.0},{y:.0} = world {wx},{wy}");
        self.selected = self.screens.iter().rposition(|s| wx >= s.x && wx < s.x + s.w && wy >= s.y && wy < s.y + s.h);
        self.drag = self.selected.map(|i| (i, wx - self.screens[i].x, wy - self.screens[i].y, self.screens[i].x, self.screens[i].y));
        dbg_log!("selected {:?}", self.selected.map(|i| self.screens[i].name.clone()));
        self.dirty = true;
    }
    fn motion(&mut self, x: f64, y: f64) {
        let (Some(v), Some(d)) = (&self.view, self.drag.as_mut()) else { return };
        let (wx, wy) = v.to_world(x as i32, y as i32);
        let others: Vec<Screen> = self.screens.iter().enumerate().filter(|(i, _)| *i != d.0).map(|(_, s)| s.clone()).collect();
        let (nx, ny) = settle(&self.screens[d.0], wx - d.1, wy - d.2, &others);
        if (d.3, d.4) != (nx, ny) {
            d.3 = nx;
            d.4 = ny;
            self.dirty = true;
        }
        dbg_log!("motion {x:.0},{y:.0} -> {} at {nx},{ny}", self.screens[d.0].name);
    }
    fn release(&mut self) {
        if let Some((i, _, _, x, y)) = self.drag.take() {
            dbg_log!("release: {} wants {x},{y} (was {},{}); the layout would be connected: {}", self.screens[i].name, self.screens[i].x, self.screens[i].y, connected(&moved(&self.screens, i, x, y)));
            if (x, y) != (self.screens[i].x, self.screens[i].y) && !connected(&moved(&self.screens, i, x, y)) {
                self.status = "not there: a screen would be left that the mouse cannot reach".into();
            } else if (x, y) != (self.screens[i].x, self.screens[i].y) {
                let name = self.screens[i].name.clone();
                let r = ctl(&["display", "place", &name, &x.to_string(), &y.to_string()]);
                self.status = if r == "ok" { format!("{name} placed at {x},{y}") } else { r };
                self.screens = read_layout();
                self.selected = self.screens.iter().position(|s| s.name == name);
                if !self.all_visible() {
                    self.refit();
                }
            }
            self.dirty = true;
        }
    }
    fn key(&mut self, code: u32) {
        match code {
            16 | 1 => self.closed = true, // q, Esc
            19 => {
                self.screens = read_layout();
                self.refit();
                self.status = "layout read again".into();
                self.dirty = true;
            }
            25 => {
                if let Some(i) = self.selected {
                    let name = self.screens[i].name.clone();
                    let r = ctl(&["display", "primary", &name]);
                    self.status = if r.starts_with("ok") { format!("{name} is the main screen now") } else { r };
                    self.screens = read_layout();
                    self.dirty = true;
                }
            }
            32 => {
                if let Some(i) = self.selected {
                    let name = self.screens[i].name.clone();
                    let r = ctl(&["display", "place", &name, "auto"]);
                    self.status = if r == "ok" { format!("{name}: automatic place") } else { r };
                    self.screens = read_layout();
                    self.refit();
                    self.dirty = true;
                }
            }
            _ => {}
        }
    }

    fn free_buffers(&mut self) {
        for b in self.bufs.drain(..) {
            b.buffer.destroy();
            unsafe { munmap(b.data, b.len) };
        }
    }

    fn make_buffers(&mut self, qh: &QueueHandle<State>) -> bool {
        let (w, h) = (self.w, self.h);
        let len = w * h * 4;
        let Some(shm) = &self.shm else { return false };
        for i in 0..2 {
            let fd = unsafe { memfd_create(c"carbonian-arrange".as_ptr(), 1) };
            if fd < 0 || unsafe { ftruncate(fd, len as i64) } != 0 {
                return false;
            }
            let data = unsafe { mmap(std::ptr::null_mut(), len, 3, 1, fd, 0) };
            if data as isize == -1 {
                return false;
            }
            let owned = unsafe { OwnedFd::from_raw_fd(fd) };
            let pool = shm.create_pool(owned.as_fd(), len as i32, qh, ());
            let buffer = pool.create_buffer(0, w as i32, h as i32, (w * 4) as i32, wl_shm::Format::Xrgb8888, qh, i);
            pool.destroy();
            self.bufs.push(Buf { buffer, data, len, busy: false });
        }
        self.buf_size = (w, h);
        true
    }

    fn draw(&mut self, qh: &QueueHandle<State>) {
        if !self.configured || self.w < 64 || self.h < 64 || self.surface.is_none() {
            return;
        }
        if self.buf_size != (self.w, self.h) {
            self.free_buffers();
        }
        if self.bufs.is_empty() && !self.make_buffers(qh) {
            return;
        }
        let Some(idx) = self.bufs.iter().position(|b| !b.busy) else {
            dbg_log!("both buffers are the compositor's: waiting for a release");
            self.waiting = true; // both held by the compositor: when it lets one go
            return;
        };
        if self.view.is_none() {
            self.refit();
        }
        let t0 = std::time::Instant::now();
        let scale = self.scale();
        let dragged = self.drag.map(|d| (d.0, d.3, d.4));
        let mut c: Canvas = render(&self.screens, self.view.as_ref().unwrap(), self.selected, dragged, self.w, self.h, scale);
        // the two lines at the bottom: what to do, and what was done
        let small = Font::parse(FONT_SMALL);
        let fh = self.footer() as i32;
        c.fill(0, self.h as i32 - fh, self.w as i32, self.h as i32, (14, 15, 19));
        let help = "drag a screen to where it is on your desk   |   click: select   p: main   d: automatic place   r: reload   q: close";
        c.text(&small, 12, self.h as i32 - fh + 6, help, (130, 136, 150));
        c.text(&small, 12, self.h as i32 - fh + 8 + 16 * scale, &self.status, (235, 238, 245));
        // the picture into the buffer (B, G, R, unused)
        let b = &mut self.bufs[idx];
        let out = unsafe { std::slice::from_raw_parts_mut(b.data, b.len) };
        for (i, px) in c.buf.chunks_exact(3).enumerate() {
            out[i * 4] = px[2];
            out[i * 4 + 1] = px[1];
            out[i * 4 + 2] = px[0];
            out[i * 4 + 3] = 255;
        }
        b.busy = true;
        dbg_log!("draw {}x{} in {:.1} ms (buffer {idx})", self.w, self.h, t0.elapsed().as_secs_f64() * 1000.0);
        let s = self.surface.as_ref().unwrap();
        s.attach(Some(&b.buffer), 0, 0);
        s.damage_buffer(0, 0, self.w as i32, self.h as i32);
        s.commit();
        self.dirty = false;
    }
}

impl Dispatch<wl_registry::WlRegistry, ()> for State {
    fn event(s: &mut Self, r: &wl_registry::WlRegistry, e: wl_registry::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_registry::Event::Global { name, interface, version } = e {
            match interface.as_str() {
                "wl_compositor" => s.compositor = Some(r.bind(name, version.min(4), qh, ())),
                "wl_shm" => s.shm = Some(r.bind(name, 1, qh, ())),
                "xdg_wm_base" => s.wm = Some(r.bind(name, version.min(2), qh, ())),
                "wl_seat" => s.seat = Some(r.bind(name, version.min(5), qh, ())),
                _ => {}
            }
        }
    }
}

impl Dispatch<xdg_wm_base::XdgWmBase, ()> for State {
    fn event(_: &mut Self, wm: &xdg_wm_base::XdgWmBase, e: xdg_wm_base::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_wm_base::Event::Ping { serial } = e {
            wm.pong(serial);
        }
    }
}

impl Dispatch<xdg_surface::XdgSurface, ()> for State {
    fn event(s: &mut Self, xs: &xdg_surface::XdgSurface, e: xdg_surface::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let xdg_surface::Event::Configure { serial } = e {
            xs.ack_configure(serial);
            s.configured = true;
            s.dirty = true;
        }
    }
}

impl Dispatch<xdg_toplevel::XdgToplevel, ()> for State {
    fn event(s: &mut Self, _: &xdg_toplevel::XdgToplevel, e: xdg_toplevel::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            xdg_toplevel::Event::Configure { width, height, .. } => {
                if width > 0 && height > 0 && (width as usize, height as usize) != (s.w, s.h) {
                    (s.w, s.h) = (width as usize, height as usize);
                    s.view = None;
                    s.dirty = true;
                }
            }
            xdg_toplevel::Event::Close => s.closed = true,
            _ => {}
        }
    }
}

impl Dispatch<wl_buffer::WlBuffer, usize> for State {
    fn event(s: &mut Self, _: &wl_buffer::WlBuffer, e: wl_buffer::Event, i: &usize, _: &Connection, _: &QueueHandle<Self>) {
        if let wl_buffer::Event::Release = e {
            if let Some(b) = s.bufs.get_mut(*i) {
                b.busy = false;
            }
            // a release is no reason to draw: only a frame that had to wait is drawn now (drawing at every release is a loop with the compositor: 87% of a CPU)
            if s.waiting {
                s.waiting = false;
                s.dirty = true;
            }
        }
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for State {
    fn event(_: &mut Self, seat: &wl_seat::WlSeat, e: wl_seat::Event, _: &(), _: &Connection, qh: &QueueHandle<Self>) {
        if let wl_seat::Event::Capabilities { capabilities: WEnum::Value(c) } = e {
            if c.contains(wl_seat::Capability::Pointer) {
                seat.get_pointer(qh, ());
            }
            if c.contains(wl_seat::Capability::Touch) {
                seat.get_touch(qh, ());
            }
            if c.contains(wl_seat::Capability::Keyboard) {
                seat.get_keyboard(qh, ());
            }
        }
    }
}

impl Dispatch<wl_pointer::WlPointer, ()> for State {
    fn event(s: &mut Self, _: &wl_pointer::WlPointer, e: wl_pointer::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        static AT: std::sync::Mutex<(f64, f64)> = std::sync::Mutex::new((0.0, 0.0));
        match e {
            wl_pointer::Event::Enter { surface_x, surface_y, .. } | wl_pointer::Event::Motion { surface_x, surface_y, .. } => {
                *AT.lock().unwrap() = (surface_x, surface_y);
                s.motion(surface_x, surface_y);
            }
            wl_pointer::Event::Button { button: 0x110, state, .. } => {
                let (x, y) = *AT.lock().unwrap();
                match state {
                    WEnum::Value(wl_pointer::ButtonState::Pressed) => s.press(x, y),
                    _ => s.release(),
                }
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_touch::WlTouch, ()> for State {
    fn event(s: &mut Self, _: &wl_touch::WlTouch, e: wl_touch::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        match e {
            wl_touch::Event::Down { id, x, y, .. } if s.touch_id.is_none() => {
                s.touch_id = Some(id);
                s.press(x, y);
            }
            wl_touch::Event::Motion { id, x, y, .. } if s.touch_id == Some(id) => s.motion(x, y),
            wl_touch::Event::Up { id, .. } if s.touch_id == Some(id) => {
                s.touch_id = None;
                s.release();
            }
            wl_touch::Event::Cancel => {
                s.touch_id = None;
                s.drag = None;
                s.dirty = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<wl_keyboard::WlKeyboard, ()> for State {
    fn event(s: &mut Self, _: &wl_keyboard::WlKeyboard, e: wl_keyboard::Event, _: &(), _: &Connection, _: &QueueHandle<Self>) {
        if let wl_keyboard::Event::Key { key, state: WEnum::Value(wl_keyboard::KeyState::Pressed), .. } = e {
            s.key(key);
        }
    }
}

delegate_noop!(State: ignore wl_compositor::WlCompositor);
delegate_noop!(State: ignore wl_surface::WlSurface);
delegate_noop!(State: ignore wl_shm::WlShm);
delegate_noop!(State: ignore wl_shm_pool::WlShmPool);

pub fn run() -> i32 {
    let screens = read_layout();
    if screens.is_empty() {
        eprintln!("carbonian-arrange: no screens from carbonian-ctl display layout (is the shell running?)");
        return 1;
    }
    let Ok(conn) = Connection::connect_to_env() else {
        eprintln!("carbonian-arrange: no Wayland display");
        return 1;
    };
    let mut queue = conn.new_event_queue();
    let qh = queue.handle();
    let mut st = State {
        compositor: None,
        shm: None,
        wm: None,
        seat: None,
        surface: None,
        toplevel: None,
        w: 1000,
        h: 640,
        configured: false,
        closed: false,
        bufs: Vec::new(),
        buf_size: (0, 0),
        screens,
        selected: None,
        drag: None,
        view: None,
        status: "drag a screen to where it is on your desk".into(),
        dirty: true,
        waiting: false,
        touch_id: None,
    };
    conn.display().get_registry(&qh, ());
    if queue.roundtrip(&mut st).is_err() {
        return 1;
    }
    let (Some(comp), Some(wm)) = (st.compositor.clone(), st.wm.clone()) else {
        eprintln!("carbonian-arrange: the compositor has no wl_compositor or xdg_wm_base");
        return 1;
    };
    let surface = comp.create_surface(&qh, ());
    let xs = wm.get_xdg_surface(&surface, &qh, ());
    let top = xs.get_toplevel(&qh, ());
    top.set_title("Screens".into());
    top.set_app_id("carbonian-arrange".into());
    surface.commit();
    st.surface = Some(surface);
    st.toplevel = Some(top);
    while !st.closed {
        if queue.blocking_dispatch(&mut st).is_err() {
            break;
        }
        if st.dirty {
            st.draw(&qh);
        }
    }
    st.free_buffers();
    0
}
