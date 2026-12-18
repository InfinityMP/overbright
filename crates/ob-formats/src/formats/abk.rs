//! The game's sound banks (`.abk`, "ABKC"): event modules (compiled AEMS graphs) followed by a "BNKl" bank of EA-XA
//! samples. The parser of the original's file, as the audio library reads it (0x7212E5 for the modules, 0x727669 /
//! 0x727A46 / 0x72AAF8 for the bank); the sample decoder, the AEMS programs and the mixer are the audio crate's. The
//! open-file index (`audio.md` §3.2) is `ob-asset-format`'s (`audio`).
//!
//! Header: +0x00 "ABKC", +0x0A u16 module count, +0x14 file size, +0x18 the bank's offset, +0x1C the first module
//! record, +0x30 / +0x34 / +0x38 the call relocations, the pointer relocations and the event table.

use super::bundle::{read_u16, read_u32};

pub use super::bank_data::*;
pub use crate::codecs::tags::tags;

impl Index {
    /// The image's tables; `None` for a file that is not an ABKC bank.
    pub fn parse(data: &[u8]) -> Option<Index> {
        if data.len() < 0x40 || &data[..4] != b"ABKC" {
            return None;
        }
        let bank = read_u32(data, 0x18) as usize;
        let mut b = Index { bank, ..Default::default() };
        if data.get(bank..bank + 4) == Some(b"BNKl") {
            let count = data.get(bank + 6..bank + 8).map_or(0, |w| read_u16(w, 0) as usize);
            for i in 0..count {
                let e = bank + 0x14 + i * 4;
                // Fuzzing: an entry past the file ends the table.
                let Some(off) = data.get(e..e + 4).map(|w| read_u32(w, 0) as usize) else { break };
                if off == 0 || e + off + 4 > data.len() || &data[e + off..e + off + 2] != b"PT" {
                    b.samples.push(None);
                    continue;
                }
                let mut s = SampleInfo {
                    rate: 22050,
                    channels: 1,
                    codec: 10,
                    samples: 0,
                    data: 0,
                    loop_start: None,
                    loop_length: None,
                };
                for (t, v) in tags(data, e + off + 4) {
                    let Some(v) = v else { continue };
                    match t {
                        0x84 => s.rate = v as u32,
                        0x82 => s.channels = v as u8,
                        0xA0 => s.codec = v as u8,
                        0x85 => s.samples = v as u32,
                        0x88 => s.data = v as usize,
                        0x86 => s.loop_start = Some(v),
                        0x87 => s.loop_length = Some(v),
                        _ => {}
                    }
                }
                b.samples.push(Some(s));
            }
        }
        // Module records (0x7212E5): 0x3C bytes then (+0x24 + +0x27) dwords.
        let mut rec = read_u32(data, 0x1C) as usize;
        for _ in 0..read_u16(data, 0x0A) {
            if rec + 0x3C > data.len() {
                break;
            }
            // Fuzz: a player offset past the file ends the record table.
            let Some(players) = (0..data[rec + 0x24] as usize)
                .map(|i| data.get(rec + 0x3C + i * 4..rec + 0x40 + i * 4).map(|w| read_u32(w, 0) as usize))
                .collect::<Option<Vec<usize>>>()
            else {
                break;
            };
            b.modules.push(Module {
                record: rec,
                code: (read_u32(data, rec + 0x28) as usize, read_u32(data, rec + 0x2C) as usize),
                size: read_u32(data, rec + 0x30) as usize,
                players,
            });
            rec += 0x3C + (data[rec + 0x24] as usize + data[rec + 0x27] as usize) * 4;
        }
        // Events (+0x38): count, then {record + 4, name block, type}; the block is {u32, name}.
        let ev = read_u32(data, 0x38) as usize;
        if ev + 4 <= data.len() {
            for i in 0..read_u32(data, ev) as usize {
                let e = ev + 4 + i * 12;
                if e + 12 > data.len() {
                    break;
                }
                let rec = read_u32(data, e) as usize;
                let name_at = read_u32(data, e + 4) as usize + 4;
                let name: String =
                    data.get(name_at..).unwrap_or(&[]).iter().take_while(|&&c| c != 0).map(|&c| c as char).collect();
                if let Some(m) = b.modules.iter().position(|m| m.record + 4 == rec) {
                    b.events.push(Event { name, module: m, kind: read_u32(data, e + 8) });
                }
            }
        }
        Some(b)
    }
}

/// The bytes the EA-XA decoder reads from the start of `d` to give `samples` samples (the audio crate's
/// `decode_eaxa` loop without the arithmetic): 15-byte blocks of 28 samples, or 61-byte raw blocks starting 0xEE. A
/// block cut off by the end of `d` is not read.
pub fn xa_span(d: &[u8], samples: usize) -> usize {
    let (mut o, mut n) = (0usize, 0usize);
    while n < samples && o < d.len() {
        let size = if d[o] == 0xEE { 61 } else { 15 };
        if o + size > d.len() {
            break;
        }
        o += size;
        n += 28;
    }
    o
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_span_counts_whole_blocks() {
        let mut d = vec![0xEE; 1];
        d.resize(61, 0);
        d.push(0x1C);
        d.resize(61 + 15, 0x11);
        assert_eq!(xa_span(&d, 56), 76);
        assert_eq!(xa_span(&d, 28), 61);
        // A cut-off block is not read.
        assert_eq!(xa_span(&d[..70], 56), 61);
    }

    #[test]
    fn a_file_that_is_no_bank_is_refused() {
        assert!(Index::parse(b"RIFF").is_none());
        assert!(Index::parse(&[0u8; 0x40]).is_none());
    }
}
