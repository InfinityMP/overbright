//! The shared files the game needs to start (issue #92, slice 5), written from our own numbers: the career tables (one
//! circuit event and its track record, in `GlobalB`'s layouts), the packed `GlobalB.lzc`, and the front end's, the HUD's and
//! the text's files. Which of them are real and which are placeholders is listed in `docs/developing/checks.md`.
//!
//! `OVERBRIGHT_TESTSET.txt` marks the folder as a generated set: the game's file check then asks for the files being there
//! and not for the original's sizes and hashes (nothing else changes; a folder without the marker is checked as before).

use crate::chunks::{Out, put_f32, put_u16, put_u32};
use crate::routes::TRACK;
use ob_formats::formats::hash::bin_hash;

/// The marker file's name and its text.
pub const MARKER: &str = "OVERBRIGHT_TESTSET.txt";
pub const MARKER_TEXT: &str =
    "A generated test set (Overbright issue #92): made from numbers in ob-testcity, no file of the original game.\n";

/// The event's name and the region's name the track record carries.
pub const EVENT_NAME: &str = "TC_CIRCUIT";
/// The rival's preset ride (the career's opponents name their car by a preset's name hash): the generated car, stock.
pub const RIVAL_PRESET: &str = "TC_RIVAL_PRESET";
pub const TRACK_NAME: &str = "TC_RING";
/// Laps of the circuit event.
pub const LAPS: u8 = 2;

/// A JDLZ block that stores `data` as literals (no back references): the format's own stream, readable by its decoder.
pub fn jdlz_stored(data: &[u8]) -> Vec<u8> {
    // Flag bytes are read as pairs (first, second) before the first literal; the first flags again after every eighth
    // literal. All bits 0: every byte is a literal.
    let mut s = vec![0u8, 0];
    for (i, block) in data.chunks(8).enumerate() {
        if i > 0 {
            s.push(0);
        }
        s.extend_from_slice(block);
    }
    let mut out = b"JDLZ\x02\x10\0\0".to_vec();
    out.extend((data.len() as u32).to_le_bytes());
    out.extend(((16 + s.len()) as u32).to_le_bytes());
    out.extend(s);
    out
}

/// One 0x88-byte event record: a two-lap circuit on [`TRACK`] against one rival.
fn event_record(pool: &mut Pool) -> Vec<u8> {
    let mut r = vec![0u8; 0x88];
    put_u16(&mut r, 0, pool.add(EVENT_NAME));
    r[0x0F] = 0; // circuit
    r[0x34] = 3; // a plain event
    r[0x37] = 1; // stage 1
    put_u16(&mut r, 0x18, TRACK);
    r[0x1A] = 0; // forward
    r[0x1B] = LAPS;
    r[0x36] = 0; // no traffic
    r[0x7C] = 1; // one rival
    let o = 0x40;
    put_u16(&mut r, o, pool.add("TC_RIVAL"));
    r[o + 2] = 0;
    r[o + 3] = 1; // skill
    put_u32(&mut r, o + 4, bin_hash(RIVAL_PRESET));
    r[0x7F] = 1; // always available
    r
}

/// One 0x128-byte track record.
fn track_record() -> Vec<u8> {
    let mut r = vec![0u8; 0x128];
    r[..TRACK_NAME.len()].copy_from_slice(TRACK_NAME.as_bytes());
    r[0x40..0x44].copy_from_slice(crate::REGION.as_bytes());
    put_u16(&mut r, 0x8A, TRACK);
    r[0x86] = 1; // reversible
    put_u32(&mut r, 0x98, 1200);
    for k in 0..2 {
        r[0xF4 + k] = 1; // no start gap
    }
    for k in 0..4 {
        put_f32(&mut r, 0x108 + 4 * k, 0.5);
    }
    r
}

/// The string pool of the career chunk: NUL-terminated names, the offset a u16.
#[derive(Default)]
struct Pool(Vec<u8>);

impl Pool {
    fn add(&mut self, s: &str) -> u16 {
        if self.0.is_empty() {
            self.0.push(0); // offset 0 is the empty string
        }
        let at = self.0.len() as u16;
        self.0.extend_from_slice(s.as_bytes());
        self.0.push(0);
        at
    }
}

/// The preset table (`0x30220`, 0x338-byte records): one stock ride of the generated car.
pub fn presets(o: &mut Out) {
    let mut r = vec![0u8; 0x338];
    let car = crate::car::NAME;
    r[0x08..0x08 + car.len()].copy_from_slice(car.as_bytes());
    r[0x28..0x28 + RIVAL_PRESET.len()].copy_from_slice(RIVAL_PRESET.as_bytes());
    // The parts by slot (from +0x4C): the body and the two wheel slots hold the car's own parts.
    for (slot, part) in [
        (crate::car::BODY_SLOT, "TC_BODY_STOCK"),
        (crate::car::FRONT_WHEELS, "TC_WHEELS_STOCK"),
        (crate::car::REAR_WHEELS, "TC_WHEELS_STOCK"),
    ] {
        put_u32(&mut r, 0x4C + slot * 4, bin_hash(part));
    }
    o.leaf(0x0003_0220, &r);
}

/// The career's chunks to append to `GlobalB`: the track table and the career container with the event table and the pool.
pub fn career(o: &mut Out) {
    o.leaf(0x0003_4201, &track_record());
    let mut pool = Pool::default();
    let event = event_record(&mut pool);
    let c = o.begin(0x8003_4A10);
    o.leaf(0x0003_4A11, &event);
    o.leaf(0x0003_4A1D, &pool.0);
    o.end(c);
}

/// The labels the HUD shows from the language table: speed units, the empty lap time and the go message.
pub const LABELS: [(u32, &str); 4] =
    [(0x8569_A25F, "KM/H"), (0x8569_AB44, "MPH"), (0x61C9_B7A2, "--:--.--"), (0x0000_0535, "GO!")];

/// The language text: the table of [`LABELS`] (sorted by hash, as the table is) and an identity character map.
pub fn english() -> Vec<u8> {
    let mut labels = LABELS.to_vec();
    labels.sort();
    let table = 16 + 4 + 512;
    let text = table + 8 * labels.len();
    let mut b = Vec::new();
    for v in [16u32, labels.len() as u32, table as u32, text as u32] {
        b.extend(v.to_le_bytes());
    }
    b.extend(256u32.to_le_bytes());
    b.extend(std::iter::repeat_n(0u8, 512));
    let mut strings = Vec::new();
    for (hash, s) in &labels {
        b.extend(hash.to_le_bytes());
        b.extend((strings.len() as u32).to_le_bytes());
        strings.extend_from_slice(s.as_bytes());
        strings.push(0);
    }
    b.extend(strings);
    let mut o = Out::default();
    o.leaf(0x0003_9000, &b);
    o.buf
}

/// Every shared file, by path below the folder root. The bundles the front end, the HUD and the fonts come from are empty
/// (a placeholder: no menu screen, no HUD package); `GlobalB.lzc` carries the same chunks as `GLOBALB.BUN`.
pub fn files(globalb: &[u8]) -> Vec<(String, Vec<u8>)> {
    let mut v = vec![
        (MARKER.to_string(), MARKER_TEXT.as_bytes().to_vec()),
        ("GLOBAL/GlobalB.lzc".to_string(), jdlz_stored(globalb)),
        ("LANGUAGES/English.bin".to_string(), english()),
        ("GLOBAL/InGameCommon.lzc".to_string(), crate::hud::bundle()),
    ];
    for p in [
        "FRONTEND/FrontB.lzc",
        "GLOBAL/GLOBALA.BUN",
        "GLOBAL/InGameCommon.bun",
        "GLOBAL/InGameRace.bun",
        "GLOBAL/InGameFreeRoam.bun",
        "GLOBAL/InGameDrag.bun",
        "GLOBAL/InGameDrift.bun",
        "GLOBAL/InGamePerformanceTuning.bun",
        "GLOBAL/HUD_CustomTextures_ALL.bin",
        "LANGUAGES/LanguageTextures.bin",
    ] {
        v.push((p.to_string(), Vec::new()));
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_stored_block_decodes_to_its_input() {
        for n in [0usize, 1, 7, 8, 9, 100, 1000] {
            let data: Vec<u8> = (0..n).map(|i| (i * 7 + 3) as u8).collect();
            assert_eq!(ob_formats::formats::jdlz::decompress(&jdlz_stored(&data)).unwrap(), data, "{n} bytes");
        }
    }
}
