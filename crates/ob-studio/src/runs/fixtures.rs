//! Recorded runs made in code, for the tests of the crates that read runs (not part of any program).

use glam::{Quat, Vec3};

use super::format::{Input, AiSample, CarInfo, CarKind, CarLook, CarSample, Drive, Event, EventKind, Frame, Header, Line, ResultRow, StateHash};
use super::record::Recording;

/// A recorded sprint along y = 0 (x = 20 m/s × t): racer 1 stops at
/// x = 200 from 10 s and never moves again; racer 2 hits the mod's lamp at
/// x = 400 at 20 s and passes over checkpoint 2; the player's slot leaves
/// the road (y = 40) from 30 to 34 s. `start_crash`: racer 2 also hits a
/// wall 1.5 s after the green at its grid spot.
pub fn lines(seed: u64, prop_crash: bool, start_crash: bool) -> Vec<Line> {
    let mut r = Vec::new();
    r.push(Line::Header(Header { version: 1, seed, race: "r".into(), checkpoints: 4, ..Default::default() }));
    for (id, kind, name) in [(0, CarKind::Player, ""), (1, CarKind::Racer, "Civic"), (2, CarKind::Racer, "Golf")] {
        r.push(Line::Car(CarInfo { id, kind, name: name.into() }));
    }
    let pos = |id: u32, t: f32| -> (Vec3, f32) {
        let t0 = t.max(0.0);
        match id {
            1 if t0 >= 10.0 => (Vec3::new(200.0, 0.0, 0.0), 0.0),
            0 if (30.0..=34.0).contains(&t0) => (Vec3::new(20.0 * t0, 40.0, 0.0), 20.0),
            _ => (Vec3::new(20.0 * t0 - 10.0 * id as f32, 0.0, 0.0), if t < 0.0 { 0.0 } else { 20.0 }),
        }
    };
    let mut tick = 0;
    let mut t = -1.0f32;
    while t <= 60.0 {
        let cars = (0..3)
            .map(|id| {
                let (p, v) = pos(id, t);
                CarSample {
                    id,
                    kind: if id == 0 { CarKind::Player } else { CarKind::Racer },
                    position: p,
                    rotation: Quat::IDENTITY,
                    speed: v,
                    lap: 0,
                    checkpoint: 0,
                    place: id + 1,
                    wheels: None,
                    drive: None,
                }
            })
            .collect();
        r.push(Line::Frame(Frame { tick, time: t, cars }));
        tick += 15;
        t += 0.25;
    }
    let ev = |time: f32, kind, car, checkpoint, value| {
        Line::Event(Event { tick: ((time + 1.0) * 60.0) as u64, time, kind, car, checkpoint, value })
    };
    r.push(ev(0.0, EventKind::Start, 0, 0, 0.0));
    if start_crash {
        r.push(ev(1.5, EventKind::Crash, 2, 1, 8.0));
    }
    r.push(ev(5.0, EventKind::Checkpoint, 1, 1, 0.0));
    r.push(ev(5.0, EventKind::Checkpoint, 2, 1, 0.0));
    r.push(ev(8.0, EventKind::Checkpoint, 1, 2, 0.0));
    r.push(ev(14.0, EventKind::Stuck, 1, 3, 4.0));
    if prop_crash {
        r.push(ev(20.0, EventKind::Crash, 2, 2, 10.0));
        r.push(ev(25.0, EventKind::Checkpoint, 2, 3, 0.0));
    }
    r.push(ev(50.0, EventKind::Finish, 0, 0, 50.0));
    r.push(ev(58.0, EventKind::Finish, 2, 0, 58.0));
    for (car, place, time) in [(0, 1, Some(50.0)), (2, 2, Some(58.0)), (1, 0, None)] {
        r.push(Line::Result(ResultRow { car, place, time, best: None, laps: Vec::new() }));
    }
    r.push(Line::End("limit".into()));
    r
}

/// A race the cars drive against: `hz` frames a second (the same race at any rate), every racer driving
/// backward along y = 0 (x = -20 m/s × t), racers 1 and 2 reported wrong way at 6 s (before checkpoint 1);
/// `all`: the player's slot too (else only racers 1 and 2 of three, still most of them).
pub fn against_lines(seed: u64, hz: u32, all: bool) -> Vec<Line> {
    let mut r = Vec::new();
    r.push(Line::Header(Header { version: 1, seed, race: "r".into(), checkpoints: 4, ..Default::default() }));
    for (id, kind, name) in [(0, CarKind::Player, ""), (1, CarKind::Racer, "Civic"), (2, CarKind::Racer, "Golf")] {
        r.push(Line::Car(CarInfo { id, kind, name: name.into() }));
    }
    let per = 60 / hz.min(60).max(1);
    for k in 0..=(20 * hz) {
        let t = k as f32 / hz as f32;
        let cars = (0..3)
            .map(|id| CarSample {
                id,
                kind: if id == 0 { CarKind::Player } else { CarKind::Racer },
                position: Vec3::new(-20.0 * t - 10.0 * id as f32, 0.0, 0.0),
                rotation: Quat::IDENTITY,
                speed: 20.0,
                lap: 0,
                checkpoint: 0,
                place: id + 1,
                wheels: None,
                drive: None,
            })
            .collect();
        r.push(Line::Frame(Frame { tick: (k * per) as u64, time: t, cars }));
    }
    let ev = |time: f32, kind, car, checkpoint, value| {
        Line::Event(Event { tick: (time * 60.0) as u64, time, kind, car, checkpoint, value })
    };
    r.push(ev(0.0, EventKind::Start, 0, 0, 0.0));
    for car in if all { vec![0, 1, 2] } else { vec![1, 2] } {
        r.push(ev(6.0, EventKind::WrongWay, car, 1, 0.0));
    }
    r.push(Line::End("limit".into()));
    r
}

pub fn against(seed: u64, hz: u32, all: bool) -> Recording {
    let mut r = Recording::default();
    for l in against_lines(seed, hz, all) {
        r.push(l);
    }
    r
}

pub fn race(seed: u64, prop_crash: bool, start_crash: bool) -> Recording {
    let mut r = Recording::default();
    for l in lines(seed, prop_crash, start_crash) {
        r.push(l);
    }
    r
}


/// A recorded drive of the player's slot with the drive channels and the state hash of every tick: 120 ticks along
/// y = 0, 2nd gear for the first second and 3rd after, full throttle, the brake from 1.5 s, the wheel turned right
/// from 1 s. The hashes are `seed`-based; from tick `parts_at` they differ from the run of any other `seed`.
pub fn driven(seed: u64, parts_at: u64) -> Vec<Line> {
    let mut r = vec![Line::Header(Header {
        version: 1,
        seed,
        hash_every: 1,
        race: "r".into(),
        math: super::format::MATH,
        ..Default::default()
    })];
    r.push(Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Peugeot 206".into() }));
    r.push(Line::Look(CarLook { id: 0, model: "PEUGOT206".into(), camber_bits: 0, parts: Vec::new() }));
    for tick in 0..120u64 {
        let t = tick as f32 / 60.0;
        let car = CarSample {
            id: 0,
            kind: CarKind::Player,
            position: Vec3::new(10.0 * t, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            speed: 10.0,
            lap: 0,
            checkpoint: 0,
            place: 1,
            wheels: Some(Default::default()),
            drive: Some(Drive {
                gear: if tick < 60 { 2 } else { 3 },
                rpm: 3000.0 + tick as f32 * 10.0,
                throttle: 1.0,
                brake: if t >= 1.5 { 0.5 } else { 0.0 },
                handbrake: 0.0,
                steer: if t >= 1.0 { 0.25 } else { 0.0 },
                nitrous: false,
            }),
        };
        r.push(Line::Frame(Frame { tick, time: t, cars: vec![car] }));
        let hash = if tick >= parts_at { 1_000_000 * seed + tick } else { tick };
        r.push(Line::Hash { tick, hash: StateHash(hash), root: None });
    }
    r.push(Line::End("quit".into()));
    r
}

/// A complete recorded drive of the player's slot along y = 0 from x = 0 to x = `length` m at 20 m/s, the clock from 0
/// (a race of track `track` when it is not 0): the line a race can be made from.
pub fn line(length: f32, track: u16) -> Vec<Line> {
    let race = if track == 0 { String::new() } else { "r".into() };
    let mut r = vec![Line::Header(Header { version: 1, seed: 1, race, track, laps: 1, ..Default::default() })];
    r.push(Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Peugeot 206".into() }));
    r.push(Line::Look(CarLook { id: 0, model: "PEUGOT206".into(), camber_bits: 0, parts: Vec::new() }));
    let ticks = (length / 20.0 * 60.0) as u64;
    for tick in 0..=ticks {
        let t = tick as f32 / 60.0;
        let car = CarSample {
            id: 0,
            kind: CarKind::Player,
            position: Vec3::new(20.0 * t, 0.0, 0.0),
            rotation: Quat::IDENTITY,
            speed: 20.0,
            lap: 0,
            checkpoint: 0,
            place: 1,
            wheels: Some(Default::default()),
            drive: None,
        };
        r.push(Line::Frame(Frame { tick, time: t, cars: vec![car] }));
    }
    r.push(Line::End("quit".into()));
    r
}

/// [`lines`] with the AI channel: at every frame racers 1 and 2 say what they do. Racer 1 drives the line, passes
/// from 5 s to 8 s and blocks after; racer 2 drives the line and recovers from 20 s to 22 s. The target speed is
/// 20 m/s (25 m/s while passing), the aim 30 m ahead.
pub fn ai_lines(seed: u64) -> Vec<Line> {
    let mut out = Vec::new();
    for l in lines(seed, true, false) {
        let at = match &l {
            Line::Frame(f) => Some((f.tick, f.time, f.cars.iter().map(|c| (c.id, c.position)).collect::<Vec<_>>())),
            _ => None,
        };
        out.push(l);
        let Some((tick, time, cars)) = at else { continue };
        for (car, position) in cars.into_iter().filter(|c| c.0 != 0) {
            let action = match car {
                1 if (5.0..8.0).contains(&time) => "pass",
                1 if time >= 8.0 => "block",
                2 if (20.0..22.0).contains(&time) => "recover",
                _ => "just-drive",
            };
            out.push(Line::Ai(AiSample {
                tick,
                car,
                action: action.into(),
                goal: "race".into(),
                target_speed: if action == "pass" { 25.0 } else { 20.0 },
                aim: Some(position + Vec3::new(30.0, 0.0, 0.0)),
            }));
        }
    }
    out
}

/// A complete run (with its inputs and a hash at every tick) of the player's slot over `secs` seconds at `mps` m/s,
/// swerving `swerve` m sideways from 4 s; checkpoints every third of the way, the finish at the end.
pub fn sprint(mps: f32, swerve: f32, secs: u64) -> Vec<Line> {
    let mut r = vec![Line::Header(Header {
        version: 1,
        seed: 1,
        hash_every: 1,
        race: "r".into(),
        track: 1,
        laps: 1,
        checkpoints: 2,
        math: super::format::MATH,
        ..Default::default()
    })];
    r.push(Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Me".into() }));
    r.push(Line::Look(CarLook { id: 0, model: "PEUGOT206".into(), camber_bits: 0, parts: Vec::new() }));
    for tick in 0..secs * 60 {
        let t = tick as f32 / 60.0;
        r.push(Line::Input(Input { tick, dt: 1.0 / 60.0, throttle: 1.0, ..Default::default() }));
        let y = if t > 4.0 { swerve } else { 0.0 };
        let car = CarSample {
            id: 0,
            kind: CarKind::Player,
            position: Vec3::new(mps * t, y, 0.0),
            rotation: Quat::IDENTITY,
            speed: mps,
            lap: 0,
            checkpoint: 0,
            place: 1,
            wheels: Some(Default::default()),
            drive: None,
        };
        r.push(Line::Frame(Frame { tick, time: t, cars: vec![car] }));
        r.push(Line::Hash { tick, hash: StateHash(tick * 31 + (mps * 100.0) as u64 + (swerve * 7.0) as u64), root: None });
    }
    let ev = |time: f32, kind, checkpoint, value| {
        Line::Event(Event { tick: (time * 60.0) as u64, time, kind, car: 0, checkpoint, value })
    };
    let third = secs as f32 / 3.0 * (20.0 / mps);
    r.push(ev(0.0, EventKind::Start, 0, 0.0));
    r.push(ev(third, EventKind::Checkpoint, 1, 0.0));
    r.push(ev(2.0 * third, EventKind::Checkpoint, 2, 0.0));
    let end = secs as f32 * 20.0 / mps;
    r.push(ev(end, EventKind::Finish, 0, end));
    r.push(Line::End("finish".into()));
    r
}

