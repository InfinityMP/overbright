//! The animation data as open files (docs/modding/asset-format/animation.md):
//!
//! - [`banks`]: the EAGL objects (animation banks and skeletons) of the track files, the in-engine scenes, the cars'
//!   part animations and `GLOBALB.BUN`, each kept as it is in a `.eagl` file with a readable index of its channels,
//!   and the part animations' rest matrices;
//! - [`scene`]: an in-engine scene's header, characters and event track;
//! - [`table`]: which race start and ending scenes the game may pick;
//! - [`keys`]: the channels a mod pack writes as plain keys.
//!
//! [`Objects`], [`scene::header`], [`scene::characters`], [`scene::events`] and [`table::load`] are the game's readers:
//! the open items where the mounted base set holds them and the file was not replaced in the game folder, else the
//! original's bytes. The result is the same either way.

pub mod banks;
pub mod keys;
pub mod merge;
pub mod scene;
pub mod table;

use ob_core::game_fs::Mapped;
use ob_formats::formats::channel_data::Channel;
use ob_formats::formats::part_anim_data::Keys;
use ob_formats::formats::skeleton_data::Skeleton;
use ob_formats::formats::{bundle, eagl, zam};
use glam::Mat4;
use std::path::Path;

/// The folder of the engine's reader the objects and pivots are served under ([`ob_core::game_fs::items_of`]).
pub const FOLDER: &str = "anim-banks";
/// The folder the scene files and the scene table are served under.
pub const SCENE_FOLDER: &str = "scene";

/// The chunk of an animation bank, and of a skeleton.
pub const BANK: u32 = 0x00E3_4010;
pub const SKELETON: u32 = 0x00E3_4009;

/// The aligned body of one EAGL object.
enum Body<'a> {
    Open(Mapped),
    Original(&'a [u8]),
}

impl std::ops::Deref for Body<'_> {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        match self {
            Body::Open(m) => m,
            Body::Original(b) => b,
        }
    }
}

/// The EAGL objects of one game file, in the file's order.
#[derive(Default)]
pub struct Objects<'a> {
    banks: Vec<Body<'a>>,
    skeletons: Vec<Body<'a>>,
}

impl Objects<'static> {
    /// The objects of the game file at `path` from the mounted base set; None when it does not hold them.
    pub fn open(path: &Path) -> Option<Objects<'static>> {
        let mut items: Vec<(usize, Mapped)> = ob_core::game_fs::items_of(path, FOLDER)
            .into_iter()
            .filter_map(|(rest, m)| Some((rest.strip_suffix(".EAGL")?.parse().ok()?, m)))
            .collect();
        if items.is_empty() {
            return None;
        }
        items.sort_by_key(|i| i.0);
        let mut o = Objects::default();
        for (_, m) in items {
            let skeleton = eagl::skeleton_name(&m).is_ok();
            if skeleton { &mut o.skeletons } else { &mut o.banks }.push(Body::Open(m));
        }
        Some(o)
    }
}

impl<'a> Objects<'a> {
    /// The objects of a game file's bytes.
    pub fn of(file: &'a [u8]) -> Objects<'a> {
        let mut o = Objects::default();
        for c in bundle::chunks(file, 0) {
            match c.id {
                BANK => o.banks.push(Body::Original(c.aligned(16))),
                SKELETON => o.skeletons.push(Body::Original(c.aligned(16))),
                _ => {}
            }
        }
        o
    }

    /// The channels whose name `want` accepts, in order. A bank with a channel type the decoder does not know gives
    /// none, as in the game so far; a bank without a wanted channel is not decoded.
    pub fn channels(&self, want: &dyn Fn(&str) -> bool) -> Vec<(String, Channel)> {
        let mut out = Vec::new();
        for b in &self.banks {
            if eagl::bank_names(b).is_ok_and(|n| n.iter().any(|n| want(n))) {
                out.extend(eagl::parse_bank(b).unwrap_or_default().into_iter().filter(|(n, _)| want(n)));
            }
        }
        out
    }

    /// The names of the channels of the banks the decoder does not read.
    pub fn undecoded(&self) -> Vec<String> {
        let odd = self.banks.iter().filter(|b| eagl::parse_bank(b).is_err() && zam::parse_bank(b).is_err());
        odd.flat_map(|b| eagl::bank_names(b).unwrap_or_default()).collect()
    }

    pub fn skeletons(&self) -> Result<Vec<Skeleton>, String> {
        self.skeletons.iter().map(|b| eagl::parse_skeleton(b)).collect()
    }

    /// The channels of a part-animation file, in order.
    pub fn part_channels(&self) -> Result<Vec<(String, Keys)>, String> {
        let mut out = Vec::new();
        for b in &self.banks {
            out.extend(zam::parse_bank(b).map_err(|e| format!("animation bank: {e:#}"))?);
        }
        Ok(out)
    }
}

/// A car's part animations as its file (`CARS/<CAR>/PARTS_ANIMATIONS.BIN`) holds them: the channels and the rest
/// matrices.
#[derive(Clone, Debug, Default)]
pub struct Parts {
    pub channels: Vec<(String, Keys)>,
    pub pivots: Vec<Mat4>,
}

/// The part animations of the game file at `path`.
pub fn parts(path: &Path) -> Result<Parts, String> {
    let open = Objects::open(path);
    let pivots = open.as_ref().and_then(|_| {
        crate::region_items::open(path, FOLDER, banks::PIVOTS_REST, |s| banks::parse_pivots(&crate::text::parse_toml(s)?))
    });
    if let (Some(o), Some(p)) = (&open, pivots) {
        return Ok(Parts { channels: o.part_channels()?, pivots: p.engine() });
    }
    let file = ob_core::game_fs::read_file(path).map_err(|e| e.to_string())?;
    let mut pivots = Vec::new();
    for c in bundle::chunks(&file, 0).filter(|c| c.id == zam::PIVOTS) {
        pivots = zam::parse_pivots(c.aligned(16)).map_err(|e| format!("{e:#}"))?;
    }
    Ok(Parts { channels: Objects::of(&file).part_channels()?, pivots })
}

#[cfg(test)]
mod tests;
