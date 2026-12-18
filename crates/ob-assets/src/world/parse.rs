use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;

use anyhow::{Context, Result};
use glam::{Mat4, Vec3};

use crate::collision::{BarrierSwitches, Collision, Source};
use ob_formats::formats::bundle;
use ob_formats::formats::bundle::id;
use ob_formats::formats::collision::{BARRIER_GROUPS, COLLISION_PACK, parse_barrier_groups, parse_collision_grid, parse_collision_pack};
use ob_formats::formats::hash::bin_hash;
use ob_asset_format::lighting::OpenPacks;
use ob_asset_format::smackables::{OpenProps, track_props};
use ob_asset_format::world_effects;
use ob_formats::formats::light_data::{FLARE_PACK, FlarePack, LIGHT_PACK, LightPack};
use ob_formats::formats::scenery::parse_scenery_section;
use ob_formats::formats::smackable_data::{OBJECT_INSTANCES, ObjectInstance};
use ob_formats::formats::solid::{Solid, parse_solid_list};
use ob_formats::formats::texture::{Texture, parse_texture_pack};
use ob_formats::formats::texture_anim::{TEXTURE_ANIMATIONS, TextureAnimation, parse_texture_animations};
use ob_formats::formats::track::{StreamingSection, parse_streaming_sections};
use ob_formats::formats::visibility_data::Visibility;

use super::*;

/// Files outside the track that hold texture packs the world refers to, in
/// the game's region ([`ob_core::region`]).
pub fn shared_texture_files() -> [&'static str; 5] {
    shared_texture_files_in(ob_core::region::get())
}

/// The same in `region`: the last is the region's textures (0x57FC5E),
/// GlobalTexturesNA.bin for region 0 (US), else ROW (the European
/// release's region 0x7FA73C is 6).
pub fn shared_texture_files_in(region: u32) -> [&'static str; 5] {
    [
        "GLOBAL/GLOBALB.BUN",
        "GLOBAL/GLOBALA.BUN",
        "GLOBAL/InGameCommon.bun",
        "TRACKS/LOC4DYNTEX.BIN",
        if region == 0 { "GLOBAL/GlobalTexturesNA.bin" } else { "GLOBAL/GlobalTexturesROW.bin" },
    ]
}

/// Floors and walls from the render triangles, for a track without
/// collision packs: upward faces are floors, steep ones walls (a stand-in).
pub fn render_collision(world: &World) -> Collision {
    let mut triangles = Vec::new();
    for (index, placement) in world.placements.iter().enumerate() {
        let solid = &world.solids[placement.solid];
        let section_in_region = placement.section % 100;
        // The race-only barriers stay out of this stand-in, as before they
        // were placed.
        if solid.name.starts_with("PAN_")
            || placement.section >= 2400
            || section_in_region >= 90
            || placement.flags & RACE_ONLY_FLAG != 0
        {
            continue;
        }
        for m in &solid.materials {
            let see_through = solid
                .textures
                .get(m.texture_slot as usize)
                .and_then(|h| world.textures.get(h))
                .is_some_and(|t| t.alpha_test || t.blend != ob_formats::formats::texture::Blend::None);
            if see_through {
                continue;
            }
            let range = m.first_index as usize..(m.first_index + m.index_count) as usize;
            for tri in solid.indices[range].chunks_exact(3) {
                let corners: [Vec3; 3] = std::array::from_fn(|i| {
                    placement.transform.transform_point3(Vec3::from(solid.vertices[tri[i] as usize].position))
                });
                let n = (corners[1] - corners[0]).cross(corners[2] - corners[0]).normalize_or_zero();
                triangles.push(Source { corners, tag: index as u32, wall: n.z.abs() < 0.5, flags: 0, group: 0 });
            }
        }
    }
    let collision = Collision::new(&triangles);
    log::info!("collision: {} triangles", collision.triangle_count());
    collision
}

/// Every texture pack in a file, parsed in file order.
pub fn texture_packs(file: &[u8]) -> Vec<Result<Vec<Texture>>> {
    let mut packs = Vec::new();
    bundle::walk(bundle::chunks(file, 0), &mut |c| {
        if c.id == id::TEXTURE_PACK {
            packs.push(c);
        }
    });
    packs.into_iter().map(parse_texture_pack).collect()
}

/// The chunks of the stream file the reader takes from the open items: the scenery's and the solid lists' (`SOLID`
/// runs; a list the set does not hold keeps its bytes).
const OPEN_STREAM_CHUNKS: [u32; 4] = [
    ob_asset_format::world::OPEN_SCENERY_CHUNKS[0],
    ob_asset_format::world::OPEN_SCENERY_CHUNKS[1],
    ob_asset_format::world::OPEN_SCENERY_CHUNKS[2],
    0x8013_4010,
];

/// One streaming section's contents, as pass 1 of [`World::load`] reads
/// them (each list in the section's chunk order).
#[derive(Default)]
pub struct SectionData {
    solids: Vec<Solid>,
    textures: Vec<Texture>,
    texture_animations: Vec<TextureAnimation>,
    light_packs: Vec<LightPack>,
    flare_packs: Vec<FlarePack>,
    placed_emitters: Vec<ob_formats::formats::effect_data::Placed>,
    objects: Vec<ObjectInstance>,
    scenery: Vec<(u32, ob_formats::formats::scenery::ScenerySection)>,
}

/// Whether the game loads a streaming section's range. Sections are loaded
/// only by number (0x5DACC0, fed by 0x5E5120's fixed list, the visible
/// lists and the extra numbers, each taken only when not zero), so the
/// table's first record, `--` (number 0, +0x10 = 0, a range from offset 0
/// over whole chunks of other sections), is never loaded: in L4RH and L4RR
/// its range holds Z0's scenery section (the SKYDOME), which would else be
/// placed a second time.
fn loads(section: &StreamingSection) -> bool {
    section.number != 0
}

/// What the load takes from the track file besides the sections' table. Read right behind the file, beside the much
/// longer read of the stream file (its time is in that span, "World::load: read"): the visibility data is some 170 KB of
/// text in a base set, 5 to 6 ms to read.
struct TrackHead {
    visibility: Result<Visibility, String>,
    parameter_maps: Result<HashMap<u32, ParameterMap>, String>,
    horizon_fog: Vec<ob_formats::formats::effect_data::HorizonSource>,
}

impl TrackHead {
    fn of(path: &Path, bytes: &[u8]) -> TrackHead {
        TrackHead {
            visibility: ob_asset_format::visibility::track_visibility(path, bytes),
            parameter_maps: ob_asset_format::lighting::parameter_maps(path, bytes),
            horizon_fog: world_effects::horizon_sources(path, bytes),
        }
    }
}

/// The stream file's solid lists as the base set's open files hold them: the lists by their number in the file, and
/// where each list chunk's body lies (the file's top-level list chunks, in file order, are numbered as the importer
/// numbered them).
struct OpenLists {
    lists: std::collections::BTreeMap<usize, ob_asset_format::meshes::OpenList>,
    by_offset: std::collections::HashMap<usize, usize>,
}

impl OpenLists {
    fn of(path: &Path, stream: &[u8]) -> Option<OpenLists> {
        let lists = ob_asset_format::meshes::open_numbered(path)?;
        let by_offset = bundle::chunks(stream, 0)
            .filter(|c| c.id == id::SOLID_LIST)
            .enumerate()
            .map(|(n, c)| (c.offset, n))
            .collect();
        Some(OpenLists { lists, by_offset })
    }
}

impl SectionData {
    fn parse(stream: &[u8], section: &StreamingSection, scenery: bool, lists: Option<&OpenLists>, packs: &OpenPacks, props: &OpenProps, emitters: &world_effects::OpenEmitters) -> Result<SectionData> {
        let mut d = SectionData::default();
        let start = section.file_offset as usize;
        let end = (start + section.size as usize).min(stream.len());
        for chunk in bundle::chunks(&stream[start..end], start) {
            match chunk.id {
                id::SOLID_LIST => {
                    let open = lists.and_then(|l| l.by_offset.get(&chunk.offset).and_then(|n| l.lists.get(n)));
                    let solids = match open {
                        Some(l) => l.solids(None).map_err(anyhow::Error::msg),
                        None => parse_solid_list(chunk),
                    };
                    d.solids.extend(solids.with_context(|| format!("section {}", section.name))?)
                }
                id::TEXTURE_PACK => {
                    d.textures.extend(parse_texture_pack(chunk).with_context(|| format!("section {}", section.name))?)
                }
                TEXTURE_ANIMATIONS => d
                    .texture_animations
                    .extend(parse_texture_animations(chunk).with_context(|| format!("section {}", section.name))?),
                LIGHT_PACK => d.light_packs.push(packs.light(chunk)),
                FLARE_PACK => d.flare_packs.extend(packs.flare(chunk)),
                id if world_effects::is_emitter_pack(id) => d.placed_emitters.extend(emitters.placed(chunk)),
                OBJECT_INSTANCES => d.objects.extend(props.instances(chunk)),
                id::SCENERY_SECTION if scenery => d.scenery.push((
                    section.number,
                    parse_scenery_section(chunk).with_context(|| format!("section {}", section.name))?,
                )),
                _ => {}
            }
        }
        Ok(d)
    }
}

impl World {
    /// Load `TRACKS/<name>.BUN` + `TRACKS/STREAM<name>.BUN`, e.g. `name = "L4RA"`.
    pub fn load(game_root: &Path, name: &str) -> Result<World> {
        let _t = ob_core::prof::span("World::load");
        let sources = World::sources(name);
        let srcs: Vec<&str> = sources.iter().map(String::as_str).collect();
        let kind = ob_core::cache::TrackCache::kind(name);
        if ob_core::cache::dir().is_none() {
            let mut world = World::parse(game_root, name)?;
            let mut w = ob_core::cache::Writer::default();
            world.put_rest(&mut w);
            world.loaded = w.buf.into();
            return Ok(world);
        }
        if let Some(file) = ob_core::cache::CacheFile::open(crate::BUILD_ID, game_root, &kind, &srcs) {
            let _t = ob_core::prof::span("World::load: from the cache");
            match World::from_sections(&file) {
                Some(mut w) => {
                    w.loaded = file.bytes("w.rest").unwrap_or_default();
                    w.cache = Some(ob_core::cache::TrackCache::hit(crate::BUILD_ID, game_root, kind, sources, file));
                    return Ok(w);
                }
                None => log::warn!("cache {kind}: does not decode, parsing"),
            }
        }
        let mut world = World::parse(game_root, name)?;
        let sections = {
            let _t = ob_core::prof::span("World::load: cache sections");
            world.to_sections()
        };
        world.loaded = sections.iter().find(|s| s.0 == "w.rest").map(|s| s.1.clone()).unwrap_or_default();
        world.cache = Some(ob_core::cache::TrackCache::miss(crate::BUILD_ID, game_root, kind, sources, sections));
        Ok(world)
    }

    /// The game files a load of `name` reads (paths under the game's
    /// folder), which its cache is keyed on.
    pub fn sources(name: &str) -> Vec<String> {
        let mut v = vec![format!("TRACKS/{name}.BUN"), format!("TRACKS/STREAM{name}.BUN")];
        v.extend(shared_texture_files().iter().map(|s| s.to_string()));
        v
    }

    /// Parse the track from the game's files (what [`World::load`] does
    /// without a valid cache).
    pub fn parse(game_root: &Path, name: &str) -> Result<World> {
        let t_read = ob_core::prof::span("World::load: read");
        // The two track files and the shared texture files are read side
        // by side (each its own allocation; the reads themselves are cheap,
        // the first touch of the pages is not).
        // The scenery from the open files when the mounted base set holds every scenery chunk of the region as items
        // (docs/modding/asset-format/world.md §6): the stream file is then read without those chunks' bodies, which
        // are never rebuilt.
        let track_path = ob_core::game_fs::path(game_root, &format!("TRACKS/{name}.BUN"));
        let stream_path = ob_core::game_fs::path(game_root, &format!("TRACKS/STREAM{name}.BUN"));
        // The scenery items are read beside the other files; the stream file is the layer's sparse one when the
        // scenery comes from the items, else the whole file.
        let (open_scenery, ((track_bun, stream), shared_files)) = rayon::join(
            || {
                let _t = ob_core::prof::span("World::load: scenery items");
                ob_asset_format::world::open_scenery(&track_path)
            },
            || {
                rayon::join(
                    || {
                        rayon::join(
                            || ob_core::game_fs::read(game_root, &format!("TRACKS/{name}.BUN")).map(|b| {
                                let head = TrackHead::of(&track_path, &b);
                                (b, head)
                            }),
                            || match ob_core::game_fs::sparse(&stream_path, &OPEN_STREAM_CHUNKS).or_else(|| ob_core::game_fs::sparse(&stream_path, &ob_asset_format::world::OPEN_SCENERY_CHUNKS)) {
                                Some(m) => Ok((ob_core::cache::SourceBytes::Layer(m), true)),
                                None => ob_core::cache::SourceBytes::open(&stream_path).map(|b| (b, false)),
                            },
                        )
                    },
                    || {
                        use rayon::prelude::*;
                        shared_texture_files().par_iter().map(|shared| ob_core::game_fs::read(game_root, shared)).collect::<Vec<_>>()
                    },
                )
            },
        );
        let open_scenery = open_scenery
            .transpose()
            .map_err(|m| anyhow::anyhow!("{name}: the base set's scenery files are refused: {m}"))?;
        let (stream, is_sparse) = stream.with_context(|| format!("reading STREAM{name}.BUN"))?;
        // Both or neither: items without the sparse file (or the sparse file without items) read the original's bytes.
        let (open_scenery, stream) = match (open_scenery, is_sparse) {
            (Some(o), true) => (Some(o), Ok(stream)),
            (None, true) => (None, ob_core::cache::SourceBytes::open(&stream_path)),
            (_, false) => (None, Ok(stream)),
        };
        let stream = stream.with_context(|| format!("reading STREAM{name}.BUN"))?;
        let (track_bun, head) = track_bun.with_context(|| format!("reading {name}.BUN"))?;
        drop(t_read);
        let t_head = ob_core::prof::span("World::load: track bundle");
        let sections = parse_streaming_sections(&track_bun)?;
        let mut world = World {
            visibility: head.visibility.map_err(anyhow::Error::msg)?,
            parameter_maps: head.parameter_maps.map_err(anyhow::Error::msg)?,
            horizon_fog: head.horizon_fog,
            ..Default::default()
        };
        drop(t_head);

        // Pass 1: solids and textures from every section the game loads ([`loads`]): they are
        // parsed side by side, each into lists of its own, and merged in
        // file order with the same rules as one pass in that order: the
        // first solid and texture of a hash win, the last flip-book of a
        // hash wins, the rest are appended in order.
        let open_lists = OpenLists::of(&stream_path, &stream);
        let open_packs = OpenPacks::of(&stream_path, &stream);
        let open_props = OpenProps::of(&stream_path, &stream);
        let open_emitters = world_effects::OpenEmitters::of(&stream_path, &stream);
        if let Some(l) = &open_lists {
            log::info!("{name}: {} solid lists read from the base set's open items", l.lists.len());
        }
        let t_pass1 = ob_core::prof::span("World::load: sections");
        let parsed: Vec<Result<SectionData>> = {
            use rayon::prelude::*;
            sections.par_iter().filter(|s| loads(s)).map(|section| SectionData::parse(&stream, section, open_scenery.is_none(), open_lists.as_ref(), &open_packs, &open_props, &open_emitters)).collect()
        };
        let mut scenery = Vec::new();
        if let Some(open) = open_scenery {
            log::info!("{name}: {} scenery sections read from the base set's open items", open.len());
            scenery = open;
        }
        let mut objects = Vec::new();
        for data in parsed {
            let data = data?;
            for solid in data.solids {
                world.add_solid(solid);
            }
            for texture in data.textures {
                world.textures.entry(texture.hash).or_insert(texture);
            }
            for a in data.texture_animations {
                world.texture_animations.insert(a.hash, a);
            }
            world.light_packs.extend(data.light_packs);
            world.flare_packs.extend(data.flare_packs);
            world.placed_emitters.extend(data.placed_emitters);
            objects.extend(data.objects);
            scenery.extend(data.scenery);
        }

        drop(t_pass1);
        world.sections = sections;
        let t_coll = ob_core::prof::span("World::load: collision");

        // Barrier groups: race and career-stage barriers. Every face is
        // kept; a face of a group other than 0 counts while its group is
        // on. All are off once the track is in (0x5D8360); a race or free
        // roam switches its own on (`set_up_barriers`).
        // From the open files when the mounted base set holds them (collision.md §5), else from the original's chunk.
        let open_shared = ob_asset_format::collision::open_shared(&ob_core::game_fs::path(game_root, &format!("TRACKS/{name}.BUN")))
            .transpose()
            .map_err(|r| anyhow::anyhow!("{name}: the base set's collision file is refused: {r}"))?;
        fn open_chunk(id: u32, body: &[u8]) -> bundle::Chunk<'_> {
            bundle::Chunk { id, body, offset: 8 }
        }
        world.barrier_groups = match open_shared.as_ref().and_then(|s| s.groups.as_deref()) {
            Some(body) => parse_barrier_groups(open_chunk(BARRIER_GROUPS, body)),
            None => bundle::chunks(&track_bun, 0).find(|c| c.id == BARRIER_GROUPS).map(parse_barrier_groups).unwrap_or_default(),
        };
        world.barriers = Arc::new(BarrierSwitches::new(world.barrier_groups.len()));

        // Collision packs sit at the top level of the stream file (parsed
        // side by side, merged in file order).
        // The packs come from the open files when the mounted base set holds every one of them (in the original's
        // order, ascending sections), checked as at import.
        let open_bodies = ob_asset_format::collision::open_packs(&ob_core::game_fs::path(game_root, &format!("TRACKS/STREAM{name}.BUN")))
            .transpose()
            .map_err(|r| anyhow::anyhow!("{name}: the base set's collision packs are refused: {r}"))?;
        if let Some(b) = &open_bodies {
            log::info!("{name}: {} collision packs read from the base set's open items", b.len());
        }
        let pack_chunks: Vec<_> = match &open_bodies {
            Some(bodies) => bodies.iter().map(|b| open_chunk(COLLISION_PACK, b)).collect(),
            None => bundle::chunks(&stream, 0).filter(|c| c.id == COLLISION_PACK).collect(),
        };
        let parsed_packs: Vec<_> = {
            use rayon::prelude::*;
            pack_chunks
                .into_par_iter()
                .map(|chunk| (parse_collision_pack(chunk), parse_collision_grid(chunk)))
                .collect()
        };
        let mut packs = Vec::new();
        for ((section, faces), grid) in parsed_packs {
            for f in &faces {
                let fans: &[[usize; 3]] = if f.corners == 4 { &[[0, 1, 2], [0, 2, 3]] } else { &[[0, 1, 2]] };
                for t in fans {
                    world.collision_faces.push(Source {
                        corners: t.map(|i| f.vertices[i]),
                        tag: section.unwrap_or(0) as u32,
                        wall: f.is_wall(),
                        flags: f.flags,
                        group: f.group,
                    });
                }
            }
            if let Some(grid) = grid {
                packs.push((grid, faces));
            }
        }
        world.ground = crate::ground::TrackGround::new(packs, world.visibility.detail_limit, world.barriers.clone());

        drop(t_coll);
        let t_shared = ob_core::prof::span("World::load: shared textures");
        // Textures the track shares with the rest of the game. Track textures
        // win over these when a hash appears in both. (Parsed side by side,
        // merged in the listed order.)
        let shared_packs: Vec<_> = {
            use rayon::prelude::*;
            shared_texture_files()
                .par_iter()
                .zip(&shared_files)
                .map(|(shared, bytes)| {
                    let bytes = bytes.as_ref().ok()?;
                    let emitters =
                        (*shared == "GLOBAL/GLOBALB.BUN").then(|| world_effects::file_descriptions(bytes));
                    Some((emitters, texture_packs(bytes)))
                })
                .collect()
        };
        for ((shared, bytes), parsed) in shared_texture_files().iter().zip(&shared_files).zip(shared_packs) {
            match (bytes, parsed) {
                (Ok(_), Some((emitters, packs))) => {
                    if let Some(e) = emitters {
                        world.emitters.descriptions.extend(e);
                        // GLOBALB's emitter records: the car effects'
                        // templates (0x48B8B0).
                        if let Ok(b) = bytes {
                            world.emitters.add_templates(b);
                        }
                    }
                    world.add_parsed_texture_packs(packs, shared);
                }
                (Err(e), _) => log::warn!("{shared}: {e}"),
                _ => {}
            }
        }
        drop(shared_files);

        // The track's own emitter descriptions follow GLOBALB's (0x491C70
        // appends each loaded chunk to 0x830D08).
        world.emitters.descriptions.extend(world_effects::descriptions(&track_path, &track_bun));

        drop(t_shared);
        let _t_rest = ob_core::prof::span("World::load: placements, props, doors");
        // Pass 2: place every scenery instance at its highest available LOD.
        // (section, index in the section) → placement, for the props.
        let mut by_instance = HashMap::new();
        for (section, group) in scenery {
            for (index, inst) in group.instances.iter().enumerate() {
                let Some(info) = group.infos.get(inst.info as usize) else { continue };
                let solid = info.lod_solids.iter().find_map(|h| world.solid_by_hash.get(h).copied());
                let Some(solid) = solid else {
                    world.missing_solids += 1;
                    continue;
                };
                if world.solids[solid].indices.is_empty() {
                    continue; // placeholder with no geometry
                }
                let transform = Mat4::from_cols(
                    inst.rotation.x_axis.extend(0.0),
                    inst.rotation.y_axis.extend(0.0),
                    inst.rotation.z_axis.extend(0.0),
                    inst.position.extend(1.0),
                );
                let low = if inst.flags & 0x0400 != 0 { 1 } else { 2 };
                let low_solid = world
                    .solid_by_hash
                    .get(&info.lod_solids[low])
                    .copied()
                    .filter(|&s| !world.solids[s].indices.is_empty());
                by_instance.insert((group.section_number as u32, index), world.placements.len());
                world.original_keys.push((group.section_number, index as u32, world.placements.len() as u32));
                let mid_solid = world
                    .solid_by_hash
                    .get(&info.lod_solids[1])
                    .copied()
                    .filter(|&s| !world.solids[s].indices.is_empty());
                world.placements.push(Placement {
                    solid,
                    low_solid,
                    mid_solid,
                    transform,
                    section,
                    flags: inst.flags,
                    cull_radius: info.radius + 6.0,
                });
            }
        }

        // Knock-over props: the infos, their collision volumes and the
        // scenery-instance table in the track bundle, the instances in the
        // sections; each stands in for a scenery placement.
        let props = track_props(&track_path, &track_bun);
        let (infos, links) = (props.infos, props.links);
        world.scenery_groups = props.groups;
        let mut volumes = Vec::new();
        let open_volumes = open_shared.as_ref().and_then(|s| s.volumes.as_deref());
        if let Some(body) = open_volumes {
            volumes.extend(ob_formats::formats::collision::parse_collision_volumes(open_chunk(
                ob_formats::formats::collision::COLLISION_VOLUMES,
                body,
            )));
        }
        bundle::walk(bundle::chunks(&track_bun, 0), &mut |c| match c.id {
            ob_formats::formats::collision::COLLISION_VOLUMES if open_volumes.is_none() => {
                volumes.extend(ob_formats::formats::collision::parse_collision_volumes(c))
            }
            _ => {}
        });
        let placement_of = |scenery: u16| {
            let link = links.get(scenery as usize)?;
            by_instance.get(&(link.section as u32, link.instance as usize)).map(|&p| (p, link.kind))
        };
        // The props pair with the groups as loaded (all off on L4RA, and
        // no group but `SMOKEABLE` lists a prop's entry there).
        let groups = world.scenery_groups.clone();
        world.smackables = Prop::pair(&world, &infos, &objects, &volumes, placement_of, &groups);
        world.link_placements =
            links.iter().map(|l| by_instance.get(&(l.section as u32, l.instance as usize)).copied()).collect();
        world.disk_link_flags = links.iter().map(|l| l.instance_flags).collect();
        world.disk_groups_on = world.scenery_groups.iter().map(|g| g.on).collect();
        world.links = links;
        world.original_keys.sort_unstable();
        world.add_doors(&track_path, &track_bun);
        world.add_loops();
        world.add_gps_aid(game_root);
        world.add_dyno_rollers();
        Ok(world)
    }

    fn add_parsed_texture_packs(&mut self, packs: Vec<Result<Vec<Texture>>>, what: &str) {
        for pack in packs {
            match pack {
                Ok(textures) => {
                    for t in textures {
                        self.textures.entry(t.hash).or_insert(t);
                    }
                }
                Err(e) => log::warn!("{what}: texture pack skipped: {e:#}"),
            }
        }
    }

    /// MARKER_GPS_AID from GLOBAL/InGameCommon.bun (0x5F3E20), placed in
    /// the always-drawn section and hidden.
    fn add_gps_aid(&mut self, game_root: &Path) {
        let Ok(bytes) = ob_core::game_fs::read(game_root, "GLOBAL/InGameCommon.bun") else { return };
        let mut lists = Vec::new();
        bundle::walk(bundle::chunks(&bytes, 0), &mut |c| {
            if c.id == id::SOLID_LIST {
                lists.push(c);
            }
        });
        let hash = bin_hash("MARKER_GPS_AID");
        let mut open = crate::open_lists::Lists::of(&ob_core::game_fs::path(game_root, "GLOBAL/InGameCommon.bun"));
        for list in lists {
            let Ok(solids) = open.next(list) else { continue };
            for solid in solids.into_iter().filter(|s| s.hash == hash) {
                let radius = solid.vertices.iter().map(|v| Vec3::from(v.position).length()).fold(0.0f32, f32::max);
                self.add_solid(solid);
                let solid = self.solid_by_hash[&hash];
                self.gps_aid = Some(self.placements.len());
                self.placements.push(Placement {
                    solid,
                    low_solid: None,
                    mid_solid: Some(solid),
                    transform: Mat4::IDENTITY,
                    section: WORLD_ANIM_SECTION,
                    flags: HIDDEN_FLAG,
                    cull_radius: radius + 6.0,
                });
                return;
            }
        }
        log::warn!("MARKER_GPS_AID not found in InGameCommon.bun");
    }

    /// The dyno rollers' placements (see [`World::dyno_rollers`]): four
    /// of the region's XO_DYNOROLLERA_1A_01 (0x56D060: the model by its
    /// name hash, 0x637DC0), in the always-drawn section and hidden.
    fn add_dyno_rollers(&mut self) {
        let Some(&solid) = self.solid_by_hash.get(&bin_hash(crate::world::DYNO_ROLLER_MODEL)) else { return };
        if self.solids[solid].indices.is_empty() {
            return;
        }
        let radius = self.solids[solid].vertices.iter().map(|v| Vec3::from(v.position).length()).fold(0.0f32, f32::max);
        self.dyno_rollers = Some(self.placements.len());
        for _ in 0..4 {
            self.placements.push(Placement {
                solid,
                low_solid: None,
                mid_solid: Some(solid),
                transform: Mat4::IDENTITY,
                section: WORLD_ANIM_SECTION,
                flags: HIDDEN_FLAG,
                cull_radius: radius + 6.0,
            });
        }
    }

    fn add_solid(&mut self, solid: Solid) {
        if self.solid_by_hash.contains_key(&solid.hash) {
            return;
        }
        self.solid_by_hash.insert(solid.hash, self.solids.len());
        self.solids.push(solid);
    }
}

#[cfg(test)]
mod region_tests {
    /// 0x57FC5E: the NA texture pack for region 0, ROW for any other.
    #[test]
    fn shared_textures_by_region() {
        assert_eq!(super::shared_texture_files_in(0)[4], "GLOBAL/GlobalTexturesNA.bin");
        assert_eq!(super::shared_texture_files_in(6)[4], "GLOBAL/GlobalTexturesROW.bin");
        assert_eq!(super::shared_texture_files_in(0)[..4], super::shared_texture_files_in(6)[..4]);
    }
}

#[cfg(test)]
mod unloaded_record_tests {
    use super::*;

    /// The table's `--` record (number 0) is not loaded: in L4RH and L4RR,
    /// whose `--` range holds Z0's scenery section, the SKYDOME is placed
    /// once, under 2600, and no placement is under section 0.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_dash_record_is_not_loaded() {
        let root = crate::testkit::game_root();
        for region in ["L4RH", "L4RR"] {
            let world = World::load(Path::new(&root), region).unwrap();
            assert_eq!(world.sections.first().map(|s| (s.name.as_str(), s.number)), Some(("--", 0)), "{region}");
            assert!(world.placements.iter().all(|p| p.section != 0), "{region}: a placement under section 0");
            let dome = world.solid_named("SKYDOME").unwrap();
            let domes: Vec<u32> = world.placements.iter().filter(|p| p.solid == dome).map(|p| p.section).collect();
            assert_eq!(domes, [2600], "{region}");
        }
    }

    /// No region's visible-section list names section 0, the only way
    /// besides the fixed and extra numbers (never 0) a section is loaded.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn no_visible_list_names_section_zero() {
        let root = crate::testkit::game_root();
        for region in crate::upscale_pack::ALL_TRACKS {
            let bun = ob_core::game_fs::read(&root, &format!("TRACKS/{region}.BUN")).unwrap();
            let v = Visibility::parse(&bun).unwrap();
            assert!(!v.lists.is_empty(), "{region}");
            assert!(v.lists.iter().all(|l| !l.visible.contains(&0)), "{region}");
            let first = parse_streaming_sections(&bun).unwrap().into_iter().next().unwrap();
            assert_eq!((first.name.as_str(), first.number), ("--", 0), "{region}");
        }
    }
}

#[cfg(test)]
mod key_tests {
    use super::*;

    /// docs/modding/asset-format/world.md §6.3 test 2: for every scenery-link
    /// entry of every region, the key `<scenery>/<index>` the link names finds
    /// the placement the load paired the link with (none for a skipped
    /// instance, which keeps its index); every key is one placement's, and
    /// the placements the load adds itself (the GPS aid, the dyno rollers,
    /// the world animations) have none.
    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn placement_keys_are_original_indices() {
        let root = crate::testkit::game_root();
        for region in crate::upscale_pack::ALL_TRACKS {
            let w = World::load(Path::new(&root), region).unwrap();
            let keys: Vec<(u32, u32)> = w.original_keys.iter().map(|&(s, i, _)| (s, i)).collect();
            assert!(keys.windows(2).all(|p| p[0] < p[1]), "{region}: keys not unique and sorted");
            let mut unpaired = 0;
            for (e, l) in w.links.iter().enumerate() {
                let found = w.original_placement(l.section as u32, l.instance as u32);
                assert_eq!(found, w.link_placements[e], "{region}: link {e}");
                unpaired += found.is_none() as usize;
            }
            for (k, &(s, i, p)) in w.original_keys.iter().enumerate() {
                assert_eq!(w.original_key(p as usize), Some((s, i)), "{region}: key {k}");
            }
            let extras = w.gps_aid.into_iter().chain(w.dyno_rollers);
            assert!(extras.into_iter().all(|p| w.original_key(p).is_none()), "{region}");
            assert!(w.original_keys.iter().all(|&(_, _, p)| (p as usize) < w.placements.len()));
            // A skipped instance leaves a hole in its section's indices, the
            // ones after it keep theirs (L4RB has 2 whose solid is missing).
            let holes = keys.windows(2).filter(|p| p[0].0 == p[1].0 && p[1].1 > p[0].1 + 1).count();
            if *region == "L4RB" {
                assert_eq!(w.missing_solids, 2);
                assert!(holes >= 1, "L4RB: no index kept by a skipped instance");
            }
            eprintln!("{region}: {} keys, {holes} holes, {} links, {unpaired} unpaired", keys.len(), w.links.len());
        }
    }
}
