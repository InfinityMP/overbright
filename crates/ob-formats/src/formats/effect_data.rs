//! The data of the world's effects as the game uses them: particle effect descriptions, placed emitters and the horizon
//! fog's sources. The parsers of the original's chunks are in [`super::effects`]; the open-file readers are in
//! `ob-asset-format` (`world_effects`).

use glam::{Mat4, Vec3};

/// A cubic in the age fraction t (0x4881D0): four rows of four, `row0·t³ +
/// row1·t² + row2·t + row3`, one column per channel.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Cubic(pub [[f32; 4]; 4]);

impl Cubic {
    pub fn at(&self, t: f32) -> [f32; 4] {
        let m = &self.0;
        let (t2, t3) = (t * t, t * t * t);
        std::array::from_fn(|c| m[0][c] * t3 + m[1][c] * t2 + m[2][c] * t + m[3][c])
    }
}

/// An emitter description (the 0x220-byte record; offsets in the record).
#[derive(Clone, Debug, Default)]
pub struct Description {
    /// +0x180, and its hash at +8.
    pub name: String,
    pub hash: u32,
    /// +0xC: the texture's hash (+0x1C0 its name).
    pub texture: u32,
    /// +0x10: the group hash (+0x1F0 its name).
    pub group: u32,
    /// +0x18: 0 jitters the emitter's z axis by ±(+0x50)/2 about each
    /// axis, else a cone of half angle +0x50 (see `direction`).
    pub spherical: bool,
    /// +0x19 / +0x1A: the flip-book's columns and rows, as powers of two.
    pub columns_log2: u8,
    pub rows_log2: u8,
    /// +0x1B: flip-book frames per second (0: no animation).
    pub fps: u8,
    /// +0x1C: start each particle on a random frame.
    pub random_frame: bool,
    /// +0x1D: flip half the particles' spin.
    pub random_flip: bool,
    /// +0x1E: the particles are carried by the emitter's owner each frame
    /// rather than taking its velocity at birth.
    pub carried: bool,
    /// +0x1F: the aspect (0..3, 0x7F3944).
    pub aspect: u8,
    /// +0x20 (low nibble): 0 faces the camera, 1 lies in the world's XY
    /// plane, 2 XZ, 3 YZ; non-zero also puts the particles in the second
    /// list, drawn as quads (0x5C7E90) after the first (0x5C0E20).
    pub orientation: u8,
    /// +0x21: spawns at low detail too.
    pub low_detail: bool,
    /// +0x24/+0x28: on time and its spread; +0x2C/+0x30: off time.
    pub on_time: [f32; 2],
    pub off_time: [f32; 2],
    /// +0x34/+0x38: particles per unit of emission and the spread fraction.
    pub rate: [f32; 2],
    /// +0x3C/+0x40: life in seconds, spread.
    pub life: [f32; 2],
    /// +0x44/+0x48: speed, spread.
    pub speed: [f32; 2],
    /// +0x4C: the start angle's range, degrees.
    pub spin_range: f32,
    /// +0x50: the cone's half angle, degrees.
    pub cone: f32,
    /// +0x54/+0x58: the share of the emitter's velocity taken, spread.
    pub inherit: [f32; 2],
    /// +0x60: the box's centre, +0x70 its size (emitter space).
    pub offset: Vec3,
    pub extent: Vec3,
    /// +0x80: no spawning beyond this distance from the view.
    pub range: f32,
    /// +0x84: gravity (down, m/s²); +0x88: quadratic drag.
    pub gravity: f32,
    pub drag: f32,
    /// +0x8C: the on-screen size bound, pixels (0: 512).
    pub max_pixels: f32,
    /// +0x100: colour (R, G, B, A, 0..255) over the age fraction.
    pub color: Cubic,
    /// +0x140: column 0 the size (m), column 1 the spin (65536 a turn).
    pub size: Cubic,
    /// +0x5C: the car effect marker group its car emitters burst at
    /// (0x615CD0: render +0x548 + 8·group; 28 the purge's hood markers,
    /// 29 its wheel points, 10 the exhausts).
    pub marker_group: u32,
    /// +0x90: the colour keys' times (× 1/3 by 0x48B920), +0xA0 the four
    /// RGBA keys the +0x100 cubic runs through.
    pub key_times: [f32; 4],
    pub key_colors: [[f32; 4]; 4],
}

impl Description {
    /// The flip-book's frame count.
    pub fn frames(&self) -> u32 {
        (1u32 << self.columns_log2.min(7)) * (1u32 << self.rows_log2.min(7))
    }
}

/// An emitter placed in a track section. 0x491C70 reads a 0x35020 chunk
/// whose version (aligned +8) is 6: from aligned +0x10, as many emitter
/// instances as aligned +0xC, 0xD0 bytes each, used as they are. Each is
/// bound to the description its +0x0C names (0x48BC00, into +0x1C) and
/// started (0x48BC50); 0x491D50 unlinks them when the section goes.
#[derive(Clone, Debug, PartialEq)]
pub struct Placed {
    /// The section whose pack holds it (the pack's first word) and its place in the pack: what a mod names it by.
    pub section: u32,
    pub index: u32,
    /// +0x90: its own name (its hash is +0x08).
    pub name: String,
    /// +0x0C: the description's name hash.
    pub description: u32,
    /// +0x10: 1 emitting, 0 waiting; any other state is filed apart by
    /// 0x48BC50 (state 2) and never runs.
    pub state: u32,
    /// +0x2C: the switch that must be held for it to run (0x492E10 →
    /// 0x5D7450, the list at 0x88A28C); 0 runs always. The shops' markers
    /// hold `FREE_ROAM`'s hash.
    pub switch: u32,
    /// +0x40: its matrix.
    pub transform: Mat4,
}

/// One horizon fog source (a type-6 record of chunk 0x34250).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct HorizonSource {
    /// Its place among the track file's records: what a mod names it by.
    pub index: u32,
    /// +0x0C…+0x14, 0–255.
    pub colour: [f32; 3],
    /// +0x20…+0x28.
    pub position: Vec3,
    /// +0x2C: from here on the weight is 1.
    pub full: f32,
    /// +0x34: nearer than this the weight is 0.
    pub start: f32,
}

ob_core::persist!(Description {
    name,
    hash,
    texture,
    group,
    spherical,
    columns_log2,
    rows_log2,
    fps,
    random_frame,
    random_flip,
    carried,
    aspect,
    orientation,
    low_detail,
    on_time,
    off_time,
    rate,
    life,
    speed,
    spin_range,
    cone,
    inherit,
    offset,
    extent,
    range,
    gravity,
    drag,
    max_pixels,
    color,
    size,
    marker_group,
    key_times,
    key_colors
});
ob_core::persist!(Placed { section, index, name, description, state, switch, transform });
ob_core::persist!(HorizonSource { index, colour, position, full, start });

impl ob_core::cache::Persist for Cubic {
    fn put(&self, w: &mut ob_core::cache::Writer) {
        ob_core::cache::Persist::put(&self.0, w)
    }
    fn get(r: &mut ob_core::cache::Reader) -> ob_core::cache::Got<Self> {
        ob_core::cache::Persist::get(r).map(Cubic)
    }
}
