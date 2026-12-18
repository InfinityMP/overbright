//! World animations ("WorldAnimations", manager 0x827EF0): animated
//! scenery in a track bundle such as the shops' roll-up doors, the jumbo
//! planes, cranes and graffiti trains. Chunks, all with a 16-byte aligned
//! record after the header (`(chunk + 0x17) & ~0xF`):
//!
//! * 0x00037080 (handled at 0x435A94 / 0x438C24), 0x78 bytes: an entity of
//!   an animation tree — +0x04 the entity's hash, +0x08 its parent's (0 for
//!   the root), +0x0C the scenery-info LOD hash of its model (the solid's
//!   hash: the door slats' `XO_DoorPieceA…D_1a_RB_00` infos in the stream
//!   sections carry 0x10246183, 0x142EF2A4, 0x183983C5, 0x1C4414E6), +0x20
//!   the tree's hash, +0x24 the bin hash of its animation's name (the
//!   bank channels less `_q` / `_t` / `_s`), +0x30 its rest matrix (row
//!   vectors, tree space).
//! * 0x00037090 (0x43A460 → 0x43A040, instances made by 0x43A4A0), 0xA0
//!   bytes: an instance — +0x04 the tree's hash (0x439EE0 finds the tree),
//!   +0x0C flags, +0x20 / +0x24 the hashes a world message addresses it by
//!   (a shop door: the shop's world trigger, e.g. CC_CAR_LOT_1's
//!   0xFFCC6A4B — 0x438CA0 matches either against 0x827ED4), +0x40 its
//!   matrix (row vectors, world space). An instance with +0x20 set starts in
//!   state 0 (held, under control), one without but with +0x3C set in
//!   state 3; the rest loop (0x43A4A0: entity controller +0x10 = 1).
//! * 0x00E34010: the animation banks (`formats::eagl`).
//!
//! L4RA has 45 instances, 23 of them shop doors (tree "DoorAnim",
//! 0xB8A18038: four slats animated by `ANM_DoorAnim_RB_00_XO_DoorPiece
//! {A,B,C,D}_1a_RB_00`).

//!
//! The data types are in [`super::world_anim_data`]; the open-file reader of the entities and instances is in
//! `ob-asset-format` (`world_anims`).

use glam::Mat4;

use super::bundle::{Chunk, chunks};
use super::eagl;
use super::reader::{FormatResult, Reader};
use super::world_anim_data::{BANK, ENTITY, Entity, INSTANCE, Instance, WorldAnimations};

fn row_matrix(b: &Reader<'_>, at: usize) -> FormatResult<Mat4> {
    // Row vectors on disk: the same 16 floats read as columns.
    let mut m = [0f32; 16];
    for (i, v) in m.iter_mut().enumerate() {
        *v = b.f32_at(at + 4 * i)?;
    }
    Ok(Mat4::from_cols_array(&m))
}

impl WorldAnimations {
    pub fn parse(track_bun: &[u8]) -> WorldAnimations {
        let mut out = WorldAnimations::default();
        for c in chunks(track_bun, 0) {
            out.add(c);
        }
        out
    }

    pub fn add(&mut self, c: Chunk<'_>) {
        let b = Reader::new(c.aligned(16));
        let entity = || -> FormatResult<Entity> {
            Ok(Entity {
                hash: b.u32_at(0x04)?,
                parent: b.u32_at(0x08)?,
                solid: b.u32_at(0x0C)?,
                tree: b.u32_at(0x20)?,
                animation: b.u32_at(0x24)?,
                rest: row_matrix(&b, 0x30)?,
            })
        };
        let instance = || -> FormatResult<Instance> {
            Ok(Instance {
                id: b.u32_at(0x00)?,
                tree: b.u32_at(0x04)?,
                // 0x43A72C: a non-zero +0x30 adds the range flag 0x40 to +0x0C.
                flags: b.u32_at(0x0C)? | if b.u32_at(0x30)? != 0 { 0x40 } else { 0 },
                keys: [b.u32_at(0x20)?, b.u32_at(0x24)?],
                transform: row_matrix(&b, 0x40)?,
                speed: b.f32_at(0x10)?,
                delay: [b.f32_at(0x14)?, b.f32_at(0x18)?],
                range: [b.u16_at(0x1C)?, b.u16_at(0x1E)?],
                window: b.array_at(0x38)?,
                hold: b.u16_at(0x3C)?,
            })
        };
        // The length guards make every read below succeed.
        match c.id {
            ENTITY if b.len() >= 0x70 => self.entities.extend(entity().ok()),
            INSTANCE if b.len() >= 0x80 => self.instances.extend(instance().ok()),
            BANK => {
                let Ok(channels) = eagl::parse_bank(b.data()) else { return };
                for (name, channel) in channels {
                    let (base, kind) = match name.rsplit_once('_') {
                        Some((base, k @ ("q" | "t" | "s"))) => (base, k),
                        _ => continue,
                    };
                    let a = self.animations.entry(super::hash::bin_hash(base)).or_default();
                    match kind {
                        "q" => a.rotation = Some(channel),
                        "t" => a.translation = Some(channel),
                        _ => a.scale = Some(channel),
                    }
                }
            }
            _ => {}
        }
    }
}
