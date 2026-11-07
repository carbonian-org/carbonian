//! What a program's controls do to each instrument: the conversion layer between Strudel's words (`cutoff(800)`,
//! `attack(.2)`, `s("sawtooth")`) and a synth's own parameters (names and ranges as its panel has them). The synths
//! keep their conventions (ObsSynth4D's `OSC1_CUTOFF`, One's `OSC_CUTOFF`); every difference lives here, as data.
//! `pos`, `engine`, `gsize`, `gdensity` and `gspray` are ours (Strudel has no control for a wavetable's position).

use crate::value::Value;

/// How a control's value becomes a parameter's 0..1.
#[derive(Clone, Copy, Debug)]
enum Scale {
    Lin(f64, f64),
    Log(f64, f64),
    /// a choice by index 0..=max
    Steps(f64),
    /// a frequency in Hz as semitones from 440 Hz, `lo` to `hi` over 0..1 (Surge's filter cutoff: -60 to 70)
    Semitones(f64, f64),
    /// the value as it is: the parameter takes it in its own units
    Real,
    /// the value is the parameter's norm raised to this power (Surge's volume: an amplitude is norm cubed)
    Root(f64),
    /// a time in seconds as 2 to the power from `lo` to `hi` over 0..1, and 0 below the shortest (Surge's envelopes: -8 to 5)
    LogTime(f64, f64),
}

/// What a control does to a plugin.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// A parameter's value, 0..1.
    Param(String, f64),
    /// A word for a parameter (a recording's name): the plugin reads it (SysEx).
    Word(String, String),
    /// A value in the parameter's own units (seconds, Hz), for the plugins whose parameters are not 0..1: it is kept inside the
    /// parameter's range.
    Real(String, f64),
}

struct Row {
    control: &'static str,
    /// the parameters it sets; a `*` stands for the oscillators 1 to 4
    params: &'static [&'static str],
    scale: Scale,
    /// words that stand for a number (`engine("wt")`)
    words: &'static [(&'static str, f64)],
    /// a word that is not one of `words` goes to this parameter as it is (`s("vcsl-cowbell")`: the sample engine's recording)
    word_param: Option<&'static str>,
}

const fn row(control: &'static str, params: &'static [&'static str], scale: Scale) -> Row {
    Row { control, params, scale, words: &[], word_param: None }
}

const WAVES: &[(&str, f64)] = &[("sine", 0.0), ("sawtooth", 1.0), ("saw", 1.0), ("square", 2.0), ("triangle", 3.0), ("tri", 3.0), ("pulse", 4.0), ("noise", 5.0), ("white", 5.0)];
const FILTERS: &[(&str, f64)] = &[("lp", 0.0), ("lowpass", 0.0), ("12db", 0.0), ("hp", 1.0), ("highpass", 1.0), ("bp", 2.0), ("bandpass", 2.0), ("notch", 3.0)];
const ENGINES: &[(&str, f64)] = &[("std", 0.0), ("wt", 1.0), ("wavetable", 1.0), ("fm", 2.0), ("gr", 3.0), ("grain", 3.0), ("granular", 3.0), ("smp", 4.0), ("sample", 4.0)];

/// ObsSynth4D: the four oscillators together (a program's `cutoff` is the voice's), the master delay.
const SYNTH4D: &[Row] = &[
    row("cutoff", &["OSC*_CUTOFF"], Scale::Log(20.0, 20_000.0)),
    row("resonance", &["OSC*_RESO"], Scale::Lin(0.0, 20.0)),
    row("pan", &["OSC*_PAN"], Scale::Lin(0.0, 1.0)),
    row("delay", &["DLY_MIX"], Scale::Lin(0.0, 1.0)),
    row("delayfeedback", &["DLY_FB"], Scale::Lin(0.0, 1.0)),
    Row { control: "preset", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("PROGRAM") },
];

/// Surge XT (a third party's plugin): scene A, its first oscillator and first filter; the parameters are 0..1 with
/// the plugin's own scaling, which the texts it gives for them show (`carbonian-strudel clap PLUGIN` lists them).
const SURGE: &[Row] = &[
    row("cutoff", &["A Filter 1 Cutoff"], Scale::Semitones(-60.0, 70.0)),
    row("resonance", &["A Filter 1 Resonance"], Scale::Lin(0.0, 1.0)),
    row("lpenv", &["A Filter 1 FEG Mod Amount"], Scale::Lin(-8.0, 8.0)),
    row("pan", &["A Pan"], Scale::Lin(0.0, 1.0)),
    row("gain", &["A Volume"], Scale::Root(3.0)),
    row("attack", &["A Amp EG Attack"], Scale::LogTime(-8.0, 5.0)),
    row("decay", &["A Amp EG Decay"], Scale::LogTime(-8.0, 5.0)),
    row("sustain", &["A Amp EG Sustain"], Scale::Lin(0.0, 1.0)),
    row("release", &["A Amp EG Release"], Scale::LogTime(-8.0, 5.0)),
    row("lpattack", &["A Filter EG Attack"], Scale::LogTime(-8.0, 5.0)),
    row("lpdecay", &["A Filter EG Decay"], Scale::LogTime(-8.0, 5.0)),
    row("lpsustain", &["A Filter EG Sustain"], Scale::Lin(0.0, 1.0)),
    row("lprelease", &["A Filter EG Release"], Scale::LogTime(-8.0, 5.0)),
    row("detune", &["A Osc 1 Pitch"], Scale::Lin(-7.0, 7.0)),
    row("shape", &["A Osc 1 Shape"], Scale::Lin(-1.0, 1.0)),
    // choices by name: the plugin says its names, the host finds the value (`ftype("lowpass 24")`, `s("sine")`)
    Row { control: "ftype", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("A Filter 1 Type") },
    Row { control: "s", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("A Osc 1 Type") },
];

/// ObsSynthCT1: five FM operators with envelopes, a matrix, and a master with the filter, drive, delay and reverb. Its parameters
/// are in real units (Hz, seconds) and the host maps 0..1 into them, so these are the same scales as for any other plugin.
/// `#` stands for the five operators.
const CT1: &[Row] = &[
    row("cutoff", &["CUTOFF"], Scale::Real),
    row("resonance", &["RESO"], Scale::Lin(0.0, 20.0)),
    row("distort", &["DRIVE"], Scale::Lin(0.0, 1.0)),
    row("delay", &["DLY_MIX"], Scale::Lin(0.0, 1.0)),
    row("delayfeedback", &["DLY_FB"], Scale::Lin(0.0, 0.95)),
    row("delaytime", &["DLY_TIME"], Scale::Real),
    row("room", &["REV_MIX"], Scale::Lin(0.0, 1.0)),
    row("roomsize", &["REV_SIZE"], Scale::Lin(0.0, 1.0)),
    row("gain", &["VOLUME"], Scale::Lin(0.0, 1.0)),
    row("fmi", &["INDEX"], Scale::Lin(0.0, 2.0)),
    row("attack", &["OP#_A"], Scale::Real),
    row("decay", &["OP#_D"], Scale::Real),
    row("sustain", &["OP#_S"], Scale::Lin(0.0, 1.0)),
    row("release", &["OP#_R"], Scale::Real),
    row("detune", &["OP#_FINE"], Scale::Lin(-100.0, 100.0)),
    row("pos", &["OP#_POS"], Scale::Lin(0.0, 1.0)),
    Row { control: "s", params: &["OP#_SHAPE"], scale: Scale::Steps(3.0), words: WAVES_4, word_param: None },
    Row { control: "preset", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("PROGRAM") },
];

/// ObsDrums: a hit's controls go to the pad its key belongs to (`{pad}`), the effects to the master.
const DRUMS: &[Row] = &[
    row("gain", &["{pad}_LEVEL"], Scale::Lin(0.0, 1.0)),
    row("pan", &["{pad}_PAN"], Scale::Lin(0.0, 1.0)),
    row("decay", &["{pad}_DECAY"], Scale::Lin(0.0, 1.0)),
    row("speed", &["{pad}_TUNE"], Scale::Lin(0.0, 2.0)),
    row("fmh", &["{pad}_A"], Scale::Lin(0.0, 1.0)),
    row("fmi", &["{pad}_B"], Scale::Lin(0.0, 1.0)),
    row("pos", &["{pad}_GRAIN_POS"], Scale::Lin(0.0, 1.0)),
    Row { control: "engine", params: &["{pad}_ENGINE"], scale: Scale::Steps(4.0), words: DRUM_ENGINES, word_param: None },
    row("delay", &["MASTER_DELAY_MIX"], Scale::Lin(0.0, 1.0)),
    row("delayfeedback", &["MASTER_DELAY_FB"], Scale::Lin(0.0, 0.95)),
    row("delaytime", &["MASTER_DELAY_TIME"], Scale::Lin(0.02, 1.0)),
    row("room", &["MASTER_REV_MIX"], Scale::Lin(0.0, 1.0)),
    row("roomsize", &["MASTER_REV_SIZE"], Scale::Lin(0.0, 1.0)),
    row("distort", &["MASTER_DRIVE"], Scale::Lin(0.0, 1.0)),
    Row { control: "preset", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("PROGRAM") },
];

/// The pad of ObsDrums that plays a General MIDI key (its default map: the free pads are tambourine, bongos and claves).
fn drum_pad(key: i16) -> Option<&'static str> {
    Some(match key {
        36 => "KICK",
        38 => "SNARE",
        39 => "CLAP",
        37 => "RIM",
        41 => "LOW_TOM",
        45 => "MID_TOM",
        50 => "HI_TOM",
        42 => "CL_HAT",
        46 => "OP_HAT",
        49 => "CRASH",
        51 => "RIDE",
        56 => "PERC",
        54 => "USER_1",
        60 => "USER_2",
        63 => "USER_3",
        75 => "USER_4",
        _ => return None,
    })
}

const WAVES_4: &[(&str, f64)] = &[("sine", 0.0), ("sawtooth", 1.0), ("saw", 1.0), ("square", 2.0), ("triangle", 3.0), ("tri", 3.0)];
const DRUM_ENGINES: &[(&str, f64)] = &[("circuit", 0.0), ("fm", 1.0), ("va", 2.0), ("sample", 3.0), ("smp", 3.0), ("grain", 4.0), ("gr", 4.0)];

/// ObsSynth One: one oscillator, four engines.
const ONE: &[Row] = &[
    Row { control: "engine", params: &["OSC_PART_TYPE"], scale: Scale::Steps(4.0), words: ENGINES, word_param: None },
    Row { control: "s", params: &["OSC_WAVE"], scale: Scale::Steps(5.0), words: WAVES, word_param: Some("OSC_SMP_SAMPLE") },
    // the engine's main axis: the wavetable's frame, the grains' read point, the sample's start (one parameter), and the FM
    // index (0..20 over the same 0..1): `pos` is the big knob of whichever engine is playing
    // ours: the preset by name or number (from 1), at the time of the note
    Row { control: "preset", params: &[], scale: Scale::Lin(0.0, 1.0), words: &[], word_param: Some("PROGRAM") },
    Row { control: "ftype", params: &["OSC_FILT_TYPE"], scale: Scale::Steps(3.0), words: FILTERS, word_param: None },
    row("pos", &["OSC_WT_MORPH", "OSC_FM_MOD_INDEX"], Scale::Lin(0.0, 1.0)),
    row("fmi", &["OSC_FM_MOD_INDEX"], Scale::Lin(0.0, 20.0)),
    row("fmh", &["OSC_FM_MOD_RATIO"], Scale::Log(0.1, 16.0)),
    row("gsize", &["OSC_GR_SIZE"], Scale::Log(0.01, 0.5)),
    row("gdensity", &["OSC_GR_DENSITY"], Scale::Log(1.0, 100.0)),
    row("gspray", &["OSC_GR_SPRAY"], Scale::Lin(0.0, 1.0)),
    row("loop", &["OSC_SMP_LOOP"], Scale::Lin(0.0, 1.0)),
    row("detune", &["OSC_FINE_TUNE"], Scale::Lin(-1.0, 1.0)),
    row("pan", &["OSC_PAN"], Scale::Lin(0.0, 1.0)),
    row("cutoff", &["OSC_CUTOFF"], Scale::Log(20.0, 20_000.0)),
    row("resonance", &["OSC_RESO"], Scale::Lin(0.0, 20.0)),
    row("hcutoff", &["OSC_HPF"], Scale::Log(20.0, 2000.0)),
    row("attack", &["OSC_AMP_ATK"], Scale::Log(0.001, 2.0)),
    row("decay", &["OSC_AMP_DEC"], Scale::Log(0.001, 2.0)),
    row("sustain", &["OSC_AMP_SUS"], Scale::Lin(0.0, 1.0)),
    row("release", &["OSC_AMP_REL"], Scale::Log(0.01, 5.0)),
    row("lpattack", &["OSC_FILT_ATK"], Scale::Log(0.001, 2.0)),
    row("lpdecay", &["OSC_FILT_DEC"], Scale::Log(0.001, 2.0)),
    row("lpsustain", &["OSC_FILT_SUS"], Scale::Lin(0.0, 1.0)),
    row("lprelease", &["OSC_FILT_REL"], Scale::Log(0.01, 5.0)),
    row("lpenv", &["OSC_FILT_ENV_AMT"], Scale::Lin(-4.0, 4.0)),
    row("distort", &["GLB_TUBE_MIX"], Scale::Lin(0.0, 1.0)),
    row("delay", &["GLB_DLY_MIX"], Scale::Lin(0.0, 1.0)),
    row("delayfeedback", &["GLB_DLY_FB"], Scale::Lin(0.0, 0.95)),
    row("delaytime", &["GLB_DLY_L", "GLB_DLY_R"], Scale::Log(0.01, 2.0)),
];

fn norm(scale: Scale, x: f64) -> f64 {
    let n = match scale {
        Scale::Lin(lo, hi) => (x - lo) / (hi - lo),
        Scale::Log(lo, hi) => (x.max(lo) / lo).ln() / (hi / lo).ln(),
        Scale::Steps(max) => x / max,
        Scale::Real => x,
        Scale::Semitones(lo, hi) => (12.0 * (x.max(1.0) / 440.0).log2() - lo) / (hi - lo),
        Scale::Root(k) => x.max(0.0).powf(1.0 / k),
        Scale::LogTime(lo, hi) => {
            if x <= 0.0 { 0.0 } else { (x.log2() - lo) / (hi - lo) }
        }
    };
    n.clamp(0.0, 1.0)
}

/// What a program's control does to a plugin. Only what is known of the plugin: the others' controls are kept in the event
/// and no more.
#[must_use]
pub fn control_params(kind: &str, control: &str, value: &Value, key: Option<i16>) -> Vec<Action> {
    let table = if kind.contains("obssynthone") {
        ONE
    } else if kind.contains("obssynth4d") {
        SYNTH4D
    } else if kind.contains("surge") {
        SURGE
    } else if kind.contains("obssynthct1") {
        CT1
    } else if kind.contains("obsdrums") {
        DRUMS
    } else {
        return Vec::new();
    };
    // ObsSynth One's modulation: `mod1("lfo1:pos:0.4")` is a route (a source, a destination, an amount from -1 to 1) and
    // `lfo1("2:tri")` an LFO (its rate in Hz and its shape); a number alone is the amount, or the rate
    if std::ptr::eq(table, ONE)
        && let Some(n) = control.strip_prefix("mod").or_else(|| control.strip_prefix("lfo")).and_then(|d| d.parse::<usize>().ok())
        && (1..=4).contains(&n)
    {
        let text = match value {
            Value::Str(s) => s.to_string(),
            other => other.as_f64().map(|x| format!("{x}")).unwrap_or_default(),
        };
        let parts: Vec<&str> = text.split(':').collect();
        let (p, num) = (control.starts_with("mod"), |s: &str| s.parse::<f64>().ok());
        let mut out = Vec::new();
        if p {
            if let [amount] = parts.as_slice() && let Some(a) = num(amount) {
                out.push(Action::Param(format!("MOD{n}_AMT"), f64::midpoint(a, 1.0).clamp(0.0, 1.0)));
            } else if let [src, dst, rest @ ..] = parts.as_slice() {
                out.push(Action::Word(format!("MOD{n}_SRC"), (*src).to_owned()));
                out.push(Action::Word(format!("MOD{n}_DST"), (*dst).to_owned()));
                if let Some(a) = rest.first().and_then(|a| num(a)) {
                    out.push(Action::Param(format!("MOD{n}_AMT"), f64::midpoint(a, 1.0).clamp(0.0, 1.0)));
                }
            }
        } else if n <= 2 {
            if let Some(rate) = parts.first().and_then(|r| num(r)) {
                out.push(Action::Param(format!("LFO{n}_RATE"), norm(Scale::Log(0.01, 20.0), rate)));
            }
            if let Some(wave) = parts.get(1) {
                out.push(Action::Word(format!("LFO{n}_WAVE"), (*wave).to_owned()));
            }
        }
        return out;
    }
    let Some(row) = table.iter().find(|r| r.control == control) else { return Vec::new() };
    // a control that is only a word for the plugin (`preset("Pluck")`, `preset(3)`)
    if row.params.is_empty() {
        let text = match value {
            Value::Str(s) => s.to_string(),
            v => v.as_f64().map(|n| format!("{n}")).unwrap_or_default(),
        };
        return row.word_param.map(|p| Action::Word(p.to_owned(), text)).into_iter().collect();
    }
    let x = match value {
        Value::Str(s) => {
            let w = s.to_lowercase();
            match row.words.iter().find(|(n, _)| *n == w) {
                Some(&(_, i)) => i,
                None => match (s.parse::<f64>(), row.word_param) {
                    (Ok(n), _) if row.words.is_empty() => n,
                    (_, Some(param)) => return vec![Action::Word(param.to_owned(), s.to_string())],
                    _ => return Vec::new(),
                },
            }
        }
        v => match v.as_f64() {
            Some(n) => n,
            None => return Vec::new(),
        },
    };
    let n = norm(row.scale, x);
    let pad = key.and_then(drum_pad);
    row.params
        .iter()
        .flat_map(|p| -> Vec<String> {
            if p.contains("{pad}") {
                return pad.map(|pd| p.replace("{pad}", pd)).into_iter().collect();
            }
            match (p.split_once('*'), p.split_once('#')) {
                (Some((a, b)), _) => (1..=4).map(|i| format!("{a}{i}{b}")).collect(),
                (_, Some((a, b))) => (1..=5).map(|i| format!("{a}{i}{b}")).collect(),
                _ => vec![(*p).to_owned()],
            }
        })
        .map(|p| if matches!(row.scale, Scale::Real) { Action::Real(p, x) } else { Action::Param(p, n) })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn num(x: f64) -> Value {
        Value::Num(x)
    }
    fn param(name: &str, n: f64) -> Action {
        Action::Param(name.to_owned(), n)
    }
    fn first_norm(a: &[Action]) -> f64 {
        match &a[0] {
            Action::Param(_, n) => *n,
            Action::Word(..) | Action::Real(..) => f64::NAN,
        }
    }

    #[test]
    fn a_cutoff_in_hz_is_on_the_log_scale() {
        let p = control_params("obssynth4d", "cutoff", &num(10_000.0), None);
        assert_eq!(p.len(), 4);
        assert!((first_norm(&p) - 0.8997).abs() < 0.001, "10 kHz is the panel's default, 0.8997");
        assert!(first_norm(&control_params("obssynth4d", "cutoff", &num(5.0), None)) >= 0.0);
        assert!(control_params("obsdrums", "cutoff", &num(800.0), None).is_empty());
    }

    #[test]
    fn one_takes_words_for_its_choices() {
        assert_eq!(control_params("obssynthone", "engine", &Value::Str("wt".into()), None), vec![param("OSC_PART_TYPE", 0.25)]);
        assert_eq!(first_norm(&control_params("obssynthone", "engine", &Value::Str("grain".into()), None)), 0.75);
        assert_eq!(first_norm(&control_params("obssynthone", "engine", &Value::Str("smp".into()), None)), 1.0);
        assert_eq!(first_norm(&control_params("obssynthone", "s", &Value::Str("sawtooth".into()), None)), 0.2);
        assert_eq!(first_norm(&control_params("obssynthone", "ftype", &Value::Str("hp".into()), None)), 1.0 / 3.0);
    }

    #[test]
    fn a_word_that_is_not_a_wave_names_a_recording() {
        assert_eq!(control_params("obssynthone", "s", &Value::Str("vcsl-cowbell".into()), None), vec![Action::Word("OSC_SMP_SAMPLE".to_owned(), "vcsl-cowbell".to_owned())]);
        assert_eq!(control_params("obssynthone", "preset", &Value::Str("Pluck".into()), None), vec![Action::Word("PROGRAM".to_owned(), "Pluck".to_owned())]);
        assert_eq!(control_params("obssynthone", "preset", &num(3.0), None), vec![Action::Word("PROGRAM".to_owned(), "3".to_owned())]);
    }

    #[test]
    fn surge_scalings_follow_the_plugins_own_texts() {
        // its texts: cutoff 0.5 is 587.33 Hz, an envelope time at 0.5 is 353.6 ms, volume 0.75 is -7.47 dB (0.4219 of the amplitude)
        assert!((first_norm(&control_params("surge xt.clap", "cutoff", &num(587.33), None)) - 0.5).abs() < 0.001);
        assert!((first_norm(&control_params("surge xt.clap", "attack", &num(0.3536), None)) - 0.5).abs() < 0.001);
        assert!((first_norm(&control_params("surge xt.clap", "gain", &num(0.4219), None)) - 0.75).abs() < 0.001);
        assert_eq!(first_norm(&control_params("surge xt.clap", "release", &num(0.0), None)), 0.0);
        assert!(control_params("surge xt.clap", "room", &num(0.3), None).is_empty());
    }

    #[test]
    fn a_drum_hit_sets_its_own_pad() {
        // key 36 is the kick, 38 the snare; the effects are the master's
        assert_eq!(control_params("obsdrums", "decay", &num(0.7), Some(36)), vec![param("KICK_DECAY", 0.7)]);
        assert_eq!(control_params("obsdrums", "decay", &num(0.7), Some(38)), vec![param("SNARE_DECAY", 0.7)]);
        assert!(control_params("obsdrums", "decay", &num(0.7), Some(99)).is_empty(), "a key no pad plays");
        assert_eq!(control_params("obsdrums", "room", &num(0.3), Some(99)), vec![param("MASTER_REV_MIX", 0.3)]);
        assert_eq!(control_params("obsdrums", "engine", &Value::Str("fm".into()), Some(42)), vec![param("CL_HAT_ENGINE", 0.25)]);
    }

    #[test]
    fn ct1_sets_all_five_operators() {
        let p = control_params("obssynthct1", "attack", &num(0.01), None);
        assert_eq!(p.iter().map(|x| match x { Action::Param(n, _) => n.as_str(), Action::Word(n, _) | Action::Real(n, _) => n.as_str() }).collect::<Vec<_>>(), ["OP1_A", "OP2_A", "OP3_A", "OP4_A", "OP5_A"]);
        assert_eq!(control_params("obssynthct1", "cutoff", &num(300.0), None), vec![Action::Real("CUTOFF".to_owned(), 300.0)]);
        assert_eq!(first_norm(&control_params("obssynthct1", "s", &Value::Str("square".into()), None)), 2.0 / 3.0);
    }

    #[test]
    fn one_routes_and_lfos() {
        let words = |a: Vec<Action>| a.into_iter().map(|x| match x { Action::Word(n, w) => format!("{n}={w}"), Action::Param(n, v) => format!("{n}~{v:.2}"), Action::Real(n, v) => format!("{n}#{v}") }).collect::<Vec<_>>();
        assert_eq!(words(control_params("obssynthone", "mod2", &Value::Str("lfo1:pos:0.5".into()), None)), ["MOD2_SRC=lfo1", "MOD2_DST=pos", "MOD2_AMT~0.75"]);
        assert_eq!(words(control_params("obssynthone", "mod1", &num(-1.0), None)), ["MOD1_AMT~0.00"]);
        assert_eq!(words(control_params("obssynthone", "lfo1", &Value::Str("2:tri".into()), None)), ["LFO1_RATE~0.70", "LFO1_WAVE=tri"]);
        assert!(control_params("obssynthone", "lfo3", &num(2.0), None).is_empty());
    }

    #[test]
    fn pos_is_the_engines_main_axis() {
        assert_eq!(control_params("obssynthone", "pos", &num(0.38), None), vec![param("OSC_WT_MORPH", 0.38), param("OSC_FM_MOD_INDEX", 0.38)]);
        assert_eq!(first_norm(&control_params("obssynthone", "pos", &num(3.0), None)), 1.0, "clamped");
        assert!(control_params("obssynth4d", "pos", &num(0.5), None).is_empty(), "the 4D has four positions: not guessed");
    }

    #[test]
    fn delay_time_sets_both_sides() {
        let p = control_params("obssynthone", "delaytime", &num(0.375), None);
        assert_eq!(p.iter().map(|x| match x { Action::Param(n, _) => n.as_str(), Action::Word(n, _) | Action::Real(n, _) => n.as_str() }).collect::<Vec<_>>(), ["GLB_DLY_L", "GLB_DLY_R"]);
    }

    #[test]
    fn a_word_fits_a_sysex_event() {
        assert!(crate::clap::Ev::word("OSC_SMP_SAMPLE", "vcsl-cowbell").is_some());
        assert!(crate::clap::Ev::word("OSC_SMP_SAMPLE", &"x".repeat(60)).is_none(), "too long");
    }
}
