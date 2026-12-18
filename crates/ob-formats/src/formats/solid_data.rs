//! The data of a mesh as the engine uses it: vertices, normals, indices and the draw ranges with their textures and
//! light materials. The parser of the original's solid lists is [`super::solid`]; the open-file reader is in
//! `ob-asset-format` (`meshes`).

/// The world vertex format: position, prelit colour, one UV set.
#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub position: [f32; 3],
    /// Baked lighting, stored as D3DCOLOR (bytes B, G, R, A).
    pub color: [u8; 4],
    pub uv: [f32; 2],
}

pub const VERTEX_STRIDE: usize = 24;
/// Car (and other lit) meshes: position, normal, colour, UV. Normals were
/// checked to be unit length on every 240SX vertex.
pub const LIT_VERTEX_STRIDE: usize = 36;

/// One contiguous run of indices drawn with one texture.
#[derive(Clone, Debug)]
pub struct Material {
    /// Index into [`Solid::textures`].
    pub texture_slot: u8,
    /// Index into [`Solid::light_materials`]; 0xFF = the default material.
    pub light_material: u8,
    pub first_index: u32,
    pub index_count: u32,
    /// The record's flags (+0x38): the car draw's flags. 0x5C5BB1 queues
    /// them with the draw (0x5CEB40 → entry +0x14) and 0x5BD4B0 builds
    /// car.efx's constants from them (0x5CF559): 0x100 clear → no env map,
    /// 0x80 clear → no diffuse / specular. They differ from the mesh
    /// header's (`Solid::mesh_flags`) per material, e.g. the 240SX's
    /// BASE_A / TRUNK_A DULLPLASTIC ranges carry 0x4080 in a 0xC180 mesh
    /// (docs/notes/graphics/car-look.md "Car paint, reflections and rims against the original").
    pub flags: u32,
}

#[derive(Clone, Debug)]
pub struct Solid {
    pub name: String,
    pub hash: u32,
    pub bbox_min: [f32; 3],
    pub bbox_max: [f32; 3],
    /// Hashes of the textures referenced by [`Material::texture_slot`].
    pub textures: Vec<u32>,
    pub vertices: Vec<Vertex>,
    /// One per vertex for 36-byte (lit) meshes, empty otherwise.
    pub normals: Vec<[f32; 3]>,
    /// Light-material name hashes (chunk 0x00134013), looked up in the
    /// global table (GLOBALB 0x00135200) to light car parts.
    pub light_materials: Vec<u32>,
    pub indices: Vec<u16>,
    pub materials: Vec<Material>,
    /// Mesh header flags (+0x0C). SPEED2.EXE 0x5C58B0 picks the mesh's
    /// effect from these through the table at 0x800464: 0x01 → worldbone,
    /// 0x40 → worldreflect (wet-road reflection), 0x80 → car; else world.
    pub mesh_flags: u32,
    /// The solid's position markers (chunk 0x13401A), as
    /// [`super::solid::solid_markers`] reads them: (name hash, column-major matrix).
    pub markers: Vec<(u32, [f32; 16])>,
    /// The markers as the scenery cull 0x5D6580 reads them for its light
    /// flares (0x5D6863…0x5D69A9, walking 0x48D8A0): (record +0x04, the
    /// marker's kind; the translation row +0x40 less the header's +0x70).
    pub light_markers: Vec<(u32, glam::Vec3)>,
}

pub const MESH_FLAG_SKINNED: u32 = 0x01;
/// Set on most car meshes; 0x5BD4B0 uses it to enable the environment map.
pub const MESH_FLAG_NORMALS: u32 = 0x100;
pub const MESH_FLAG_REFLECTIVE: u32 = 0x40;
pub const MESH_FLAG_CAR_SHADER: u32 = 0x80;

ob_core::persist!(Solid { name, hash, bbox_min, bbox_max, textures, vertices: pod, normals: pod, light_materials, indices: pod, materials, mesh_flags, markers, light_markers });
ob_core::persist!(Material { texture_slot, light_material, first_index, index_count, flags });
