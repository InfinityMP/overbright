//! The streaming sections of a track as the world's loader takes them: the table of `TRACKS/<R>.BUN` and the contents of
//! each section of `TRACKS/STREAM<R>.BUN`, typed. Each part comes from the mounted base set's open items when it holds
//! them (the solid lists, the lights, the props' instances, the emitters; the scenery is [`crate::world::open_scenery`]),
//! else from the original's chunk.

use crate::lighting::OpenPacks;
use crate::meshes::{OpenList, open_numbered};
use crate::smackables::OpenProps;
use crate::world_effects::{OpenEmitters, is_emitter_pack};
use ob_formats::formats::bundle::{self, id};
use ob_formats::formats::effect_data::Placed;
use ob_formats::formats::light_data::{FLARE_PACK, FlarePack, LIGHT_PACK, LightPack};
use ob_formats::formats::scenery::parse_scenery_section;
use ob_formats::formats::scenery_data::ScenerySection;
use ob_formats::formats::smackable_data::{OBJECT_INSTANCES, ObjectInstance};
use ob_formats::formats::solid::parse_solid_list;
use ob_formats::formats::solid_data::Solid;
use ob_formats::formats::texture::parse_texture_pack;
use ob_formats::formats::texture_anim::{TEXTURE_ANIMATIONS, parse_texture_animations};
use ob_formats::formats::texture_anim_data::TextureAnimation;
use ob_formats::formats::texture_data::Texture;
use ob_formats::formats::track::parse_streaming_sections;
use ob_formats::formats::track_data::StreamingSection;
use std::collections::{BTreeMap, HashMap};
use std::path::Path;

/// The chunks of the stream file the reader takes from the open items: the scenery's and the solid lists' (`SOLID`
/// runs; a list the set does not hold keeps its bytes). For [`ob_core::game_fs::sparse`].
pub const OPEN_STREAM_CHUNKS: [u32; 4] = [
    crate::world::OPEN_SCENERY_CHUNKS[0],
    crate::world::OPEN_SCENERY_CHUNKS[1],
    crate::world::OPEN_SCENERY_CHUNKS[2],
    0x8013_4010,
];

/// The table of the streaming sections in a track file's bytes.
pub fn table(track: &[u8]) -> Result<Vec<StreamingSection>, String> {
    parse_streaming_sections(track).map_err(|e| format!("{e:#}"))
}

/// The records of the world's triggers in a track file's bytes (chunks `0x37090`, at least 0xA0 bytes each after the
/// alignment), in the file's order. They are in the residual: no kind names their fields yet.
pub fn trigger_records(track: &[u8]) -> impl Iterator<Item = &[u8]> {
    bundle::chunks(track, 0).filter(|c| c.id == 0x37090).map(|c| c.payload()).filter(|b| b.len() >= 0xA0)
}

/// One streaming section's contents, each list in the section's chunk order.
#[derive(Default)]
pub struct SectionData {
    pub solids: Vec<Solid>,
    pub textures: Vec<Texture>,
    pub texture_animations: Vec<TextureAnimation>,
    pub light_packs: Vec<LightPack>,
    pub flare_packs: Vec<FlarePack>,
    pub placed_emitters: Vec<Placed>,
    pub objects: Vec<ObjectInstance>,
    /// The scenery sections, each with the number of the stream section that holds it.
    pub scenery: Vec<(u32, ScenerySection)>,
}

/// The stream file's solid lists as the base set's open files hold them: the lists by their number in the file, and
/// where each list chunk's body lies (the file's top-level list chunks, in file order, are numbered as the importer
/// numbered them).
struct OpenLists {
    lists: BTreeMap<usize, OpenList>,
    by_offset: HashMap<usize, usize>,
}

impl OpenLists {
    fn of(path: &Path, stream: &[u8]) -> Option<OpenLists> {
        let lists = open_numbered(path)?;
        let by_offset =
            bundle::chunks(stream, 0).filter(|c| c.id == id::SOLID_LIST).enumerate().map(|(n, c)| (c.offset, n)).collect();
        Some(OpenLists { lists, by_offset })
    }
}

/// A stream file with the open items that stand for its chunks.
pub struct StreamFile<'a> {
    bytes: &'a [u8],
    lists: Option<OpenLists>,
    packs: OpenPacks,
    props: OpenProps,
    emitters: OpenEmitters,
}

impl<'a> StreamFile<'a> {
    /// The stream file at `path`, whose bytes are `bytes` (the layer's sparse ones where [`OPEN_STREAM_CHUNKS`] are
    /// read from the items).
    pub fn of(path: &Path, bytes: &'a [u8]) -> StreamFile<'a> {
        StreamFile {
            bytes,
            lists: OpenLists::of(path, bytes),
            packs: OpenPacks::of(path, bytes),
            props: OpenProps::of(path, bytes),
            emitters: OpenEmitters::of(path, bytes),
        }
    }

    /// How many solid lists come from the open items.
    pub fn open_lists(&self) -> Option<usize> {
        self.lists.as_ref().map(|l| l.lists.len())
    }

    /// The contents of `section`; its scenery only with `scenery` (the caller has it from the open items else).
    pub fn section(&self, section: &StreamingSection, scenery: bool) -> Result<SectionData, String> {
        let why = |e: String| format!("section {}: {e}", section.name);
        let mut d = SectionData::default();
        let start = section.file_offset as usize;
        let end = (start + section.size as usize).min(self.bytes.len());
        for chunk in bundle::chunks(&self.bytes[start..end], start) {
            match chunk.id {
                id::SOLID_LIST => {
                    let open = self.lists.as_ref().and_then(|l| l.by_offset.get(&chunk.offset).and_then(|n| l.lists.get(n)));
                    let solids = match open {
                        Some(l) => l.solids(None),
                        None => parse_solid_list(chunk).map_err(|e| format!("{e:#}")),
                    };
                    d.solids.extend(solids.map_err(why)?)
                }
                id::TEXTURE_PACK => d.textures.extend(parse_texture_pack(chunk).map_err(|e| why(format!("{e:#}")))?),
                TEXTURE_ANIMATIONS => {
                    d.texture_animations.extend(parse_texture_animations(chunk).map_err(|e| why(format!("{e:#}")))?)
                }
                LIGHT_PACK => d.light_packs.push(self.packs.light(chunk)),
                FLARE_PACK => d.flare_packs.extend(self.packs.flare(chunk)),
                id if is_emitter_pack(id) => d.placed_emitters.extend(self.emitters.placed(chunk)),
                OBJECT_INSTANCES => d.objects.extend(self.props.instances(chunk)),
                id::SCENERY_SECTION if scenery => {
                    d.scenery.push((section.number, parse_scenery_section(chunk).map_err(|e| why(format!("{e:#}")))?))
                }
                _ => {}
            }
        }
        Ok(d)
    }
}
