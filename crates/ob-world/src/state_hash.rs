//! The state hash: one definition of "the same world state", used by everything that compares runs (docs/modding/
//! asset-format/runs.md "Root hash", docs/developing/checks.md "Rate gate").
//!
//! The world is split into [`PARTS`]; each part's sub-hash is xxh3-64 over the exact bits of its state (floats by
//! their bits, integers little endian, in the fixed order of the functions below); the **root hash** is xxh3-64 over
//! the sub-hashes in [`PARTS`] order. The game (its update, a window's recording, a headless run) and a bare
//! [`World`](crate::World) (the world loop, a restored snapshot, a re-simulation) both build a [`StateView`] of what
//! they hold and call [`root_of`]: the same state gives the same root on either side, at every frame rate and on
//! every build (the parts read only simulation state; nothing here does float math).
//!
//! What the root covers is what the world crate holds: the shared generator, the world clock's tick, the scene's
//! frame, the player's car and camera, the race (clock, progress, every racer's generator, the replay's playback),
//! the rivals, the traffic and free roam's encounters and outrun. The game's own free-roam bookkeeping (its zone and
//! the free-roam game clock) stays with the developer columns until the world holds it. What only the window holds (the HUD, the front end, particles, the screen's visuals, the
//! env cube's schedule, the mixer) stays out: the game's developer columns (`NFSU2_STATE_HASH`) hash those on their
//! own, and a world without a window could never give them.
//!
//! Run files with the hash channel carry the root on each `H` line from `ob.run/1.5` ([`ROOT_SCHEMA_MINOR`]); the
//! `ob.run/1.4` root of 0.11 was the game's developer hash over the window's parts as well and compares with
//! nothing a world gives (`ob_map::tools::map::sim::format::RootKind`).
use glam::{Quat, Vec3};
use ob_sim::drive::{AiControls, CarState};
use xxhash_rust::xxh3::Xxh3;

use crate::encounters::Encounters;
use crate::player::Drive;
use crate::race::Race;
use crate::traffic::Traffic;

/// The names of the parts, in the order the root folds them.
pub const PARTS: [&str; 6] = ["world", "player", "race", "rivals", "traffic", "enc"];

/// The run file schema minor from which the `H` record's root column is this definition.
pub const ROOT_SCHEMA_MINOR: u32 = 5;

/// Bits of the state fed to a hasher.
pub trait Feed {
    /// A float by its bits.
    fn f(&mut self, v: f32);
    fn v3(&mut self, v: Vec3);
    fn q(&mut self, v: Quat);
    /// An integer (little endian u64).
    fn u(&mut self, v: u64);
}

impl Feed for Xxh3 {
    fn f(&mut self, v: f32) {
        self.update(&v.to_bits().to_le_bytes());
    }
    fn v3(&mut self, v: Vec3) {
        for c in v.to_array() {
            self.f(c);
        }
    }
    fn q(&mut self, v: Quat) {
        for c in v.to_array() {
            self.f(c);
        }
    }
    fn u(&mut self, v: u64) {
        self.update(&v.to_le_bytes());
    }
}

/// A car body's simulated state.
pub fn car(h: &mut Xxh3, s: &CarState) {
    h.v3(s.position);
    h.q(s.orientation);
    h.v3(s.velocity);
    h.v3(s.world_acceleration);
    h.v3(s.spin);
    h.v3(s.angular_momentum);
    h.f(s.rest_damping);
    h.u(u64::from(s.rest));
    h.f(s.handbrake_ramp);
    h.u(s.hop as u64);
    h.f(s.hop_timer);
    h.f(s.steer_degrees);
    h.f(s.last_gas);
    h.f(s.brake_input);
    h.f(s.rpm());
    let gear = s.melo.as_ref().map(|m| m.gear).or(s.drivetrain.as_ref().map(|d| d.gear)).unwrap_or(1);
    h.u(gear as u64);
    h.u(s.nitrous.map_or(u64::MAX, |t| t.left as u64));
}

/// An AI driver's controls.
pub fn ai(h: &mut Xxh3, c: &AiControls) {
    h.f(c.steer_degrees);
    h.f(c.gas);
    h.f(c.brake);
    h.f(c.handbrake);
    h.u(c.gear as u64);
    h.u(u64::from(c.nitrous));
}

/// The traffic's cars (bodies, lanes, controls).
pub fn traffic(h: &mut Xxh3, t: &Traffic) {
    h.u(t.cars.len() as u64);
    for c in &t.cars {
        car(h, &c.state);
        h.u(u64::from(c.lane.is_some()));
        h.u(u64::from(c.stopped));
        ai(h, &c.controls);
    }
}

/// Free roam's encounters and outrun (the career's street racers).
pub fn encounters(e: &mut Xxh3, x: &Encounters) {
    e.u(u64::from(x.state));
    e.u(u64::from(x.career));
    e.f(x.timer);
    e.u(x.target.map_or(u64::MAX, |t| t as u64));
    e.u(u64::from(x.icon) | u64::from(x.start) << 1 | u64::from(x.forward) << 2);
    e.f(x.clock);
    e.f(x.race_clock_from);
    e.u(u64::from(x.rng.0));
    e.u(u64::from(x.field.rng.0));
    e.u(x.throttle as u64);
    e.update(format!("{:?}", x.result).as_bytes());
    if let Some(o) = x.outrun.as_ref() {
        e.u(o.opponent as u64);
        e.f(o.clock);
        e.u(u64::from(o.start_tick));
        e.f(o.player);
        e.f(o.rival);
        e.u(u64::from(o.player_leads));
    }
    for k in &x.cars {
        e.u(u64::from(k.active) | u64::from(k.held) << 1 | u64::from(k.recovery_pending) << 2);
        if k.active {
            car(e, &k.state);
        }
        e.f(k.placed.unwrap_or(f32::NAN));
        e.f(k.done.unwrap_or(f32::NAN));
        e.u(k.belt_hold as u64);
        e.u(k.belt_block_ticks as u64);
        e.f(k.belt_rating);
    }
}

/// What the state hash reads: borrowed views of the simulation, the same whether a game or a [`World`](crate::World)
/// holds it.
#[derive(Clone, Copy, Default)]
pub struct StateView<'a> {
    /// The shared generator's state (`GameRng`).
    pub rng: u32,
    /// The player's drive (None before one is loaded).
    pub drive: Option<&'a Drive>,
    /// The race the world holds (running, paused or over at its results).
    pub race: Option<&'a Race>,
    /// The frame of the scene holding the cars (a shop's drive-in, a race's start or ending), when one plays.
    pub scene_frame: Option<f32>,
    /// Free roam only (no race held): its traffic and its encounters (the world's [`Roam`](crate::sim_world::Roam)).
    pub roam_traffic: Option<&'a Traffic>,
    pub roam_encounters: Option<&'a Encounters>,
}

/// A missing value's marker.
const NONE: u64 = u64::MAX;

/// The sub-hash of every part (see [`PARTS`]).
pub fn parts(v: &StateView) -> [u64; 6] {
    let mut w = Xxh3::new();
    w.u(u64::from(v.rng));
    w.u(v.drive.map_or(NONE, |d| u64::from(d.world_clock.tick)));
    w.f(v.scene_frame.unwrap_or(f32::NAN));
    let mut p = Xxh3::new();
    if let Some(d) = v.drive {
        car(&mut p, &d.state);
        p.v3(d.camera.position);
        p.f(d.camera.yaw);
        p.f(d.camera.pitch);
        p.f(d.clock);
        p.f(d.weather.amount);
    }
    let (mut r, mut rv, mut tr) = (Xxh3::new(), Xxh3::new(), Xxh3::new());
    if let Some(race) = v.race {
        r.f(race.timing.clock);
        r.f(race.racers.me.finished.unwrap_or(f32::NAN));
        r.f(race.racers.me.along);
        if let Some(l) = race.racers.me.laps.as_ref() {
            r.u(l.lap as u64);
            r.f(l.progress);
        }
        for x in &race.racers.rivals {
            car(&mut rv, &x.state);
            ai(&mut rv, &x.controls);
            rv.u(u64::from(x.rng.0));
            r.f(x.progress.along);
            r.f(x.progress.finished.unwrap_or(f32::NAN));
            if let Some(l) = x.progress.laps.as_ref() {
                r.u(l.lap as u64);
                r.f(l.progress);
            }
        }
        r.u(u64::from(race.racers.cars.rng.0));
        r.u(race.autopilot.as_ref().map_or(NONE, |a| u64::from(a.rng.0)));
        if let Some(pb) = race.replay.playback.as_ref() {
            r.u(pb.at as u64);
            r.f(pb.carry);
            r.f(pb.clock);
            r.u(u64::from(pb.frames));
            r.u(u64::from(pb.paused));
        }
    }
    let t = v.race.and_then(|r| r.racers.traffic.as_ref()).or(v.roam_traffic);
    if let Some(t) = t {
        traffic(&mut tr, t);
        tr.u(u64::from(t.field.rng.0));
    }
    let mut e = Xxh3::new();
    match v.roam_encounters {
        Some(x) => encounters(&mut e, x),
        None => e.u(NONE),
    }
    [w.digest(), p.digest(), r.digest(), rv.digest(), tr.digest(), e.digest()]
}

/// The root hash: xxh3-64 over the sub-hashes in [`PARTS`] order.
pub fn root(parts: &[u64; 6]) -> u64 {
    let mut h = Xxh3::new();
    for &p in parts {
        h.u(p);
    }
    h.digest()
}

/// The root hash of the state `v` shows.
pub fn root_of(v: &StateView) -> u64 {
    root(&parts(v))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_root_folds_the_parts_in_order() {
        let p = parts(&StateView::default());
        let mut q = p;
        q.swap(0, 1);
        assert_ne!(root(&p), root(&q), "the order counts");
        assert_eq!(root(&p), root_of(&StateView::default()));
        // The fold is fixed: the parts of an empty view and their root never change without a schema bump.
        assert_eq!(format!("{:016x}", root(&p)), EMPTY_ROOT, "the definition changed: bump ROOT_SCHEMA_MINOR");
    }

    /// The root of an empty view (no drive, no race, generator 0): pins the definition.
    const EMPTY_ROOT: &str = "a299fb3e9cca38ff";

    #[test]
    fn each_field_of_the_view_moves_its_own_part_only() {
        let base = StateView::default();
        let p0 = parts(&base);
        let cases: [(&str, StateView); 2] =
            [("world", StateView { rng: 1, ..base }), ("world", StateView { scene_frame: Some(2.0), ..base })];
        for (part, v) in cases {
            let p = parts(&v);
            for (i, name) in PARTS.iter().enumerate() {
                assert_eq!(p[i] != p0[i], *name == part, "{part}: {name} moved: {}", p[i] != p0[i]);
            }
        }
    }
}
