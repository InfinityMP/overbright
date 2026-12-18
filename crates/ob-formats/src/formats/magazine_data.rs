//! The magazine covers and the in-game photo shoot as the game uses them: cameras, setups, environment maps and what is
//! picked for a cover. The parser of the original's chunks is [`super::magazines`]; the open-file reader is in
//! `ob-asset-format` (`magazines`).

use glam::Vec3;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PhotoCamera {
    pub hash: u32,
    pub flags: u8,
    /// +0x08 / +0x0C, set on the FE car object (0x4C2070).
    pub car: [f32; 2],
    /// +0x10 → mover +0x100.
    pub lens: f32,
    /// +0x14: the point looked at, car space.
    pub target: Vec3,
    /// +0x20: the eye, car space.
    pub eye: Vec3,
    /// +0x2C / +0x30 → mover +0x130 / +0x134.
    pub extra: [f32; 2],
    /// +0x34: roll about the view direction, degrees.
    pub roll: f32,
}

impl PhotoCamera {
    /// The view's up vector (0x444DE0): right = (0, 0, −1) × forward, up =
    /// forward × right, so the image's up is world +z; the roll turns it
    /// about forward.
    pub fn up(&self) -> Vec3 {
        let forward = (self.target - self.eye).normalize_or(Vec3::X);
        let right = Vec3::new(0.0, 0.0, -1.0).cross(forward).normalize_or(Vec3::Y);
        let down = forward.cross(right).normalize_or(-Vec3::Z);
        let up = -down;
        if self.roll > 1e-5 {
            glam::Quat::from_axis_angle(forward, self.roll.to_radians()) * up
        } else {
            up
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct MagazineSetup {
    pub hash: u32,
    /// The layer choices: backgrounds (+0x20 ×3), mastheads (+0x2C ×2),
    /// models (+0x34 ×5), extras (+0x48 ×3), as stored (unused slots 0).
    pub layers: [Vec<u32>; 4],
    /// The camera choices (+0x54, `counts[4]` of them).
    pub cameras: Vec<u32>,
    /// The six counts at +0x08.
    pub counts: [u32; 6],
    /// The environment map choices (+0x60, `counts[5]` of them).
    pub envmaps: Vec<u32>,
}

/// An environment map entry (+0xE0C, 0x18 bytes).
#[derive(Clone, Debug, PartialEq)]
pub struct EnvMap {
    pub hash: u32,
    /// +0x04: the FE car's light material (0x4A7990 → 0x48A2D0).
    pub light: u32,
    /// +0x08: the FRONTEND\ENVMAPS file name.
    pub name: String,
}

/// The cube faces' texture names in face order (0x5B9920: D3D faces
/// +X, −X, +Y, −Y, +Z, −Z of the static cube 0x87088C).
pub const ENVMAP_FACES: [&str; 6] = ["XPOS", "XNEG", "YPOS", "YNEG", "ZPOS", "ZNEG"];

#[derive(Clone, Debug, Default)]
pub struct Magazines {
    pub cameras: Vec<PhotoCamera>,
    pub setups: Vec<MagazineSetup>,
    pub envmaps: Vec<EnvMap>,
}

impl Magazines {
    /// The setup for a cover (0x510790), else the first.
    pub fn setup(&self, cover: u32) -> Option<&MagazineSetup> {
        self.setups.iter().find(|s| s.hash == cover).or(self.setups.first())
    }

    /// The setup's camera choice `pick` (0x5105C0: index 0 with fewer
    /// than two, else the random pick over the count).
    pub fn camera(&self, cover: u32, pick: u32) -> Option<&PhotoCamera> {
        let setup = self.setup(cover)?;
        let n = setup.cameras.len() as u32;
        let i = if n < 2 { 0 } else { pick % n };
        let hash = *setup.cameras.get(i as usize)?;
        self.cameras.iter().find(|c| c.hash == hash)
    }

    /// What 0x5105C0 picks for `cover` with the game's generator: each of
    /// the four layer lists draws only with a count of 2 or more (else its
    /// first slot, which may be 0 = none), the camera list whenever its
    /// count is not 0, then the environment map list likewise.
    pub fn pick(&self, cover: u32, rng: &mut ob_core::game_rng::GameRng) -> Option<CoverPicks> {
        let setup = self.setup(cover)?;
        let mut layers = [0; 4];
        for (k, layer) in layers.iter_mut().enumerate() {
            let n = setup.counts[k];
            let i = if n >= 2 { rng.below(n) } else { 0 };
            *layer = setup.layers[k].get(i as usize).copied().unwrap_or(0);
        }
        let n = setup.counts[4];
        let pick = if n == 0 { 0 } else { rng.below(n) };
        let envmap = if setup.counts[5] != 0 { rng.below(setup.counts[5]) } else { 0 };
        let envmap = setup.envmaps.get(envmap as usize).copied().unwrap_or(0);
        let hash = *setup.cameras.get(pick as usize).or(setup.cameras.first())?;
        let camera = *self.cameras.iter().find(|c| c.hash == hash)?;
        Some(CoverPicks { layers, camera, envmap })
    }

    /// The environment map entry of a hash (0x510750; none for 0 or an
    /// unknown hash, when 0x523D10 loads nothing).
    pub fn envmap(&self, hash: u32) -> Option<&EnvMap> {
        self.envmaps.iter().find(|e| e.hash == hash)
    }
}

/// A cover's picks (0x5105C0 into UI_MagazineView +0x54..+0x68): the
/// background, masthead, model and extra textures (0 for none) and the
/// photo-shoot camera.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CoverPicks {
    pub layers: [u32; 4],
    pub camera: PhotoCamera,
    /// The environment map's hash (+0x68).
    pub envmap: u32,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ShowcaseCamera {
    pub hash: u32,
    /// +0x08..+0x28 → mover +0x2C (yaw, degrees), +0x30 (pitch, degrees),
    /// +0x34 (distance), +0x40..+0x48 (the point looked at, in the car's
    /// ground frame), +0x50 (field of view, degrees), +0x54 / +0x58 (the
    /// camera's focus +0xB4 / +0xB8).
    pub params: [f32; 9],
}

#[derive(Clone, Debug, PartialEq)]
pub struct ShowcaseSetup {
    pub cover: u32,
    /// +0x08..+0x14: the counts of the four lists.
    pub counts: [u32; 4],
    pub mastheads: [u32; 2],
    pub extras: [u32; 1],
    pub cameras: [u32; 3],
    pub lights: [u32; 2],
}

/// What 0x510680 picks into the screen's +0x80..+0x90.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct ShowcasePicks {
    /// +0x80: the masthead texture (0x523BD0's second layer).
    pub masthead: u32,
    /// +0x84: the extra texture (its fourth).
    pub extra: u32,
    /// +0x88 / +0x8C: the camera's hash and its index in the setup.
    pub camera: u32,
    pub index: u32,
    /// +0x90: the +0x30 pick.
    pub light: u32,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Showcase {
    pub cameras: Vec<ShowcaseCamera>,
    pub setups: Vec<ShowcaseSetup>,
}

impl Showcase {
    /// 0x4B57B0's set: the cover's (0x510840), else the first (0x510880(0)).
    pub fn setup(&self, cover: u32) -> Option<usize> {
        self.setups.iter().position(|s| s.cover == cover).or(if self.setups.is_empty() { None } else { Some(0) })
    }

    /// 0x510680 with the game's generator: each list draws only with a
    /// count of 2 or more (the cameras' and +0x30's with any count not 0),
    /// else its first slot.
    pub fn pick(&self, setup: usize, rng: &mut ob_core::game_rng::GameRng) -> ShowcasePicks {
        let Some(s) = self.setups.get(setup) else { return ShowcasePicks::default() };
        let masthead = s.mastheads[if s.counts[0] < 2 { 0 } else { rng.below(s.counts[0]) as usize }.min(1)];
        let extra = s.extras[if s.counts[1] < 2 { 0 } else { rng.below(s.counts[1]) as usize }.min(0)];
        let index = if s.counts[2] == 0 { 0 } else { rng.below(s.counts[2]) };
        let camera = s.cameras[(index as usize).min(2)];
        let light = s.lights[if s.counts[3] == 0 { 0 } else { rng.below(s.counts[3]) as usize }.min(1)];
        ShowcasePicks { masthead, extra, camera, index, light }
    }

    /// Cycle Cameras (0x510710): the setup's next camera, wrapping to the
    /// first after the last (count +0x10).
    pub fn next_camera(&self, setup: usize, picks: &mut ShowcasePicks) {
        let Some(s) = self.setups.get(setup) else { return };
        let last = s.counts[2] as i64 - 1;
        let i = picks.index as i64;
        picks.index = if i < last { (i + 1) as u32 } else if i == last { 0 } else { picks.index };
        picks.camera = s.cameras[(picks.index as usize).min(2)];
    }

    /// 0x5107D0: a camera by hash.
    pub fn camera(&self, hash: u32) -> Option<&ShowcaseCamera> {
        self.cameras.iter().find(|c| c.hash == hash)
    }
}
