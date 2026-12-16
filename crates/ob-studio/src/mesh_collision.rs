//! Collision from a mesh, for Studio (docs/modding/map-editor.md "Collision from a mesh"; part of #93): the
//! window's Build collision action and the `collision mesh` command are [`Op::BuildMeshCollision`], which runs
//! [`build`] on an added prop's model. The faces come from `ob_assets::world::faces_from_mesh`; what is added here
//! is reading the model's triangles, leaving out what the world's collision has already (an original barrier),
//! and telling the player about thin or open meshes ([`warnings`]).

use glam::{Mat4, Vec3};
use ob_assets::world::{MeshParams, World, face_key, face_of_record, faces_from_mesh, packs_of};
use ob_formats::formats::collision::face_record;
use ob_map::tools::map::format::{CollisionEdit, MapMod, mesh_records};
use ob_map::tools::map::ops::Refused;
use std::collections::{HashMap, HashSet};

/// The surface id a build gives its faces unless told otherwise (the road's, in L4RA).
pub const DEFAULT_SURFACE: u8 = 16;
/// A mesh thinner than this (metres, in any direction) can be driven through at speed.
pub const THIN: f32 = 0.5;

/// An object's triangles in its own space.
pub struct SolidMesh {
    pub vertices: Vec<Vec3>,
    pub triangles: Vec<[u32; 3]>,
}

/// The triangles of placement `i`'s model (its detail model; the index list is a triangle list).
pub fn solid_mesh(world: &World, i: usize) -> Option<SolidMesh> {
    let p = world.placements.get(i)?;
    let s = world.solids.get(p.solid)?;
    let vertices: Vec<Vec3> = s.vertices.iter().map(|v| Vec3::from(v.position)).collect();
    let triangles: Vec<[u32; 3]> =
        s.indices.chunks_exact(3).map(|t| [t[0] as u32, t[1] as u32, t[2] as u32]).filter(|t| t.iter().all(|&k| (k as usize) < vertices.len())).collect();
    (!triangles.is_empty()).then_some(SolidMesh { vertices, triangles })
}

/// What a build made.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Built {
    /// The face records the object owns now, sorted (the record a `[collision.mesh]` keeps).
    pub record: Vec<[u8; 32]>,
    pub floors: usize,
    pub walls: usize,
    /// Triangles left out (facing down, without area, off the model).
    pub skipped: usize,
    /// Faces the world's collision has already (an original barrier or an earlier copy), not written again.
    pub present: usize,
    /// Faces outside every collision grid of the region, not written.
    pub outside: usize,
    /// What to tell the player: thin or open meshes, faces that did not go in.
    pub notes: Vec<String>,
}

/// How a build is made (each as the last build had it when left out).
#[derive(Clone, Copy, Debug)]
pub struct Params {
    pub surface: u8,
    pub levels: bool,
    pub flip: bool,
}

impl Default for Params {
    fn default() -> Params {
        Params { surface: DEFAULT_SURFACE, levels: false, flip: false }
    }
}

/// The collision of placement `i`'s mesh as it stands now. `previous` is the object's record (what the world's
/// collision holds of it already, which does not count as "present").
pub fn build(world: &World, i: usize, previous: &[[u8; 32]], params: Params) -> Result<Built, Refused> {
    let mesh = solid_mesh(world, i).ok_or(Refused::NoMesh)?;
    let to_world = world.placements[i].transform;
    let p = MeshParams { surface: params.surface, levels: params.levels, flip_winding: params.flip, ..MeshParams::default() };
    let made = faces_from_mesh(ob_assets::world::Mesh { vertices: &mesh.vertices, triangles: &mesh.triangles }, to_world, &p);
    if made.faces.is_empty() {
        return Err(Refused::NoMesh);
    }
    let mut out = Built { floors: made.floors, walls: made.walls, skipped: made.skipped, ..Built::default() };
    // What the collision already has near the new faces, other than this object's own faces.
    let own: HashSet<(bool, Vec<[i32; 3]>)> = previous
        .iter()
        .map(|r| {
            let f = face_of_record(r);
            (f.is_wall(), sorted_key(&f.vertices[..f.corners.clamp(3, 4)]))
        })
        .collect();
    let (lo, hi) = made.faces.iter().flat_map(|(f, _)| f.vertices[..f.corners.clamp(3, 4)].iter().copied()).fold(
        (Vec3::MAX, Vec3::MIN),
        |(l, h), v| (l.min(v), h.max(v)),
    );
    let mut there: HashSet<(bool, Vec<[i32; 3]>)> = HashSet::new();
    for f in world.ground.faces() {
        let n = f.corners.clamp(3, 4);
        let c = &f.vertices[..n];
        if c.iter().any(|v| v.x >= lo.x - 1.0 && v.x <= hi.x + 1.0 && v.y >= lo.y - 1.0 && v.y <= hi.y + 1.0) {
            there.insert((f.is_wall(), sorted_key(c)));
        }
    }
    let grids: Vec<([f32; 2], u16, u16)> = world.ground.grids().map(|g| (g.origin, g.width, g.height)).collect();
    for (face, rec) in &made.faces {
        let k = (face.is_wall(), sorted_key(&face.vertices[..face.corners.clamp(3, 4)]));
        if there.contains(&k) && !own.contains(&k) {
            out.present += 1;
        } else if !grids.is_empty() && packs_of(face, &grids).is_empty() {
            out.outside += 1;
        } else {
            out.record.push(*rec);
        }
    }
    if out.record.is_empty() {
        return Err(Refused::NoMesh);
    }
    out.notes = warnings(&mesh, to_world, made.walls);
    if out.present > 0 {
        out.notes.push(format!("{} faces are already in the region's collision (an original barrier) and were not doubled", out.present));
    }
    if out.outside > 0 {
        out.notes.push(format!("{} faces lie outside the region's collision and were not written", out.outside));
    }
    Ok(out)
}

fn sorted_key(c: &[Vec3]) -> Vec<[i32; 3]> {
    let mut k = face_key(c);
    k.sort_unstable();
    k
}

/// Warnings about a mesh the builder can take but a car may drive through: an open surface (an edge that
/// only one triangle has) and a thin mesh with walls (at speed a car crosses a wall in one step).
pub fn warnings(mesh: &SolidMesh, to_world: Mat4, walls: usize) -> Vec<String> {
    let mut notes = Vec::new();
    // Weld vertices by position (a model repeats vertices for its texture seams).
    let mut ids: HashMap<[i64; 3], u32> = HashMap::new();
    let mut weld = |v: Vec3| -> u32 {
        let k = [(v.x * 1000.0).round() as i64, (v.y * 1000.0).round() as i64, (v.z * 1000.0).round() as i64];
        let n = ids.len() as u32;
        *ids.entry(k).or_insert(n)
    };
    let w: Vec<u32> = mesh.vertices.iter().map(|v| weld(*v)).collect();
    let mut edges: HashMap<(u32, u32), u32> = HashMap::new();
    for t in &mesh.triangles {
        let c = t.map(|i| w[i as usize]);
        if c[0] == c[1] || c[1] == c[2] || c[0] == c[2] {
            continue;
        }
        for (a, b) in [(c[0], c[1]), (c[1], c[2]), (c[2], c[0])] {
            *edges.entry((a.min(b), a.max(b))).or_default() += 1;
        }
    }
    let open = edges.values().filter(|&&n| n == 1).count();
    let crowded = edges.values().filter(|&&n| n > 2).count();
    if open > 0 {
        notes.push(format!(
            "the mesh is open ({open} edges belong to one triangle only): a car can pass through the gaps; draw closed solids"
        ));
    }
    if crowded > 0 {
        notes.push(format!("{crowded} edges are shared by more than two triangles: the mesh is not a clean solid"));
    }
    let (lo, hi) = mesh.vertices.iter().map(|v| to_world.transform_point3(*v)).fold(
        (Vec3::MAX, Vec3::MIN),
        |(l, h), v| (l.min(v), h.max(v)),
    );
    let size = hi - lo;
    if walls > 0 && size.min_element() < THIN {
        notes.push(format!(
            "the mesh is thin ({:.2} m in one direction): a wall less than {THIN} m thick can be driven through at speed",
            size.min_element()
        ));
    }
    notes
}

/// Where a prop's mesh collision stands.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Status {
    /// No build for it.
    None,
    /// Built, and the prop has not moved since.
    Current { faces: usize },
    /// Built, and the prop has moved or turned since: the faces stand where it was.
    Moved { faces: usize },
}

/// The edit that holds object `id`'s mesh collision.
pub fn edit_of<'a>(map: &'a MapMod, id: &str) -> Option<(usize, &'a CollisionEdit)> {
    map.collision.iter().enumerate().find(|(_, e)| matches!(e, CollisionEdit::Mesh { object, .. } if object == id))
}

/// Whether the build of added prop `id` (placement `i`) still stands where the prop does.
pub fn status(map: &MapMod, world: &World, id: &str, i: usize) -> Status {
    let Some((_, CollisionEdit::Mesh { faces, surface, levels, flip, .. })) = edit_of(map, id) else { return Status::None };
    let stored = mesh_records(faces).unwrap_or_default();
    let (Some(mesh), Some(p)) = (solid_mesh(world, i), world.placements.get(i)) else {
        return Status::Moved { faces: stored.len() };
    };
    let params = MeshParams { surface: *surface, levels: *levels, flip_winding: *flip, ..MeshParams::default() };
    let now = faces_from_mesh(ob_assets::world::Mesh { vertices: &mesh.vertices, triangles: &mesh.triangles }, p.transform, &params);
    let now: HashSet<[u8; 32]> = now.faces.iter().map(|f| f.1).collect();
    // `face_record` of a stored record is the record itself; the builder's own bytes are compared.
    debug_assert!(stored.iter().all(|r| face_record(&face_of_record(r)) == *r));
    if stored.iter().all(|r| now.contains(r)) { Status::Current { faces: stored.len() } } else { Status::Moved { faces: stored.len() } }
}

/// What to tell about placement `i`'s mesh before (or after) a build: thin or open meshes.
pub fn check(world: &World, i: usize) -> Vec<String> {
    let Some(mesh) = solid_mesh(world, i) else { return vec!["its model has no mesh to build collision from".into()] };
    let to_world = world.placements[i].transform;
    let made = faces_from_mesh(
        ob_assets::world::Mesh { vertices: &mesh.vertices, triangles: &mesh.triangles },
        to_world,
        &MeshParams::default(),
    );
    warnings(&mesh, to_world, made.walls)
}
