//! A run file read for verification, with bounds (docs/developing/verify.md, "Reading"): its size, its lines and
//! each line's length are checked before anything is parsed; every line is parsed once, every tick number is bounded,
//! the file must be complete (`ob_map::tools::map::sim::complete`), and every recorded input must be one the game
//! makes. The header's portable-run keys (`build=`, `data=`, `settings=`, `rules=`, `inputs=`;
//! docs/modding/asset-format/runs.md, "Portable runs") are read from its words with the format's own rules.
use crate::{GhostOnly, Here, Limits, Refusal};
use ob_map::tools::map::sim::complete::check_complete;
use ob_map::tools::map::sim::format::{Header, Input, Line, MATH, StateHash};

/// The header's portable-run keys (absent: an earlier release's run).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RunKeys {
    /// `build=`: the simulation build that recorded it (empty: absent).
    pub build: String,
    /// `data=`: the gameplay data's hash (0: the game's own).
    pub data: u64,
    /// `settings=`: the gameplay settings that were not native (empty: all native).
    pub settings: String,
    /// `rules=1`: recorded under a verified session's rules.
    pub rules: bool,
    /// `inputs=1`: the run says it carries its inputs.
    pub inputs: bool,
}

impl RunKeys {
    /// The keys of a header line; a key of the wrong form refuses the file (the format's CONV.6).
    pub fn of_header(line: &str) -> Result<RunKeys, String> {
        let mut k = RunKeys::default();
        for word in line.split(' ').skip(1) {
            let Some((key, v)) = word.split_once('=') else { continue };
            match key {
                "build" if is_build(v) => k.build = v.into(),
                "data" if is_hex16(v) => k.data = u64::from_str_radix(v, 16).map_err(|_| bad(key, v))?,
                "settings" if is_settings(v) => k.settings = v.into(),
                "rules" | "inputs" if v == "0" || v == "1" => {
                    *(if key == "rules" { &mut k.rules } else { &mut k.inputs }) = v == "1";
                }
                "build" | "data" | "settings" | "rules" | "inputs" => return Err(bad(key, v)),
                _ => {}
            }
        }
        Ok(k)
    }
}

fn bad(key: &str, v: &str) -> String {
    let v: String = v.chars().take(40).collect();
    format!("the header's `{key}=` is malformed (`{v}`)")
}

fn is_build(s: &str) -> bool {
    (1..=40).contains(&s.len()) && s.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'.' | b'+' | b'-'))
}

fn is_hex16(s: &str) -> bool {
    s.len() == 16 && s.bytes().all(|c| matches!(c, b'0'..=b'9' | b'a'..=b'f'))
}

fn is_settings(s: &str) -> bool {
    (1..=120).contains(&s.len()) && s.bytes().all(|c| matches!(c, b'a'..=b'z' | b'0'..=b'9' | b'+' | b'-'))
}

/// A run file read whole, within its limits.
#[derive(Clone, Debug)]
pub struct RunFile<'a> {
    /// The file's text.
    pub text: &'a str,
    pub header: Header,
    pub keys: RunKeys,
    /// The recorded inputs, one per tick from tick 0 (empty: the run carries none).
    pub inputs: Vec<Input>,
    /// The run's end word (`finish`, `quit`, `limit`, `restart`).
    pub end: String,
    /// The drive channels are in every car of every tick.
    pub drive: bool,
    /// The run carries the AI channel (`A` records).
    pub ai: bool,
}

/// The widest steering wheel range a player can set (degrees); a wheel range outside 0..this is no wheel's.
const MAX_WHEEL_RANGE: f32 = 3600.0;

/// The longest tick the game makes: the native frame clock's 3 × 1/60 s cap (`frame_clock::MAX_FRAME`).
const MAX_DT: f32 = ob_core::frame_clock::MAX_FRAME;

/// Every `ACT_*` bit of a run file.
const ACTS: u8 = 0x0F;

impl<'a> RunFile<'a> {
    /// Read `bytes` as a run: refused, in words, when it is past a limit, not text, not a complete run, or one of its
    /// inputs is not one the game makes. A ghost-only run reads (with no inputs); [`RunFile::ghost_only`] says so.
    pub fn read(bytes: &'a [u8], limits: &Limits) -> Result<RunFile<'a>, Refusal> {
        if bytes.len() > limits.max_bytes {
            return Err(Refusal::Limit(format!("{} bytes, the limit is {}", bytes.len(), limits.max_bytes)));
        }
        let text =
            std::str::from_utf8(bytes).map_err(|e| Refusal::NotARun(format!("not text (byte {})", e.valid_up_to())))?;
        if !text.starts_with("OBSIM ") {
            return Err(Refusal::NotARun("the file does not start with its header line (OBSIM)".into()));
        }
        // The bounds on the lines before any is parsed.
        let mut lines = 0usize;
        for (i, l) in text.split('\n').enumerate() {
            lines += 1;
            if lines > limits.max_lines {
                return Err(Refusal::Limit(format!("more than {} lines", limits.max_lines)));
            }
            if l.len() > limits.max_line {
                return Err(Refusal::Limit(format!(
                    "line {} is {} bytes long, the limit is {}",
                    i + 1,
                    l.len(),
                    limits.max_line
                )));
            }
        }
        let first = text.lines().next().unwrap_or("");
        let keys = RunKeys::of_header(first).map_err(Refusal::NotARun)?;
        // One pass: every line parsed, every tick bounded, the inputs collected and checked.
        let mut inputs: Vec<Input> = Vec::new();
        let mut ai = false;
        for (i, l) in text.lines().enumerate() {
            let line = match Line::parse(l) {
                Ok(Some(line)) => line,
                Ok(None) => continue,
                Err(e) => return Err(Refusal::NotARun(format!("line {}: {}", i + 1, clip(&e)))),
            };
            let tick = match &line {
                Line::Frame(f) => Some(f.tick),
                Line::Event(e) => Some(e.tick),
                Line::Ai(a) => {
                    ai = true;
                    Some(a.tick)
                }
                Line::Hash { tick, .. } => Some(*tick),
                Line::Input(input) => Some(input.tick),
                _ => None,
            };
            if let Some(t) = tick
                && t >= limits.max_ticks
            {
                return Err(Refusal::Limit(format!(
                    "line {}: tick {t}, the limit is {} ticks",
                    i + 1,
                    limits.max_ticks
                )));
            }
            if let Line::Input(input) = line {
                if input.tick != inputs.len() as u64 {
                    return Err(Refusal::NotARun(format!(
                        "line {}: the inputs of tick {} follow those of tick {}",
                        i + 1,
                        input.tick,
                        inputs.len() as i64 - 1
                    )));
                }
                check_input(&input)?;
                inputs.push(input);
            }
        }
        let info = check_complete(text).map_err(|r| Refusal::NotARun(clip(&r.to_string())))?;
        if info.header.hash_every > 1 {
            return Err(Refusal::NotARun(format!(
                "a state hash every {} ticks: the game writes it every tick or every {}",
                info.header.hash_every,
                StateHash::EVERY
            )));
        }
        if !inputs.is_empty() && (info.first_tick != 0 || inputs.len() != info.frames) {
            return Err(Refusal::NotARun(format!(
                "{} ticks of inputs for {} ticks from tick {}",
                inputs.len(),
                info.frames,
                info.first_tick
            )));
        }
        Ok(RunFile { text, header: info.header, keys, inputs, end: info.end, drive: info.drive, ai })
    }

    /// Whether the run is a ghost only: it carries no inputs, or it is an earlier release's.
    pub fn ghost_only(&self) -> Option<GhostOnly> {
        if !self.keys.inputs || self.inputs.is_empty() {
            Some(GhostOnly::NoInputs)
        } else if self.header.math < MATH || self.keys.build.is_empty() {
            Some(GhostOnly::EarlierRelease)
        } else {
            None
        }
    }

    /// Whether the run re-simulates here: Err with the first thing that differs (the math, the build, the gameplay
    /// data, the settings).
    pub fn fits(&self, here: &Here) -> Result<(), Refusal> {
        if self.header.math != here.math {
            return Err(Refusal::Math { run: self.header.math });
        }
        if self.keys.build != here.build {
            return Err(Refusal::Build { run: self.keys.build.clone() });
        }
        if self.keys.data != here.data {
            return Err(Refusal::Data);
        }
        if self.keys.settings != here.settings {
            return Err(Refusal::Settings { run: self.keys.settings.clone(), here: here.settings.clone() });
        }
        Ok(())
    }
}

/// A message cut to a readable length (a hostile file's text is not echoed whole).
fn clip(s: &str) -> String {
    if s.len() <= 300 {
        return s.into();
    }
    let mut end = 300;
    while !s.is_char_boundary(end) {
        end -= 1;
    }
    format!("{}…", &s[..end])
}

/// An input the game can make: a tick of positive length up to the frame clock's cap, pedals in 0..1, steering in
/// -1..1, a wheel's range in 0..3600 degrees, known press bits.
fn check_input(i: &Input) -> Result<(), Refusal> {
    let bad = |what: String| Err(Refusal::Input { tick: i.tick, what });
    if !(i.dt.is_finite() && i.dt > 0.0 && i.dt <= MAX_DT) {
        return bad(format!("a tick of {} s", i.dt));
    }
    for (name, v) in [("throttle", i.throttle), ("brake", i.brake), ("handbrake", i.handbrake)] {
        if !(0.0..=1.0).contains(&v) {
            return bad(format!("{name} {v}"));
        }
    }
    if !(-1.0..=1.0).contains(&i.steer) {
        return bad(format!("steering {}", i.steer));
    }
    if let Some(w) = i.wheel
        && !(0.0..=MAX_WHEEL_RANGE).contains(&w)
    {
        return bad(format!("a wheel range of {w}"));
    }
    if i.acts & !ACTS != 0 {
        return bad(format!("press bits {:#x}", i.acts));
    }
    Ok(())
}
