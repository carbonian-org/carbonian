# carbonian-strudel

Live coding patterns in the terminal: a Rust program that reads Strudel-style code (`s("bd sd").fast(2)`), plays
it as MIDI through the ALSA sequencer and has a small editor on the terminal. It makes no sound of its own: the
sound comes from what listens on its ports (ObsDrums, ObsSynth4D, ObsSynthCT1, any synth).

Source: `devtools/strudel`. Licence: AGPL-3.0-or-later (the Strudel source was read while writing it, and its
dictionaries of scales, chords and voicings are used as data; tonal's are MIT).

## Use

    carbonian-strudel [--to PORT] [--drums PORT] [FILE]     the editor
    carbonian-strudel play 'PROGRAM' [--to PORT] [--drums PORT] [--secs N]
    carbonian-strudel query 'PROGRAM' BEGIN END              the events between two cycles (what the tests compare)

Editor keys (all of them in `man carbonian-strudel`): `^E` or Ctrl+Enter runs, `^G` or Ctrl+. stops and goes, `^S` saves, `^Q` quits, `^Z`
undoes. Moving: Ctrl+arrows by word, Ctrl+Home/End, Home twice. Selecting: Shift with any movement, `^A`, `^C` `^X` `^V` (the screen's
clipboard through wl-copy when there is one; a paste through the terminal goes in as it is). Editing: Ctrl+Backspace deletes a word, `^K` cuts
the rest of the line, `^D` duplicates it, Alt+Up/Down move it, Ctrl+/ comments. `^P` shows a piano roll of the next cycles under the editor and `^O` a scope of the sound that comes out (a program with `.pianoroll()` or `.scope()` opens them
when it runs). The words that are sounding light up. Notes go out of the port
`out`, the percussion channel (10) out of the port `drums`; `--to` and `--drums` subscribe them to a MIDI client by part of its name (or
`client:port`).

## The language

The full reference is `man carbonian-strudel-language` (sources in `devtools/strudel/man`; not packaged yet: `sudo install -m644` them
to `/usr/local/share/man`).

The code looks like Strudel's JavaScript and is read here (no JavaScript engine): mini notation in strings, method
chains, `const`, arrow functions, `$:` blocks (`_$:` muted), `setcps`/`setcpm`. Patterns: `s`, `n`, `note`, `stack`,
`cat`, `seq`, `arrange`, `fast`, `slow`, `early`, `late`, `rev`, `every`, `off`, `layer`, `mask`, `struct`, `euclid`,
`ply`, `echo`, `jux`, `add`/`sub`/`mul` (with `.out`, `.mix`), `scale`, `scaleTranspose`, `transpose`, `chord`,
`voicing` (Strudel's dictionaries), signals (`sine`, `saw`, `tri`, `square`, `perlin`, `rand`) with `segment` and
`range`, the random family (`?`, `|`, `degradeBy`, `sometimes`), and every control name Strudel has.

Two things of ours:

    use("lead", "obssynthct1", "Harmonic Scan Lead")    starts the instrument with that preset if it is not running
    pattern.to("lead")                                  sends a pattern to it

Each instrument starts in a tmux window of its own, named `nickname:Instrument` (`keys:ObsSynth4D`), so the shell docks
it there and not in the editor's pane. Plugins can also play inside the program: `clap("keys", "obssynth4d", "Warm Strings")` loads a CLAP plugin (the Obs instruments are
ones) into it and plays its sound through ALSA, with the notes placed by their exact time; `.to("keys")` sends to it, the pattern's `cutoff`,
`resonance`, `pan` and `delay` become the plugin's parameters, and changing the preset in the line changes the one that is playing. `use`
keeps working for an instrument that is a program of its own. Plugins are looked for in `$CARBONIAN_CLAP_DIR`, `~/.clap`, `/usr/lib/clap`.

For **ObsSynthCT1**, `cutoff` (Hz), `resonance`, `distort`, `delay`, `delayfeedback`, `delaytime`, `room`, `roomsize`, `gain`, `fmi` (the master's index) and, for all five operators, `attack`, `decay`, `sustain`, `release`, `detune` (cents), `pos` and `s("sine"|"sawtooth"|"square"|"triangle")`; `preset("Glass Organ")` picks a preset. Its parameters are in real units, so a value goes in as it is (`cutoff(800)` is 800 Hz).
For **ObsDrums**, the controls of a hit go to the pad that plays its key (`s("bd")` is the kick, `s("sd")` the snare...): `gain`, `pan`, `decay`, `speed` (the tune), `fmh` and `fmi` (the model's two knobs), `pos` (the grain or sample position), `engine("circuit"|"fm"|"va"|"sample"|"grain")`; the master takes `delay`, `delayfeedback`, `delaytime`, `room`, `roomsize`, `distort`. For **Surge XT** (any `.clap` with surge in its name), scene A's oscillator 1 and filter 1: `cutoff`, `resonance`, `lpenv`, `pan`, `gain`, the two envelopes, `detune`, `shape`, and by name `s("sine")` and `ftype("lp24")` (the host asks the plugin for its names); the filter did not take effect in the tests, the rest did.

The synths keep their own parameter names and ranges; the conversion from the program's words is data in `src/maps.rs`, one table per instrument.
For **ObsSynth One** (one oscillator, five engines) the table covers `engine("std"|"wt"|"fm"|"grain"|"smp")`, `s("sine"|"sawtooth"|"square"|"triangle"|"pulse"|"noise")`,
`pos` (0..1: the engine's main axis: the wavetable's frame, the grains' read point, the sample's start, the FM index), `loop` (the sample engine), `fmi`, `fmh`, `gsize`, `gdensity`, `gspray`, `cutoff`, `resonance`, `hcutoff`, `attack`/`decay`/`sustain`/`release`,
`lpattack`... `lprelease`, `lpenv`, `distort`, `delay`, `delayfeedback`, `delaytime`. `pos`, `engine`, `gsize`, `gdensity` and `gspray` are ours (Strudel has no control for them):

A name a number cannot say goes to the plugin as a **SysEx** event, at the time of the note (the protocol is `docs/ONE_SYSEX.md` of the synth
repository): `s("vcsl-cowbell")` (a word that is not a wave names a recording; with or without `.wav`), `preset("Pluck")` or `preset(3)` (the
preset changes at that note), and `engine("smp")`, `ftype("hp")` (numbers, converted). The plugin lists the recordings when it opens, and a name
it does not know is ignored.

    clap("one", "obssynthone", "Morph Pad")
    note("c3 e3 g3 c4").engine("wt").pos(sine.range(0, 1).slow(4)).cutoff(3000).to("one")

Changing the preset in the `use` line and running again replaces that instrument (the new one comes up, then the old
one goes). `ccn(74).ccv(sine.segment(32))` sends controller changes (only when the 7-bit value changes).

## How much of Strudel's language this is

Every method of Strudel's `Pattern` and every function that makes a pattern is here: `devtools/strudel/tests/coverage.py` asks the
parser for each name the JavaScript engine has (265 methods, 57 functions; the JavaScript API a text program never calls is left
out) and finds all of them. What is checked is not the name only: `devtools/strudel/diff.sh` runs the programs of `tests/exprs.txt`
through this crate and through Strudel's own engine and compares the events, and `diff-steps.sh` compares the step count of each
one (the "tactus" the stepwise functions `take`, `pace`, `polymeter`, `stepcat`... work on).

Programs are read by this crate, not run as JavaScript, so what a function is given has to be something the language can say: numbers,
strings (mini notation), patterns, lists, and functions of one or two parameters (`x => x.rev()`, `(x, i) => ...`) with arithmetic,
`%`, comparisons, `&&`, `||`, `!`, `list[i]` and the methods of events (`h.value`, `h.whole.begin.cyclePos()`), lists (`length`,
`reverse`, `slice`, `map`, `filter`) and times. That is enough for `filter`, `filterWhen`, `arpWith`. Where Strudel's engine differs
from this, it is written here: `timeline` runs as in a query (each id starts where its own event does; there is no scheduler memory
between cycles), `collect` makes a list of the values of events that share a span (Strudel's are the events themselves), the
distortion shapes (`soft`, `hard`...) keep their arguments as the text `amount:1:name` (Strudel's is an array), `mouseX` and
`mouseY` are 0.5 (no mouse in a terminal), and `modulate` is taken in and ignored (it is the browser's audio modulation).

## What is not here

The sounds of Strudel itself (samples, its synths, effects: they are stored in the events, a MIDI synth does not get
them), Tone.js and Csound (the objects are accepted and ignored), `chop`/`loopAt` (accepted, no effect), the visualisations other than the piano roll and the scope.

## Tests

`cargo test -p carbonian-strudel` (unit tests) and `STRUDEL_JS=DIR sh devtools/strudel/diff.sh`: every program of
`tests/exprs.txt` through this program and through the JavaScript engine of a Strudel checkout (DIR holds
`node_modules` with `@strudel/*` linked to the checkout's packages), over three cycles; the events must be the same.
97 programs agree. A panic (all sound off, all notes off, sustain up, on every channel and port) goes out when it
stops and when the program ends: the notes still waiting in the sequencer's queue for their note-off are lost when
the process ends, and a synth keeps the voice.
