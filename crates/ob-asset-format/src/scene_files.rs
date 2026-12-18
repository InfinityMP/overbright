//! The garage platforms, the light setups of the front end and the table of the race scenes as the game uses them.
//!
//! A platform's meshes come from the mounted base set's open files when it holds them ([`crate::meshes`]); everything
//! else is read from the bytes [`ob_core::game_fs`] gives for the file, which are the player's original where no set is
//! mounted.

use anyhow::{Context, Result};
use glam::Vec3;
use ob_formats::exe_tables::records::RigLight;
use ob_formats::formats::bundle::{chunks, walk};
use ob_formats::formats::hash::bin_hash;
use ob_formats::formats::magazine_data::ENVMAP_FACES;
use ob_formats::formats::reader::read_u32;
use ob_formats::formats::solid_data::Solid;
use ob_formats::formats::texture_data::Texture;
use std::collections::HashMap;
use std::path::Path;

const SOLID_LIST: u32 = 0x8013_4000;
const TEXTURE_PACK: u32 = 0xB330_0000;

/// The textures of a bundle's texture packs that `keep` accepts, in the file's order; a pack that does not read is left
/// out whole.
pub fn bundle_textures(bundle: &[u8], keep: impl Fn(&Texture) -> bool) -> Vec<Texture> {
    let mut out = Vec::new();
    walk(chunks(bundle, 0), &mut |c| {
        if c.id == TEXTURE_PACK
            && let Ok(ts) = ob_formats::formats::texture::parse_texture_pack(c)
        {
            out.extend(ts.into_iter().filter(|t| keep(t)));
        }
    });
    out
}

/// The models and textures of a `FRONTEND/PLATFORMS/<name>.BIN`.
pub struct PlatformFile {
    pub solids: Vec<Solid>,
    /// By hash, the first of each; the environment map's faces are not among them.
    pub textures: HashMap<u32, Texture>,
    /// The environment map, in [`ENVMAP_FACES`] order.
    pub faces: [Option<Texture>; 6],
}

/// Reads the platform file at `path`, whose bytes are `data`.
pub fn platform(path: &Path, data: &[u8]) -> Result<PlatformFile> {
    let mut out = PlatformFile { solids: Vec::new(), textures: HashMap::new(), faces: Default::default() };
    let mut error = None;
    let open = crate::meshes::open_numbered(path);
    let mut lists = 0;
    walk(chunks(data, 0), &mut |c| match c.id {
        SOLID_LIST => {
            let n = lists;
            lists += 1;
            let solids = match open.as_ref().and_then(|o| o.get(&n)) {
                Some(l) => l.solids(None).map_err(anyhow::Error::msg).with_context(|| format!("open list {n}")),
                None => ob_formats::formats::solid::parse_solid_list(c),
            };
            match solids {
                Ok(s) => out.solids.extend(s),
                Err(e) => error = Some(e),
            }
        }
        TEXTURE_PACK => match ob_formats::formats::texture::parse_texture_pack(c) {
            Ok(ts) => {
                for t in ts {
                    match ENVMAP_FACES.iter().position(|f| bin_hash(f) == t.hash) {
                        Some(i) => {
                            out.faces[i].get_or_insert(t);
                        }
                        None => {
                            out.textures.entry(t.hash).or_insert(t);
                        }
                    }
                }
            }
            Err(e) => error = Some(e),
        },
        _ => {}
    });
    match error {
        Some(e) => Err(e.context(format!("{}", path.display()))),
        None => Ok(out),
    }
}

/// Chunk of named light setups (FRONTEND/FrontB; 0x48A280 keeps its records for 0x48A2D0's lookup by name hash).
pub const LIGHT_SETUPS: u32 = 0x0003_B700;

/// The named light setups of a bundle, by name hash: records of 0x74 bytes, the name hash at +0 and the three lights at
/// +0x20 + i·0x1C.
pub fn light_setups(bundle: &[u8]) -> HashMap<u32, [RigLight; 3]> {
    let mut setups = HashMap::new();
    walk(chunks(bundle, 0), &mut |c| {
        if c.id != LIGHT_SETUPS {
            return;
        }
        for r in c.body.chunks_exact(0x74) {
            let f = |at: usize| f32::from_bits(read_u32(r, at));
            let light = |i: usize| {
                let at = 0x20 + 0x1C * i;
                RigLight {
                    camera_relative: read_u32(r, at) != 0,
                    theta: f(at + 4),
                    phi: f(at + 8),
                    colour: Vec3::new(f(at + 12), f(at + 16), f(at + 20)),
                    intensity: f(at + 24),
                }
            };
            setups.insert(read_u32(r, 0), [light(0), light(1), light(2)]);
        }
    });
    setups
}

/// A race start scene of the scene table (chunk 0x80037050 → 0x37070 in `GLOBAL\InGameCommon.bun`, kept at 0x827AD4 by
/// 0x431870): the race intro list is the table's fourth (count +0x0C, 0x14-byte entries from +0x2BC).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct IntroEntry {
    /// +0x00: BinHash("IntroNis<nn>").
    pub hash: u32,
    /// +0x05: flags; 0x40 marks it a race start scene, the low bits the grid slots (1 << (slot − 1)) a human racer may
    /// start from.
    pub flags: u8,
    /// +0x06 / +0x07: the racer counts it is for.
    pub min_racers: u8,
    pub max_racers: u8,
    /// +0x08: the start kind it is for (the track record's +0xF6).
    pub start_kind: u8,
    /// +0x0C: the scene car each grid slot takes (0x436840's car number, table byte (index·5 + 0xAF)·4 + 0x0B + slot).
    pub slot_cars: [u8; 4],
}

/// A race ending scene (0x436840 case 1; 8 bytes from table +0x25C).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EndingEntry {
    /// +0x00: BinHash("EndingNis<nn>").
    pub hash: u32,
    /// +0x04: the variant, handed out with the hash (the camera track, "Track %d").
    pub variant: u8,
    /// +0x05: flags (0x40 offline single player, 0x80 see ob-sim's `IntroTable::ending_candidates`).
    pub flags: u8,
    pub rest: [u8; 2],
}

/// A single-player race start scene (0x436840 case 0; 12 bytes).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RaceEntry {
    /// +0x00: BinHash("IntroNis<nn>").
    pub hash: u32,
    /// +0x04: the variant (case 0 hands it out with the hash: the scene's camera track, "Track %d").
    pub variant: u8,
    /// +0x05: flags, 0x40 and the grid slots a human may start from.
    pub flags: u8,
    /// +0x06 / +0x07: the racer counts.
    pub min_racers: u8,
    pub max_racers: u8,
    /// +0x08: the start kind (track record +0xF6).
    pub start_kind: u8,
}

/// A track's record in the scene table (12 bytes): which entries of a list the game may pick for it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackMask {
    pub track: u16,
    /// +0x02: the mask of the multiplayer start list.
    pub starts: u16,
    /// +0x04 and +0x08: the mask of the single-player list, entries 0–31 and 32.. (0x430070); None on a record cut off.
    pub race: Option<(u32, u16)>,
    /// +0x0A: the mask of the ending list (0x4300F0); None on a record cut off.
    pub endings: Option<u16>,
}

/// The race start and ending scenes the game may pick.
#[derive(Clone, Debug, Default)]
pub struct SceneTable {
    /// Count +0x0C, from +0x2BC: the multiplayer start scenes.
    pub starts: Vec<IntroEntry>,
    /// Count +0x00, from +0x1C: the single-player start scenes.
    pub race: Vec<RaceEntry>,
    /// Count +0x04, from +0x25C.
    pub endings: Vec<EndingEntry>,
    /// The tracks that name their scenes: the list at +0x37C (count +0x14) and the one at +0x91C (count +0x18).
    pub tracks: [Vec<TrackMask>; 2],
}

/// Reads the scene table's body.
pub fn scene_table(t: &[u8]) -> SceneTable {
    let count = |o: usize| if t.len() >= o + 4 { read_u32(t, o) as usize } else { 0 };
    let rows = |from: usize, size: usize, n: usize| (0..n).map_while(move |k| t.get(from + k * size..from + (k + 1) * size));
    let half = |r: &[u8], o: usize| Some(u16::from_le_bytes([*r.get(o)?, *r.get(o + 1)?]));
    let masks = |from: usize, n: usize| -> Vec<TrackMask> {
        (0..n)
            .map_while(|k| {
                let rest = t.get(from + k * 12..)?;
                let r = &rest[..rest.len().min(12)];
                let whole = r.len() == 12;
                Some(TrackMask {
                    track: half(r, 0)?,
                    starts: half(r, 2)?,
                    race: whole.then(|| (read_u32(r, 4), u16::from_le_bytes([r[8], r[9]]))),
                    endings: whole.then(|| u16::from_le_bytes([r[10], r[11]])),
                })
            })
            .collect()
    };
    SceneTable {
        starts: rows(0x2BC, 0x14, count(0x0C))
            .map(|e| IntroEntry {
                hash: read_u32(e, 0),
                flags: e[5],
                min_racers: e[6],
                max_racers: e[7],
                start_kind: e[8],
                slot_cars: [e[0xC], e[0xD], e[0xE], e[0xF]],
            })
            .collect(),
        race: rows(0x1C, 12, count(0x00))
            .map(|e| RaceEntry {
                hash: read_u32(e, 0),
                variant: e[4],
                flags: e[5],
                min_racers: e[6],
                max_racers: e[7],
                start_kind: e[8],
            })
            .collect(),
        endings: rows(0x25C, 8, count(0x04))
            .map(|e| EndingEntry { hash: read_u32(e, 0), variant: e[4], flags: e[5], rest: [e[6], e[7]] })
            .collect(),
        tracks: [masks(0x37C, count(0x14)), masks(0x91C, count(0x18))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_cut_off_scene_table_gives_the_rows_it_holds() {
        let mut t = vec![0u8; 0x37C + 12 + 4];
        (t[0x0C], t[0x14], t[0x18]) = (1, 200, 200);
        t[0x2BC..0x2C0].copy_from_slice(&5u32.to_le_bytes());
        t[0x37C..0x37C + 12].copy_from_slice(&[1, 0, 2, 0, 3, 0, 0, 0, 4, 0, 6, 0]);
        let s = scene_table(&t);
        assert_eq!((s.starts.len(), s.starts[0].hash), (1, 5));
        let first = TrackMask { track: 1, starts: 2, race: Some((3, 4)), endings: Some(6) };
        assert_eq!(s.tracks[0], [first, TrackMask { track: 0, starts: 0, race: None, endings: None }]);
        assert!(s.tracks[1].is_empty() && scene_table(&[]).starts.is_empty());
    }

    #[test]
    fn light_setups_are_found_by_their_name_hash() {
        let mut r = vec![0u8; 0x74];
        r[0..4].copy_from_slice(&9u32.to_le_bytes());
        r[0x20 + 0x1C] = 1;
        r[0x20 + 0x1C + 24..0x20 + 0x1C + 28].copy_from_slice(&2.5f32.to_le_bytes());
        let file = [&LIGHT_SETUPS.to_le_bytes()[..], &0x74u32.to_le_bytes(), &r].concat();
        let s = light_setups(&file);
        assert!(!s[&9][0].camera_relative && s[&9][1].camera_relative);
        assert_eq!(s[&9][1].intensity, 2.5);
    }
}
