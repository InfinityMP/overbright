//! The public determinism check's scenario (issue #705, docs/developing/checks.md "The public determinism check"): a
//! synthetic car on a generated flat world, driven for a fixed script, one hash per tick. Nothing here reads the game's
//! files, `NFSU2_ROOT` or the player's folders: the car's handling record is written below, the world is a flat floor
//! ([`Region::flat`]) and the inputs are a fixed script. The same hashes must come out on every system the simulation
//! runs on (Linux, and the Windows build under Wine or on a hosted Windows runner).
//!
//! The values are made up for the check (a light front-drive coupe's order of magnitude), not the original's: they only
//! have to give a car that accelerates, steers, brakes and slides through the same code the game's cars use.
//!
//! One world per process: the collision query's stamp counters are process-wide, so a second world in the same process
//! would start from the first one's counters. The check runs one scenario in its own test binary.

use crate::{TickInputs, World, WorldSetup};
use glam::Vec3;
use ob_assets::car::{Car, car_type};
use ob_assets::world::World as Region;
use ob_core::detmath;
use ob_sim::drive::Controls;

/// Ticks of the script (20 s at 60 Hz).
pub const TICKS: u32 = 1200;
/// The tick length: 1/60 s, as the game's fixed step at 60 Hz.
pub const DT: f32 = 1.0 / 60.0;

fn put(r: &mut [u8], at: usize, values: &[f32]) {
    for (i, v) in values.iter().enumerate() {
        r[at + i * 4..at + i * 4 + 4].copy_from_slice(&v.to_le_bytes());
    }
}

/// The handling record of the check's car, in the layout the game's car table has (`ob_assets::car::car_type` reads it).
pub fn record() -> Vec<u8> {
    let mut r = vec![0u8; 0x900];
    r[..9].copy_from_slice(b"CHECKCOUP");
    r[0xC0..0xC5].copy_from_slice(b"CHECK");
    put(&mut r, 0x110, &[0.3, 0.0, 0.3]); // centre of mass
    // Wheels: front left, front right, rear right, rear left (x forward, y left, z up), radius, width.
    for (i, (x, y)) in [(1.2, 0.72), (1.2, -0.72), (-1.3, -0.74), (-1.3, 0.74)].into_iter().enumerate() {
        let r0 = 0x120 + i * 0x30;
        put(&mut r, r0, &[x, y, 0.1]);
        put(&mut r, r0 + 0x10, &[0.3, 0.2]);
    }
    put(&mut r, 0x1E0, &[12.0, 1.0, 1.0, 1.4, 1.2]); // front tyres
    put(&mut r, 0x200, &[12.0, 1.0, 1.0, 1.45, 1.2]); // rear tyres
    put(&mut r, 0x220, &[1.1, 3.9, 1.7, 1.3]); // mass (t), length, width, height
    put(&mut r, 0x230, &[0.45]);
    put(&mut r, 0x244, &[1.5]);
    put(&mut r, 0x258, &[1.6]);
    put(&mut r, 0x270, &[2.2]);
    put(&mut r, 0x280, &[4.8, 27.0, 5.1, 5.5, 20.0, 0.16, -0.15, 0.15]); // front suspension
    put(&mut r, 0x2A0, &[5.8, 35.0, 5.6, 5.5, 27.0, 0.165, -0.15, 0.05]); // rear suspension
    put(&mut r, 0x2C0, &[0.8, 500.0, 3.8, 3.8, 0.0, 0.04]); // gearbox: front drive
    r[0x2D8..0x2DC].copy_from_slice(&5u32.to_le_bytes());
    put(&mut r, 0x2DC, &[2.0]); // clutch rate
    put(&mut r, 0x2E0, &[-3.3, 0.0, 3.45, 1.87, 1.36, 1.05, 0.84, 0.0]); // reverse, neutral, five forward
    put(&mut r, 0x300, &[800.0, 6500.0, 7000.0, 0.0006]); // idle, redline, max rpm, crank inertia
    put(&mut r, 0x310, &[0.2, 0.26, 0.3, 0.34, 0.38, 0.36, 0.34, 0.32, 0.27]); // torque, kN m
    put(&mut r, 0x358, &[0.075, 0.16, 0.1]); // closed-throttle drag
    put(&mut r, 0x370, &[0.0, 0.141, 0.145, 0.0, 1.15, 0.47, 0.43, 0.55, 0.0, 2.5, 17.0, 0.0]);
    put(&mut r, 0x3A0, &[125.0]); // top speed, mph
    // Camera table: one far chase view.
    r[0x720..0x724].copy_from_slice(&1u32.to_le_bytes());
    r[0x730..0x732].copy_from_slice(&0u16.to_le_bytes());
    put(&mut r, 0x734, &[0.0]);
    put(&mut r, 0x738, &[3.0]);
    put(&mut r, 0x73C, &[-8.0]);
    r
}

/// The car of the check: the record above and nothing drawn.
pub fn car() -> Car {
    Car::bare("CHECKCOUP", car_type(&record(), 0))
}

/// The scripted inputs of tick `t`: settle, full throttle, a steering sweep from detmath's sine, the brakes, the handbrake
/// in a turn, part throttle.
pub fn controls(t: u32) -> Controls {
    let f = t as f32;
    match t {
        0..=59 => Controls::default(),
        60..=359 => Controls { throttle: 1.0, ..Default::default() },
        360..=599 => Controls { throttle: 0.8, steer: 0.6 * detmath::sin(f * 0.05), ..Default::default() },
        600..=719 => Controls { brake: 1.0, steer: 0.2, ..Default::default() },
        720..=839 => Controls { throttle: 0.7, steer: 0.5, handbrake: if t >= 780 { 1.0 } else { 0.0 }, ..Default::default() },
        _ => Controls { throttle: 0.6, steer: -0.4 * detmath::cos(f * 0.03), ..Default::default() },
    }
}

/// Every bit of the world's state the tick changed that a player could see or feel, as one 64-bit hash (FNV-1a over the
/// words).
pub fn state_hash(w: &World) -> u64 {
    let d = &w.drive;
    let s = &d.state;
    let words = s
        .position
        .to_array()
        .into_iter()
        .chain(s.orientation.to_array())
        .chain(s.velocity.to_array())
        .chain(s.spin.to_array())
        .chain([s.shown_rpm, d.clock])
        .map(f32::to_bits)
        .chain([d.world_clock.tick, w.rng.0]);
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for word in words {
        for k in 0..4 {
            h = (h ^ ((word >> (8 * k)) & 0xff) as u64).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}

/// What the scenario gave: the hash after each tick, and a few plain numbers that show the car really drove.
pub struct Run {
    pub hashes: Vec<u64>,
    /// The car's position at the end.
    pub end: Vec3,
    /// The fastest the car got, m/s.
    pub top_speed: f32,
    /// The highest the car got above the floor, m.
    pub highest: f32,
}

/// The scenario: the hash after each of the script's [`TICKS`] ticks. Run it once per process.
pub fn run() -> Run {
    let mut w = World::new(
        WorldSetup {
            region: "FLAT".into(),
            world: Region::flat(5000.0),
            car: car(),
            at: Vec3::new(0.0, 0.0, 0.5),
            heading: 0.0,
            camera_kind: ob_sim::chase::VIEW_ORDER[0],
            fov_offset: 0.0,
            clock: None,
            lens: None,
        },
        1,
    );
    let (mut top_speed, mut highest) = (0.0f32, 0.0f32);
    let hashes = (0..TICKS)
        .map(|t| {
            w.step(&TickInputs { controls: controls(t), dt: DT });
            top_speed = top_speed.max(w.drive.state.velocity.length());
            highest = highest.max(w.drive.state.position.z);
            state_hash(&w)
        })
        .collect();
    Run { hashes, end: w.drive.state.position, top_speed, highest }
}

/// One digest of all the tick hashes (FNV-1a over them).
pub fn digest(hashes: &[u64]) -> u64 {
    let mut h = 0xcbf2_9ce4_8422_2325u64;
    for x in hashes {
        for k in 0..8 {
            h = (h ^ ((x >> (8 * k)) & 0xff)).wrapping_mul(0x0000_0100_0000_01b3);
        }
    }
    h
}
