//! The game's particle effects (the emitter module 0x48B000..0x493FFF):
//! emitter descriptions from the bundles, the spawner 0x491E50, the
//! per-frame update 0x492E10 and the renderer 0x48BDF0's quads.
//!
//! * Descriptions: chunk `0x35021` (GLOBALB 92, a track bundle its own, L4RA
//!   37), version 4 at body +8, the count at +0xC, then 0x220-byte records
//!   from +0x10 (0x491C70 links each into the list 0x830D08 and resolves
//!   the texture hash +0xC through 0x4901D0 into +0x14). Placed emitters:
//!   chunk `0x35020` (GLOBALB only), version 6, 0xD0-byte records (their
//!   description hash +0xC is resolved by 0x48BC00 into +0x1C, then
//!   0x48BC50 queues each on the manager 0x8357E0).
//! * An emitter's description hash at +0x10 is its *group*: the name the
//!   contact effects (0x5E0630) and the props' attached effects (0x48B8B0)
//!   gather emitters by — `XECS_SOLID_WALL` is `XECS_SolidWall_GlowA` and
//!   `XECS_SolidWall_SprksA`, `XECI_CAR` `XECI_Car_SmokeA` and
//!   `XECI_Car_SprksA`, the tyres' `XETT_ROAD_SK` `XETT_RoadSk_SmkA`, the
//!   nitrous `CARFX_NITRO` `XES_NOS_FlameA` (one system for all of them).
//! * Particles are 0x20 bytes from a pool of 1000 (300 on one hardware
//!   class, 0x488750; the clone keeps 1000), packed: life left in 1/1024 s
//!   (i16 +8), the angle (u16 +0xA, bit 0 the flip), the speed in 1/128 m/s
//!   (u16 +0xC), the carried share (u8 +0xE), orientation | aspect << 4
//!   (+0xF), the position (+0x10), the direction in 1/127 (i8 ×3 +0x1C)
//!   and the flip-book frame (+0x1F). The clone keeps the same
//!   quantisation.
//!
// prov: inferred particles.module
//! **Inferred** (not bit-exact): the random draws (the game steps one
//! xorshift per emitter, seeded from a global one through `_ftol`; the
//! clone draws one step per value), the direction distributions (below),
//! the group pool (400 groups, 0x488730) which the clone does not bound.

use glam::{Mat4, Vec3};

mod between;
mod color;
mod contact_fx;
mod emitter;
mod ground_fx;
mod rng;
mod spawn;
mod system;

pub use between::{between, JUMP as BETWEEN_JUMP};
pub use color::*;
pub use contact_fx::*;
pub use emitter::*;
pub use ground_fx::*;
pub use rng::*;
use spawn::*;
pub use system::*;

use ob_formats::formats::effect_data::{Cubic, Description};
use ob_asset_format::world_effects::{file_descriptions, file_emitters};

/// The particle pool (0x488750: 0x3E8 entries of 0x20 bytes).
pub const MAX_PARTICLES: usize = 1000;
/// Life is kept in 1/1024 s (0x78A194 = 1024).
const TICKS: f32 = 1024.0;
/// The renderer's on-screen size bound when a description has none (+0x8C
/// = 0), and the cap for any (0x48C2C0: 512).
const MAX_PIXELS: f32 = 512.0;
/// The aspect table 0x7F3944 (w, h) by the description's +0x1F (0..3; the
/// fourth pair is not floats in the EXE, the clone uses 1 × 1).
const ASPECT: [[f32; 2]; 4] = [[1.0, 1.0], [1.0, 0.5], [0.5, 1.0], [1.0, 1.0]];

/// The descriptions the game has loaded (0x830D08: GLOBALB's, then the
/// track's), by group.
#[derive(Clone, Debug, Default)]
pub struct Library {
    pub descriptions: Vec<Description>,
    /// The loaded emitters a car effect clones (0x48B8B0 walks the
    /// manager's list 0x8357E8 for those whose description is in a
    /// group): GLOBALB's emitter records (chunk 0x35020, state 3 — never
    /// run themselves), by description name hash, with their matrix.
    pub templates: Vec<(u32, Mat4)>,
}

impl Library {
    pub fn add(&mut self, data: &[u8]) {
        self.descriptions.extend(file_descriptions(data));
    }

    /// GLOBALB's emitter records (chunk 0x35020) as car effect templates.
    pub fn add_templates(&mut self, data: &[u8]) {
        self.templates.extend(file_emitters(data).into_iter().map(|p| (p.description, p.transform)));
    }

    /// 0x48B8B0: the emitters of a description group, cloned from the
    /// loaded ones in list order: (description, the emitter's matrix).
    pub fn group_templates(&self, group: u32) -> Vec<(usize, Mat4)> {
        if group == 0 {
            return Vec::new();
        }
        self.templates
            .iter()
            .filter_map(|&(h, m)| self.by_hash(h).filter(|&d| self.descriptions[d].group == group).map(|d| (d, m)))
            .collect()
    }

    /// The descriptions in a group, in list order (0x48B8B0 / 0x5E0630).
    pub fn group(&self, hash: u32) -> Vec<usize> {
        self.descriptions.iter().enumerate().filter(|(_, d)| d.group == hash).map(|(i, _)| i).collect()
    }

    pub fn by_name(&self, name: &str) -> Option<usize> {
        self.descriptions.iter().position(|d| d.name == name)
    }

    /// The first description in load order whose name hash (+0x08) is
    /// `hash` (0x48BC00, walking the list at 0x830D08).
    pub fn by_hash(&self, hash: u32) -> Option<usize> {
        if hash == 0 {
            return None;
        }
        self.descriptions.iter().position(|d| d.hash == hash)
    }
}

/// One textured quad to draw (the renderer's 0x5C7E90 / 0x5C0E20 input).
#[derive(Clone, Copy, Debug)]
pub struct Quad {
    pub texture: u32,
    pub corners: [Vec3; 4],
    pub uv: [[f32; 2]; 4],
    pub rgba: [u8; 4],
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cubic_matches_keys() {
        // XEBO_ROAD_DirtA01's colour: 255 → 70 in red, 250 → 0 in alpha.
        let c = Cubic([
            [85.92, 0.0, 0.0, -682.2],
            [-22.29, 0.0, 0.0, 1028.0],
            [-248.6, 0.0, 0.0, -596.0],
            [255.0, 0.0, 0.0, 250.0],
        ]);
        let end = c.at(1.0);
        assert!((end[0] - 70.0).abs() < 0.1 && end[3].abs() < 0.5);
        assert_eq!(c.at(0.0)[0], 255.0);
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn shares() {
        assert_eq!(share(10.0, 10.0, 15.0), None);
        assert_eq!(share(12.5, 10.0, 15.0), Some(0.5));
        assert_eq!(share(99.0, 10.0, 15.0), Some(1.0));
        assert_eq!(pair_surface(CAR_SURFACE, 20), 20);
        assert_eq!(pair_surface(CAR_SURFACE, CAR_SURFACE), CAR_SURFACE);
    }

    #[test]
    fn recolor_fits_the_keys_and_shifts_hue() {
        // XES_NOSBO_*'s keys (GLOBALB): the unshifted cubic is the stored
        // +0x100 one (147.19 at t = 0.5 for R).
        let mut d = Description { key_times: [0.0, 1.0, 2.0, 3.0], ..Default::default() };
        d.key_colors = [
            [130.0, 130.0, 135.0, 40.0],
            [140.0, 140.0, 150.0, 150.0],
            [150.0, 150.0, 160.0, 80.0],
            [125.0, 125.0, 125.0, 0.0],
        ];
        let c = recolor(&d, 0.0, 0.0, 0.0);
        assert!(
            (c.at(0.0)[0] - 130.0).abs() < 0.05
                && (c.at(0.5)[0] - 147.1875).abs() < 0.05
                && (c.at(1.0)[3]).abs() < 0.05,
            "{:?}",
            c.at(0.5)
        );
        // Full saturation, a third of a turn: grey-blue goes saturated, alpha kept.
        let c = recolor(&d, 0.33, 1.0, 0.0);
        let k = c.at(1.0 / 3.0);
        assert!((k[3] - 150.0).abs() < 0.05 && (k[0] - k[1]).abs() > 50.0, "{k:?}");
    }

    #[test]
    fn camera_sprites_stand_upright_and_do_not_spin() {
        // A marker icon (XEE_*_IconA_01): camera-facing, aspect 1 (1 × 0.5),
        // 0x5C0E20 / 0x5BB440: u along right, v along down, no angle.
        let mut d = Description { life: [10.0, 0.0], aspect: 1, spin_range: 360.0, range: 100.0, ..Default::default() };
        d.size = Cubic([[0.0; 4], [0.0; 4], [0.0; 4], [2.0, 90.0, 0.0, 0.0]]);
        d.color = Cubic([[0.0; 4], [0.0; 4], [0.0; 4], [255.0; 4]]);
        let lib = Library { descriptions: vec![d], ..Default::default() };
        let mut sys = System::default();
        let mut e = Emitter::new(0, Mat4::IDENTITY, 7);
        sys.emit(&lib, &mut e, -1.0);
        let q = sys.quads(&lib, Vec3::new(0.0, -5.0, 0.0), Vec3::X, Vec3::Z, Vec3::Y, 500.0);
        let q = &q[0];
        let at = sys.particles[0].position;
        // The texture's top left (u0, v0) at −right + up, its width (1)
        // across, its height (0.5) up.
        let tl = q.uv.iter().position(|uv| *uv == [0.0, 0.0]).unwrap();
        assert!((q.corners[tl] - (at + Vec3::new(-1.0, 0.0, 0.5))).length() < 1e-4);
        let br = q.uv.iter().position(|uv| *uv == [1.0, 1.0]).unwrap();
        assert!((q.corners[br] - (at + Vec3::new(1.0, 0.0, -0.5))).length() < 1e-4);
    }

    #[test]
    fn burst_counts_and_falls() {
        let mut d = Description {
            life: [1.0, 0.0],
            speed: [2.0, 0.0],
            gravity: 10.0,
            cone: 10.0,
            range: 100.0,
            ..Default::default()
        };
        d.size = Cubic([[0.0; 4], [0.0; 4], [0.0; 4], [1.0, 0.0, 0.0, 0.0]]);
        d.color = Cubic([[0.0; 4], [0.0; 4], [0.0; 4], [255.0; 4]]);
        let lib = Library { descriptions: vec![d], ..Default::default() };
        let mut sys = System::default();
        let mut e = Emitter::new(0, Mat4::IDENTITY, 7);
        // Rate 0 steps 0.1: a full share gives the first particle and
        // nine more.
        sys.emit(&lib, &mut e, -1.0);
        assert_eq!(sys.particles.len(), 10);
        let z0 = sys.particles[0].position.z;
        for _ in 0..30 {
            sys.update(&lib, 1.0 / 60.0, |_| None);
        }
        assert!(sys.particles[0].position.z < z0 + 1.0);
        assert!(sys.particles[0].velocity().z < 2.0 - 4.0);
        for _ in 0..40 {
            sys.update(&lib, 1.0 / 60.0, |_| None);
        }
        assert!(sys.particles.is_empty());
        let q = sys.quads(&lib, Vec3::new(0.0, -5.0, 0.0), Vec3::X, Vec3::Z, Vec3::Y, 500.0);
        assert!(q.is_empty());
    }
}

ob_core::persist!(Library { descriptions, templates });
