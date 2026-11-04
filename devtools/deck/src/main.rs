//! carbonian-deck: Carbonian's Stream Deck. Each key shows a label in the palette's colours and runs a program
//! when pressed (deck.conf(5)); a palette change recolours the keys, an edit of deck.conf redraws them, the deck
//! dims after a while without a press (the press that wakes it runs nothing). It drives the device through
//! /dev/hidraw, nothing else: started by udev when a Stream Deck is plugged in (carbonian-deck.service, a user
//! unit), it exits when the deck is unplugged.
//!
//! `carbonian-deck --list` names the Stream Decks it sees.

mod conf;
mod device;
mod draw;
mod sys;

use std::process::{Child, Command, Stdio, exit};
use std::thread::sleep;
use std::time::{Duration, Instant};

use conf::{Conf, Palette};
use device::Deck;
use draw::Fonts;
use sys::Ready;

const HELP: &str = "usage: carbonian-deck [--list | --help | --version]
Draws the keys of the Stream Deck plugged in (deck.conf: /etc/carbonian, then ~/.config/carbonian) in the
palette's colours and runs each key's program when it is pressed. Exits when the deck is unplugged.
  --list     the Stream Decks this machine has, and their /dev/hidraw node
  --preview DIR  each key of an XL as DIR/key-N.jpg (upright), without a deck";

/// What is drawn: the configuration, its palette and fonts.
#[derive(Debug)]
struct Look {
    conf: Conf,
    palette: Palette,
    fonts: Fonts,
}

impl Look {
    fn load(previous: Option<Look>) -> Result<Look, String> {
        let (conf, problems) = conf::load();
        for p in problems {
            eprintln!("carbonian-deck: {p}");
        }
        let fonts = match previous {
            Some(p) if p.conf.font == conf.font && p.conf.symbols == conf.symbols => p.fonts,
            _ => Fonts::load(&conf.font, &conf.symbols)?,
        };
        Ok(Look {
            conf,
            palette: Palette::load(),
            fonts,
        })
    }

    fn image(&self, deck: &Deck, slot: usize, pressed: bool) -> Vec<u8> {
        draw::key(
            &self.fonts,
            &self.palette,
            deck.model.px,
            self.conf.font_size,
            self.conf.keys.get(&(slot + 1)).map(conf::Key::shown).as_ref(),
            pressed,
        )
    }
}

fn draw_all(deck: &mut Deck, look: &Look) -> std::io::Result<()> {
    for slot in 0..deck.model.keys {
        let jpeg = look.image(deck, slot, false);
        deck.set_image(slot, &jpeg)?;
    }
    Ok(())
}

/// Every key of an XL as DIR/key-N.jpg, upright: to see a layout without the deck.
fn preview(dir: &str) {
    let look = Look::load(None).unwrap_or_else(|e| {
        eprintln!("carbonian-deck: {e}");
        exit(1);
    });
    let m = device::MODELS[1];
    for slot in 0..m.keys {
        let jpeg = draw::key_upright(
            &look.fonts,
            &look.palette,
            m.px,
            look.conf.font_size,
            look.conf.keys.get(&(slot + 1)),
            false,
        );
        let path = format!("{dir}/key-{:02}.jpg", slot + 1);
        if let Err(e) = std::fs::write(&path, jpeg) {
            eprintln!("carbonian-deck: {path}: {e}");
            exit(1);
        }
    }
}

/// Runs a key's program through sh, detached from the deck's input and output; kept to be reaped.
fn run(program: &str, children: &mut Vec<Child>) {
    if program.is_empty() {
        return;
    }
    match Command::new("sh")
        .args(["-c", program])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .spawn()
    {
        Ok(child) => children.push(child),
        Err(e) => eprintln!("carbonian-deck: {program}: {e}"),
    }
}

/// The deck opens a moment after udev starts the unit (the node's permissions come last): a few tries.
/// At login it may be started with none plugged in: that is an exit 0.
fn open() -> Deck {
    let mut last = None;
    for _ in 0..20 {
        match Deck::open_first() {
            Ok(d) => return d,
            Err(e) => last = Some(e),
        }
        sleep(Duration::from_millis(250));
    }
    // none plugged in (the unit also starts with the session): nothing to do, and nothing for systemd to retry
    if device::find().is_empty() {
        eprintln!("carbonian-deck: no Stream Deck plugged in");
        exit(0);
    }
    eprintln!(
        "carbonian-deck: {}",
        last.map_or_else(|| "no Stream Deck".to_string(), |e| e.to_string())
    );
    exit(1);
}

fn fail(what: &str, e: &std::io::Error) -> ! {
    // the deck went away mid-write or mid-read: unplugged, the usual way out
    eprintln!("carbonian-deck: {what}: {e}");
    exit(0);
}

/// The keys held, and whether the deck is dimmed.
#[derive(Debug)]
struct State {
    held: Vec<bool>,
    /// A key whose press woke the deck: its release redraws nothing (it was never drawn pressed).
    swallow: Vec<bool>,
    last_press: Instant,
    dimmed: bool,
    /// The programs the keys started, until they exit (reaped once a second).
    children: Vec<Child>,
}

/// One input report: a key going down is drawn pressed and runs its program, going up is drawn again.
fn input(deck: &mut Deck, look: &Look, keys: &[bool], st: &mut State) {
    for (slot, &down) in keys.iter().enumerate() {
        if down == st.held[slot] {
            continue;
        }
        st.held[slot] = down;
        if down {
            st.last_press = Instant::now();
            if st.dimmed {
                // the press that wakes the deck runs nothing
                st.dimmed = false;
                st.swallow[slot] = true;
                if let Err(e) = deck.set_brightness(look.conf.brightness) {
                    fail("brightness", &e);
                }
                continue;
            }
            let jpeg = look.image(deck, slot, true);
            if let Err(e) = deck.set_image(slot, &jpeg) {
                fail("drawing", &e);
            }
            if let Some(k) = look.conf.keys.get(&(slot + 1)) {
                run(&k.program, &mut st.children);
            }
        } else if st.swallow[slot] {
            st.swallow[slot] = false;
        } else {
            let jpeg = look.image(deck, slot, false);
            if let Err(e) = deck.set_image(slot, &jpeg) {
                fail("drawing", &e);
            }
        }
    }
}

/// The command line: false when an option did all there was to do.
fn arguments() -> bool {
    match std::env::args().nth(1).as_deref() {
        None => {}
        Some("--list") => {
            for (node, m) in device::find() {
                println!(
                    "{}\t{} ({} keys, {} x {}, {}px)",
                    node.display(),
                    m.name,
                    m.keys,
                    m.cols,
                    m.keys / m.cols,
                    m.px
                );
            }
            return false;
        }
        Some("--preview") => {
            let dir = std::env::args().nth(2).unwrap_or_else(|| ".".into());
            preview(&dir);
            return false;
        }
        Some("--version") => {
            println!("carbonian-deck {}", env!("CARGO_PKG_VERSION"));
            return false;
        }
        Some("-h" | "--help") => {
            println!("{HELP}");
            return false;
        }
        Some(other) => {
            eprintln!("carbonian-deck: unknown argument {other}\n{HELP}");
            exit(2);
        }
    }
    true
}

fn main() {
    if !arguments() {
        return;
    }
    let mut look = Look::load(None).unwrap_or_else(|e| {
        eprintln!("carbonian-deck: {e}");
        exit(1);
    });
    let mut deck = open();
    eprintln!(
        "carbonian-deck: {} on {}",
        deck.model.name,
        deck.node.display()
    );
    if let Err(e) = deck
        .reset()
        .and_then(|()| deck.set_brightness(look.conf.brightness))
    {
        fail("setting up", &e);
    }
    if let Err(e) = draw_all(&mut deck, &look) {
        fail("drawing", &e);
    }

    let mut state = State {
        held: vec![false; deck.model.keys],
        swallow: vec![false; deck.model.keys],
        last_press: Instant::now(),
        dimmed: false,
        children: Vec::new(),
    };
    let mut stamp = conf::stamp();
    let lit_now = |look: &Look, n: usize| look.conf.keys.get(&(n + 1)).is_some_and(conf::Key::lit);
    let mut lit: Vec<bool> = (0..deck.model.keys).map(|n| lit_now(&look, n)).collect();
    loop {
        match sys::wait(deck.fd(), 1000) {
            Err(e) => fail("waiting", &e),
            Ok(Ready::Gone) => fail("waiting", &std::io::Error::other("unplugged")),
            Ok(Ready::Input) => match deck.read_keys() {
                Ok(Some(keys)) => input(&mut deck, &look, &keys, &mut state),
                Ok(None) => {}
                Err(e) => fail("reading", &e),
            },
            Ok(Ready::Timeout) => {
                state
                    .children
                    .retain_mut(|c| matches!(c.try_wait(), Ok(None)));
                let now = conf::stamp();
                if now != stamp {
                    stamp = now;
                    match Look::load(Some(look)) {
                        Ok(l) => look = l,
                        Err(e) => {
                            eprintln!("carbonian-deck: {e}");
                            exit(1);
                        }
                    }
                    let brightness = if state.dimmed {
                        look.conf.idle_brightness
                    } else {
                        look.conf.brightness
                    };
                    if let Err(e) = deck
                        .set_brightness(brightness)
                        .and_then(|()| draw_all(&mut deck, &look))
                    {
                        fail("redrawing", &e);
                    }
                }
                // a key whose on file came or went: drawn again
                for (n, was) in lit.iter_mut().enumerate() {
                    let now = lit_now(&look, n);
                    if now != *was {
                        *was = now;
                        let jpeg = look.image(&deck, n, false);
                        if let Err(e) = deck.set_image(n, &jpeg) {
                            fail("redrawing", &e);
                        }
                    }
                }
                let idle = look.conf.idle;
                if !state.dimmed && !idle.is_zero() && state.last_press.elapsed() >= idle {
                    state.dimmed = true;
                    if let Err(e) = deck.set_brightness(look.conf.idle_brightness) {
                        fail("dimming", &e);
                    }
                }
            }
        }
    }
}
