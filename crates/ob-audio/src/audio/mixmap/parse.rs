use super::*;

/// One 3D control's variant (0x18 bytes): w0 the view selector (byte 3
/// & 0xF) and the sources (bits 12–15 distance: 0 camera, 1 car, else
/// −1; bits 8–11 the azimuth: 0 camera, 1 car, else kept), w1 the four
/// curve types (bits 16..31), then per direction {lo, hi} metres.
pub(super) type Variant = [u32; 6];

#[derive(Clone, Debug)]
pub(super) struct ThreeD {
    pub(super) id: u32,
    pub(super) variants: Vec<Variant>,
}

#[derive(Clone, Debug)]
pub(super) struct Control {
    pub(super) id: u32,
    /// Its word 1: bit 15 clear → +0x24 = w & 0x7FFF (a boost), +0x28 =
    /// 0x7FFF − lin(−that); set → +0x24 = 0, +0x28 = 0x7FFF − lin(w as
    /// i16) (0x477B60).
    pub(super) boost: i32,
    pub(super) k: i32,
    pub(super) input: u32,
}

#[derive(Clone, Debug)]
pub(super) struct Evt {
    /// {id (byte 3 & 0xF the mode), V (u16 mB, > 10000 negative), the
    /// scale's id, the trigger's id, attack, hold, release} (0x468900;
    /// the time words: bits 0–11 × 16.67 ms, bits 12–15 the curve).
    pub(super) w: [u32; 7],
}

#[derive(Clone, Debug)]
pub(super) struct Chan {
    pub(super) base: i32,
    pub(super) max: i32,
    pub(super) min: i32,
    pub(super) out: u32,
    /// The 3D connections (the 0x8 / 0x9 input words, in order).
    pub(super) threed: Vec<u32>,
    pub(super) inputs: Vec<u32>,
    /// The output map (master channels): {slot bits 16–19, block dword
    /// 24–27, 3D connection 20–23, mB offset i16}.
    pub(super) map: Vec<u32>,
}

/// One section (an object group's mix).
#[derive(Clone, Debug, Default)]
pub struct Section {
    pub(super) controls: Vec<Control>,
    pub(super) threed: Vec<ThreeD>,
    pub(super) evts: Vec<Evt>,
    pub(super) subs: Vec<Chan>,
    pub(super) masters: Vec<Chan>,
}

/// A parsed .mxb.
#[derive(Clone, Debug, Default)]
pub struct MixMap {
    pub sections: Vec<Section>,
}

impl MixMap {
    /// The file (0x467610 / 0x477F80 / 0x477EB0 / 0x477DF0 / 0x480270 /
    /// 0x480320 / 0x479030): +4 the section count, +8 the offset of their
    /// offsets; a section: +4 controls, +8 3D controls, +0xC sub
    /// channels, +0x10 master channels, +0x14 the master output maps,
    /// +0x18 event controls (offsets from the section, −1 none); each
    /// block a count and 12 bytes before its entries.
    pub fn parse(d: &[u8]) -> Option<MixMap> {
        Some(MixMap::from_raw(&ob_formats::formats::mixmap_data::Raw::parse(d)?))
    }

    /// The levels and curves the engine derives from a file's words (`ob_formats::formats::mixmap_data`): the same
    /// for the original's file and for the open-file form that holds the same words.
    pub fn from_raw(raw: &ob_formats::formats::mixmap_data::Raw) -> MixMap {
        let mut sections = Vec::new();
        for r in &raw.sections {
            let mut sec = Section::default();
            for &[id, w, input] in &r.controls {
                let (boost, k) = if w & 0x8000 == 0 {
                    ((w & 0x7FFF) as i32, 0x7FFF - db_to_lin(-((w & 0x7FFF) as i32)))
                } else {
                    (0, 0x7FFF - db_to_lin((w | 0xFFFF_0000) as i32))
                };
                sec.controls.push(Control { id, boost, k, input });
            }
            for (id, variants) in &r.threed {
                sec.threed.push(ThreeD { id: *id, variants: variants.clone() });
            }
            sec.evts = r.events.iter().map(|&w| Evt { w }).collect();
            let chan = |c: &ob_formats::formats::mixmap_data::Channel| {
                let (id, w1) = (c.id, c.w1);
                let (base, max, min) = if id & 0x1000_0000 == 0 {
                    let up = (w1 >> 16) as i16 as i32;
                    (-up, (w1 >> 16) as i32, -up - 10000)
                } else {
                    (0, ((w1 >> 16) & 0x7FFF) as i32, (w1 | 0xFFFF_0000) as i32)
                };
                let (threed, inputs) = c.words.iter().partition(|&&w| w & 0xE000_0000 == 0x8000_0000);
                Chan { base, max, min, out: c.out.unwrap_or(0), threed, inputs, map: c.map.as_ref().map(|m| m.1.clone()).unwrap_or_default() }
            };
            sec.subs = r.subs.iter().map(chan).collect();
            sec.masters = r.masters.iter().map(chan).collect();
            sections.push(sec);
        }
        MixMap { sections }
    }

    /// The map 0x4869A0 loads: 0 MAPOUTPUT, 1 DFT (drift), 2 DRG (drag),
    /// 3 URL.
    /// Every object field a section reads (ids of kind 4, a sound
    /// object's field, and 6, a controller's: the controls' inputs and
    /// own ids, the event controls' triggers and scales, the 3D
    /// controls' position objects), sorted.
    pub fn field_ids(&self, s: usize) -> Vec<u32> {
        let Some(sec) = self.sections.get(s) else {
            return Vec::new();
        };
        let mut v: Vec<u32> = sec
            .controls
            .iter()
            .flat_map(|c| [c.id, c.input])
            .chain(sec.evts.iter().flat_map(|e| [e.w[2], e.w[3]]))
            .chain(sec.threed.iter().map(|t| 0x6000_0000 | (t.id & 0x00FF_FFF0)))
            .filter(|id| matches!(id >> 28, 4 | 6))
            .collect();
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn file_name(k: usize) -> &'static str {
        ["MAPOUTPUT.mxb", "MAPOUTPUTDFT.mxb", "MAPOUTPUTDRG.mxb", "MAPOUTPUTURL.mxb"][k.min(3)]
    }

    pub fn load(root: &std::path::Path, k: usize) -> Option<MixMap> {
        let path = ob_core::game_fs::find_in(root, "SOUND/MixMaps", Self::file_name(k))?;
        MixMap::parse(&ob_core::game_fs::read_file(&path).ok()?)
    }
}
