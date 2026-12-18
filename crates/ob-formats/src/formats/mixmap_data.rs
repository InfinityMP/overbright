//! The mix map file (`.mxb`) as the words the audio engine reads from it, before it derives anything: the parser of
//! the original's file (0x467610 / 0x477F80 / 0x477EB0 / 0x477DF0 / 0x480270 / 0x480320 / 0x479030). The derived
//! levels and curves are the audio crate's (`mixmap`); the open-file form (`audio.md` §3.6) is `ob-asset-format`'s.
//!
//! The file: +4 the section count, +8 the offset of the section offsets; a section: +4 controls, +8 3D controls,
//! +0xC sub channels, +0x10 master channels, +0x14 the master output maps, +0x18 event controls (offsets from the
//! section, −1 none); each block has a count and 12 bytes before its entries (not read).

/// Most sections the engine reads.
pub const MAX_SECTIONS: usize = 32;

/// A sub or master channel: its id word (bits 16–23 the word count, bit 28 the short form), its second word, the
/// output word (only when bit 28 is clear) and the words after (3D connections and inputs, in file order).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Channel {
    pub id: u32,
    pub w1: u32,
    pub out: Option<u32>,
    pub words: Vec<u32>,
    /// A master channel's output map (block 5): the head word (low nibble = the entry count) and the entries.
    pub map: Option<(u32, Vec<u32>)>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Section {
    /// Block 1: `{id, level word, input}`.
    pub controls: Vec<[u32; 3]>,
    /// Block 2: an id (byte 3 & 0xF = the variant count) and its variants of six words.
    pub threed: Vec<(u32, Vec<[u32; 6]>)>,
    /// Block 6: seven words each.
    pub events: Vec<[u32; 7]>,
    /// Block 3.
    pub subs: Vec<Channel>,
    /// Block 4 (with block 5's maps).
    pub masters: Vec<Channel>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Raw {
    pub sections: Vec<Section>,
}

fn rd(d: &[u8], o: usize) -> Option<u32> {
    d.get(o..o.checked_add(4)?).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl Raw {
    /// The words of a file; `None` for one the engine cannot read (a block that runs past the file).
    pub fn parse(d: &[u8]) -> Option<Raw> {
        let n = rd(d, 4)? as usize;
        let tab = rd(d, 8)? as usize;
        let mut sections = Vec::new();
        for s in 0..n.min(MAX_SECTIONS) {
            let b = rd(d, tab.checked_add(4 * s)?)? as usize;
            let off = |k: usize| rd(d, b.checked_add(4 * k)?).map(|v| v as i32).filter(|&v| v >= 0).map(|v| b + v as usize);
            let mut sec = Section::default();
            if let Some(o) = off(1) {
                let mut p = o + 16;
                for _ in 0..rd(d, o)? {
                    sec.controls.push([rd(d, p)?, rd(d, p + 4)?, rd(d, p + 8)?]);
                    p += 12;
                }
            }
            if let Some(o) = off(2) {
                let mut p = o + 16;
                for _ in 0..rd(d, o)? {
                    let nv = (*d.get(p + 3)? & 0xF) as usize;
                    let mut variants = Vec::new();
                    for v in 0..nv {
                        let q = p + 4 + 24 * v;
                        let mut w = [0u32; 6];
                        for (j, x) in w.iter_mut().enumerate() {
                            *x = rd(d, q + 4 * j)?;
                        }
                        variants.push(w);
                    }
                    sec.threed.push((rd(d, p)?, variants));
                    p += 4 + 24 * nv;
                }
            }
            if let Some(o) = off(6) {
                let mut p = o + 16;
                for _ in 0..rd(d, o)? {
                    let mut w = [0u32; 7];
                    for (j, x) in w.iter_mut().enumerate() {
                        *x = rd(d, p + 4 * j)?;
                    }
                    sec.events.push(w);
                    p += 28;
                }
            }
            for (k, list) in [(3usize, 0usize), (4, 1)] {
                let Some(o) = off(k) else { continue };
                let mut p = o + 16;
                for _ in 0..rd(d, o)? {
                    let (id, w1) = (rd(d, p)?, rd(d, p + 4)?);
                    let n = ((id >> 16) & 0xFF) as usize;
                    let (out, start) = if id & 0x1000_0000 == 0 { (Some(rd(d, p + 8)?), p + 12) } else { (None, p + 8) };
                    let words: Vec<u32> = (0..n).map(|i| rd(d, start + 4 * i)).collect::<Option<_>>()?;
                    let c = Channel { id, w1, out, words, map: None };
                    if list == 0 {
                        sec.subs.push(c)
                    } else {
                        sec.masters.push(c)
                    }
                    p = start + 4 * n;
                }
            }
            if let Some(mut p) = off(5) {
                for m in sec.masters.iter_mut() {
                    let h = rd(d, p)?;
                    let entries: Vec<u32> =
                        (0..(h & 0xF) as usize).map(|i| rd(d, p + 4 + 4 * i)).collect::<Option<_>>()?;
                    p += 4 + 4 * entries.len();
                    m.map = Some((h, entries));
                }
            }
            sections.push(sec);
        }
        Some(Raw { sections })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_short_or_empty_file_is_refused() {
        assert!(Raw::parse(&[]).is_none());
        assert!(Raw::parse(&[0; 8]).is_none());
        // Zero sections: nothing to read.
        let mut d = vec![0u8; 12];
        d[8] = 12;
        assert_eq!(Raw::parse(&d), Some(Raw::default()));
    }
}
