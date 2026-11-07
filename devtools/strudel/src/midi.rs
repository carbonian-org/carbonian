//! MIDI out through the ALSA sequencer: a port of our own that other programs (a synth, a drum machine) subscribe
//! to, with every note scheduled on the sequencer's queue at its exact time, so the timing is the kernel's and
//! not this program's wake-ups.

use alsa::seq::{Addr, ClientIter, EvCtrl, EvNote, Event, EventType, PortCap, PortIter, PortSubscribe, PortType, Seq};
use std::ffi::CString;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[derive(Debug)]
pub struct Out {
    seq: Seq,
    /// Notes go out of `port`; the percussion channel (10) goes out of its own port, so a drum machine and a
    /// synth can each take what is theirs.
    port: i32,
    drums: i32,
    /// One port for each instrument a program named (`use("lead", ...)`), by that name.
    routes: Mutex<HashMap<String, i32>>,
    /// The last value sent to each (port, channel, controller): a controller is sent only when its 7-bit value changes.
    last_cc: Mutex<HashMap<(i32, u8, u8), u8>>,
    queue: i32,
    /// The moment the sequencer's clock read zero.
    t0: Instant,
}

impl Out {
    /// Opens the port `out` of a client named `carbonian-strudel`, and subscribes it to `dest` (part of a client's
    /// name, or `client:port` numbers) when one is given.
    ///
    /// # Errors
    /// ALSA's, or a destination no client has.
    pub fn open(dest: Option<&str>, drums_dest: Option<&str>) -> Result<Out, String> {
        let e = |what: &str, err: alsa::Error| format!("ALSA sequencer: {what}: {err}");
        let seq = Seq::open(None, Some(alsa::Direction::Playback), false).map_err(|x| e("open", x))?;
        let name = CString::new("carbonian-strudel").map_err(|_| "name".to_owned())?;
        seq.set_client_name(&name).map_err(|x| e("client name", x))?;
        let port = seq
            .create_simple_port(&CString::new("out").map_err(|_| "name".to_owned())?, PortCap::READ | PortCap::SUBS_READ, PortType::MIDI_GENERIC | PortType::APPLICATION)
            .map_err(|x| e("port", x))?;
        let drums = seq
            .create_simple_port(&CString::new("drums").map_err(|_| "name".to_owned())?, PortCap::READ | PortCap::SUBS_READ, PortType::MIDI_GENERIC | PortType::APPLICATION)
            .map_err(|x| e("port", x))?;
        let queue = seq.alloc_queue().map_err(|x| e("queue", x))?;
        seq.control_queue(queue, EventType::Start, 0, None).map_err(|x| e("queue start", x))?;
        seq.drain_output().map_err(|x| e("queue start", x))?;
        let out = Out { seq, port, drums, routes: Mutex::new(HashMap::new()), last_cc: Mutex::new(HashMap::new()), queue, t0: Instant::now() };
        if let Some(d) = dest {
            out.connect(d, out.port)?;
        }
        // the drums go where the notes go, unless a port of their own is named
        if let Some(d) = drums_dest.or(dest) {
            out.connect(d, out.drums)?;
        }
        Ok(out)
    }

    /// The (client, port) of the first port whose client name has `want` in it, or of `client:port`.
    fn find(&self, want: &str) -> Option<Addr> {
        if let Some((c, p)) = want.split_once(':')
            && let (Ok(client), Ok(port)) = (c.parse(), p.parse())
        {
            return Some(Addr { client, port });
        }
        let me = self.seq.client_id().ok()?;
        let want = want.to_lowercase();
        for client in ClientIter::new(&self.seq) {
            if client.get_client() == me {
                continue;
            }
            let name = client.get_name().unwrap_or("").to_lowercase();
            if name.contains(&want) {
                for port in PortIter::new(&self.seq, client.get_client()) {
                    if port.get_capability().contains(PortCap::WRITE | PortCap::SUBS_WRITE) {
                        return Some(Addr { client: client.get_client(), port: port.get_port() });
                    }
                }
            }
        }
        None
    }

    /// # Errors
    /// No such destination, or ALSA refused the connection.
    pub fn connect(&self, dest: &str, from: i32) -> Result<(), String> {
        let to = self.find(dest).ok_or_else(|| format!("no MIDI port for {dest:?} (aconnect -l lists them)"))?;
        let me = self.seq.client_id().map_err(|e| e.to_string())?;
        let sub = PortSubscribe::empty().map_err(|e| e.to_string())?;
        sub.set_sender(Addr { client: me, port: from });
        sub.set_dest(to);
        self.seq.subscribe_port(&sub).map_err(|e| format!("subscribing to {dest:?}: {e}"))
    }

    /// A port named `name` (once), connected to the MIDI client `client`: what `.to(name)` sends to.
    ///
    /// # Errors
    /// ALSA's, or no such client.
    pub fn route(&self, name: &str, client: &str) -> Result<(), String> {
        let mut routes = self.routes.lock().map_err(|_| "routes".to_owned())?;
        if let Some(&port) = routes.get(name) {
            // the instrument may be a new one (replaced for another preset): subscribe again, and a refusal because
            // it already is subscribed is fine
            let _ = self.connect(client, port);
            return Ok(());
        }
        let cname = CString::new(name).map_err(|_| "a name with a NUL".to_owned())?;
        let port = self
            .seq
            .create_simple_port(&cname, PortCap::READ | PortCap::SUBS_READ, PortType::MIDI_GENERIC | PortType::APPLICATION)
            .map_err(|e| format!("ALSA sequencer: port {name}: {e}"))?;
        self.connect(client, port)?;
        routes.insert(name.to_owned(), port);
        Ok(())
    }

    /// A note from `at` for `len` (channel 0-15), out of the port of the instrument `to` when there is one.
    ///
    /// # Errors
    /// ALSA's.
    pub fn note(&self, at: Instant, len: Duration, channel: u8, note: u8, velocity: u8, to: Option<&str>) -> Result<(), String> {
        if let Some(engine) = to.and_then(crate::clap::engine) {
            engine.send(at, crate::clap::Ev::NoteOn { key: i16::from(note), channel: i16::from(channel), velocity: f64::from(velocity) / 127.0 });
            engine.send(at + len, crate::clap::Ev::NoteOff { key: i16::from(note), channel: i16::from(channel) });
            return Ok(());
        }
        let routed = to.and_then(|n| self.routes.lock().ok().and_then(|r| r.get(n).copied()));
        let port = routed.unwrap_or(if channel == 9 { self.drums } else { self.port });
        let on = EvNote { channel, note, velocity, off_velocity: 0, duration: 0 };
        self.send(EventType::Noteon, on, at, port)?;
        let off = EvNote { channel, note, velocity: 0, off_velocity: 0, duration: 0 };
        self.send(EventType::Noteoff, off, at + len, port)
    }

    /// A controller change (`value` 0-127) at `at`, to the instrument `to` or the notes port. Nothing is sent when the
    /// controller already has that value: a sine sweeping slowly is a few messages, not one per sample.
    ///
    /// # Errors
    /// ALSA's.
    pub fn cc(&self, at: Instant, channel: u8, controller: u8, value: u8, to: Option<&str>) -> Result<(), String> {
        if let Some(engine) = to.and_then(crate::clap::engine) {
            engine.send(at, crate::clap::Ev::Midi([0xB0 | (channel & 15), controller, value]));
            return Ok(());
        }
        let routed = to.and_then(|n| self.routes.lock().ok().and_then(|r| r.get(n).copied()));
        let port = routed.unwrap_or(self.port);
        if let Ok(mut last) = self.last_cc.lock() {
            if last.get(&(port, channel, controller)) == Some(&value) {
                return Ok(());
            }
            last.insert((port, channel, controller), value);
        }
        let data = EvCtrl { channel, param: u32::from(controller), value: i32::from(value) };
        let mut ev = Event::new(EventType::Controller, &data);
        ev.set_source(port);
        ev.set_subs();
        ev.schedule_real(self.queue, false, at.saturating_duration_since(self.t0));
        self.seq.event_output(&mut ev).map_err(|e| format!("ALSA sequencer: {e}"))?;
        Ok(())
    }

    fn send(&self, kind: EventType, data: EvNote, at: Instant, port: i32) -> Result<(), String> {
        let mut ev = Event::new(kind, &data);
        ev.set_source(port);
        ev.set_subs();
        ev.schedule_real(self.queue, false, at.saturating_duration_since(self.t0));
        self.seq.event_output(&mut ev).map_err(|e| format!("ALSA sequencer: {e}"))?;
        Ok(())
    }

    /// A panic: every sound off, now, on every channel of every port we have (all sound off, all notes off, and the
    /// sustain pedal up). The notes still waiting in the queue for their own note-off would be lost when this program ends,
    /// and a synth that never hears the off keeps the voice: the voices pile up from one program to the next.
    ///
    /// # Errors
    /// ALSA's.
    pub fn panic(&self) -> Result<(), String> {
        crate::clap::all_off();
        let mut ports = vec![self.port, self.drums];
        if let Ok(r) = self.routes.lock() {
            ports.extend(r.values().copied());
        }
        for port in ports {
            for channel in 0..16u8 {
                for (controller, value) in [(120u32, 0), (123, 0), (64, 0)] {
                    let data = EvCtrl { channel, param: controller, value };
                    let mut ev = Event::new(EventType::Controller, &data);
                    ev.set_source(port);
                    ev.set_subs();
                    ev.set_direct();
                    self.seq.event_output(&mut ev).map_err(|e| format!("ALSA sequencer: {e}"))?;
                }
            }
        }
        if let Ok(mut last) = self.last_cc.lock() {
            last.clear();
        }
        self.flush()?;
        // the events go out of this process on their own: give them the moment they need before it can end
        std::thread::sleep(Duration::from_millis(80));
        Ok(())
    }

    /// Sends what was queued.
    ///
    /// # Errors
    /// ALSA's.
    pub fn flush(&self) -> Result<(), String> {
        self.seq.drain_output().map(|_| ()).map_err(|e| format!("ALSA sequencer: {e}"))
    }
}
