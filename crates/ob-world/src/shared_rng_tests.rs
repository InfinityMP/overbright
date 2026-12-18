//! The shared generator (the original's 0x7EA624, `World::rng`) and what a run compares (docs/developing/verify.md
//! "Runs with sound"). The game's sound draws on it (natively: the audio objects' Rand_Int / Rand_Float), the world
//! crate has no sound, and a verifier re-simulates a run recorded with sound on the world alone. That is only sound
//! while nothing a run file compares reads the shared generator: during a play its readers are the camera director,
//! the weather's gusts and lens drops and the hull support's visit stamp, none of which reaches a car, an event or a
//! result. These tests change the generator's state before every tick and require every line of the run file to stay
//! the same, as a run is compared (`ob-verify`'s `comparable`: an `H` record without its root column). The root column
//! covers the shared generator itself (`state_hash`'s `world` part, as the game's own hash does), so it moves with the
//! generator and nothing else: every part but `world` stays, and `world` too with the generator held aside. If one
//! fails, a gameplay read was wired to the shared generator: then runs recorded with sound cannot be re-simulated on
//! the world alone and `ob-verify` must refuse them again.
use crate::stream::{Channels, Streamer};
use crate::world_loop::{Presses, RecordedTick};
use crate::{World, WorldSetup};
use ob_core::frame_clock::TickClock;
use ob_map::tools::map::sim::format::{ACT_CAMERA, ACT_SHIFT_UP, Input, SimMode};

/// The public determinism check's flat world with its synthetic car (`public_check`: no game files).
fn flat_world() -> World {
    World::new(
        WorldSetup {
            region: "FLAT".into(),
            world: ob_assets::world::World::flat(5000.0),
            car: crate::public_check::car(),
            at: glam::Vec3::new(0.0, 0.0, 0.5),
            heading: 0.0,
            camera_kind: ob_sim::chase::VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        1,
    )
}

/// A run file as a re-simulation compares it: every `H` record without its root column (`ob-verify`'s `comparable`).
pub(crate) fn without_root(run: &str) -> String {
    run.lines()
        .map(|l| match l.starts_with("H ") {
            true => l.match_indices(' ').nth(2).map_or(l, |(i, _)| &l[..i]),
            false => l,
        })
        .collect::<Vec<_>>()
        .join("\n")
}

/// The state hash's parts of `w` with the shared generator held aside: what the root covers besides the generator.
pub(crate) fn parts_but_the_generator(w: &World) -> [u64; 6] {
    crate::state_hash::parts(&crate::state_hash::StateView { rng: 0, ..w.state_view() })
}

/// A different value for every tick (a stand-in for any number of sound draws made in between).
pub(crate) fn perturbation(tick: u64) -> u32 {
    (tick as u32).wrapping_add(1).wrapping_mul(0x9E37_79B9) ^ 0x5bd1_e995
}

/// The check's drive (its scripted controls, a shift up and camera presses) for `ticks` ticks of frames drawn at
/// `fps`, every channel written; `perturb`: the shared generator changed before every tick. Also the state hash's
/// parts of every tick with the generator held aside.
fn run(ticks: u64, fps: u32, perturb: bool) -> (String, Vec<[u64; 6]>) {
    let mut w = flat_world();
    let mut out = Streamer::with_channels(Vec::new(), Channels { drive: true, hash: true, inputs: true, ai: false });
    out.windowed = true;
    let mut clock = TickClock::default();
    let mut n = 0u64;
    let mut parts = Vec::new();
    'frames: loop {
        let units = clock.units_of_secs(1.0 / fps as f32);
        let mut frame = clock.begin(units);
        while let Some(dt) = clock.tick(&mut frame, w.tick_rate()) {
            if perturb {
                w.rng.0 ^= perturbation(n);
            }
            let controls = crate::public_check::controls(n as u32);
            let acts = match n % 300 {
                200 => ACT_SHIFT_UP,
                100 => ACT_CAMERA,
                _ => 0,
            };
            w.replay_tick(&RecordedTick { dt, controls, held: 0, presses: Presses::of_acts(acts) }, None, 0);
            out.input = Some(Input {
                tick: n,
                dt,
                throttle: controls.throttle,
                brake: controls.brake,
                handbrake: controls.handbrake,
                steer: controls.steer,
                wheel: None,
                nitrous: controls.nitrous,
                held: 0,
                acts,
            });
            assert_eq!(out.step(&w.stream_in(), SimMode::World, dt).unwrap(), None);
            parts.push(parts_but_the_generator(&w));
            n += 1;
            if n == ticks {
                break 'frames;
            }
        }
    }
    out.end("quit").unwrap();
    (String::from_utf8(out.out).unwrap(), parts)
}

/// No game files: the check's drive with the shared generator changed every tick writes the same run file, line for
/// line as a run is compared, at 30, 60, 120 and 200 fps; the root column differs (it covers the generator) and only
/// by the generator: every part of the state hash is the same with it held aside.
#[test]
fn the_shared_generator_reaches_nothing_a_run_compares() {
    for fps in [30, 60, 120, 200] {
        let (plain, plain_parts) = run(1200, fps, false);
        let (perturbed, perturbed_parts) = run(1200, fps, true);
        assert!(plain.lines().filter(|l| l.starts_with("H ")).count() >= 1200, "a state hash every tick");
        assert!(plain.lines().filter(|l| l.starts_with("I ")).count() == 1200, "the inputs every tick");
        assert!(plain.lines().any(|l| l.starts_with("H ") && l.split(' ').count() == 4), "the root column");
        assert_ne!(plain, perturbed, "{fps} fps: the root column covers the shared generator");
        let (plain, perturbed) = (without_root(&plain), without_root(&perturbed));
        let first = plain.lines().zip(perturbed.lines()).position(|(a, b)| a != b);
        assert_eq!(
            first.map(|i| (plain.lines().nth(i), perturbed.lines().nth(i))),
            None,
            "{fps} fps: the first line the shared generator changed"
        );
        assert_eq!(plain.lines().count(), perturbed.lines().count(), "{fps} fps");
        let first = plain_parts.iter().zip(&perturbed_parts).position(|(a, b)| a != b);
        let moved = first.map(|t| {
            let names = crate::state_hash::PARTS.iter().enumerate();
            (t, names.filter(|(i, _)| plain_parts[t][*i] != perturbed_parts[t][*i]).map(|(_, n)| *n).collect::<Vec<_>>())
        });
        assert_eq!(moved, None, "{fps} fps: the first tick and the parts of the root the shared generator moved");
    }
}
