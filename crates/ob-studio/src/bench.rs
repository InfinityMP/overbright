//! The car test bench (docs/modding/studio.md, "Bench"): one car as the game has it and as a mod makes it, what it
//! does on a standing start, and two cars side by side. No window: the Bench page and the command line's `bench`
//! commands read these functions.
//!
//! The numbers are the game's own. A car's launch figures (0-60 and 0-100 mph, the quarter mile and its speed) are what
//! the garage shows and the race belt reads, worked out by `ob_assets::handling::launch_run`, the port of the game's
//! standing-start loop (0x5B06B0): 1/60 s steps from a standstill at full throttle with the game's own gear changes.
//! The loop does not look at a clock, so a launch gives the same figures however often a window draws; [`Playback`]
//! only decides how much of a finished launch is shown at a moment, and counts whole steps, so two different frame
//! rates that have run for the same time show the same step.
//!
//! A mod's car is held to the range the game's own cars use ([`crate::dyno::within`]) unless the mod turned on
//! "Beyond the original's limits": [`car`] puts a value outside the range back to its end for the figures and says how
//! many it held, so a launch is never shown for a car the dyno would have refused.

use ob_asset_format::records::{self as rec, File};
use ob_assets::car::CarType;
use ob_assets::handling::{self, LaunchStep, LaunchTimes};

use crate::cars::{self, Added};

/// Seconds in one launch step (the game's loop).
pub const STEP: f64 = 1.0 / 60.0;
/// Metres per second in miles per hour.
const MPH: f64 = 2.236_936;

/// Which version of a car.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Version {
    /// The game's own record.
    Original,
    /// The record with the mod's overlay on it (the original when the mod has none for the car).
    Mod,
}

/// A car as the bench works with it: its record, the car type the game builds from it and what was held.
#[derive(Clone, Debug)]
pub struct Car {
    pub name: String,
    /// The 0-60 and 0-100 mph factors its launch times are worked out with (the game's, by the car's place in its
    /// table; an added car's own, [`car_of`]).
    pub factors: [f32; 2],
    pub version: Version,
    pub record: Vec<u8>,
    pub kind: CarType,
    /// Values of the mod that were outside the game's range and are shown at its end (0 with the opt-in).
    pub held: Vec<String>,
}

/// The record of `name` as `version` has it; None when the game has no such car.
pub fn car(originals: &[Vec<u8>], mine: &File, name: &str, version: Version) -> Option<Car> {
    let index = originals.iter().position(|r| rec::record_name(rec::CAR, r) == name)?;
    let mut record = originals[index].clone();
    let mut held = Vec::new();
    if version == Version::Mod {
        for e in mine.entries.iter().filter(|e| e.record == name) {
            let Some(f) = rec::field(rec::CAR, &e.field) else { continue };
            let mut v = e.value;
            if !mine.beyond_limits
                && let Some((lo, hi)) = rec::limits(rec::CAR, &e.field, originals)
                && (v < lo - 1e-9 || v > hi + 1e-9)
            {
                v = v.clamp(lo, hi);
                held.push(f.label.clone());
            }
            rec::write(f, &mut record, v);
        }
    }
    // The set-up the game runs on a stock car (0x5AC500): the turbo curve joins the torque and the inertia follows
    // the mass.
    ob_assets::performance::upgrade(&mut record, &[], &|_| false);
    let kind = ob_assets::car::car_type(&record, index);
    Some(Car { name: name.to_string(), factors: handling::launch_factors(index), version, record, kind, held })
}

/// [`car`], where `name` can also be a car the mod adds (`added`; `originals` then holds its record,
/// [`crate::records::with_added_cars`]): its factors are its own where the mod gives them, else those of the game's car
/// it is a copy of. Its original is the copied record with the game's factors.
pub fn car_of(originals: &[Vec<u8>], mine: &File, added: &Added, name: &str, version: Version) -> Option<Car> {
    let mut c = car(originals, mine, name, version)?;
    if let Some(base) = cars::base_of(added, name) {
        let index = originals.iter().position(|r| rec::record_name(rec::CAR, r) == base)?;
        c.factors = handling::launch_factors(index);
        if version == Version::Mod {
            let own = cars::tables_of(added, name);
            c.factors = [own.zero_60_factor.unwrap_or(c.factors[0]), own.zero_100_factor.unwrap_or(c.factors[1])];
        }
    }
    Some(c)
}

/// The names of the cars, in the game's order.
pub fn names(originals: &[Vec<u8>]) -> Vec<String> {
    crate::dyno::names(originals)
}

/// One step of a launch, in the units a person reads.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sample {
    pub t: f64,
    pub mph: f64,
    pub metres: f64,
    /// 1 = first gear.
    pub gear: usize,
    pub rpm: f64,
    pub shifting: bool,
}

/// A finished launch: every step the game's loop walked, and its figures.
#[derive(Clone, Debug, PartialEq)]
pub struct Launch {
    /// Every step as the loop walked it, `t` the loop's own seconds ([`Launch::seconds`] has the car's).
    pub samples: Vec<Sample>,
    pub times: LaunchTimes,
    /// The car's 0-60 and 0-100 mph factors.
    factors: [f32; 2],
}

/// The standing start of `car`, run to the end of the game's loop (all four figures known, or the loop's own limit).
pub fn launch(car: &Car) -> Launch {
    let mut samples = Vec::new();
    let times = handling::launch_run_by(&car.kind.handling, car.factors, |s: &LaunchStep| {
        // The game's own loop may run a million steps for a car without figures; the picture keeps the first minute.
        if samples.len() < 60 * 60 {
            samples.push(Sample {
                t: f64::from(s.t),
                mph: f64::from(s.v) * MPH,
                metres: f64::from(s.x),
                gear: s.gear.saturating_sub(1),
                rpm: f64::from(s.rpm),
                shifting: s.shifting,
            });
        }
    });
    Launch { samples, times, factors: car.factors }
}

impl Launch {
    /// The step at 60 and at 100 mph (the first sample at or over it), for the markers.
    pub fn at_mph(&self, mph: f64) -> Option<&Sample> {
        self.samples.iter().find(|s| s.mph >= mph)
    }

    /// When the car is at `mph`, `t` of the loop's seconds in. The game multiplies the loop's time to 60 and to 100 mph by
    /// the car's own factors before it shows them (`handling::launch_run_by`), so the bare loop is up to a third too fast
    /// beside its figures. A graph of the run takes the same factors: the first up to 60 mph, the second from 100 on,
    /// and between the two a straight mix, which is Studio's own (the game has no figure there).
    pub fn seconds(&self, t: f64, mph: f64) -> f64 {
        let [a, b] = self.factors.map(|f| if f > 0.0 { f64::from(f) } else { 1.0 });
        t * (a + (b - a) * ((mph - 60.0) / 40.0).clamp(0.0, 1.0))
    }

    /// Where the gears change: (the gear it leaves, the loop's seconds, mph).
    pub fn shifts(&self) -> Vec<(usize, f64, f64)> {
        self.samples.windows(2).filter(|w| w[1].gear != w[0].gear).map(|w| (w[0].gear, w[0].t, w[0].mph)).collect()
    }
}

/// How much of a finished launch a window shows. It counts whole 1/60 s steps of the time it was given, so the step
/// shown depends on how much time went by and never on how it was cut into frames.
#[derive(Clone, Debug, Default)]
pub struct Playback {
    seconds: f64,
}

impl Playback {
    /// `dt` more seconds (a frame's time; any size, a stall too).
    pub fn advance(&mut self, dt: f64) {
        self.seconds += dt.max(0.0);
    }

    /// Whole steps shown.
    pub fn steps(&self) -> usize {
        // The same sum in a different order may land a hair under a whole step.
        (self.seconds / STEP + 1e-6).floor() as usize
    }

    /// The time shown, as a whole (a window that knows its own clock gives it, so frame times never add up).
    pub fn set(&mut self, seconds: f64) {
        self.seconds = seconds.max(0.0);
    }

    pub fn seconds(&self) -> f64 {
        self.seconds
    }

    pub fn restart(&mut self) {
        self.seconds = 0.0;
    }

    /// The samples of `launch` shown.
    pub fn shown<'a>(&self, launch: &'a Launch) -> &'a [Sample] {
        &launch.samples[..self.steps().min(launch.samples.len())]
    }

    pub fn finished(&self, launch: &Launch) -> bool {
        self.steps() >= launch.samples.len()
    }
}

/// What a car does, in the game's own numbers.
#[derive(Clone, Debug, PartialEq)]
pub struct Figures {
    pub name: String,
    pub zero_60: f64,
    pub zero_100: f64,
    pub quarter: f64,
    pub quarter_mph: f64,
    /// The game's computed top speed, mph.
    pub top_mph: f64,
    pub peak_hp: f64,
    pub peak_hp_rpm: f64,
    pub peak_nm: f64,
    pub peak_nm_rpm: f64,
    pub mass_kg: f64,
    pub redline: f64,
    pub gears: usize,
    /// Speed at the first up-shift, mph.
    pub first_shift_mph: f64,
    /// The performance class, 0 (fastest) to 3.
    pub class: usize,
}

/// The torque (N m) and power (hp) of `car`'s engine over its rpm range, `n` + 1 points.
pub fn engine_curve(car: &Car, n: usize) -> Vec<(f64, f64, f64)> {
    let e = &car.kind.handling.engine;
    (0..=n)
        .map(|i| {
            let rpm = f64::from(e.idle_rpm) + f64::from(e.max_rpm - e.idle_rpm) * i as f64 / n.max(1) as f64;
            let nm = f64::from(e.torque.at(rpm as f32)) * 1000.0;
            (rpm, nm, nm / 1000.0 * rpm / crate::dyno::RPM_PER_RAD_S * crate::dyno::HP_PER_KW)
        })
        .collect()
}

pub fn figures(car: &Car) -> Figures {
    let h = &car.kind.handling;
    let l = handling::launch_run_by(h, car.factors, |_| {});
    let curve = engine_curve(car, 200);
    let best = |f: fn(&(f64, f64, f64)) -> f64| {
        curve.iter().max_by(|a, b| f(a).total_cmp(&f(b))).map(|p| (p.0, f(p))).unwrap_or((0.0, 0.0))
    };
    let (nm_rpm, nm) = best(|p| p.1);
    let (hp_rpm, hp) = best(|p| p.2);
    let (up, _) = handling::shift_points(h);
    let first = up.get(2).copied().unwrap_or(0.0);
    let g = &h.gearbox;
    let split = f64::from(g.rear_split);
    let final_drive = split * f64::from(g.final_drive_rear) + (1.0 - split) * f64::from(g.final_drive_front);
    let radius = (1.0 - split) * f64::from(h.wheel_radii[0]) + split * f64::from(h.wheel_radii[1]);
    let ratio = f64::from(g.ratios.get(2).copied().unwrap_or(0.0));
    let first_shift_mph = if ratio.abs() < 1e-6 || final_drive.abs() < 1e-6 {
        0.0
    } else {
        f64::from(first) / (crate::dyno::RPM_PER_RAD_S * ratio * final_drive) * radius * MPH
    };
    Figures {
        name: car.name.clone(),
        zero_60: f64::from(l.zero_60),
        zero_100: f64::from(l.zero_100),
        quarter: f64::from(l.quarter),
        quarter_mph: f64::from(l.quarter_speed) * MPH,
        top_mph: f64::from(h.computed_top_speed) * MPH,
        peak_hp: hp,
        peak_hp_rpm: hp_rpm,
        peak_nm: nm,
        peak_nm_rpm: nm_rpm,
        mass_kg: f64::from(h.mass) * 1000.0,
        redline: f64::from(h.engine.redline_rpm),
        gears: g.ratios.len().saturating_sub(2),
        first_shift_mph,
        class: h.performance_class,
    }
}

/// Whether a bigger number is better.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Better {
    Higher,
    Lower,
    /// Neither: a different car, not a better one.
    Neither,
}

/// One row of the numbers of two cars.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The row's id (the command line's `rows` and the window's words are keyed by it).
    pub id: &'static str,
    pub a: f64,
    pub b: f64,
    pub better: Better,
    /// Decimals the number is shown with.
    pub decimals: usize,
}

impl Row {
    /// B minus A.
    pub fn delta(&self) -> f64 {
        self.b - self.a
    }

    /// B is better than A, worse, or the same to the row's shown precision.
    pub fn tone(&self) -> Tone {
        let q = 10f64.powi(self.decimals as i32);
        let d = ((self.b - self.a) * q).round() / q;
        match (d == 0.0, d > 0.0, self.better) {
            (true, _, _) | (_, _, Better::Neither) => Tone::Same,
            (_, true, Better::Higher) | (_, false, Better::Lower) => Tone::Better,
            _ => Tone::Worse,
        }
    }
}

/// How a change reads to a player.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Better,
    Worse,
    Same,
}

/// The rows, in the order the page and the command line show them.
pub fn rows(a: &Figures, b: &Figures) -> Vec<Row> {
    let r = |id, a, b, better, decimals| Row { id, a, b, better, decimals };
    vec![
        r("zero_60", a.zero_60, b.zero_60, Better::Lower, 2),
        r("zero_100", a.zero_100, b.zero_100, Better::Lower, 2),
        r("quarter", a.quarter, b.quarter, Better::Lower, 2),
        r("quarter_mph", a.quarter_mph, b.quarter_mph, Better::Higher, 1),
        r("top_mph", a.top_mph, b.top_mph, Better::Higher, 0),
        r("peak_hp", a.peak_hp, b.peak_hp, Better::Higher, 0),
        r("peak_nm", a.peak_nm, b.peak_nm, Better::Higher, 0),
        r("mass_kg", a.mass_kg, b.mass_kg, Better::Lower, 0),
        r("redline", a.redline, b.redline, Better::Neither, 0),
        r("gears", a.gears as f64, b.gears as f64, Better::Neither, 0),
        r("first_shift_mph", a.first_shift_mph, b.first_shift_mph, Better::Neither, 0),
        r("class", a.class as f64, b.class as f64, Better::Lower, 0),
    ]
}

/// What a row means in play: the strip's lines, the rows that differ, biggest effect first.
pub const PLAY: &[&str] =
    &["zero_60", "zero_100", "quarter", "top_mph", "class", "first_shift_mph", "mass_kg", "peak_hp"];

/// The rows that differ (to their shown precision) and that a player feels, as the strip lists them.
pub fn what_changed(rows: &[Row]) -> Vec<Row> {
    PLAY.iter().filter_map(|id| rows.iter().find(|r| r.id == *id)).filter(|r| r.tone() != Tone::Same).cloned().collect()
}

/// The other values of two cars' records that differ, by group (the dyno's own values are in the rows above):
/// (group, how many fields).
pub fn other_changes(a: &Car, b: &Car) -> Vec<(&'static str, usize)> {
    let mut groups: Vec<(&'static str, usize)> = Vec::new();
    for f in rec::catalog(rec::CAR) {
        // The engine and gearbox are the dyno's rows, mass and drag have their own; the inertia follows the mass.
        if f.key.starts_with("engine.")
            || f.key.starts_with("gearbox.")
            || f.key.starts_with("inertia.")
            || f.key == "mass"
            || f.key == "aero.drag"
        {
            continue;
        }
        if rec::read(f, &a.record) != rec::read(f, &b.record) {
            match groups.iter_mut().find(|g| g.0 == f.group) {
                Some(g) => g.1 += 1,
                None => groups.push((f.group, 1)),
            }
        }
    }
    groups
}

/// A car's body for the turntable and the side-by-side: the box it fits in and where its wheels are, in metres.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Hull {
    /// Length, width, height.
    pub size: [f32; 3],
    /// Wheel centres (front left, front right, rear right, rear left) and their radius and width.
    pub wheels: [[f32; 3]; 4],
    pub radius: [f32; 4],
    pub width: [f32; 4],
    pub centre_of_mass: [f32; 3],
}

pub fn hull(car: &Car) -> Hull {
    let h = &car.kind.handling;
    Hull {
        size: h.dimensions,
        wheels: std::array::from_fn(|i| car.kind.wheels[i].position.to_array()),
        radius: std::array::from_fn(|i| car.kind.wheels[i].radius),
        width: std::array::from_fn(|i| car.kind.wheels[i].width),
        centre_of_mass: h.centre_of_mass,
    }
}

#[cfg(test)]
#[path = "bench_tests.rs"]
mod tests;
