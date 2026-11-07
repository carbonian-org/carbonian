//! A CLAP host: a plugin (the Obs instruments are CLAP plugins) loaded into this program, played with timed events and
//! its sound sent to the sound card through ALSA (PipeWire's `default`). Every call into a plugin is in this module.
#![allow(unsafe_code)]

use alsa::pcm::{Access, Format, HwParams, PCM};
use alsa::{Direction, ValueOr};
use clap_sys::audio_buffer::clap_audio_buffer;
use clap_sys::entry::clap_plugin_entry;
use clap_sys::events::{
    CLAP_CORE_EVENT_SPACE_ID, CLAP_EVENT_MIDI, CLAP_EVENT_MIDI_SYSEX, CLAP_EVENT_NOTE_OFF, CLAP_EVENT_NOTE_ON, CLAP_EVENT_PARAM_VALUE, clap_event_header, clap_event_midi, clap_event_midi_sysex,
    clap_event_note, clap_event_param_value, clap_input_events, clap_output_events,
};
use clap_sys::ext::gui::{CLAP_EXT_GUI, CLAP_WINDOW_API_WAYLAND, clap_plugin_gui};
use clap_sys::ext::params::{CLAP_EXT_PARAMS, clap_param_info, clap_plugin_params};
use clap_sys::string_sizes::CLAP_NAME_SIZE;
use clap_sys::factory::plugin_factory::{CLAP_PLUGIN_FACTORY_ID, clap_plugin_factory};
use clap_sys::host::clap_host;
use clap_sys::plugin::clap_plugin;
use clap_sys::process::clap_process;
use clap_sys::version::CLAP_VERSION;
use std::cmp::Reverse;
use std::collections::{BinaryHeap, HashMap};
use std::ffi::{CStr, CString, c_char, c_void};
use std::path::{Path, PathBuf};
use std::ptr;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const RATE: u32 = 48_000;
const BLOCK: usize = 256;

impl Ev {
    /// `NAME VALUE` as a SysEx event; None when it does not fit or is not plain ASCII.
    #[must_use]
    pub fn word(name: &str, value: &str) -> Option<Ev> {
        let line = format!("{name} {value}");
        if line.len() > 62 || !line.is_ascii() {
            return None;
        }
        let mut text = [0u8; 62];
        text[..line.len()].copy_from_slice(line.as_bytes());
        Some(Ev::Sysex { len: u8::try_from(line.len()).ok()?, text })
    }
}

/// What a plugin can be told, at a time.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Ev {
    NoteOn { key: i16, channel: i16, velocity: f64 },
    NoteOff { key: i16, channel: i16 },
    /// A value of one of its parameters (`ParamInfo::id`), in the parameter's own range.
    Param { id: u32, value: f64 },
    /// Raw MIDI (controller changes, pitch bend).
    Midi([u8; 3]),
    /// A word for the plugin, as SysEx (`F0 7D "NAME VALUE" F7`): a parameter's name and a value that is a name too (an engine,
    /// a recording). The text is kept inline (62 bytes at most) so an event stays a plain value.
    Sysex { len: u8, text: [u8; 62] },
    /// Every voice off, now.
    AllOff,
}

#[derive(Clone, Debug)]
pub struct ParamInfo {
    /// the parameter's text at 0, 1/4, 1/2, 3/4 and 1 of its range, as the plugin says it (how a value is scaled)
    pub samples: Vec<String>,
    /// for a parameter that picks among named things (a filter type): where each name starts in its range, found by asking the
    /// plugin for its text along the range (empty for the ones that are numbers)
    pub choices: Vec<(f64, String)>,
    /// what the parameter was when the plugin was loaded
    pub value: f64,
    pub id: u32,
    pub name: String,
    pub module: String,
    pub min: f64,
    pub max: f64,
    pub default: f64,
}

struct Timed {
    at: Instant,
    seq: u64,
    ev: Ev,
}

impl PartialEq for Timed {
    fn eq(&self, o: &Timed) -> bool {
        (self.at, self.seq) == (o.at, o.seq)
    }
}
impl Eq for Timed {}
impl PartialOrd for Timed {
    fn partial_cmp(&self, o: &Timed) -> Option<std::cmp::Ordering> {
        Some(self.cmp(o))
    }
}
impl Ord for Timed {
    fn cmp(&self, o: &Timed) -> std::cmp::Ordering {
        (self.at, self.seq).cmp(&(o.at, o.seq))
    }
}

/// A plugin playing: events go in with their time; the audio thread takes them when their block comes.
pub struct Engine {
    pub name: String,
    /// What the plugin is (`obssynth4d`), for the table that turns a program's controls into its parameters.
    pub kind: String,
    pub params: Vec<ParamInfo>,
    /// The names of its presets, in the order of the `PROGRAM` parameter (empty when it has none).
    pub programs: Vec<String>,
    queue: Mutex<BinaryHeap<Reverse<Timed>>>,
    seq: AtomicU64,
    stop: AtomicBool,
}

impl std::fmt::Debug for Engine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Engine({})", self.name)
    }
}

impl Engine {
    /// The value in a parameter's range that the plugin calls `word`: letters and digits only, case aside, a part of its text
    /// will do (`lp24` finds "LP 24 dB"), the first in the plugin's own order when several match.
    #[must_use]
    pub fn choice(&self, param: &str, word: &str) -> Option<f64> {
        let plain = |t: &str| t.chars().filter(|c| c.is_alphanumeric()).collect::<String>().to_lowercase();
        let w = plain(word);
        if w.is_empty() {
            return None;
        }
        let p = self.param(param)?;
        p.choices.iter().find(|(_, t)| plain(t).contains(&w)).map(|(v, _)| *v)
    }

    /// An event for `at` (an earlier time plays as soon as it can).
    pub fn send(&self, at: Instant, ev: Ev) {
        if let Ok(mut q) = self.queue.lock() {
            q.push(Reverse(Timed { at, seq: self.seq.fetch_add(1, Ordering::Relaxed), ev }));
        }
    }

    /// The parameter named so (case aside), or whose name contains it when no name is exactly it.
    #[must_use]
    pub fn param(&self, name: &str) -> Option<&ParamInfo> {
        let want = name.to_lowercase();
        self.params.iter().find(|p| p.name.to_lowercase() == want).or_else(|| self.params.iter().find(|p| p.name.to_lowercase().contains(&want)))
    }

    /// A preset by name (case aside, then a part of a name) or by number (from 1, as the programs' `--preset` has it).
    #[must_use]
    pub fn program_index(&self, preset: &str) -> Option<usize> {
        let want = preset.to_lowercase();
        if let Ok(n) = preset.parse::<usize>() {
            return (n >= 1 && n <= self.programs.len()).then(|| n - 1);
        }
        self.programs.iter().position(|p| p.to_lowercase() == want).or_else(|| self.programs.iter().position(|p| p.to_lowercase().contains(&want)))
    }

    /// Chooses a preset now.
    ///
    /// # Errors
    /// No such preset (the message says what there is), or the plugin has none.
    pub fn set_preset(&self, preset: &str) -> Result<(), String> {
        let program = self.param("program").ok_or_else(|| format!("{} has no presets to choose from", self.name))?;
        let i = self.program_index(preset).ok_or_else(|| format!("no preset {preset:?} in {} (it has: {})", self.name, self.programs.join(", ")))?;
        self.send(Instant::now(), Ev::Param { id: program.id, value: i as f64 });
        Ok(())
    }

    /// Asks the audio thread to end (the plugin is closed there).
    pub fn stop(&self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

static ENGINES: Mutex<Option<HashMap<String, Arc<Engine>>>> = Mutex::new(None);

/// The engine started under a nickname.
#[must_use]
pub fn engine(nick: &str) -> Option<Arc<Engine>> {
    ENGINES.lock().ok()?.as_ref()?.get(nick).cloned()
}

/// Ends every engine (the program is leaving).
pub fn shutdown() {
    if let Ok(mut all) = ENGINES.lock()
        && let Some(map) = all.take()
    {
        for e in map.values() {
            e.send(Instant::now(), Ev::AllOff);
            e.stop();
        }
        std::thread::sleep(Duration::from_millis(150));
    }
}

/// Where a plugin is, from its short name (`obssynth4d`) or a path: the CLAP folders, then `$CARBONIAN_CLAP_DIR`.
#[must_use]
pub fn find(kind: &str) -> Option<PathBuf> {
    let direct = PathBuf::from(kind);
    if direct.is_file() {
        return Some(direct);
    }
    let home = std::env::var_os("HOME").map(PathBuf::from)?;
    let mut dirs = vec![home.join(".clap"), PathBuf::from("/usr/lib/clap"), PathBuf::from("/usr/local/lib/clap")];
    if let Some(d) = std::env::var_os("CARBONIAN_CLAP_DIR") {
        dirs.insert(0, PathBuf::from(d));
    }
    let want = kind.to_lowercase();
    for d in dirs {
        let Ok(rd) = std::fs::read_dir(&d) else { continue };
        for e in rd.flatten() {
            let p = e.path();
            let stem = p.file_stem().map(|s| s.to_string_lossy().to_lowercase()).unwrap_or_default();
            if p.extension().is_some_and(|x| x == "clap") && stem == want {
                return Some(p);
            }
        }
    }
    None
}

/// What the audio thread holds: raw pointers into the plugin, used only there.
struct Loaded {
    _lib: libloading::Library,
    entry: *const clap_plugin_entry,
    plugin: *const clap_plugin,
    host: Box<clap_host>,
}

// SAFETY: the pointers are used by one thread at a time: loaded and closed where they are made, played on the audio thread.
unsafe impl Send for Loaded {}

unsafe extern "C" fn host_extension(_h: *const clap_host, _id: *const c_char) -> *const c_void {
    ptr::null()
}
unsafe extern "C" fn host_nothing(_h: *const clap_host) {}

/// A plugin asked for a call on the main thread (`clap_host.request_callback`): Surge, for one, does part of what a parameter
/// change needs there. The run loop makes the call between two blocks.
static MAIN_THREAD_CALL: AtomicBool = AtomicBool::new(false);
unsafe extern "C" fn host_request_callback(_h: *const clap_host) {
    MAIN_THREAD_CALL.store(true, Ordering::Relaxed);
}

fn cstr(buf: &[c_char]) -> String {
    // SAFETY: the plugin fills a nul-terminated name in a fixed array
    unsafe { CStr::from_ptr(buf.as_ptr()) }.to_string_lossy().into_owned()
}

#[allow(clippy::too_many_lines)] // the plugin's entry, its parameters with their texts and choices, its presets: one walk
fn load(path: &Path) -> Result<(Loaded, Vec<ParamInfo>, Vec<String>), String> {
    // SAFETY: loading a plugin runs its initialisers; it is a library the user named
    let lib = unsafe { libloading::Library::new(path) }.map_err(|e| format!("{}: {e}", path.display()))?;
    // SAFETY: clap_entry is a data symbol: the address of the entry struct
    let entry: *const clap_plugin_entry = unsafe { *lib.get::<*const clap_plugin_entry>(b"clap_entry\0").map_err(|e| format!("not a CLAP plugin: {e}"))? };
    let cpath = CString::new(path.to_string_lossy().as_bytes()).map_err(|_| "path".to_owned())?;
    // SAFETY: the CLAP entry's functions, called as the specification says (init, then the factory)
    unsafe {
        let e = &*entry;
        if !e.init.ok_or("no init")?(cpath.as_ptr()) {
            return Err("the plugin's init failed".into());
        }
        let factory = e.get_factory.ok_or("no factory")?(CLAP_PLUGIN_FACTORY_ID.as_ptr()).cast::<clap_plugin_factory>();
        if factory.is_null() {
            return Err("no plugin factory".into());
        }
        let f = &*factory;
        if f.get_plugin_count.ok_or("no count")?(factory) == 0 {
            return Err("the library has no plugin".into());
        }
        let desc = f.get_plugin_descriptor.ok_or("no descriptor")?(factory, 0);
        let host = Box::new(clap_host {
            clap_version: CLAP_VERSION,
            host_data: ptr::null_mut(),
            name: c"carbonian-strudel".as_ptr(),
            vendor: c"Carbonian".as_ptr(),
            url: c"".as_ptr(),
            version: c"0.1".as_ptr(),
            get_extension: Some(host_extension),
            request_restart: Some(host_nothing),
            request_process: Some(host_nothing),
            request_callback: Some(host_request_callback),
        });
        let plugin = f.create_plugin.ok_or("no create")?(factory, &raw const *host, (*desc).id);
        if plugin.is_null() {
            return Err("the plugin could not be created".into());
        }
        let p = &*plugin;
        if !p.init.ok_or("no plugin init")?(plugin) {
            return Err("the plugin's init failed".into());
        }
        if !p.activate.ok_or("no activate")?(plugin, f64::from(RATE), 1, 4096) {
            return Err("the plugin could not be activated".into());
        }
        if !p.start_processing.ok_or("no start")?(plugin) {
            return Err("the plugin would not start processing".into());
        }
        let mut params = Vec::new();
        let ext = p.get_extension.ok_or("no extension")?(plugin, CLAP_EXT_PARAMS.as_ptr()).cast::<clap_plugin_params>();
        if !ext.is_null() {
            let x = &*ext;
            let count = x.count.map_or(0, |c| c(plugin));
            for i in 0..count {
                let mut info: clap_param_info = std::mem::zeroed();
                if x.get_info.is_some_and(|g| g(plugin, i, &raw mut info)) {
                    let mut samples = Vec::new();
                    if let Some(to_text) = x.value_to_text {
                        for k in 0..=4 {
                            let mut buf = [0 as c_char; CLAP_NAME_SIZE];
                            let v = info.min_value + (info.max_value - info.min_value) * f64::from(k) / 4.0;
                            if to_text(plugin, info.id, v, buf.as_mut_ptr(), CLAP_NAME_SIZE as u32) {
                                samples.push(cstr(&buf));
                            }
                        }
                    }
                    let mut choices: Vec<(f64, String)> = Vec::new();
                    if samples.first().is_some_and(|t| t.chars().next().is_some_and(char::is_alphabetic)) && let Some(to_text) = x.value_to_text {
                        for k in 0..=256 {
                            let mut buf = [0 as c_char; CLAP_NAME_SIZE];
                            let v = info.min_value + (info.max_value - info.min_value) * f64::from(k) / 256.0;
                            if to_text(plugin, info.id, v, buf.as_mut_ptr(), CLAP_NAME_SIZE as u32) {
                                let t = cstr(&buf);
                                if choices.last().is_none_or(|(_, last)| *last != t) {
                                    choices.push((v, t));
                                }
                            }
                        }
                    }
                    let mut value = info.default_value;
                    if let Some(get) = x.get_value {
                        get(plugin, info.id, &raw mut value);
                    }
                    params.push(ParamInfo {
                        samples,
                        choices,
                        value,
                        id: info.id,
                        name: cstr(&info.name),
                        module: cstr(&info.module),
                        min: info.min_value,
                        max: info.max_value,
                        default: info.default_value,
                    });
                }
            }
        }
        // the presets: the PROGRAM parameter's value as text
        let mut programs = Vec::new();
        if let Some(program) = params.iter().find(|p| p.name.eq_ignore_ascii_case("program"))
            && !ext.is_null()
            && let Some(to_text) = (*ext).value_to_text
        {
            for k in 0..=(program.max as u32) {
                let mut buf = [0 as c_char; CLAP_NAME_SIZE];
                if to_text(plugin, program.id, f64::from(k), buf.as_mut_ptr(), CLAP_NAME_SIZE as u32) {
                    programs.push(cstr(&buf));
                }
            }
        }
        Ok((Loaded { _lib: lib, entry, plugin, host }, params, programs))
    }
}

/// The events of one block, laid out as the plugin reads them.
struct Block {
    notes: Vec<clap_event_note>,
    params: Vec<clap_event_param_value>,
    midis: Vec<clap_event_midi>,
    sysex: Vec<(Box<[u8]>, clap_event_midi_sysex)>,
    headers: Vec<*const clap_event_header>,
}

unsafe extern "C" fn in_size(list: *const clap_input_events) -> u32 {
    // SAFETY: ctx is the Block this list was made from, alive for the whole process call
    let b = unsafe { &*((*list).ctx as *const Block) };
    u32::try_from(b.headers.len()).unwrap_or(0)
}
unsafe extern "C" fn in_get(list: *const clap_input_events, index: u32) -> *const clap_event_header {
    // SAFETY: as above
    let b = unsafe { &*((*list).ctx as *const Block) };
    b.headers.get(index as usize).copied().unwrap_or(ptr::null())
}
unsafe extern "C" fn out_push(_l: *const clap_output_events, _e: *const clap_event_header) -> bool {
    true
}

fn header(size: usize, time: u32, ty: u16) -> clap_event_header {
    clap_event_header { size: u32::try_from(size).unwrap_or(0), time, space_id: CLAP_CORE_EVENT_SPACE_ID, type_: ty, flags: 0 }
}

impl Block {
    fn build(events: &[(u32, Ev)]) -> Block {
        let mut b = Block { notes: Vec::new(), params: Vec::new(), midis: Vec::new(), sysex: Vec::new(), headers: Vec::new() };
        // what goes in one vector first; pointers are taken after, when none of them can move
        let mut order: Vec<(u32, u8, usize)> = Vec::new();
        for &(time, ev) in events {
            match ev {
                Ev::NoteOn { key, channel, velocity } => {
                    order.push((time, 0, b.notes.len()));
                    b.notes.push(clap_event_note { header: header(size_of::<clap_event_note>(), time, CLAP_EVENT_NOTE_ON), note_id: -1, port_index: 0, channel, key, velocity });
                }
                Ev::NoteOff { key, channel } => {
                    order.push((time, 0, b.notes.len()));
                    b.notes.push(clap_event_note { header: header(size_of::<clap_event_note>(), time, CLAP_EVENT_NOTE_OFF), note_id: -1, port_index: 0, channel, key, velocity: 0.0 });
                }
                Ev::AllOff => {
                    order.push((time, 0, b.notes.len()));
                    b.notes.push(clap_event_note { header: header(size_of::<clap_event_note>(), time, CLAP_EVENT_NOTE_OFF), note_id: -1, port_index: -1, channel: -1, key: -1, velocity: 0.0 });
                }
                Ev::Param { id, value } => {
                    order.push((time, 1, b.params.len()));
                    b.params.push(clap_event_param_value {
                        header: header(size_of::<clap_event_param_value>(), time, CLAP_EVENT_PARAM_VALUE),
                        param_id: id,
                        cookie: ptr::null_mut(),
                        note_id: -1,
                        port_index: -1,
                        channel: -1,
                        key: -1,
                        value,
                    });
                }
                Ev::Sysex { len, text } => {
                    let mut bytes = vec![0xF0, 0x7D];
                    bytes.extend_from_slice(&text[..usize::from(len)]);
                    bytes.push(0xF7);
                    let bytes = bytes.into_boxed_slice(); // its heap block does not move when the Box does
                    order.push((time, 3, b.sysex.len()));
                    let event = clap_event_midi_sysex {
                        header: header(size_of::<clap_event_midi_sysex>(), time, CLAP_EVENT_MIDI_SYSEX),
                        port_index: 0,
                        buffer: bytes.as_ptr(),
                        size: u32::try_from(bytes.len()).unwrap_or(0),
                    };
                    b.sysex.push((bytes, event));
                }
                Ev::Midi(data) => {
                    order.push((time, 2, b.midis.len()));
                    b.midis.push(clap_event_midi { header: header(size_of::<clap_event_midi>(), time, CLAP_EVENT_MIDI), port_index: 0, data });
                }
            }
        }
        for (_, kind, i) in order {
            b.headers.push(match kind {
                0 => &raw const b.notes[i].header,
                1 => &raw const b.params[i].header,
                3 => &raw const b.sysex[i].1.header,
                _ => &raw const b.midis[i].header,
            });
        }
        b
    }
}

/// Plays the engine until it is told to stop: blocks of sound out of the plugin into the sound card, the events of each
/// block placed in it by their time.
fn run(loaded: &Loaded, engine: &Engine) -> Result<(), String> {
    let pcm = PCM::new("default", Direction::Playback, false).map_err(|e| format!("sound card: {e}"))?;
    {
        let hwp = HwParams::any(&pcm).map_err(|e| e.to_string())?;
        hwp.set_channels(2).map_err(|e| e.to_string())?;
        hwp.set_rate(RATE, ValueOr::Nearest).map_err(|e| e.to_string())?;
        hwp.set_format(Format::float()).map_err(|e| e.to_string())?;
        hwp.set_access(Access::RWInterleaved).map_err(|e| e.to_string())?;
        hwp.set_period_size(BLOCK as i64, ValueOr::Nearest).map_err(|e| e.to_string())?;
        hwp.set_buffer_size((BLOCK * 4) as i64).map_err(|e| e.to_string())?;
        pcm.hw_params(&hwp).map_err(|e| format!("sound card: {e}"))?;
    }
    let io = pcm.io_f32().map_err(|e| e.to_string())?;
    let mut left = vec![0f32; BLOCK];
    let mut right = vec![0f32; BLOCK];
    let mut channels = [left.as_mut_ptr(), right.as_mut_ptr()];
    let mut out_buffer = clap_audio_buffer { data32: channels.as_mut_ptr(), data64: ptr::null_mut(), channel_count: 2, latency: 0, constant_mask: 0 };
    let mut inter = vec![0f32; BLOCK * 2];
    let t0 = Instant::now();
    let mut frames: u64 = 0;
    let debug = std::env::var_os("STRUDEL_CLAP_DEBUG").is_some();
    let mut peak = 0.0f32;
    let pushed = clap_output_events { ctx: ptr::null_mut(), try_push: Some(out_push) };
    // SAFETY: the plugin was made and started by `load`; the process call is made as the specification says: one thread, the buffers and
    // the event lists alive for the call
    let process = unsafe { (*loaded.plugin).process }.ok_or("no process")?;
    while !engine.stop.load(Ordering::Relaxed) {
        let start = t0 + Duration::from_secs_f64(frames as f64 / f64::from(RATE));
        let end = start + Duration::from_secs_f64(BLOCK as f64 / f64::from(RATE));
        let mut events: Vec<(u32, Ev)> = Vec::new();
        if let Ok(mut q) = engine.queue.lock() {
            while q.peek().is_some_and(|Reverse(t)| t.at < end) {
                if let Some(Reverse(t)) = q.pop() {
                    let offset = t.at.saturating_duration_since(start).as_secs_f64() * f64::from(RATE);
                    events.push((offset as u32, t.ev));
                }
            }
        }
        let block = Block::build(&events);
        let in_events = clap_input_events { ctx: ptr::from_ref(&block).cast_mut().cast(), size: Some(in_size), get: Some(in_get) };
        let p = clap_process {
            steady_time: i64::try_from(frames).unwrap_or(0),
            frames_count: BLOCK as u32,
            transport: ptr::null(),
            audio_inputs: ptr::null(),
            audio_outputs: &raw mut out_buffer,
            audio_inputs_count: 0,
            audio_outputs_count: 1,
            in_events: &raw const in_events,
            out_events: &raw const pushed,
        };
        left.fill(0.0);
        right.fill(0.0);
        // SAFETY: see above
        unsafe { process(loaded.plugin, &raw const p) };
        if MAIN_THREAD_CALL.swap(false, Ordering::Relaxed)
            // SAFETY: the plugin is alive, and no other call into it is running (this loop is its only caller)
            && let Some(on_main) = unsafe { (*loaded.plugin).on_main_thread }
        {
            unsafe { on_main(loaded.plugin) };
        }
        if debug && !events.is_empty() {
            eprintln!("[clap] block {frames}: {} events", events.len());
        }
        peak = peak.max(left.iter().chain(right.iter()).fold(0.0f32, |m, v| m.max(v.abs())));
        if debug && frames % (u64::from(RATE) / 2) < BLOCK as u64 {
            eprintln!("[clap] peak {peak:.4} at {:.1}s", frames as f64 / f64::from(RATE));
            peak = 0.0;
        }
        for i in 0..BLOCK {
            inter[2 * i] = left[i].clamp(-1.0, 1.0);
            inter[2 * i + 1] = right[i].clamp(-1.0, 1.0);
        }
        if let Err(e) = io.writei(&inter) {
            pcm.try_recover(e, true).map_err(|e| format!("sound card: {e}"))?;
        }
        frames += BLOCK as u64;
    }
    Ok(())
}

fn close(loaded: &Loaded) {
    // SAFETY: the plugin is stopped and destroyed once, where it was made
    unsafe {
        let p = &*loaded.plugin;
        if let Some(stop) = p.stop_processing {
            stop(loaded.plugin);
        }
        if let Some(deactivate) = p.deactivate {
            deactivate(loaded.plugin);
        }
        if let Some(destroy) = p.destroy {
            destroy(loaded.plugin);
        }
        if let Some(deinit) = (*loaded.entry).deinit {
            deinit();
        }
    }
    let _ = &loaded.host;
}

/// Loads a plugin and starts playing it under a nickname (`engine(nick)` finds it). Returns when it is playing.
///
/// # Errors
/// The plugin not found, not a CLAP plugin, or the sound card refused.
pub fn start(nick: &str, kind: &str) -> Result<Arc<Engine>, String> {
    // STRUDEL_GUI=1: the editors open too (for trying them out)
    start_with(nick, kind, std::env::var_os("STRUDEL_GUI").is_some())
}

/// The plugin's editor, floating, if it has one (the Obs plugins run their panel as a program of its own).
fn open_editor(plugin: *const clap_plugin) -> Result<(), String> {
    // SAFETY: the plugin was made and started by `load`; the calls are made on this one thread, before the run loop takes it over
    unsafe {
        let p = &*plugin;
        let gui = p.get_extension.ok_or("no extension")?(plugin, CLAP_EXT_GUI.as_ptr()).cast::<clap_plugin_gui>();
        if gui.is_null() {
            return Err("the plugin has no editor".into());
        }
        let g = &*gui;
        let api = CLAP_WINDOW_API_WAYLAND.as_ptr();
        if !g.is_api_supported.ok_or("no gui api check")?(plugin, api, true) {
            return Err("the plugin's editor has no floating Wayland window".into());
        }
        if !g.create.ok_or("no gui create")?(plugin, api, true) {
            return Err("the plugin's editor would not be made (is its panel program found?)".into());
        }
        if !g.show.ok_or("no gui show")?(plugin) {
            return Err("the plugin's editor would not show".into());
        }
    }
    Ok(())
}

/// Like `start`, and with `gui` the plugin's own editor opens (a window of its own).
///
/// # Errors
/// No such plugin, it would not load, or its editor would not open.
pub fn start_with(nick: &str, kind: &str, gui: bool) -> Result<Arc<Engine>, String> {
    if let Some(old) = engine(nick) {
        old.send(Instant::now(), Ev::AllOff);
        old.stop();
        if let Ok(mut all) = ENGINES.lock()
            && let Some(map) = all.as_mut()
        {
            map.remove(nick);
        }
    }
    let path = find(kind).ok_or_else(|| format!("no CLAP plugin {kind:?} (looked in ~/.clap, /usr/lib/clap, /usr/local/lib/clap and $CARBONIAN_CLAP_DIR)"))?;
    let (loaded, params, programs) = load(&path)?;
    if gui {
        open_editor(loaded.plugin)?;
    }
    let eng = Arc::new(Engine { name: nick.to_owned(), kind: kind.to_lowercase(), params, programs, queue: Mutex::new(BinaryHeap::new()), seq: AtomicU64::new(0), stop: AtomicBool::new(false) });
    if let Ok(mut all) = ENGINES.lock() {
        all.get_or_insert_with(HashMap::new).insert(nick.to_owned(), eng.clone());
    }
    // STRUDEL_INIT="Name=value;Name=value": parameters set once at the start, by number or by the plugin's own words (for trying a
    // plugin out: a name with spaces cannot be said in a program)
    if let Ok(init) = std::env::var("STRUDEL_INIT") {
        for pair in init.split(';') {
            let Some((name, value)) = pair.split_once('=') else { continue };
            let v = value.trim().parse::<f64>().ok().or_else(|| eng.choice(name.trim(), value.trim()));
            if let (Some(p), Some(v)) = (eng.param(name.trim()), v) {
                eng.send(Instant::now(), Ev::Param { id: p.id, value: v });
            }
        }
    }
    let for_thread = eng.clone();
    std::thread::spawn(move || {
        if let Err(e) = run(&loaded, &for_thread) {
            eprintln!("carbonian-strudel: {}: {e}", for_thread.name);
        }
        close(&loaded);
    });
    Ok(eng)
}

/// Every engine's voices off, now.
pub fn all_off() {
    if let Ok(all) = ENGINES.lock()
        && let Some(map) = all.as_ref()
    {
        for e in map.values() {
            e.send(Instant::now(), Ev::AllOff);
        }
    }
}

/// One `clap("nickname", "plugin", "preset")` of a program.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Spec {
    pub name: String,
    pub plugin: String,
    pub preset: Option<String>,
}

/// Brings the plugins a program names up: one that is playing under that nickname stays (and takes the preset when it is
/// another), the others are loaded. What is said of each, for the screen.
///
/// # Errors
/// A plugin that is not found, or a preset it does not have.
pub fn launch(specs: &[Spec]) -> Result<Vec<String>, String> {
    let mut said = Vec::new();
    for s in specs {
        let kind = s.plugin.to_lowercase();
        let (eng, fresh) = match engine(&s.name).filter(|e| e.kind == kind) {
            Some(e) => (e, false),
            None => (start(&s.name, &s.plugin)?, true),
        };
        if let Some(preset) = &s.preset {
            eng.set_preset(preset)?;
        }
        if fresh || s.preset.is_some() {
            said.push(format!("{}{}{}", if fresh { "loaded " } else { "" }, s.plugin, s.preset.as_ref().map_or(String::new(), |p| format!(" ({p})"))));
        }
    }
    Ok(said)
}
