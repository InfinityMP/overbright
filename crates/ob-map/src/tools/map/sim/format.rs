//! The simulation stream: what `game --simulate` / `--simulate-world`
//! writes and the editor's Simulate tab reads. One line per record, plain
//! text (UTF-8, `\n`), so a stream can be read in a terminal and diffed:
//!
//! ```text
//! OBSIM 1 schema=ob.run/1.0 mode=race seed=7 race=dock_sprint track=4014 laps=1 checkpoints=5
//! C 0 P Player car name             a car's first appearance: id, kind, name
//! L 0 PEUGOT206 0.0000 3f:1a2b3c4d,… a car's look: id, model, front camber,
//!                                   the fitted visual parts (slot:hash, hex)
//! F 12 -2.483 0 P -310.25 88.12 4.50 0.0000 0.0000 0.7071 0.7071 0.00 0 0 1|1 R …
//!                                   a tick: tick, time, then per car (`|`):
//!                                   id kind x y z qx qy qz qw speed lap checkpoint place
//!                                   [steer0 steer1 roll0..3 lift0..3 lights]
//! E 640 8.217 checkpoint 2 3 0.000  an event: tick time kind car checkpoint value
//! A 640 3 pass race 41.35 x y z     an AI car's action, goal, target speed and aim (`ob.run/1.3`)
//! H 659 5c1c3ad4e8f20b17            the state hash: last tick, hash (every 60 ticks
//!                                   and after the last tick)
//! R 0 1 83.410 41.200 42.210,41.200 a result: car place time best laps
//! END finish                        the end and why
//! ```
//!
//! Times are seconds on the race clock (negative before the green) or, in
//! world mode, since the start. Positions are world metres, the rotation a
//! unit quaternion, speed m/s. `lap` counts from 0 (the lap under way),
//! `checkpoint` is the number of the race's checkpoints passed in that lap,
//! `place` 1-based (0 outside a race). The car's wheels and lights follow
//! when the game wrote them: the front wheels' steer, each wheel's roll
//! (radians, 0..2π) and lift (m), and the lights (bit 1 headlights, bit 2
//! brake lights). A car's look comes before its first tick and again when
//! it changes (a traffic slot taking another car). Readers skip records
//! they do not know and the fields after the ones they know, so a newer
//! game's stream still reads; the version in the first line changes only
//! when a known record or field changes meaning.
//!
//! This is the asset format's run file, `ob.run` (docs/modding/asset-format/
//! runs.md): its table of records (`ob_asset_format::kinds::run::RUN`) gives
//! the file check and the schema, and this module's tests keep the writer
//! and the reader on it.

use std::fmt::Write as _;

use glam::{Quat, Vec3};

/// The stream's version (the header's second word).
pub const VERSION: u32 = 1;
/// The asset format's schema id of what this writer writes (the header's
/// `schema=`; `ob.run/1.<minor>`, the minor growing with each record or
/// field added).
pub const SCHEMA: &str = "ob.run/1.0";
/// The schema id of a run written with the drive channels or a state hash at another interval (`ob.run/1.1`:
/// the car's gear, rpm and pedals after its lights, the header's `hash=`).
pub const SCHEMA_DRIVE: &str = "ob.run/1.1";
/// The schema id of a run written with the AI channel (`ob.run/1.3`: the `A` records).
pub const SCHEMA_AI: &str = "ob.run/1.3";
/// The schema id of a run written with the inputs channel (`ob.run/1.2`: an `I` line before each `F` with the
/// player's controls of that tick as exact numbers, and the header's `car=`, `clock=` and `at=`), so the run can
/// be replayed from its inputs.
pub const SCHEMA_INPUTS: &str = "ob.run/1.2";
/// The simulation's math the game writes in the header (`math=`): 1, the same-everywhere math (`ob_core::detmath`,
/// #701), whose ticks give the same bits on every PC. A run without it was recorded by an earlier release, on the
/// system's own math library: it still reads and plays as a ghost from its recorded positions, but it no longer
/// re-simulates (a replay of its inputs parts from it).
pub const MATH: u32 = 1;
/// The schema id of a run written with the hash channel (`ob.run/1.5`: the `H` record's root hash over every part
/// of the world, `ob_world::state_hash`).
pub const SCHEMA_ROOT: &str = "ob.run/1.5";
/// The schema id of a 0.11 run with the hash channel (`ob.run/1.4`): its root column is the game's developer hash
/// over the window's parts as well ([`RootKind::Game011`]).
pub const SCHEMA_ROOT_011: &str = "ob.run/1.4";

/// Which definition a run's root hash column follows (by its header's schema).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RootKind {
    /// Before `ob.run/1.4`: no root column.
    None,
    /// `ob.run/1.4` (0.11): the game's developer hash over the world and the window's parts; no world gives it, so
    /// it compares only with another 1.4 run's.
    Game011,
    /// `ob.run/1.5` on: the one state hash of the game and the world crate (`ob_world::state_hash`).
    World,
}

impl RootKind {
    /// The definition of the root column in a file of `schema` (`ob.run/1.<minor>`).
    pub fn of_schema(schema: &str) -> RootKind {
        let minor = schema.strip_prefix("ob.run/1.").and_then(|m| m.parse::<u32>().ok());
        match minor {
            Some(4) => RootKind::Game011,
            Some(m) if m >= 5 => RootKind::World,
            _ => RootKind::None,
        }
    }

    /// In words, for a report.
    pub fn words(self) -> &'static str {
        match self {
            RootKind::None => "no root hash",
            RootKind::Game011 => "the 0.11 root hash (ob.run/1.4)",
            RootKind::World => "the world's root hash",
        }
    }
}

/// What runs.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum SimMode {
    /// A custom race, every car (the player's slot too) driven by the AI.
    #[default]
    Race,
    /// Free roam from a spot: traffic and street racers, the player's car
    /// parked.
    World,
}

/// The first line.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Header {
    pub version: u32,
    /// `ob.run/1.<minor>`; empty in a stream from before the kind (1.0).
    pub schema: String,
    pub mode: SimMode,
    pub seed: u64,
    /// The custom race's id (empty in world mode).
    pub race: String,
    pub track: u16,
    pub laps: u32,
    pub checkpoints: u32,
    /// How often the file carries the state hash, in ticks (`hash=`; 0: the default, [`StateHash::EVERY`]).
    pub hash_every: u64,
    /// The test car the run was asked with (`car=`; empty: the save's or the first Quick Race car).
    pub car: String,
    /// The world clock the run was asked to start at (`clock=`, seconds; none: the game's own).
    pub clock: Option<f32>,
    /// Free roam's start: the spot and heading (degrees around +z from +x) the run began at (`at=x,y,z,heading`).
    pub at: Option<(Vec3, f32)>,
    /// Whether the run had sound (`sound=1`): the tick's sounds draw on the game's random numbers, so a replay
    /// runs them too (with no device).
    pub sound: Option<bool>,
    /// The simulation's math the run was recorded with (`math=`, [`MATH`]); 0: absent, an earlier release's run.
    pub math: u32,
    /// The simulation build the run was recorded by (`build=`, [`crate::tools::map::sim::portable::build`]); empty:
    /// absent, an earlier release's run.
    pub build: String,
    /// A hash of the gameplay data the run was recorded with (`data=`, hex; handling, collision, roads and the
    /// gameplay mods, never a looks-only mod); 0: none, the game's own data.
    pub data: u64,
    /// The gameplay settings that were not native (`settings=`, words joined by `+`); empty: all native.
    pub settings: String,
    /// The player's car as it was raced when the run did not name one (`garage=`, `portable::Garage::encode`); empty:
    /// the run named its car (`car=`), or it is from before runs carried it.
    pub garage: String,
    /// The run was recorded under a verified session's rules (`rules=1`).
    pub rules: bool,
    /// The run carries its inputs (`inputs=1`): it can be re-simulated, not only played as a ghost.
    pub inputs: bool,
    /// A verified time trial's attempt word (`attempt=`, hex; docs/modding/asset-format/runs.md, "Portable runs"): the
    /// server's token for the attempt the run was recorded under. Empty for every other run; a reader keeps it out of
    /// the fields above, so a file read back has none.
    pub attempt: String,
}

impl Header {
    /// The ticks between two state hashes of this run.
    pub fn hash_interval(&self) -> u64 {
        if self.hash_every == 0 { StateHash::EVERY } else { self.hash_every }
    }
}

/// A car's role.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum CarKind {
    /// The player's slot (AI-driven in a simulation).
    Player,
    /// A race opponent.
    Racer,
    Traffic,
    /// A street racer met in free roam.
    Encounter,
}

impl CarKind {
    pub fn letter(self) -> char {
        match self {
            CarKind::Player => 'P',
            CarKind::Racer => 'R',
            CarKind::Traffic => 'T',
            CarKind::Encounter => 'X',
        }
    }

    pub fn from_letter(s: &str) -> Option<CarKind> {
        Some(match s {
            "P" => CarKind::Player,
            "R" => CarKind::Racer,
            "T" => CarKind::Traffic,
            "X" => CarKind::Encounter,
            _ => return None,
        })
    }

    /// A racer of the race (the player's slot or an opponent).
    pub fn races(self) -> bool {
        matches!(self, CarKind::Player | CarKind::Racer)
    }
}

/// A car's first appearance.
#[derive(Clone, Debug, PartialEq)]
pub struct CarInfo {
    pub id: u32,
    pub kind: CarKind,
    pub name: String,
}

/// A car's look: what builds the same car again (the game library's
/// `Car::load_with` on the model and its parts).
#[derive(Clone, Debug, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct CarLook {
    pub id: u32,
    /// The model's folder name (`CARS/<model>`).
    pub model: String,
    /// The front wheels' x-turn (radians, as bits so the look compares
    /// and hashes exactly).
    pub camber_bits: u32,
    /// The fitted visual parts: slot, part hash (in slot order).
    pub parts: Vec<(u8, u32)>,
}

impl CarLook {
    pub fn camber(&self) -> f32 {
        f32::from_bits(self.camber_bits)
    }

    /// The same look on another car.
    pub fn same_car(&self, other: &CarLook) -> bool {
        (&self.model, self.camber_bits, &self.parts) == (&other.model, other.camber_bits, &other.parts)
    }
}

/// Lights on at a tick ([`Wheels::lights`]).
pub const LIGHT_HEAD: u8 = 1;
pub const LIGHT_BRAKE: u8 = 2;

/// A car's wheels and lights at one tick, as drawn.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Wheels {
    /// The front wheels' steer (radians; left, right).
    pub steer: [f32; 2],
    /// Each wheel's roll about its axle (radians, 0..2π; table order).
    pub roll: [f32; 4],
    /// Each wheel's lift: the hub's offset from rest (m).
    pub lift: [f32; 4],
    /// [`LIGHT_HEAD`] | [`LIGHT_BRAKE`].
    pub lights: u8,
}

impl Wheels {
    /// Between `a` (t = 0) and `b` (t = 1): the roll the short way round.
    pub fn lerp(a: &Wheels, b: &Wheels, t: f32) -> Wheels {
        let l = |x: f32, y: f32| x + (y - x) * t;
        let tau = std::f32::consts::TAU;
        let turn = |x: f32, y: f32| {
            let d = (y - x + std::f32::consts::PI).rem_euclid(tau) - std::f32::consts::PI;
            (x + d * t).rem_euclid(tau)
        };
        Wheels {
            steer: [l(a.steer[0], b.steer[0]), l(a.steer[1], b.steer[1])],
            roll: std::array::from_fn(|i| turn(a.roll[i], b.roll[i])),
            lift: std::array::from_fn(|i| l(a.lift[i], b.lift[i])),
            lights: if t < 0.5 { a.lights } else { b.lights },
        }
    }
}

/// A car's gearbox, engine and pedals at one tick (the drive channels, `ob.run/1.1`): what the car did, not where
/// it was.
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Drive {
    /// -1 reverse, 0 neutral, 1.. the gear.
    pub gear: i32,
    /// The shown engine speed (rpm).
    pub rpm: f32,
    /// The pedals as the car took them, 0..1.
    pub throttle: f32,
    pub brake: f32,
    pub handbrake: f32,
    /// The steering input, -1 (left) .. 1 (right).
    pub steer: f32,
    /// The nitrous key held.
    pub nitrous: bool,
}

impl Drive {
    /// Between `a` (t = 0) and `b` (t = 1): the pedals straight, the gear and the key from the nearer tick.
    pub fn lerp(a: &Drive, b: &Drive, t: f32) -> Drive {
        let l = |x: f32, y: f32| x + (y - x) * t;
        let near = if t < 0.5 { a } else { b };
        Drive {
            rpm: l(a.rpm, b.rpm),
            throttle: l(a.throttle, b.throttle),
            brake: l(a.brake, b.brake),
            handbrake: l(a.handbrake, b.handbrake),
            steer: l(a.steer, b.steer),
            ..*near
        }
    }
}

/// What an AI car was doing at one tick (the AI channel, `ob.run/1.3`'s `A` record): its running action and goal as
/// words, the speed it aimed for and the farthest point of the path it drove.
#[derive(Clone, Debug, PartialEq)]
pub struct AiSample {
    pub tick: u64,
    pub car: u32,
    /// The running action: `just-drive`, `pass`, `block`, `got-hit`, `avoid`, `recover`, `pursuit`, `drag-lane`,
    /// `drag-wall`, `drag-hit` (a reader shows a word it does not know as it is).
    pub action: String,
    /// The goal: `race`, `pursuit`.
    pub goal: String,
    /// The target speed (m/s).
    pub target_speed: f32,
    /// The farthest point of the driven path, when the think made one.
    pub aim: Option<Vec3>,
}

/// The driving actions of [`Input::acts`] a tick applied (the keys' and the pads' presses).
pub const ACT_SHIFT_UP: u8 = 1;
pub const ACT_SHIFT_DOWN: u8 = 2;
pub const ACT_RESET: u8 = 4;
pub const ACT_CAMERA: u8 = 8;

/// The player's inputs of one tick (the inputs channel, `ob.run/1.2`): everything the tick took from the keys,
/// pads and wheel, as exact numbers, so the run is replayed from them (Rust writes a float's shortest decimal that
/// reads back to the same bits).
#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Input {
    pub tick: u64,
    /// The tick's length (s), as the tick clock gave it.
    pub dt: f32,
    /// The driving controls the tick handed the car (after the script's hold, before the hydraulics).
    pub throttle: f32,
    pub brake: f32,
    pub handbrake: f32,
    /// -1 (left) .. 1 (right).
    pub steer: f32,
    /// A wheel's range when a wheel drives (none: keys and pads).
    pub wheel: Option<f32>,
    pub nitrous: bool,
    /// The actions held (`ob_sim::pad::act` bits; the hydraulics read them).
    pub held: u64,
    /// [`ACT_SHIFT_UP`] | [`ACT_SHIFT_DOWN`] | [`ACT_RESET`] | [`ACT_CAMERA`]: what the tick's presses did.
    pub acts: u8,
}

impl Input {
    /// The same inputs, compared by their bits (a replay puts them back exactly).
    pub fn same(&self, o: &Input) -> bool {
        let b = |i: &Input| {
            (
                i.tick,
                [i.dt, i.throttle, i.brake, i.handbrake, i.steer].map(f32::to_bits),
                i.wheel.map(f32::to_bits),
                i.nitrous,
                i.held,
                i.acts,
            )
        };
        b(self) == b(o)
    }
}

/// One car at one tick.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarSample {
    pub id: u32,
    pub kind: CarKind,
    pub position: Vec3,
    pub rotation: Quat,
    pub speed: f32,
    pub lap: i32,
    pub checkpoint: u32,
    pub place: u32,
    /// Its wheels and lights (none in a stream from before they were
    /// written).
    pub wheels: Option<Wheels>,
    /// Its gear, rpm and pedals (none unless the run was written with the drive channels; the car then has its
    /// wheels too).
    pub drive: Option<Drive>,
}

impl CarSample {
    /// The heading around +z from +x, radians (the car's forward is +x).
    pub fn heading(&self) -> f32 {
        let f = self.rotation * Vec3::X;
        f.y.atan2(f.x)
    }

    /// Between `a` (t = 0) and `b` (t = 1), the same car one tick on:
    /// position and speed straight, the rotation along the sphere, the
    /// wheels the short way round; the race counts from the nearer tick.
    pub fn lerp(a: &CarSample, b: &CarSample, t: f32) -> CarSample {
        let near = if t < 0.5 { a } else { b };
        CarSample {
            position: a.position.lerp(b.position, t),
            rotation: a.rotation.slerp(b.rotation, t).normalize(),
            speed: a.speed + (b.speed - a.speed) * t,
            wheels: match (&a.wheels, &b.wheels) {
                (Some(x), Some(y)) => Some(Wheels::lerp(x, y, t)),
                _ => near.wheels,
            },
            drive: match (&a.drive, &b.drive) {
                (Some(x), Some(y)) => Some(Drive::lerp(x, y, t)),
                _ => near.drive,
            },
            ..*near
        }
    }
}

/// Every car at one tick.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Frame {
    pub tick: u64,
    pub time: f32,
    pub cars: Vec<CarSample>,
}

/// What happened.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum EventKind {
    /// The green light.
    Start,
    /// A checkpoint passed (`checkpoint` its 1-based number).
    Checkpoint,
    /// A lap completed (`value` its time).
    Lap,
    /// The racer finished (`value` its time).
    Finish,
    /// A hard hit: speed lost in one tick (`value` m/s lost).
    Crash,
    /// Barely moving for a while after the green (`value` seconds).
    Stuck,
    /// Driving against the race's direction for a while.
    WrongWay,
    /// A problem mark the player dropped while driving (the test game's mark key; `checkpoint` the next one).
    Mark,
}

impl EventKind {
    pub const ALL: [EventKind; 8] = [
        EventKind::Start,
        EventKind::Checkpoint,
        EventKind::Lap,
        EventKind::Finish,
        EventKind::Crash,
        EventKind::Stuck,
        EventKind::WrongWay,
        EventKind::Mark,
    ];

    pub fn word(self) -> &'static str {
        match self {
            EventKind::Start => "start",
            EventKind::Checkpoint => "checkpoint",
            EventKind::Lap => "lap",
            EventKind::Finish => "finish",
            EventKind::Crash => "crash",
            EventKind::Stuck => "stuck",
            EventKind::WrongWay => "wrong-way",
            EventKind::Mark => "mark",
        }
    }

    pub fn from_word(s: &str) -> Option<EventKind> {
        EventKind::ALL.into_iter().find(|k| k.word() == s)
    }

    /// A problem the race's validation reports.
    pub fn is_problem(self) -> bool {
        matches!(self, EventKind::Crash | EventKind::Stuck | EventKind::WrongWay)
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Event {
    pub tick: u64,
    pub time: f32,
    pub kind: EventKind,
    pub car: u32,
    /// The checkpoint passed, or for a problem the next one to reach
    /// (1-based; 0: none).
    pub checkpoint: u32,
    pub value: f32,
}

/// A racer's result at the end.
#[derive(Clone, Debug, PartialEq)]
pub struct ResultRow {
    pub car: u32,
    /// 1-based; 0: did not finish.
    pub place: u32,
    pub time: Option<f32>,
    pub best: Option<f32>,
    pub laps: Vec<f32>,
}

/// The state hash ([`Line::Hash`]): FNV-1a 64 over every tick so far, per
/// car its id and the exact bits of its position, rotation, velocity and
/// spin, in the tick's car order. The same seed gives the same hashes; a
/// replay or a second run that parts shows it at the first hash that
/// differs.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct StateHash(pub u64);

impl Default for StateHash {
    fn default() -> StateHash {
        StateHash(0xcbf2_9ce4_8422_2325)
    }
}

impl StateHash {
    /// How often the run file carries the hash (and after the last tick).
    pub const EVERY: u64 = 60;

    fn bytes(&mut self, b: &[u8]) {
        for &x in b {
            self.0 = (self.0 ^ u64::from(x)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }

    /// One car's state at the tick.
    pub fn car(&mut self, id: u32, position: Vec3, rotation: Quat, velocity: Vec3, spin: Vec3) {
        self.bytes(&id.to_le_bytes());
        let v = position.to_array().into_iter().chain(rotation.to_array()).chain(velocity.to_array()).chain(spin.to_array());
        for f in v {
            self.bytes(&f.to_bits().to_le_bytes());
        }
    }

    /// The end of a tick (so cars cannot move between ticks unseen).
    pub fn tick(&mut self, tick: u64) {
        self.bytes(&tick.to_le_bytes());
    }
}

/// One record.
#[derive(Clone, Debug, PartialEq)]
pub enum Line {
    Header(Header),
    Car(CarInfo),
    Look(CarLook),
    Frame(Frame),
    Event(Event),
    /// What an AI car did in the tick before it (`ob.run/1.3`).
    Ai(AiSample),
    Result(ResultRow),
    /// The state hash after a tick.
    Hash {
        tick: u64,
        hash: StateHash,
        /// The root hash of the world (`ob.run/1.4` on, its definition by the schema: [`RootKind`]; none in an
        /// older file or a run written without the hash channel).
        root: Option<u64>,
    },
    /// The player's inputs of the tick after it (`I`, the inputs channel).
    Input(Input),
    /// The end: `finish`, `quit`, `limit` or `error <why>`.
    End(String),
}

fn opt(v: Option<f32>) -> String {
    v.map_or_else(|| "-".to_string(), |t| format!("{t:.3}"))
}

fn parse_opt(s: &str) -> Result<Option<f32>, String> {
    if s == "-" { Ok(None) } else { s.parse().map(Some).map_err(|_| format!("bad number `{s}`")) }
}

/// One-line names: no line breaks, no `|`.
fn clean(name: &str) -> String {
    name.chars().map(|c| if c.is_control() || c == '|' { ' ' } else { c }).collect::<String>().trim().to_string()
}

/// A word of the file: lower case, digits and `-`, never empty.
fn clean_word(w: &str) -> String {
    let c: String = w.chars().map(|c| if c.is_ascii_alphanumeric() || c == '-' { c.to_ascii_lowercase() } else { '-' }).collect();
    if c.is_empty() { "-".into() } else { c }
}

impl Line {
    /// The record as one line, without its `\n`.
    pub fn write(&self) -> String {
        let mut o = String::new();
        match self {
            Line::Header(h) => {
                let mode = match h.mode {
                    SimMode::Race => "race",
                    SimMode::World => "world",
                };
                let race = if h.race.is_empty() { "-" } else { h.race.as_str() };
                let _ = write!(o, "OBSIM {}", h.version);
                if !h.schema.is_empty() {
                    let _ = write!(o, " schema={}", h.schema);
                }
                let _ = write!(
                    o,
                    " mode={mode} seed={} race={race} track={} laps={} checkpoints={}",
                    h.seed, h.track, h.laps, h.checkpoints
                );
                if h.hash_every != 0 {
                    let _ = write!(o, " hash={}", h.hash_every);
                }
                if !h.car.is_empty() {
                    let _ = write!(o, " car={}", clean(&h.car).replace(' ', "_"));
                }
                if let Some(c) = h.clock {
                    let _ = write!(o, " clock={c}");
                }
                if let Some((p, hd)) = h.at {
                    let _ = write!(o, " at={},{},{},{hd}", p.x, p.y, p.z);
                }
                if let Some(on) = h.sound {
                    let _ = write!(o, " sound={}", u8::from(on));
                }
                if h.math != 0 {
                    let _ = write!(o, " math={}", h.math);
                }
                if !h.build.is_empty() {
                    let _ = write!(o, " build={}", h.build);
                    if h.data != 0 {
                        let _ = write!(o, " data={:016x}", h.data);
                    }
                    if !h.settings.is_empty() {
                        let _ = write!(o, " settings={}", h.settings);
                    }
                    if !h.garage.is_empty() {
                        let _ = write!(o, " garage={}", h.garage);
                    }
                    if h.rules {
                        o.push_str(" rules=1");
                    }
                    if h.inputs {
                        o.push_str(" inputs=1");
                    }
                    if !h.attempt.is_empty() {
                        let _ = write!(o, " attempt={}", h.attempt);
                    }
                }
            }
            Line::Car(c) => {
                let _ = write!(o, "C {} {} {}", c.id, c.kind.letter(), clean(&c.name));
            }
            Line::Look(l) => {
                let _ = write!(o, "L {} {} {:.4}", l.id, clean(&l.model).replace(' ', "_"), l.camber());
                if l.parts.is_empty() {
                    o.push_str(" -");
                }
                for (i, (slot, hash)) in l.parts.iter().enumerate() {
                    let _ = write!(o, "{}{slot:02x}:{hash:08x}", if i == 0 { " " } else { "," });
                }
            }
            Line::Frame(f) => {
                let _ = write!(o, "F {} {:.3}", f.tick, f.time);
                for (i, c) in f.cars.iter().enumerate() {
                    let (p, q) = (c.position, c.rotation);
                    let _ = write!(
                        o,
                        "{}{} {} {:.2} {:.2} {:.2} {:.4} {:.4} {:.4} {:.4} {:.2} {} {} {}",
                        if i == 0 { " " } else { "|" },
                        c.id,
                        c.kind.letter(),
                        p.x,
                        p.y,
                        p.z,
                        q.x,
                        q.y,
                        q.z,
                        q.w,
                        c.speed,
                        c.lap,
                        c.checkpoint,
                        c.place
                    );
                    if let Some(w) = &c.wheels {
                        let _ = write!(o, " {:.3} {:.3}", w.steer[0], w.steer[1]);
                        for r in w.roll {
                            let _ = write!(o, " {:.3}", r);
                        }
                        for l in w.lift {
                            let _ = write!(o, " {:.3}", l);
                        }
                        let _ = write!(o, " {}", w.lights);
                        if let Some(d) = &c.drive {
                            let _ = write!(
                                o,
                                " {} {:.0} {:.3} {:.3} {:.3} {:.3} {}",
                                d.gear, d.rpm, d.throttle, d.brake, d.handbrake, d.steer, u8::from(d.nitrous)
                            );
                        }
                    }
                }
            }
            Line::Event(e) => {
                let _ =
                    write!(o, "E {} {:.3} {} {} {} {:.3}", e.tick, e.time, e.kind.word(), e.car, e.checkpoint, e.value);
            }
            Line::Ai(a) => {
                let _ = write!(o, "A {} {} {} {} {:.2}", a.tick, a.car, clean_word(&a.action), clean_word(&a.goal), a.target_speed);
                if let Some(p) = a.aim {
                    let _ = write!(o, " {:.2} {:.2} {:.2}", p.x, p.y, p.z);
                }
            }
            Line::Result(r) => {
                let laps: Vec<String> = r.laps.iter().map(|t| format!("{t:.3}")).collect();
                let laps = if laps.is_empty() { "-".to_string() } else { laps.join(",") };
                let _ = write!(o, "R {} {} {} {} {laps}", r.car, r.place, opt(r.time), opt(r.best));
            }
            Line::Hash { tick, hash, root } => {
                let _ = write!(o, "H {tick} {:016x}", hash.0);
                if let Some(r) = root {
                    let _ = write!(o, " {r:016x}");
                }
            }
            Line::Input(i) => {
                let wheel = i.wheel.map_or_else(|| "-".to_string(), |w| w.to_string());
                let _ = write!(
                    o,
                    "I {} {} {} {} {} {} {wheel} {} {:x} {}",
                    i.tick,
                    i.dt,
                    i.throttle,
                    i.brake,
                    i.handbrake,
                    i.steer,
                    u8::from(i.nitrous),
                    i.held,
                    i.acts
                );
            }
            Line::End(why) => {
                let _ = write!(o, "END {}", clean(why));
            }
        }
        o
    }

    /// One line read back. `Ok(None)`: a record this reader does not know
    /// (skipped); `Err`: a known record that is malformed.
    pub fn parse(line: &str) -> Result<Option<Line>, String> {
        let line = line.trim_end_matches(['\r', '\n']);
        let (tag, rest) = line.split_once(' ').unwrap_or((line, ""));
        let num = |s: Option<&str>, what: &str| -> Result<f32, String> {
            let s = s.ok_or_else(|| format!("{tag}: no {what}"))?;
            s.parse::<f32>().map_err(|_| format!("{tag}: bad {what} `{s}`"))
        };
        let int = |s: Option<&str>, what: &str| -> Result<i64, String> {
            let s = s.ok_or_else(|| format!("{tag}: no {what}"))?;
            s.parse::<i64>().map_err(|_| format!("{tag}: bad {what} `{s}`"))
        };
        Ok(Some(match tag {
            "OBSIM" => {
                let mut w = rest.split_whitespace();
                let version = int(w.next(), "version")? as u32;
                let mut h = Header { version, ..Default::default() };
                for (k, v) in w.filter_map(|kv| kv.split_once('=')) {
                    match k {
                        "schema" => h.schema = v.to_string(),
                        "mode" => h.mode = if v == "world" { SimMode::World } else { SimMode::Race },
                        "seed" => h.seed = v.parse().map_err(|_| format!("OBSIM: bad seed `{v}`"))?,
                        "race" => h.race = if v == "-" { String::new() } else { v.to_string() },
                        "track" => h.track = v.parse().map_err(|_| format!("OBSIM: bad track `{v}`"))?,
                        "laps" => h.laps = v.parse().map_err(|_| format!("OBSIM: bad laps `{v}`"))?,
                        "checkpoints" => h.checkpoints = v.parse().map_err(|_| format!("OBSIM: bad count `{v}`"))?,
                        "hash" => h.hash_every = v.parse().map_err(|_| format!("OBSIM: bad hash interval `{v}`"))?,
                        "car" => h.car = v.to_string(),
                        "sound" => h.sound = Some(v == "1"),
                        "math" => h.math = v.parse().map_err(|_| format!("OBSIM: bad math `{v}`"))?,
                        "build" => h.build = v.to_string(),
                        "data" => h.data = u64::from_str_radix(v, 16).map_err(|_| format!("OBSIM: bad data hash `{v}`"))?,
                        "settings" => h.settings = v.to_string(),
                        "garage" => h.garage = v.to_string(),
                        "rules" => h.rules = v == "1",
                        "inputs" => h.inputs = v == "1",
                        "clock" => h.clock = Some(v.parse().map_err(|_| format!("OBSIM: bad clock `{v}`"))?),
                        "at" => {
                            let n: Vec<f32> = v.split(',').map(str::parse).collect::<Result<_, _>>().map_err(|_| format!("OBSIM: bad spot `{v}`"))?;
                            let [x, y, z, hd] = n[..] else { return Err(format!("OBSIM: bad spot `{v}`")) };
                            h.at = Some((Vec3::new(x, y, z), hd));
                        }
                        _ => {}
                    }
                }
                Line::Header(h)
            }
            "C" => {
                let mut w = rest.splitn(3, ' ');
                let id = int(w.next(), "id")? as u32;
                let kind = w.next().and_then(CarKind::from_letter).ok_or("C: bad kind")?;
                Line::Car(CarInfo { id, kind, name: w.next().unwrap_or("").to_string() })
            }
            "L" => {
                let mut w = rest.split_whitespace();
                let id = int(w.next(), "id")? as u32;
                let model = w.next().ok_or("L: no model")?.to_string();
                let camber = num(w.next(), "camber")?;
                let mut parts = Vec::new();
                if let Some(list) = w.next().filter(|l| *l != "-") {
                    for p in list.split(',') {
                        let bad = || format!("L: bad part `{p}`");
                        let (slot, hash) = p.split_once(':').ok_or_else(bad)?;
                        parts.push((
                            u8::from_str_radix(slot, 16).map_err(|_| bad())?,
                            u32::from_str_radix(hash, 16).map_err(|_| bad())?,
                        ));
                    }
                }
                Line::Look(CarLook { id, model, camber_bits: camber.to_bits(), parts })
            }
            "F" => {
                let mut w = rest.splitn(3, ' ');
                let tick = int(w.next(), "tick")? as u64;
                let time = num(w.next(), "time")?;
                let mut cars = Vec::new();
                if let Some(list) = w.next().filter(|l| !l.trim().is_empty()) {
                    for car in list.split('|') {
                        let v: Vec<&str> = car.split_whitespace().collect();
                        if v.len() < 13 {
                            return Err(format!("F: a car with {} fields", v.len()));
                        }
                        let f = |i: usize, what: &str| num(Some(v[i]), what);
                        cars.push(CarSample {
                            id: int(Some(v[0]), "id")? as u32,
                            kind: CarKind::from_letter(v[1]).ok_or("F: bad kind")?,
                            position: Vec3::new(f(2, "x")?, f(3, "y")?, f(4, "z")?),
                            rotation: Quat::from_xyzw(f(5, "qx")?, f(6, "qy")?, f(7, "qz")?, f(8, "qw")?),
                            speed: f(9, "speed")?,
                            lap: int(Some(v[10]), "lap")? as i32,
                            checkpoint: int(Some(v[11]), "checkpoint")? as u32,
                            place: int(Some(v[12]), "place")? as u32,
                            wheels: if v.len() >= 24 {
                                Some(Wheels {
                                    steer: [f(13, "steer")?, f(14, "steer")?],
                                    roll: [f(15, "roll")?, f(16, "roll")?, f(17, "roll")?, f(18, "roll")?],
                                    lift: [f(19, "lift")?, f(20, "lift")?, f(21, "lift")?, f(22, "lift")?],
                                    lights: int(Some(v[23]), "lights")? as u8,
                                })
                            } else {
                                None
                            },
                            drive: if v.len() >= 31 {
                                Some(Drive {
                                    gear: int(Some(v[24]), "gear")? as i32,
                                    rpm: f(25, "rpm")?,
                                    throttle: f(26, "throttle")?,
                                    brake: f(27, "brake")?,
                                    handbrake: f(28, "handbrake")?,
                                    steer: f(29, "steer")?,
                                    nitrous: int(Some(v[30]), "nitrous")? != 0,
                                })
                            } else {
                                None
                            },
                        });
                    }
                }
                Line::Frame(Frame { tick, time, cars })
            }
            "E" => {
                let mut w = rest.split_whitespace();
                let tick = int(w.next(), "tick")? as u64;
                let time = num(w.next(), "time")?;
                let Some(kind) = w.next().and_then(EventKind::from_word) else { return Ok(None) };
                Line::Event(Event {
                    tick,
                    time,
                    kind,
                    car: int(w.next(), "car")? as u32,
                    checkpoint: int(w.next(), "checkpoint")? as u32,
                    value: num(w.next(), "value")?,
                })
            }
            "A" => {
                let mut w = rest.split_whitespace();
                let tick = int(w.next(), "tick")? as u64;
                let car = int(w.next(), "car")? as u32;
                let action = w.next().ok_or("A: no action")?.to_string();
                let goal = w.next().ok_or("A: no goal")?.to_string();
                let target_speed = num(w.next(), "target speed")?;
                let aim = match (w.next(), w.next(), w.next()) {
                    (Some(x), Some(y), Some(z)) => {
                        Some(Vec3::new(num(Some(x), "x")?, num(Some(y), "y")?, num(Some(z), "z")?))
                    }
                    _ => None,
                };
                Line::Ai(AiSample { tick, car, action, goal, target_speed, aim })
            }
            "R" => {
                let mut w = rest.split_whitespace();
                let car = int(w.next(), "car")? as u32;
                let place = int(w.next(), "place")? as u32;
                let time = parse_opt(w.next().ok_or("R: no time")?)?;
                let best = parse_opt(w.next().ok_or("R: no best")?)?;
                let laps = match w.next() {
                    None | Some("-") => Vec::new(),
                    Some(l) => l
                        .split(',')
                        .map(|t| t.parse().map_err(|_| format!("R: bad lap `{t}`")))
                        .collect::<Result<_, _>>()?,
                };
                Line::Result(ResultRow { car, place, time, best, laps })
            }
            "H" => {
                let mut w = rest.split_whitespace();
                let tick = int(w.next(), "tick")? as u64;
                let h = w.next().ok_or("H: no hash")?;
                let hash = u64::from_str_radix(h, 16).map_err(|_| format!("H: bad hash `{h}`"))?;
                let root = match w.next() {
                    Some(r) => Some(u64::from_str_radix(r, 16).map_err(|_| format!("H: bad root hash `{r}`"))?),
                    None => None,
                };
                Line::Hash { tick, hash: StateHash(hash), root }
            }
            "I" => {
                let mut w = rest.split_whitespace();
                let tick = int(w.next(), "tick")? as u64;
                let dt = num(w.next(), "dt")?;
                let throttle = num(w.next(), "throttle")?;
                let brake = num(w.next(), "brake")?;
                let handbrake = num(w.next(), "handbrake")?;
                let steer = num(w.next(), "steer")?;
                let wheel = parse_opt(w.next().ok_or("I: no wheel")?).map_err(|e| format!("I: {e}"))?;
                let nitrous = int(w.next(), "nitrous")? != 0;
                let h = w.next().ok_or("I: no held")?;
                let held = u64::from_str_radix(h, 16).map_err(|_| format!("I: bad held `{h}`"))?;
                let acts = int(w.next(), "acts")? as u8;
                Line::Input(Input { tick, dt, throttle, brake, handbrake, steer, wheel, nitrous, held, acts })
            }
            "END" => Line::End(rest.trim().to_string()),
            _ => return Ok(None),
        }))
    }
}

/// The values a written line keeps (positions to 1 cm, rotations to 1e-4,
/// times to 1 ms): what a sample reads back as.
pub fn quantize(l: &Line) -> Line {
    match Line::parse(&l.write()) {
        Ok(Some(q)) => q,
        _ => l.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample(id: u32, kind: CarKind, x: f32) -> CarSample {
        CarSample {
            id,
            kind,
            position: Vec3::new(x, -12.5, 3.25),
            rotation: Quat::from_rotation_z(0.7),
            speed: 31.4,
            lap: 1,
            checkpoint: 3,
            place: 2,
            wheels: None,
            drive: None,
        }
    }

    fn wheeled(id: u32, x: f32) -> CarSample {
        CarSample {
            wheels: Some(Wheels {
                steer: [0.125, 0.11],
                roll: [0.5, 6.2, 3.0, 0.0],
                lift: [0.01, -0.02, 0.0, 0.03],
                lights: LIGHT_HEAD | LIGHT_BRAKE,
            }),
            ..sample(id, CarKind::Racer, x)
        }
    }

    fn driven(id: u32, x: f32) -> CarSample {
        CarSample {
            drive: Some(Drive { gear: 3, rpm: 5120.0, throttle: 0.75, brake: 0.0, handbrake: 0.0, steer: -0.25, nitrous: true }),
            ..wheeled(id, x)
        }
    }

    fn all() -> Vec<Line> {
        vec![
            Line::Header(Header {
                version: VERSION,
                schema: SCHEMA.into(),
                mode: SimMode::Race,
                seed: 7,
                race: "dock_sprint".into(),
                track: 4014,
                laps: 2,
                checkpoints: 5,
                hash_every: 0,
                ..Default::default()
            }),
            Line::Header(Header {
                version: VERSION,
                schema: SCHEMA_DRIVE.into(),
                mode: SimMode::Race,
                seed: 9,
                race: "dock_sprint".into(),
                track: 4014,
                laps: 1,
                checkpoints: 3,
                hash_every: 1,
                ..Default::default()
            }),
            Line::Header(Header {
                version: VERSION,
                schema: SCHEMA_INPUTS.into(),
                mode: SimMode::World,
                seed: 123_456_789_012,
                hash_every: 1,
                car: "RX8".into(),
                clock: Some(1234.5),
                at: Some((Vec3::new(-310.25, 88.125, 4.5), 92.5)),
                sound: Some(true),
                math: MATH,
                ..Default::default()
            }),
            Line::Input(Input {
                tick: 15,
                dt: 31.0 / 1800.0,
                throttle: 0.123_456_79,
                brake: 1.0e-7,
                handbrake: -0.0,
                steer: -0.987_654_3,
                wheel: Some(0.55),
                nitrous: true,
                held: 0x8000_0000_0000_0013,
                acts: ACT_SHIFT_UP | ACT_CAMERA,
            }),
            Line::Input(Input { tick: 16, dt: 1.0 / 60.0, ..Default::default() }),
            Line::Header(Header { version: VERSION, mode: SimMode::World, seed: 1, ..Default::default() }),
            Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Peugeot 206".into() }),
            Line::Car(CarInfo { id: 104, kind: CarKind::Traffic, name: String::new() }),
            Line::Frame(Frame {
                tick: 12,
                time: -2.5,
                cars: vec![sample(0, CarKind::Player, 10.0), sample(3, CarKind::Racer, -310.25)],
            }),
            Line::Frame(Frame { tick: 13, time: 0.0, cars: Vec::new() }),
            Line::Frame(Frame { tick: 14, time: 0.017, cars: vec![wheeled(1, 4.0), sample(104, CarKind::Traffic, 9.0)] }),
            Line::Frame(Frame { tick: 15, time: 0.033, cars: vec![driven(0, 4.0), wheeled(1, 5.0)] }),
            Line::Look(CarLook {
                id: 1,
                model: "PEUGOT206".into(),
                camber_bits: 0.0612f32.to_bits(),
                parts: vec![(0x1d, 0x1a2b_3c4d), (0x3f, 0xdead_beef)],
            }),
            Line::Look(CarLook { id: 104, model: "COROLLA".into(), camber_bits: 0, parts: Vec::new() }),
            Line::Event(Event { tick: 640, time: 8.25, kind: EventKind::Stuck, car: 2, checkpoint: 3, value: 4.0 }),
            Line::Ai(AiSample {
                tick: 15,
                car: 1,
                action: "pass".into(),
                goal: "race".into(),
                target_speed: 41.25,
                aim: Some(Vec3::new(-300.5, 88.0, 4.5)),
            }),
            Line::Ai(AiSample { tick: 16, car: 0, action: "just-drive".into(), goal: "race".into(), target_speed: 0.0, aim: None }),
            Line::Result(ResultRow { car: 0, place: 1, time: Some(83.41), best: Some(41.2), laps: vec![42.21, 41.2] }),
            Line::Result(ResultRow { car: 3, place: 0, time: None, best: None, laps: Vec::new() }),
            Line::Hash { tick: 659, hash: StateHash(0x5c1c_3ad4_e8f2_0b17), root: Some(0x0123_4567_89ab_cdef) },
            Line::Hash { tick: 0, hash: StateHash(7), root: None },
            Line::End("finish".into()),
        ]
    }

    #[test]
    fn every_record_is_the_asset_formats_run_record() {
        use ob_asset_format::kinds::run;
        for l in all() {
            let text = l.write();
            let (rec, t) = run::read_line(&text).unwrap_or_else(|| panic!("not a record of ob.run: {text}"));
            run::check_line(rec, &t, Some(run::MINOR)).unwrap_or_else(|e| panic!("{text}: {e}"));
        }
        assert_eq!(SCHEMA, run::SCHEMA);
        assert_eq!(VERSION, run::MAJOR);
        // The format's example reads and writes back byte for byte, and
        // shows every record this reader knows.
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/modding/asset-format/examples/runs/race.obrun");
        let example = std::fs::read_to_string(path).unwrap();
        run::check_run(&example).unwrap();
        let mut tags = std::collections::BTreeSet::new();
        for line in example.lines() {
            let l = Line::parse(line).unwrap().unwrap_or_else(|| panic!("unknown here: {line}"));
            assert_eq!(l.write(), line);
            tags.insert(line.split(' ').next().unwrap());
        }
        // Every record but the inputs (the replay example's) and the AI channel's (its own example).
        let known: std::collections::BTreeSet<&str> =
            run::RUN.iter().map(|r| r.tag).filter(|t| !matches!(*t, "I" | "A")).collect();
        assert_eq!(tags, known);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/modding/asset-format/examples/runs/ai.obrun");
        let ai = std::fs::read_to_string(path).unwrap();
        run::check_run(&ai).unwrap();
        let mut seen_ai = false;
        for line in ai.lines() {
            let l = Line::parse(line).unwrap().unwrap_or_else(|| panic!("unknown here: {line}"));
            assert_eq!(l.write(), line);
            seen_ai |= matches!(l, Line::Ai(_));
        }
        assert!(seen_ai);
        let path = concat!(env!("CARGO_MANIFEST_DIR"), "/../../docs/modding/asset-format/examples/runs/replay.obrun");
        let example = std::fs::read_to_string(path).unwrap();
        assert_eq!(run::check_run(&example).unwrap().schema, SCHEMA_INPUTS);
        for line in example.lines() {
            let l = Line::parse(line).unwrap().unwrap_or_else(|| panic!("unknown here: {line}"));
            assert_eq!(l.write(), line);
        }
        assert!(example.lines().any(|l| l.starts_with("I ")) && example.contains(" mark "), "inputs and a mark");
    }

    #[test]
    fn the_state_hash_sees_every_bit() {
        let at = |x: f32| {
            let mut h = StateHash::default();
            h.car(1, Vec3::new(x, 2.0, 3.0), Quat::IDENTITY, Vec3::ZERO, Vec3::ZERO);
            h.tick(0);
            h
        };
        assert_eq!(at(1.0), at(1.0));
        assert_ne!(at(1.0), at(f32::from_bits(1.0f32.to_bits() + 1)));
        // FNV-1a 64 of nothing is its offset basis; of "a" the published value.
        let mut a = StateHash::default();
        a.bytes(b"a");
        assert_eq!(a.0, 0xaf63_dc4c_8601_ec8c);
    }

    #[test]
    fn every_record_reads_back_as_written() {
        for l in all() {
            let text = l.write();
            assert!(!text.contains('\n'), "{text}");
            let back = Line::parse(&text).unwrap().unwrap();
            // Written again, the same text: the round trip loses nothing
            // beyond the written precision.
            assert_eq!(back.write(), text);
            match (&l, &back) {
                (Line::Frame(a), Line::Frame(b)) => {
                    for (x, y) in a.cars.iter().zip(&b.cars) {
                        assert!(x.position.distance(y.position) < 0.01);
                        assert!(x.rotation.angle_between(y.rotation) < 1e-3);
                        assert_eq!(
                            (x.id, x.kind, x.lap, x.checkpoint, x.place),
                            (y.id, y.kind, y.lap, y.checkpoint, y.place)
                        );
                        assert_eq!(x.wheels.is_some(), y.wheels.is_some());
                        if let (Some(a), Some(b)) = (x.wheels, y.wheels) {
                            assert_eq!(a.lights, b.lights);
                            for (p, q) in a.roll.iter().chain(&a.steer).zip(b.roll.iter().chain(&b.steer)) {
                                assert!((p - q).abs() < 1e-3);
                            }
                        }
                    }
                    assert_eq!(a.cars.len(), b.cars.len());
                }
                (Line::Input(a), Line::Input(b)) => assert!(a.same(b), "every input exact: {a:?} {b:?}"),
                _ => assert_eq!(&back, &l),
            }
        }
    }

    #[test]
    fn unknown_records_are_skipped_and_bad_ones_refused() {
        assert_eq!(Line::parse("Z something new"), Ok(None));
        assert_eq!(Line::parse("E 1 0.5 jumped 2 0 1.0"), Ok(None), "an event kind from a newer game");
        assert!(Line::parse("F 1 x").is_err());
        assert!(Line::parse("F 1 0.0 3 P 1 2").is_err());
        assert!(Line::parse("C 1 Q name").is_err());
        assert!(Line::parse("R 1 1 abc - -").is_err());
        assert!(Line::parse("L 1 COROLLA 0 1d:xyz").is_err());
        // A stream from before the wheels: its cars read without them, and a
        // newer stream's extra fields after the wheels are skipped.
        let old = Line::parse("F 1 0.000 3 R 1 2 3 0 0 0 1 5.0 0 0 1").unwrap().unwrap();
        let Line::Frame(f) = old else { panic!() };
        assert_eq!(f.cars[0].wheels, None);
        let newer = format!("{} 7 8 9", Line::Frame(Frame { tick: 1, time: 0.0, cars: vec![wheeled(1, 0.0)] }).write());
        let Line::Frame(f) = Line::parse(&newer).unwrap().unwrap() else { panic!() };
        assert_eq!(f.cars[0].wheels.unwrap().lights, LIGHT_HEAD | LIGHT_BRAKE);
        // Names keep to one line.
        let l = Line::Car(CarInfo { id: 1, kind: CarKind::Racer, name: "a|b\nc".into() });
        assert_eq!(l.write(), "C 1 R a b c");
    }

    #[test]
    fn samples_blend_between_ticks() {
        let a = wheeled(1, 0.0);
        let mut b = wheeled(1, 2.0);
        b.rotation = Quat::from_rotation_z(0.9);
        b.place = 1;
        let w = b.wheels.as_mut().unwrap();
        // Rolled past 2π: the short way round, not back over the turn.
        w.roll[1] = 0.1;
        w.lights = LIGHT_HEAD;
        let m = CarSample::lerp(&a, &b, 0.25);
        assert!((m.position.x - 0.5).abs() < 1e-5);
        assert!(m.rotation.angle_between(Quat::from_rotation_z(0.75)) < 1e-4);
        let r = m.wheels.unwrap().roll[1];
        let want = (6.2 + 0.25 * (0.1 + std::f32::consts::TAU - 6.2)).rem_euclid(std::f32::consts::TAU);
        assert!((r - want).abs() < 1e-4, "{r} {want}");
        // Counts and lights from the nearer tick.
        assert_eq!((m.place, m.wheels.unwrap().lights), (2, LIGHT_HEAD | LIGHT_BRAKE));
        let late = CarSample::lerp(&a, &b, 0.75);
        assert_eq!((late.place, late.wheels.unwrap().lights), (1, LIGHT_HEAD));
    }

    #[test]
    fn the_drive_channels_read_back_and_old_streams_have_none() {
        let line = Line::Frame(Frame { tick: 1, time: 0.0, cars: vec![driven(0, 1.0), wheeled(1, 2.0)] }).write();
        let Some(Line::Frame(f)) = Line::parse(&line).unwrap() else { panic!() };
        assert_eq!(f.cars[0].drive, driven(0, 1.0).drive);
        assert_eq!(f.cars[1].drive, None, "a car without the channels, in the same tick");
        // A stream of the first minor: the same car, its fields stop at the lights.
        let old = line.split('|').next().unwrap().split(' ').take(3 + 24).collect::<Vec<_>>().join(" ");
        let Some(Line::Frame(f)) = Line::parse(&old).unwrap() else { panic!() };
        assert!(f.cars[0].wheels.is_some() && f.cars[0].drive.is_none());
        // The pedals blend between ticks; the gear is the nearer tick's.
        let (a, mut b) = (driven(0, 0.0), driven(0, 1.0));
        let d = b.drive.as_mut().unwrap();
        (d.gear, d.throttle) = (4, 0.25);
        let m = CarSample::lerp(&a, &b, 0.25).drive.unwrap();
        assert_eq!((m.gear, m.throttle), (3, 0.625));
        assert_eq!(CarSample::lerp(&a, &b, 0.75).drive.unwrap().gear, 4);
        // The header's hash interval.
        let Some(Line::Header(h)) = Line::parse("OBSIM 1 schema=ob.run/1.1 mode=race hash=1").unwrap() else { panic!() };
        assert_eq!((h.hash_interval(), Header::default().hash_interval()), (1, StateHash::EVERY));
    }

    #[test]
    fn heading_follows_the_rotation() {
        let s = sample(0, CarKind::Player, 0.0);
        assert!((s.heading() - 0.7).abs() < 1e-5);
    }
}
