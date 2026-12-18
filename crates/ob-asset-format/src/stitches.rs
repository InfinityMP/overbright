//! The stitch sounds' records (chunk 0x8003B500 of `GLOBAL/InGameCommon.bun`): which samples of the stitch banks an
//! impact or a scrape plays, at which volume, pitch and delay. No kind holds them as an open file yet, so they are read
//! from the original's bytes, with a base set mounted too (the set gives the file back byte for byte). Playing them is
//! the audio crate's (`ob_audio::audio::collision`).

use ob_formats::formats::bundle::{chunks, walk};
use ob_formats::formats::reader::{read_i16, read_u16, read_u32};

/// One layer of a stitch record (16 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layer {
    /// +0: the entry in the bank's sound list; +1: the bank kind.
    pub sound: u8,
    pub bank: u8,
    /// +2 / +0xA: volume (0x3FFF typical) less rand(+0xA).
    pub volume: u16,
    pub volume_rand: u16,
    /// +4 / +0xC: pitch (0x1000 = 1) less rand(|+0xC|).
    pub pitch: u16,
    pub pitch_rand: i16,
    /// +6: the start delay (at most 4000; inferred ms).
    pub delay: u16,
    /// +8: azimuth added to the object's (0x10000 a turn).
    pub azimuth: u16,
}

/// A stitch record (`0x3B502`) and its layers (`0x3B503`).
#[derive(Clone, Debug, PartialEq)]
pub struct Stitch {
    pub hash: u32,
    /// +4: the record's gain (0x7FFF for all).
    pub gain: u16,
    /// +6: its index (the gain table's).
    pub index: u16,
    pub layers: Vec<Layer>,
}

/// The stitch lists of `GLOBAL/InGameCommon.bun` below `root`; `None` when the file cannot be read.
pub fn load(root: &std::path::Path) -> Option<[Vec<Stitch>; 2]> {
    Some(parse(&ob_core::game_fs::read(root, "GLOBAL/InGameCommon.bun").ok()?))
}

/// The stitch lists (0x47BC30): records by the list byte (+8), in file
/// order.
pub fn parse(data: &[u8]) -> [Vec<Stitch>; 2] {
    let mut lists: [Vec<Stitch>; 2] = Default::default();
    walk(chunks(data, 0), &mut |c| {
        if c.id != 0x8003_B500 {
            return;
        }
        let mut kids = c.children().peekable();
        while let Some(head) = kids.next() {
            if head.id != 0x3_B502 {
                break;
            }
            let h = head.body;
            let layers_chunk = kids.next();
            if h.len() < 10 {
                continue;
            }
            let body = layers_chunk.map(|l| l.body).unwrap_or(&[]);
            let layers = (0..h[9] as usize)
                .filter(|i| (i + 1) * 16 <= body.len())
                .map(|i| {
                    let e = &body[i * 16..];
                    Layer {
                        sound: e[0],
                        bank: e[1],
                        volume: read_u16(e, 2),
                        pitch: read_u16(e, 4),
                        delay: read_u16(e, 6),
                        azimuth: read_u16(e, 8),
                        volume_rand: read_u16(e, 0xA),
                        pitch_rand: read_i16(e, 0xC),
                    }
                })
                .collect();
            if let Some(list) = lists.get_mut(h[8] as usize) {
                list.push(Stitch { hash: read_u32(h, 0), gain: read_u16(h, 4), index: read_u16(h, 6), layers });
            }
        }
    });
    lists
}
