//! The AI's shared numbers (issue #92, slice 2): the tuning record and the rating bounds of the AI data in the layout the
//! engine's readers take (`ob_sim::ai::route::AiTuning`, `ob_sim::opponents::Bounds`, `ClassCurves`), from numbers made
//! up here. They give a racer that follows its route at the road's own pace; they are not the original's tuning.

use crate::chunks::{Out, f32s, put_f32, put_u32};

/// `0x34B00`: the tuning record (0xAE0 bytes).
fn tuning() -> Vec<u8> {
    let mut t = vec![0u8; 0xAE0];
    // Ten catch-up curves of 11 points (x: the gap in m, y: the bonus), all flat at 0.
    for c in 0..10 {
        for i in 0..11 {
            put_f32(&mut t, c * 0x58 + i * 8, -100.0 + 20.0 * i as f32);
        }
    }
    // The fade over the race (+0x504, 4 points): none.
    for (i, x) in [0.0f32, 0.3, 0.6, 1.0].into_iter().enumerate() {
        put_f32(&mut t, 0x504 + i * 8, x);
        put_f32(&mut t, 0x504 + i * 8 + 4, 1.0);
    }
    // Ten skill rows of 0x68 bytes.
    for r in 0..10usize {
        let at = |o: usize| 0x524 + r * 0x68 + (o - 0x524);
        put_f32(&mut t, at(0x524), 0.0); // junction odds a, b, c
        put_f32(&mut t, at(0x528), 0.0);
        put_f32(&mut t, at(0x52C), 1.0);
        put_f32(&mut t, at(0x530), 0.5); // pass odds
        put_f32(&mut t, at(0x538), 0.9 + 0.01 * r as f32); // route speed factor
        put_f32(&mut t, at(0x53C), 0.8);
        put_f32(&mut t, at(0x540), 0.9 + 0.01 * r as f32); // the same in a Street X race
        put_f32(&mut t, at(0x544), 0.8);
        put_f32(&mut t, at(0x568), 8.0); // nitrous: gap, last-lap gap, fewest seconds, longest shot
        put_f32(&mut t, at(0x56C), 4.0);
        put_f32(&mut t, at(0x570), 1.0);
        put_f32(&mut t, at(0x574), 2.0);
        put_f32(&mut t, at(0x580), 10.0); // catch-up hold, s
        put_f32(&mut t, at(0x584), 2.0); // jitter half range, m
        t[at(0x588)] = 4;
        t[at(0x589)] = 1;
    }
    // Block rows: priority 200, bumper-to-bumper measuring.
    for r in 0..3 {
        put_u32(&mut t, 0x934 + r * 8, 200);
        t[0x938 + r * 8] = 1;
    }
    for i in 0..12 {
        put_f32(&mut t, 0x94C + i * 4, 1.0);
    }
    // Cumulative odds of the skill rows, ten per difficulty.
    for d in 0..3 {
        for i in 0..10 {
            put_f32(&mut t, 0x9F4 + d * 0x28 + i * 4, (i + 1) as f32 / 10.0);
        }
    }
    // Traffic spacing, nine rows of (min, max) m.
    for r in 0..9 {
        put_f32(&mut t, 0xA8C + r * 8, 100.0 - 8.0 * r as f32);
        put_f32(&mut t, 0xA90 + r * 8, 140.0 - 8.0 * r as f32);
    }
    put_f32(&mut t, 0xAD4, 5.0); // the offset is drawn again every 5 s
    put_f32(&mut t, 0xAD8, 0.3); // the catch-up is refreshed every 0.3 s
    put_f32(&mut t, 0xADC, 100.0); // the gap below which the catch-up applies
    t
}

/// `0x34A32`: the rating bounds (0x78 bytes of floats read in pairs).
fn bounds() -> Vec<u8> {
    let mut b = vec![0u8; 0x78];
    for (at, lo, hi) in [
        (0x28, 0.0f32, 10.0f32),
        (0x30, 0.0, 1.0),
        (0x38, 0.0, 1.0),
        (0x40, 0.0, 1.0),
        (0x48, 0.0, 1.0),
        (0x50, 0.0, 1.0),
        (0x58, 0.0, 1.0),
        (0x60, 0.0, 1.0),
        (0x68, 0.0, 1.0),
        (0x70, 0.0, 1.0),
    ] {
        put_f32(&mut b, at, lo);
        put_f32(&mut b, at + 4, hi);
    }
    b
}

/// `0x34A33`: the class curves, four rows of 0x10C bytes (the top speed, then 64 acceleration samples from 0 to the top).
fn class_curves() -> Vec<u8> {
    let mut o = Vec::new();
    for (class, top) in [60.0f32, 70.0, 80.0, 90.0].into_iter().enumerate() {
        let mut row = vec![0u8; 0x10C];
        put_f32(&mut row, 0, top);
        let samples: Vec<f32> = (0..64).map(|i| (8.0 - 6.0 * i as f32 / 63.0) * (1.0 + 0.1 * class as f32)).collect();
        let mut s = Vec::new();
        f32s(&mut s, &samples);
        row[0x0C..0x0C + 256].copy_from_slice(&s);
        o.extend(row);
    }
    o
}

/// The AI chunks as one chunk file (`GlobalB`'s own chunks, the three the AI reads, in a file of their own).
pub fn data_file() -> Vec<u8> {
    let mut o = Out::default();
    o.leaf(0x34B00, &tuning());
    o.leaf(0x34A32, &bounds());
    o.leaf(0x34A33, &class_curves());
    o.buf
}
