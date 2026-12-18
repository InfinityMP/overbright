//! The data of the world animations (doors, planes, cranes, trains) as the game uses them. The parser of the original's
//! chunks, with the chunk layout, is [`super::world_anim`]; the open-file reader of the entities and instances is in
//! `ob-asset-format` (`world_anims`).

use std::collections::HashMap;

use glam::Mat4;

use super::channel_data::Channel;

pub const ENTITY: u32 = 0x0003_7080;
pub const INSTANCE: u32 = 0x0003_7090;
pub const BANK: u32 = 0x00E3_4010;

/// The door tree's hash, bin_hash("DoorAnim").
pub const DOOR_TREE: u32 = 0xB8A1_8038;

#[derive(Clone, Debug)]
pub struct Entity {
    pub hash: u32,
    pub parent: u32,
    /// The model's solid hash (0 for none).
    pub solid: u32,
    pub tree: u32,
    /// bin_hash of the animation's name (0 for none).
    pub animation: u32,
    /// Rest matrix, column-major, tree space.
    pub rest: Mat4,
}

#[derive(Clone, Debug)]
pub struct Instance {
    /// +0x00: the instance's number, the key the sound objects find it by
    /// (0x432170 compares record +0x00; 0x439F40).
    pub id: u32,
    pub tree: u32,
    pub flags: u32,
    /// +0x20 / +0x24: the hashes world messages address it by.
    pub keys: [u32; 2],
    /// Local → world, column-major.
    pub transform: Mat4,
    /// +0x10: the play speed (0 → 1, 0x4389AE).
    pub speed: f32,
    /// +0x14 / +0x18: the player's +0x68 / +0x6C (0x4389C2, 0x4389DA).
    pub delay: [f32; 2],
    /// +0x1C / +0x1E: the frame range used with flag 0x40 (0x438B23).
    pub range: [u16; 2],
    /// +0x38..+0x3B: the track-number window (0x43A4E7).
    pub window: [u8; 4],
    /// +0x3C (u16): set → starts in state 3 when +0x20 is 0 (0x43A763).
    pub hold: u16,
}

/// One animation's channels: rotation (`_q`), translation (`_t`) and scale
/// (`_s`), whichever the bank has.
#[derive(Clone, Debug, Default)]
pub struct Animation {
    pub rotation: Option<Channel>,
    pub translation: Option<Channel>,
    pub scale: Option<Channel>,
}

impl Animation {
    /// The frame count (the longest channel's).
    pub fn frames(&self) -> usize {
        [&self.rotation, &self.translation, &self.scale].iter().filter_map(|c| c.as_ref().map(|c| c.frames())).max().unwrap_or(0)
    }

    /// The player's length +0x60 (0x438860 → 0x4350C0): each bound channel
    /// (`_t`, then `_q`, then `_s`) writes its compound header's frame
    /// count (vtable +0x10 = 0x6E2110: header +0x0A, as a float), so the
    /// last one bound wins.
    pub fn length(&self) -> f32 {
        [&self.scale, &self.rotation, &self.translation].iter().find_map(|c| c.as_ref().map(|c| c.frame_count as f32)).unwrap_or(0.0)
    }

    /// The pose a world-animation controller gives its node at `frame`
    /// (0x4316B0): the pose buffer starts as the "ROOT" skeleton's two
    /// bones (0x434F20 → 0x6E3C70; read from the running original: both
    /// scale 1, rotation identity, translation 0, bone 1's parent bone 0),
    /// each channel writes its floats at its slots (12 a bone: scale 0–2,
    /// rotation 4–7, translation 8–10), 0x6E3B10 makes each bone S · R(q)
    /// · T (0x6E2D60, the quaternion as is) times its parent's, and the
    /// node takes bone 1's. A channel that is missing keeps the skeleton's
    /// value, not the entity's rest matrix.
    pub fn bone_pose(&self, frame: f32) -> Mat4 {
        let mut p = [0.0f32; 24];
        for b in 0..2 {
            p[b * 12..b * 12 + 12].copy_from_slice(&[1.0, 1.0, 1.0, 1.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 1.0]);
        }
        for c in [&self.rotation, &self.scale, &self.translation].into_iter().flatten() {
            c.sample_each(frame, |k, v| {
                if let Some(f) = c.slots.get(k).and_then(|&slot| p.get_mut(slot as usize)) {
                    *f = v;
                }
            });
        }
        let bone = |b: usize| {
            let f = &p[b * 12..];
            Mat4::from_scale_rotation_translation(glam::Vec3::new(f[0], f[1], f[2]), glam::Quat::from_xyzw(f[4], f[5], f[6], f[7]), glam::Vec3::new(f[8], f[9], f[10]))
        };
        bone(0) * bone(1)
    }

    /// The pose at `frame` (clamped), as a column-major matrix
    /// S · R · T in the game's row-vector order, `rest` standing in for a
    /// missing rotation or translation.
    pub fn pose(&self, frame: f32, rest: Mat4) -> Mat4 {
        let (rest_scale, rest_rot, rest_pos) = rest.to_scale_rotation_translation();
        let rot = self.rotation.as_ref().map_or(rest_rot, |c| c.quat(frame));
        let pos = self.translation.as_ref().map_or(rest_pos, |c| c.vec3(frame));
        let scale = self.scale.as_ref().map_or(rest_scale, |c| c.vec3(frame));
        Mat4::from_scale_rotation_translation(scale, rot, pos)
    }
}

/// The entities, instances and animations of a track bundle.
#[derive(Clone, Debug, Default)]
pub struct WorldAnimations {
    pub entities: Vec<Entity>,
    pub instances: Vec<Instance>,
    /// By bin_hash of the name less its `_q` / `_t` / `_s`.
    pub animations: HashMap<u32, Animation>,
}

impl WorldAnimations {
    /// A bank's channels: the last one of a name counts.
    pub fn add_channels(&mut self, channels: Vec<(String, Channel)>) {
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

    /// The entities of a tree.
    pub fn tree(&self, tree: u32) -> impl Iterator<Item = &Entity> {
        self.entities.iter().filter(move |e| e.tree == tree)
    }
}

ob_core::persist!(WorldAnimations { entities, instances, animations });
ob_core::persist!(Entity { hash, parent, solid, tree, animation, rest });
ob_core::persist!(Instance { id, tree, flags, keys, transform, speed, delay, range, window, hold });
ob_core::persist!(Animation { rotation, translation, scale });
