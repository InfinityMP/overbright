//! The types of the scenery sections ([`super::scenery`] reads them from the original's chunks).

use glam::{Mat3, Vec3};

#[derive(Clone, Debug)]
pub struct SceneryInfo {
    pub name: String,
    /// Solid hashes, highest detail first. `0` means "no solid at this LOD".
    pub lod_solids: [u32; 3],
    /// Bounding radius (+0x3C). The scenery cull (0x5D6580) adds 6
    /// (0x7A47D4) and sizes the prop on screen with it (0x5D64E0).
    pub radius: f32,
}

#[derive(Clone, Debug)]
pub struct SceneryInstance {
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    /// Index into the section's [`SceneryInfo`] table.
    pub info: u16,
    pub flags: u16,
    pub position: Vec3,
    /// `p_world = rotation * p_local + position`. The file stores the local
    /// X, Y, Z axes as rows and the game multiplies row vectors (`p * M`);
    /// that convention was checked against the stored bounding boxes.
    pub rotation: Mat3,
}

#[derive(Clone, Debug, Default)]
pub struct ScenerySection {
    pub section_number: u32,
    pub infos: Vec<SceneryInfo>,
    pub instances: Vec<SceneryInstance>,
}
