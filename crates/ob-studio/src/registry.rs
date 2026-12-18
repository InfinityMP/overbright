//! The registries: every kind of content, its fields and every command, declared once. The declarations give the
//! schema export (`ob://schema/commands` and the kinds, [`export`]), and later the tables, inspector rows,
//! command-line verbs and docs; a test keeps each kind's fields in step with its file's schema in the asset format
//! (docs/modding/asset-format/schemas/, generated from the same tables), and the export in step with
//! `crates/ob-studio/schema/studio.json`.

pub use ob_asset_format::fields::{Field, Req, Ty};
use ob_asset_format::json::Json;
use ob_asset_format::kinds;
use ob_asset_format::layering::{KindRules, ListKey};
use ob_map::tools::map::ops::Op;

/// Studio's name of a field's type (the export's `type`, the inspector's editor): `bool`, `u8`/`u16`/`u32`, `f32`,
/// `vec2`/`vec3`/`mat3`, `text`, `enum`, `ref <kind>`, `key` (a keyed list element's), `table`, `list of <type>`,
/// `extras`.
pub fn type_name(ty: &Ty) -> String {
    match ty {
        Ty::Bool => "bool".into(),
        Ty::Int { min, max } | Ty::Def(_, Ty::Int { min, max }) if *min >= 0 => if *max <= 255 {
            "u8"
        } else if *max <= 65535 {
            "u16"
        } else {
            "u32"
        }
        .into(),
        Ty::Int { .. } | Ty::Const(_) => "int".into(),
        Ty::F32 | Ty::F32In { .. } => "f32".into(),
        Ty::Str { .. } => "text".into(),
        Ty::Enum(_) => "enum".into(),
        Ty::Ref(kind, _) => format!("ref {kind}"),
        Ty::Def("json", _) => "json".into(),
        Ty::Def(_, inner) | Ty::Local(_, inner) => type_name(inner),
        Ty::Array { item, min, max: Some(max), .. }
            if min == max && matches!(*min, 2 | 3 | 9) && type_name(item) == "f32" =>
        {
            match min {
                2 => "vec2",
                3 => "vec3",
                _ => "mat3",
            }
            .into()
        }
        Ty::Array { item, .. } => format!("list of {}", type_name(item)),
        Ty::Map { .. } => "map".into(),
        Ty::Either(..) => "key".into(),
        Ty::Table(_) => "table".into(),
        Ty::Extras => "extras".into(),
    }
}

/// The sub-fields of a table field or of a list of tables.
fn sub_fields(ty: &Ty) -> Option<&'static [Field]> {
    match ty {
        Ty::Table(sub) => Some(sub),
        Ty::Def(_, inner) | Ty::Local(_, inner) | Ty::Ref(_, inner) => sub_fields(inner),
        Ty::Array { item, .. } => sub_fields(item),
        _ => None,
    }
}

/// The words of an enum field.
pub fn enum_words(ty: &Ty) -> Option<&'static [&'static str]> {
    match ty {
        Ty::Enum(words) => Some(words),
        Ty::Def(_, inner) | Ty::Local(_, inner) => enum_words(inner),
        _ => None,
    }
}

const fn f(key: &'static str, ty: Ty, req: Req, label: &'static str) -> Field {
    Field { key, ty, req, label, ..Field::BLANK }
}

/// How an item of a kind is named (the asset format's kind registry, docs/modding/asset-format/README.md §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct KeyRule {
    /// The key's form, as the asset format writes it.
    pub form: &'static str,
    /// An example.
    pub example: &'static str,
}

/// One kind of content.
#[derive(Clone, Copy, Debug)]
pub struct Kind {
    /// The short name references use (`placement`).
    pub short: &'static str,
    /// The file kind's schema id (`ob.placements/1.0`).
    pub schema: &'static str,
    /// The asset format's schema file of that file kind (docs/modding/asset-format/schemas/).
    pub schema_file: &'static str,
    /// The table an entry sits in (`placement` for `[[placement]]`), or "" when the file is one item.
    pub entries: &'static str,
    /// The keys of original items and of items a pack adds.
    pub keys: [KeyRule; 2],
    /// The entry's fields.
    pub fields: &'static [Field],
    /// What packs may do with the kind's items.
    pub rules: KindRules,
}

/// The kind of a command (who may run it, and how).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommandKind {
    /// Reads only.
    Read,
    /// Changes the open pack, as one undo step.
    Edit,
    /// A job with progress and a result; not undoable.
    Run,
    /// Cannot be undone; asks first.
    Destructive,
}

impl CommandKind {
    /// Its word in the schema export and the help.
    pub fn word(self) -> &'static str {
        match self {
            CommandKind::Read => "read",
            CommandKind::Edit => "edit",
            CommandKind::Run => "run",
            CommandKind::Destructive => "destructive",
        }
    }
}

/// One command: a stable name (`props.move`), its kind and its arguments.
#[derive(Clone, Copy, Debug)]
pub struct Command {
    pub name: &'static str,
    pub kind: CommandKind,
    /// One line for help texts and tool lists.
    pub summary: &'static str,
    pub args: &'static [Field],
}

// ---- the kinds ----------------------------------------------------------------------------------------------------
// Their fields are the asset format's tables (ob_asset_format::kinds): the same table checks the file, writes its
// schema and gives the inspector's rows.

/// A scenery placement (docs/modding/asset-format/world.md §3.9).
pub const PLACEMENT: Kind = Kind {
    short: "placement",
    schema: "ob.placements/1.0",
    schema_file: "placements.schema.json",
    entries: "placement",
    keys: [
        KeyRule { form: "placement:<REGION>/<scenery>/<index>", example: "placement:L4RA/1407/12" },
        KeyRule { form: "placement:<REGION>/<pack>:<id>", example: "placement:L4RA/docks-remix:a12" },
    ],
    fields: kinds::PLACEMENT,
    rules: KindRules { add: true, replace: false, disable: true, keyed_lists: &[] },
};

/// A custom race of a mod pack (docs/modding/asset-format/roads-ai.md §3.7).
pub const RACE: Kind = Kind {
    short: "race",
    schema: "ob.race/1.0",
    schema_file: "race.schema.json",
    entries: "",
    keys: [
        KeyRule { form: "(races are never original)", example: "" },
        KeyRule { form: "race:<pack>:<id>", example: "race:docks-remix:sprint" },
    ],
    fields: kinds::RACE,
    // A race is its pack's own (`race:<pack>:<id>`): the pack adds it; a pack that depends on it may merge into it
    // or disable it (layering.md §3.1), its grid merged slot by slot.
    rules: KindRules { add: true, replace: false, disable: true, keyed_lists: &[("grid", ListKey::Index)] },
};

/// Every kind Studio edits.
pub const KINDS: &[Kind] = &[PLACEMENT, RACE];

/// A kind of line records Studio reads (not pack content, not layered): its records are the asset format's table,
/// the same one that checks the file and writes its schema.
#[derive(Clone, Copy, Debug)]
pub struct RecordKind {
    pub short: &'static str,
    /// The schema id a writer of this version puts in the file.
    pub schema: &'static str,
    pub schema_file: &'static str,
    pub records: &'static [kinds::run::Record],
}

/// The run file (docs/modding/asset-format/runs.md): simulations, recordings and replays.
pub const RUN: RecordKind =
    RecordKind { short: "run", schema: kinds::run::SCHEMA, schema_file: "run.schema.json", records: kinds::run::RUN };

/// Every record kind Studio reads.
pub const RECORD_KINDS: &[RecordKind] = &[RUN];

/// The kind with this short name.
pub fn kind(short: &str) -> Option<&'static Kind> {
    KINDS.iter().find(|k| k.short == short)
}

// ---- the commands -------------------------------------------------------------------------------------------------

const TEXT: Ty = Ty::Str { min: 0, max: usize::MAX, pattern: None };
const F32: Ty = Ty::Def("f32", &Ty::F32);
const VEC3: Ty = Ty::Def("vec3", &Ty::Array { item: &F32, min: 3, max: Some(3), unique: false });
const RGB: Ty = Ty::Def("rgb", &Ty::Array { item: &U8, min: 3, max: Some(3), unique: false });
const MAT3: Ty = Ty::Def("mat3", &Ty::Array { item: &F32, min: 9, max: Some(9), unique: false });
const VEC2: Ty = Ty::Def("vec2", &Ty::Array { item: &F32, min: 2, max: Some(2), unique: false });
const LANE_LIST: Ty = Ty::Array { item: &F32, min: 0, max: Some(4), unique: false };
const U8: Ty = Ty::Def("u8", &Ty::Int { min: 0, max: 255 });
const OUTLINE: Ty = Ty::Array { item: &VEC3, min: 3, max: Some(32), unique: false };
const U16: Ty = Ty::Def("u16", &Ty::Int { min: 0, max: 65535 });
const U32: Ty = Ty::Def("u32", &Ty::Int { min: 0, max: u32::MAX as i64 });
const SOLID: Ty = Ty::Ref("solid", &TEXT);
const RACE_KIND: Ty = Ty::Enum(&["circuit", "sprint", "streetx", "drift"]);
const PART: Ty = Ty::Enum(&["checkpoint", "grid", "start", "finish", "ai_line"]);
/// A JSON value of the shape the command's summary names (a whole race, a list of edits).
const JSON: Ty = Ty::Def("json", &Ty::Extras);
const KEY: Field = f("key", TEXT, Req::Yes, "Object");
/// A road: an original one by its number, one of the mod's by its id (`roads show` lists them).
const ROAD: Field = f("road", TEXT, Req::Yes, "Road (its number, or an added road's id)");
const ROAD_POINT: Field = f("point", TEXT, Req::Yes, "Point (its number in the road from 0, or an inserted point's id)");
const FORWARD: &str = "Lanes the way the points run: each one's middle, metres right of the road's middle";
const BACKWARD: &str = "Lanes the other way, metres right of the road's middle (negative: left)";
const LANE_SPEED: Field = f("speed", F32, Req::No, "Traffic speed, metres a second");
const RACERS: Field = f("racers", Ty::Bool, Req::No, "Opponents on their own way may turn in");
const RACE_ID: Field = f("race", TEXT, Req::Yes, "Race");
const AT: Field = f("position", VEC3, Req::Yes, "Position");
const HEADING: Field = f("heading", F32, Req::No, "Heading");
const POINT_PART: Field = f("part", PART, Req::Yes, "Part");
const POINT_INDEX: Field = f("index", U32, Req::No, "Number");
const RUN_NAME: Field = f("run", TEXT, Req::Yes, "The run's name (`runs list`)");
const FILE: Field = f("file", TEXT, Req::Yes, "File");
/// A game texture (`world:0x1A2B3C4D`, Studio Looks).
const TEXTURE: Field = f("texture", TEXT, Req::Yes, "Texture");

/// Every command, by stable name. Each map edit ([`Op`]) has one ([`command_of`]); the command-line tool has one
/// verb per command (`props move` runs `props.move`) and one flag per argument.
pub const COMMANDS: &[Command] = &[
    Command {
        name: "props.move",
        kind: CommandKind::Edit,
        summary: "Move a prop",
        args: &[KEY, AT, f("rotation", MAT3, Req::No, "Rotation"), HEADING],
    },
    Command {
        name: "props.delete",
        kind: CommandKind::Edit,
        summary: "Hide an original prop or remove an added one",
        args: &[KEY],
    },
    Command {
        name: "props.reset",
        kind: CommandKind::Edit,
        summary: "Put an original prop back as the original has it",
        args: &[KEY],
    },
    Command {
        name: "props.add",
        kind: CommandKind::Edit,
        summary: "Add a prop of one of the region's objects",
        args: &[
            f("solid", SOLID, Req::Yes, "Object"),
            AT,
            f("rotation", MAT3, Req::No, "Rotation"),
            HEADING,
            f("id", TEXT, Req::No, "Id"),
            f("ground", Ty::Bool, Req::No, "On the ground"),
        ],
    },
    Command {
        name: "props.duplicate",
        kind: CommandKind::Edit,
        summary: "Copy a prop to a new place",
        args: &[KEY, AT],
    },
    Command {
        name: "props.drop",
        kind: CommandKind::Edit,
        summary: "Stand a prop on the floor under it",
        args: &[KEY],
    },
    Command {
        name: "props.stream",
        kind: CommandKind::Edit,
        summary: "Load and draw an added prop with a stream section (left out: the nearest placement's, as before)",
        args: &[KEY, f("section", U32, Req::No, "Stream section number")],
    },
    Command {
        name: "props.swap",
        kind: CommandKind::Edit,
        summary: "Put another of the region's textures on one texture of a prop (to equal from takes the swap back)",
        args: &[KEY, f("from", TEXT, Req::Yes, "Texture"), f("to", TEXT, Req::Yes, "New texture")],
    },
    Command {
        name: "props.tint",
        kind: CommandKind::Edit,
        summary: "Multiply a prop's colours by a tint (red, green, blue, 0 to 2; left out takes the tint back)",
        args: &[KEY, f("tint", VEC3, Req::No, "Tint")],
    },
    Command {
        name: "props.look.reset",
        kind: CommandKind::Edit,
        summary: "Take every swapped texture and the tint off a prop",
        args: &[KEY],
    },
    Command {
        name: "lamps.put",
        kind: CommandKind::Edit,
        summary: "Place a lamp (a new point-light record) or change the one with this id; what is left out keeps its value",
        args: &[
            f("id", TEXT, Req::Yes, "Lamp"),
            f("position", VEC3, Req::No, "Position"),
            f("colour", RGB, Req::No, "Colour (red, green, blue, 0 to 255)"),
            f("radius", F32, Req::No, "Reach in metres"),
            f("inner", F32, Req::No, "Full-strength radius in metres"),
            f("intensity", F32, Req::No, "Strength (0 to 4)"),
        ],
    },
    Command {
        name: "lamps.remove",
        kind: CommandKind::Edit,
        summary: "Take a placed lamp away",
        args: &[f("id", TEXT, Req::Yes, "Lamp")],
    },
    Command {
        name: "roads.put",
        kind: CommandKind::Edit,
        summary: "Add a road through points (JSON [[x, y, z], ...], with the half widths behind them when they differ) or change the added one with this id; its ends join the roads named; what is left out keeps its value",
        args: &[
            f("id", TEXT, Req::No, "Road id (road-<n> when left out)"),
            f("points", JSON, Req::No, "Points"),
            f("width", F32, Req::No, "Half width on each side in metres, of points given without (7 when left out)"),
            f("start", TEXT, Req::No, "The road its start joins"),
            f("end", TEXT, Req::No, "The road its end joins"),
            f("forward", LANE_LIST, Req::No, FORWARD),
            f("backward", LANE_LIST, Req::No, BACKWARD),
            LANE_SPEED,
            RACERS,
        ],
    },
    Command {
        name: "roads.lanes",
        kind: CommandKind::Edit,
        summary: "Give a road other lanes: both lists, an empty one as [] (no lane that way)",
        args: &[
            ROAD,
            f("forward", LANE_LIST, Req::Yes, FORWARD),
            f("backward", LANE_LIST, Req::Yes, BACKWARD),
            LANE_SPEED,
            RACERS,
        ],
    },
    Command {
        name: "roads.point.add",
        kind: CommandKind::Edit,
        summary: "Put a point into a road after one of its points",
        args: &[ROAD, f("after", TEXT, Req::Yes, "After this point"), f("position", VEC3, Req::No, "Position (the middle of the piece when left out)")],
    },
    Command {
        name: "roads.point.move",
        kind: CommandKind::Edit,
        summary: "Move a road's point and/or give it other half widths",
        args: &[ROAD, ROAD_POINT, f("position", VEC3, Req::No, "Position"), f("width", VEC2, Req::No, "Half widths left and right in metres")],
    },
    Command { name: "roads.point.delete", kind: CommandKind::Edit, summary: "Take a point out of a road", args: &[ROAD, ROAD_POINT] },
    Command {
        name: "roads.split",
        kind: CommandKind::Edit,
        summary: "Cut a road in two at one of its points; the parts stay joined",
        args: &[ROAD, ROAD_POINT, f("id", TEXT, Req::No, "The later part's id (road-<n> when left out)")],
    },
    Command {
        name: "roads.join",
        kind: CommandKind::Edit,
        summary: "Join two roads where they meet or cross near a place",
        args: &[f("a", TEXT, Req::Yes, "Road"), f("b", TEXT, Req::Yes, "Other road"), f("at", VEC2, Req::Yes, "Near this place (x, y)")],
    },
    Command {
        name: "roads.separate",
        kind: CommandKind::Edit,
        summary: "Take a join away: by its id, or an added road's end",
        args: &[
            f("join", TEXT, Req::No, "Join id"),
            f("road", TEXT, Req::No, "Added road"),
            f("end", Ty::Enum(&["start", "end"]), Req::No, "Which end of it"),
        ],
    },
    Command {
        name: "roads.delete",
        kind: CommandKind::Edit,
        summary: "Take a road out: an added one leaves the mod, an original one carries no traffic and no way leads over it",
        args: &[ROAD],
    },
    Command {
        name: "roads.reset",
        kind: CommandKind::Edit,
        summary: "Put an original road, or one of its points, back as the original has it",
        args: &[ROAD, f("point", TEXT, Req::No, "Only this point")],
    },
    Command {
        name: "roads.show",
        kind: CommandKind::Read,
        summary: "The roads with the mod's edits: those the mod changes and what is wrong with them, those near a place, or one with its points and lanes",
        args: &[
            f("road", TEXT, Req::No, "Only this road, with its points"),
            f("near", VEC2, Req::No, "The roads near this place (x, y), nearest first"),
            f("reach", F32, Req::No, "How near, in metres (60 when left out)"),
        ],
    },
    Command {
        name: "collision.remove",
        kind: CommandKind::Edit,
        summary: "Take out a wall of the original's collision, or a drawn wall or ground",
        args: &[f("target", JSON, Req::Yes, "Collision")],
    },
    Command {
        name: "collision.wall",
        kind: CommandKind::Edit,
        summary: "Draw a wall of a height between two points",
        args: &[
            f("from", VEC3, Req::Yes, "From"),
            f("to", VEC3, Req::Yes, "To"),
            f("height", F32, Req::Yes, "Height"),
            f("surface", U8, Req::Yes, "Surface"),
            f("id", TEXT, Req::No, "Id"),
        ],
    },
    Command {
        name: "collision.ground",
        kind: CommandKind::Edit,
        summary: "Draw ground over an outline",
        args: &[
            f("outline", OUTLINE, Req::Yes, "Outline"),
            f("surface", U8, Req::Yes, "Surface"),
            f("id", TEXT, Req::No, "Id"),
        ],
    },
    Command {
        name: "collision.mesh",
        kind: CommandKind::Edit,
        summary: "Build (or rebuild) the walls and floors of a prop this mod added from its model's mesh; a second build changes nothing, a build after a move replaces the old faces",
        args: &[
            KEY,
            f("surface", U8, Req::No, "Surface (default what the last build used, else 16)"),
            f("levels", Ty::Bool, Req::No, "Floors compete by height, for overpasses (default as the last build)"),
            f("flip", Ty::Bool, Req::No, "The mesh winds clockwise (default as the last build)"),
        ],
    },
    Command {
        name: "race.create",
        kind: CommandKind::Edit,
        summary: "Make a race on a base track",
        args: &[
            f("track", U16, Req::Yes, "Base track"),
            f("kind", RACE_KIND, Req::No, "Mode"),
            f("id", TEXT, Req::No, "Id"),
        ],
    },
    Command { name: "race.delete", kind: CommandKind::Edit, summary: "Delete a race", args: &[RACE_ID] },
    Command {
        name: "race.set",
        kind: CommandKind::Edit,
        summary: "Change a race's name, id, track, mode, laps or direction",
        args: &[
            RACE_ID,
            f("name", TEXT, Req::No, "Name"),
            f("id", TEXT, Req::No, "Id"),
            f("track", U16, Req::No, "Base track"),
            f("kind", RACE_KIND, Req::No, "Mode"),
            f("laps", U32, Req::No, "Laps"),
            f("backward", Ty::Bool, Req::No, "Backward"),
        ],
    },
    Command {
        name: "race.point.add",
        kind: CommandKind::Edit,
        summary: "Add a checkpoint, grid slot or AI line point, or place the start or finish line",
        args: &[RACE_ID, POINT_PART, POINT_INDEX, AT, HEADING],
    },
    Command {
        name: "race.point.move",
        kind: CommandKind::Edit,
        summary: "Move a race point, or a checkpoint one place later or earlier in the route",
        args: &[
            RACE_ID,
            POINT_PART,
            POINT_INDEX,
            f("position", VEC3, Req::No, "Position"),
            HEADING,
            f("later", Ty::Bool, Req::No, "Later in the route"),
        ],
    },
    Command {
        name: "race.point.delete",
        kind: CommandKind::Edit,
        summary: "Delete a race point",
        args: &[RACE_ID, POINT_PART, POINT_INDEX],
    },
    Command {
        name: "race.put",
        kind: CommandKind::Edit,
        summary: "Put a whole race in place (the race as JSON)",
        args: &[RACE_ID, f("to", JSON, Req::Yes, "Race")],
    },
    Command {
        name: "pack.create",
        kind: CommandKind::Run,
        summary: "Make a new map mod, nothing changed yet or from a template (its folder from its name unless given)",
        args: &[
            f("name", TEXT, Req::Yes, "Name"),
            f("folder", TEXT, Req::No, "Folder"),
            f("template", TEXT, Req::No, "Start from: empty (default), sprint, circuit or sample"),
            f("maps", TEXT, Req::No, "Mods folder (default: the game's map mods folder)"),
        ],
    },
    Command {
        name: "pack.details",
        kind: CommandKind::Edit,
        summary: "Change the pack's name, author and description",
        args: &[
            f("name", TEXT, Req::No, "Name"),
            f("author", TEXT, Req::No, "Author"),
            f("description", TEXT, Req::No, "Description"),
        ],
    },
    Command {
        name: "pack.put",
        kind: CommandKind::Edit,
        summary: "Put the whole map in place (from a map file)",
        args: &[FILE],
    },
    Command {
        name: "pack.export",
        kind: CommandKind::Run,
        summary: "Export the mod as one file to share: a .zip (or a folder), without its work files",
        args: &[
            f("to", TEXT, Req::Yes, "Export to"),
            f("derived-ok", Ty::Bool, Req::No, "Share textures made from the original game's pixels"),
        ],
    },
    Command {
        name: "modpack.export",
        kind: CommandKind::Run,
        summary: "Export the mod as a mod pack file (.obpk): its placements, races and textures as the asset format's own files",
        args: &[
            f("to", TEXT, Req::Yes, "Export to: a .obpk file, or a folder"),
            f("version", TEXT, Req::No, "Pack version (default 1.0.0)"),
            f("licence", TEXT, Req::No, "SPDX licence; without one the pack stays on this computer"),
            f("derived-ok", Ty::Bool, Req::No, "Share textures made from the original game's pixels"),
        ],
    },
    Command {
        name: "modpack.convert",
        kind: CommandKind::Run,
        summary: "Convert a plain map mod or a texture pack (a folder or .zip) to a mod pack file (.obpk)",
        args: &[
            f("from", TEXT, Req::Yes, "The map mod or texture pack: a folder or .zip"),
            f("to", TEXT, Req::Yes, "Write to: a .obpk file, or a folder"),
            f("id", TEXT, Req::No, "Pack id (default: made from the name)"),
            f("version", TEXT, Req::No, "Pack version (default 1.0.0)"),
            f("licence", TEXT, Req::No, "SPDX licence; without one the pack stays on this computer"),
            f("derived-ok", Ty::Bool, Req::No, "Convert textures made from the original game's pixels"),
        ],
    },
    Command {
        name: "modpack.report",
        kind: CommandKind::Read,
        summary: "What a mod pack changes compared with the game, in words: its props, races, textures, credits and clashes",
        args: &[
            f("pack", TEXT, Req::Yes, "A .obpk file or pack folder, or the id of an installed pack"),
            f("to", TEXT, Req::No, "Also write the report to this text file"),
        ],
    },
    Command {
        name: "cars.show",
        kind: CommandKind::Read,
        summary: "The cars the mod adds (each a copy of another car) and what is wrong with them",
        args: &[],
    },
    Command {
        name: "cars.add",
        kind: CommandKind::Edit,
        summary: "Make a new car from a copy of one the game has (or one the mod added), as one undo step",
        args: &[
            f("name", TEXT, Req::Yes, "The new car's name: capital letters, digits and _, up to 31 characters"),
            f("from", TEXT, Req::Yes, "The car to copy"),
            f("unlock", TEXT, Req::No, "The career event whose win offers the car in the car lot (default: offered from the start)"),
            f("engine", TEXT, Req::No, "The original car whose engine sound the car has (default: the copied car's)"),
            f("zero-60", F32, Req::No, "The car's 0-60 mph factor: the dyno's time is the standing start's times this (default: the copied car's)"),
            f("zero-100", F32, Req::No, "The car's 0-100 mph factor (default: the copied car's)"),
        ],
    },
    Command {
        name: "cars.unlock",
        kind: CommandKind::Edit,
        summary: "Set which career event's win offers an added car in the car lot, or with no --event offer it from the start again (as one undo step)",
        args: &[
            f("name", TEXT, Req::Yes, "The added car's name"),
            f("event", TEXT, Req::No, "The career event (a name from `career show`); leave out for from the start"),
        ],
    },
    Command {
        name: "cars.engine",
        kind: CommandKind::Edit,
        summary: "Set the original car whose engine sound an added car has (engine, shifts, turbo and skids), or with no --engine the copied car's again (as one undo step)",
        args: &[
            f("name", TEXT, Req::Yes, "The added car's name"),
            f("engine", TEXT, Req::No, "The original car (a racer, such as RX7); leave out for the copied car's"),
        ],
    },
    Command {
        name: "cars.times",
        kind: CommandKind::Edit,
        summary: "Set an added car's own 0-60 and 0-100 mph factors, which the dyno's times are worked out with; one left out is the copied car's again (as one undo step)",
        args: &[
            f("name", TEXT, Req::Yes, "The added car's name"),
            f("zero-60", F32, Req::No, "The 0-60 mph factor (the original cars have 0.81 to 1.344)"),
            f("zero-100", F32, Req::No, "The 0-100 mph factor (the original cars have 1 to 1.38)"),
        ],
    },
    Command {
        name: "cars.remove",
        kind: CommandKind::Edit,
        summary: "Take an added car out of the mod, with the cars copied from it (as one undo step)",
        args: &[f("name", TEXT, Req::Yes, "The added car's name")],
    },
    Command {
        name: "cars.part.add",
        kind: CommandKind::Edit,
        summary: "Add a part for a car to the mod (`cars/parts.toml`): a new variant of a part of the game's part tables, as one undo step; refused with the loader's own words when the loader would leave it out",
        args: &[
            f("car", TEXT, Req::Yes, "The car it is for (a game car or one the mod added), or * for every car"),
            f("slot", U8, Req::Yes, "The part slot it fills, 0 to 0xA9 (12 the spoiler, 9 the hood)"),
            f("name", TEXT, Req::Yes, "What the shop shows: 1 to 40 plain characters"),
            f("copy_of", TEXT, Req::Yes, "The part it starts from: its hash (0x1A2B3C4D) or its name"),
            f("level", U8, Req::No, "The upgrade level, 1 to 3 (default: the source part's)"),
        ],
    },
    Command {
        name: "cars.part.remove",
        kind: CommandKind::Edit,
        summary: "Take an added part out of the mod by its name (as one undo step); the other parts and comments of the file stay",
        args: &[f("name", TEXT, Req::Yes, "The added part's name")],
    },
    Command {
        name: "career.show",
        kind: CommandKind::Read,
        summary: "The career's stages with each event (type, track, laps, reward), what opens it and what it gives, as the Career board shows them",
        args: &[
            f("stage", TEXT, Req::No, "Only this stage (0 to 5)"),
            f("event", TEXT, Req::No, "Only events whose name has these letters"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "career.check",
        kind: CommandKind::Read,
        summary: "The career's reachability check: every event that can never open, every stage that can never end and every limit of the original's tables the career passes, each with the number of the limit it cites; why an event is locked with --event",
        args: &[
            f("event", TEXT, Req::No, "Say why this event (its name) is locked or what opens it, instead of the list"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "world.files",
        kind: CommandKind::Read,
        summary: "The region's horizon fog, placed emitters, effects and visible lists, or one entry as the file a mod changes it with (world/<REGION>/<file>)",
        args: &[
            f("file", TEXT, Req::No, "horizon, emitters, effects or visibility (default: how many each has)"),
            f("item", TEXT, Req::No, "Only this entry, as the list names it (a source's number, 226/0, an effect's name, a section)"),
            f("to", TEXT, Req::No, "Write to this file (default: list the entries, or print the one of --item); never over an existing file"),
        ],
    },
    Command {
        name: "places.show",
        kind: CommandKind::Read,
        summary: "Where the shops, the garage, the car lots and the race starts of free roam stand, with the mod's moves on them",
        args: &[
            f("place", TEXT, Req::No, "Only places whose name has these letters"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "places.move",
        kind: CommandKind::Edit,
        summary: "Move a shop, the garage, a car lot or a race start of free roam (as one undo step); its trigger, marker, glow, map icon and GPS point go with it",
        args: &[
            f("place", TEXT, Req::Yes, "The place, as `places show` names it (CRIB_1, EV_12)"),
            f("x", F32, Req::No, "Position east, in metres"),
            f("y", F32, Req::No, "Position north, in metres"),
            f("z", F32, Req::No, "Height, in metres (experimental)"),
            f("heading", F32, Req::No, "Heading of the car's scene, 0 to 360 degrees (experimental; not for race starts)"),
            f("gps-x", F32, Req::No, "GPS point east of the place, in metres (experimental)"),
            f("gps-y", F32, Req::No, "GPS point north of the place, in metres (experimental)"),
            f("gps-z", F32, Req::No, "GPS point above the place, in metres (experimental)"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "places.reset",
        kind: CommandKind::Edit,
        summary: "Put a moved place back where the game has it (as one undo step)",
        args: &[
            f("place", TEXT, Req::Yes, "The place, as `places show` names it (CRIB_1, EV_12)"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.show",
        kind: CommandKind::Read,
        summary: "The districts of free roam, each with the name it shows, its size and its corners, with the mod's edits on them",
        args: &[
            f("district", TEXT, Req::No, "Only this district, with every corner"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.name",
        kind: CommandKind::Edit,
        summary: "Give a district another of the game's thirteen names (as one undo step)",
        args: &[
            f("district", TEXT, Req::Yes, "The district, as `districts show` names it (AIRPORT)"),
            f("name", TEXT, Req::Yes, "The name (EL_NORTE), or none: it then shows and says nothing"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.move",
        kind: CommandKind::Edit,
        summary: "Move one corner of a district's outline (as one undo step)",
        args: &[
            f("district", TEXT, Req::Yes, "The district, as `districts show` names it (AIRPORT)"),
            f("corner", U32, Req::Yes, "The corner, counted from 1 as `districts show` lists them"),
            f("x", F32, Req::Yes, "Position east, in metres"),
            f("y", F32, Req::Yes, "Position north, in metres"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.insert",
        kind: CommandKind::Edit,
        summary: "Add a corner to a district's outline after another one (as one undo step; at most 16 corners)",
        args: &[
            f("district", TEXT, Req::Yes, "The district, as `districts show` names it (AIRPORT)"),
            f("corner", U32, Req::Yes, "The corner, counted from 1 as `districts show` lists them"),
            f("x", F32, Req::No, "Position east, in metres (default: halfway to the next corner)"),
            f("y", F32, Req::No, "Position north, in metres"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.delete",
        kind: CommandKind::Edit,
        summary: "Take a corner out of a district's outline (as one undo step; at least 3 stay)",
        args: &[
            f("district", TEXT, Req::Yes, "The district, as `districts show` names it (AIRPORT)"),
            f("corner", U32, Req::Yes, "The corner, counted from 1 as `districts show` lists them"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "districts.reset",
        kind: CommandKind::Edit,
        summary: "Make a district the game's own again, its name and its outline (as one undo step)",
        args: &[
            f("district", TEXT, Req::Yes, "The district, as `districts show` names it (AIRPORT)"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
        ],
    },
    Command {
        name: "hud.export",
        kind: CommandKind::Read,
        summary: "The native HUD as a starting layout file for a mod pack (every object, nothing changed)",
        args: &[f("to", TEXT, Req::No, "Write to this file (default: print it); never over an existing file")],
    },
    Command {
        name: "hud.fonts",
        kind: CommandKind::Read,
        summary: "The game's own fonts as font files to start a mod's from (frontend/ui/fonts/<NAME>.bin or .toml); never over a file",
        args: &[
            f("to", TEXT, Req::No, "Write the font files into this folder (default: list the names)"),
            f("format", TEXT, Req::No, "bin (default): the game's own format; toml: open files, of which a mod keeps the glyphs it changes"),
        ],
    },
    Command {
        name: "hud.packages",
        kind: CommandKind::Read,
        summary: "The game's menu and HUD packages, or one of them as the open file a mod changes it with (frontend/ui/packages/<NAME>.toml)",
        args: &[
            f("package", TEXT, Req::No, "This package (default: list the names)"),
            f("object", TEXT, Req::No, "Only the object of this id: the file to start from for one element"),
            f("to", TEXT, Req::No, "Write to this file (default: print it); never over an existing file"),
        ],
    },
    Command {
        name: "hud.show",
        kind: CommandKind::Read,
        summary: "The mod's HUD layout: each object it moves, resizes, hides or anchors",
        args: &[],
    },
    Command {
        name: "hud.art",
        kind: CommandKind::Read,
        summary: "The UI textures, fonts and menu packages the mod changes (frontend/textures/images, frontend/ui/fonts, frontend/ui/packages), each with what it does",
        args: &[],
    },
    Command {
        name: "hud.start",
        kind: CommandKind::Edit,
        summary: "Start the mod's HUD layout from the native HUD (every object, nothing changed), as one undo step",
        args: &[],
    },
    Command {
        name: "hud.set",
        kind: CommandKind::Edit,
        summary: "Change one HUD object's offset, size, visibility or anchor in the mod's layout (as one undo step)",
        args: &[
            f("package", TEXT, Req::Yes, "The HUD package (HUD_SingleRace, HUD_Drag, HUD_Drift, HUD_Short_Track)"),
            f("object", TEXT, Req::Yes, "The object's id, 0x1234ABCD"),
            f("dx", F32, Req::No, "Canvas pixels to the right (640 x 480 canvas)"),
            f("dy", F32, Req::No, "Canvas pixels down"),
            f("scale", F32, Req::No, "Size factor, 0.05 to 20"),
            f("hidden", Ty::Bool, Req::No, "Leave the object out (--hidden=false shows it again)"),
            f("anchor", TEXT, Req::No, "left, right, top, bottom, centre or a pair such as top-left; none: the native rule"),
            f("reset", Ty::Bool, Req::No, "Take the object's entry out: native values again"),
        ],
    },
    Command {
        name: "pack.repair",
        kind: CommandKind::Edit,
        summary: "Repair a map file that no longer reads, where a safe repair exists (as one undo step)",
        args: &[],
    },
    Command {
        name: "edit.group",
        kind: CommandKind::Edit,
        summary: "Several edits as one undo step (the edits as a JSON list)",
        args: &[f("label", TEXT, Req::Yes, "Name"), f("ops", JSON, Req::Yes, "Edits")],
    },
    Command {
        name: "ops.apply",
        kind: CommandKind::Edit,
        summary: "Apply an operations file (one edit per line) as one undo step",
        args: &[FILE, f("label", TEXT, Req::No, "Name")],
    },
    Command {
        name: "looks.open",
        kind: CommandKind::Run,
        summary: "Open a texture in your own paint program: its work file, from the game's pixels or blank",
        args: &[TEXTURE, f("blank", Ty::Bool, Req::No, "Repaint from blank")],
    },
    Command {
        name: "looks.import",
        kind: CommandKind::Edit,
        summary: "Take a texture's work file in now, as one step",
        args: &[TEXTURE],
    },
    Command {
        name: "looks.watch",
        kind: CommandKind::Run,
        summary: "Watch the work files and take each save in as one step",
        args: &[f("seconds", F32, Req::No, "For how long (default: until Ctrl+C)")],
    },
    Command {
        name: "looks.list",
        kind: CommandKind::Read,
        summary: "The mod's textures and work files, with where their pixels started",
        args: &[],
    },
    Command {
        name: "props.solids",
        kind: CommandKind::Read,
        summary: "List the region's placeable solids (the prop browser's list), by name, with where they are placed",
        args: &[
            f("filter", TEXT, Req::No, "Words the name has (all of them, any case)"),
            f(
                "category",
                TEXT,
                Req::No,
                "Only one category: knock-over, barriers, signs, street, trees or all (default all)",
            ),
        ],
    },
    Command {
        name: "race.tracks",
        kind: CommandKind::Read,
        summary: "List the region's base tracks a race can be on (number and name)",
        args: &[],
    },
    Command {
        name: "looks.find",
        kind: CommandKind::Read,
        summary: "Find the region's world textures by name or hash, with where each is used, or with --cars the car textures (words after the command or --text)",
        args: &[
            f("text", TEXT, Req::Yes, "Words of the name, or the hash (0x1A2B3C4D)"),
            f("cars", Ty::Bool, Req::No, "Search the car textures (the car files, no region) instead of the region's world textures"),
        ],
    },
    Command {
        name: "vcs.init",
        kind: CommandKind::Run,
        summary: "Make the mod's folder ready for git: a .gitattributes (text with line feeds, images binary) and a .gitignore (Studio's own folder and the Looks work files stay local); runs no git",
        args: &[],
    },
    Command {
        name: "vcs.status",
        kind: CommandKind::Read,
        summary: "Where the mod's folder stands for git: whether .gitattributes and .gitignore are as `vcs init` writes them, and the git repository it is in, if any",
        args: &[],
    },
    Command {
        name: "vcs.merge",
        kind: CommandKind::Run,
        summary: "Git's merge driver for the mod's files (also spelled `vcs merge-driver`, as the git configuration names it), set up by `vcs init` (not run by hand): merges the base, ours and theirs files field by field, keeps ours in the file where both sides changed a field and writes a conflict entry for it (words after the command: the base file, ours, theirs and the file's path in the repository)",
        args: &[f("text", TEXT, Req::Yes, "Git's %O %A %B %P")],
    },
    Command {
        name: "vcs.conflicts",
        kind: CommandKind::Read,
        summary: "The conflicts a git merge left in the mod: each field both sides changed, with the base, ours and theirs values (resolve one with `vcs resolve`)",
        args: &[],
    },
    Command {
        name: "vcs.resolve",
        kind: CommandKind::Run,
        summary: "Decide one conflict: keep ours, take theirs or give a value; each is one step of the mod's history and the conflict leaves the list",
        args: &[
            f("doc", TEXT, Req::Yes, "The document (`map.obmap`), as `vcs conflicts` lists it"),
            f("item", TEXT, Req::Yes, "The item (`prop:add/a1`)"),
            f("field", TEXT, Req::No, "The field inside the item; leave out when the whole item conflicts"),
            f("pick", TEXT, Req::Yes, "ours, theirs or value"),
            f("value", TEXT, Req::No, "With --pick value: the value as JSON"),
        ],
    },
    Command {
        name: "import.check",
        kind: CommandKind::Read,
        summary: "What the importer that reads a file from another tool finds in it, before anything is written: the verdict list of Studio's Import dialog (an error stops the import)",
        args: &[f("file", TEXT, Req::Yes, "The file from the other tool")],
    },
    Command {
        name: "import.run",
        kind: CommandKind::Run,
        summary: "Bring a file from another tool into the mod, when its verdicts have no error; nothing is written over a file the mod has",
        args: &[f("file", TEXT, Req::Yes, "The file from the other tool")],
    },
    Command {
        name: "ext.show",
        kind: CommandKind::Run,
        summary: "What an extension adds and exactly what it may read and write: the install dialog's list, for a folder or .zip (--from) or an installed one (--name); nothing is copied",
        args: &[
            f("from", TEXT, Req::No, "The extension's folder or .zip"),
            f("name", TEXT, Req::No, "An installed extension"),
            f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)"),
        ],
    },
    Command {
        name: "ext.install",
        kind: CommandKind::Run,
        summary: "Install an extension: copy its files into Studio's extensions folder, run nothing. Without --yes it only shows what it would install (the install dialog's list)",
        args: &[
            f("from", TEXT, Req::Yes, "The extension's folder or .zip"),
            f("yes", Ty::Bool, Req::No, "Install after reading the list"),
            f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)"),
        ],
    },
    Command {
        name: "ext.list",
        kind: CommandKind::Run,
        summary: "The installed extensions, what each adds and whether it is on",
        args: &[f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)")],
    },
    Command {
        name: "ext.on",
        kind: CommandKind::Run,
        summary: "Turn an installed extension on",
        args: &[f("name", TEXT, Req::Yes, "The extension"), f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)")],
    },
    Command {
        name: "ext.off",
        kind: CommandKind::Run,
        summary: "Turn an installed extension off: its tools, forms, templates and rules are not offered; its files stay",
        args: &[f("name", TEXT, Req::Yes, "The extension"), f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)")],
    },
    Command {
        name: "ext.remove",
        kind: CommandKind::Destructive,
        summary: "Remove an installed extension and its files; asks first (--yes)",
        args: &[
            f("name", TEXT, Req::Yes, "The extension"),
            f("yes", Ty::Bool, Req::No, "Remove it"),
            f("folder", TEXT, Req::No, "The extensions folder (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.list",
        kind: CommandKind::Read,
        summary: "The game's profiles (read only) and Studio's working copies of them, each with its stage and money",
        args: &[
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.show",
        kind: CommandKind::Read,
        summary: "A profile read into its career, cars with parts and vinyls, unlocks, statistics and settings, and the check on open; of a working copy (--copy) or of a profile as the game keeps it (--profile)",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name"),
            f("copy", Ty::Bool, Req::No, "Read the working copy (default: the copy when there is one)"),
            f("profile", Ty::Bool, Req::No, "Read the game's profile itself"),
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.copy",
        kind: CommandKind::Run,
        summary: "Make a working copy of a profile in Studio's folder; the profile is only read, and a copy already there is kept as a backup first",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name"),
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.set",
        kind: CommandKind::Run,
        summary: "Change fields of a working copy (never the game's profile): --field names one (`saves fields` lists them) and --value is its value; the change is shown first and written only with --yes, after the copy's earlier state was kept as a backup. Fields marked experimental are written where the file keeps them but are not traced",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name (its working copy)"),
            f("field", TEXT, Req::Yes, "The field, for example cash, stage, record.3.completed, part.career.1.0x0C, slot.1.own.0x09.HOOD 3, slot.1.car"),
            f("value", TEXT, Req::Yes, "The value (a part field: the part's name or hash; slot.N.car: the car type's name or hash)"),
            f("yes", Ty::Bool, Req::No, "Write it; without it the change is only shown"),
            f("game", TEXT, Req::No, "The game folder, for a part field (default: the one Overbright uses)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.parts",
        kind: CommandKind::Read,
        summary: "The parts a car of a working copy takes, from the game's part tables: without --slot the slots it can change with the part fitted in each; with --slot that slot's parts, each with its hash, level, the owned bit it sets (career cars) and whether it is fitted or owned",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name (its working copy)"),
            f("car", TEXT, Req::Yes, "The car: career 1 to 5, mycar 1 to 20, ranked 1 to 6"),
            f("slot", TEXT, Req::No, "A part slot, 0 to 0xA9"),
            f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.cars",
        kind: CommandKind::Read,
        summary: "The cars a career slot can be changed to (`saves set --field slot.N.car --value <type or hash>`): the game's stock cars the car lot can offer, with each type's name and hash",
        args: &[f("game", TEXT, Req::No, "The game folder (default: the one Overbright uses)")],
    },
    Command {
        name: "saves.undo",
        kind: CommandKind::Run,
        summary: "Put a working copy back to the state before its last apply (the state it has now is kept as a backup too)",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name (its working copy)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.compare",
        kind: CommandKind::Read,
        summary: "What differs between a working copy and the profile it came from (--with profile, what a session of play changed), or the copy's earlier state (--with backup, what the last apply changed), or between any two profiles or copies (--with <profile:NAME | copy:NAME | NAME>, NAME the first), field by field, with the bytes that differ in all",
        args: &[
            f("name", TEXT, Req::Yes, "The profile's name (its working copy); with a second profile or copy in --with, any profile:NAME, copy:NAME or NAME"),
            f("with", TEXT, Req::No, "profile (default), backup, or a second profile or copy: profile:NAME, copy:NAME or NAME"),
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.duplicate",
        kind: CommandKind::Run,
        summary: "Make a second working copy under another name (the folder, the file and the payload's name change together)",
        args: &[f("name", TEXT, Req::Yes, "The working copy"), f("to", TEXT, Req::Yes, "The new name"), f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)")],
    },
    Command {
        name: "saves.rename",
        kind: CommandKind::Run,
        summary: "Give a working copy another name; its backups go with it",
        args: &[f("name", TEXT, Req::Yes, "The working copy"), f("to", TEXT, Req::Yes, "The new name"), f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)")],
    },
    Command {
        name: "saves.remove",
        kind: CommandKind::Destructive,
        summary: "Remove a working copy and its backups (never a profile of the game); asks first (--yes)",
        args: &[f("name", TEXT, Req::Yes, "The working copy"), f("yes", Ty::Bool, Req::No, "Remove it"), f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)")],
    },
    Command {
        name: "saves.restore",
        kind: CommandKind::Run,
        summary: "Put one of a working copy's backups back as the copy (--backup N, counted from 1; `saves show` lists how many); what the copy had is kept as a backup first",
        args: &[f("name", TEXT, Req::Yes, "The working copy"), f("backup", TEXT, Req::Yes, "The backup's number"), f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)")],
    },
    Command {
        name: "saves.export",
        kind: CommandKind::Run,
        summary: "Write a working copy as <to>/<NAME>/<NAME>, a folder of profiles for a test run; refused inside the game's own profile folder",
        args: &[
            f("name", TEXT, Req::Yes, "The working copy"),
            f("to", TEXT, Req::Yes, "The folder to write into"),
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.sets",
        kind: CommandKind::Run,
        summary: "Profile sets, copies kept together to test a mod against the same profiles again: --action list (default), make (all working copies, or --members), export (--to a folder, never the game's profile folder), restore (the set's profiles become the working copies) or remove (--yes)",
        args: &[
            f("action", TEXT, Req::No, "list, make, export, restore or remove"),
            f("set", TEXT, Req::No, "The set's name"),
            f("members", TEXT, Req::No, "make: the copies to keep, comma separated (default: all)"),
            f("to", TEXT, Req::No, "export: the folder to write into"),
            f("yes", Ty::Bool, Req::No, "remove: remove it"),
            f("profiles", TEXT, Req::No, "The game's profile folder (default: the player's own)"),
            f("folder", TEXT, Req::No, "Studio's folder of working copies (default: Studio's own)"),
        ],
    },
    Command {
        name: "saves.fields",
        kind: CommandKind::Read,
        summary: "The fields `saves set` writes, and which are verified and which experimental",
        args: &[],
    },
    Command {
        name: "agents.show",
        kind: CommandKind::Read,
        summary: "What agents did on the mod: the latest connection with each tool call, its result and the history step it made, the suggestions waiting, and what the user lets agents do now",
        args: &[],
    },
    Command {
        name: "agents.stop",
        kind: CommandKind::Run,
        summary: "Stop agents: every tool call of a connected agent is refused until `agents resume`",
        args: &[],
    },
    Command {
        name: "agents.resume",
        kind: CommandKind::Run,
        summary: "Let agents work again after `agents stop`",
        args: &[],
    },
    Command {
        name: "agents.mode",
        kind: CommandKind::Run,
        summary: "Limit what connected agents may do, over what their server was started with: read-only, suggest or write (it can lower, never raise)",
        args: &[f("mode", TEXT, Req::Yes, "read-only, suggest or write")],
    },
    Command {
        name: "suggestions.accept",
        kind: CommandKind::Run,
        summary: "Make an agent's suggested edit now, as one undo step authored by the agent (`--id` as `agents show` lists it; a unique start is enough); an edit the mod has moved away from is refused with the reason",
        args: &[f("id", TEXT, Req::Yes, "The suggestion")],
    },
    Command {
        name: "suggestions.reject",
        kind: CommandKind::Run,
        summary: "Turn an agent's suggested edit down: it is not made and leaves the list",
        args: &[f("id", TEXT, Req::Yes, "The suggestion")],
    },
    Command {
        name: "tools.list",
        kind: CommandKind::Read,
        summary: "The external tools the mod and Studio's own folder declare: what each works on, what it may read and write, its command line, and any tool file that does not read",
        args: &[],
    },
    Command {
        name: "tools.run",
        kind: CommandKind::Run,
        summary: "Run an external tool the user chose on the mod: its output is shown, or the documents it declares it writes are taken back as one history step; only a person starts a tool (it is never an agent's tool)",
        args: &[
            f("tool", TEXT, Req::Yes, "The tool (`tools list`)"),
            f("selection", TEXT, Req::No, "What a tool on a selection works on (a prop's key, a race's id)"),
        ],
    },
    Command {
        name: "forms.list",
        kind: CommandKind::Read,
        summary: "The forms the mod and Studio's own folder declare: the fields of a record with their defaults and checks",
        args: &[],
    },
    Command {
        name: "forms.show",
        kind: CommandKind::Read,
        summary: "One form: each field's type, default, limits and help",
        args: &[f("form", TEXT, Req::Yes, "The form (`forms list`)")],
    },
    Command {
        name: "forms.check",
        kind: CommandKind::Read,
        summary: "Check values against a form as the window's form editor does: every problem with a field, or the values with the defaults put in",
        args: &[f("form", TEXT, Req::Yes, "The form"), f("values", JSON, Req::No, "The values, as a JSON object by field key")],
    },
    Command {
        name: "templates.list",
        kind: CommandKind::Read,
        summary: "The templates the mod and Studio's own folder declare (and Studio's built-in ones): a new race, prop or record, with the values each asks for",
        args: &[],
    },
    Command {
        name: "templates.show",
        kind: CommandKind::Read,
        summary: "One template: its fields with their defaults and limits, and how many edits it makes",
        args: &[f("template", TEXT, Req::Yes, "The template (`templates list`)")],
    },
    Command {
        name: "templates.apply",
        kind: CommandKind::Edit,
        summary: "Make a new race, prop or record from a template, as one undo step (values not given take the template's defaults; every value is checked first)",
        args: &[
            f("template", TEXT, Req::Yes, "The template"),
            f("values", JSON, Req::No, "The values, as a JSON object by field key"),
        ],
    },
    Command {
        name: "forms.apply",
        kind: CommandKind::Edit,
        summary: "Change a record with a form's values, as the window's form editor does: the form's fields are the record's values (a race's name, id, track, mode, laps or direction), each checked by the form first; one undo step, and values the form does not name stay",
        args: &[
            f("form", TEXT, Req::Yes, "The form (its record kind is race)"),
            f("record", TEXT, Req::Yes, "The record (a race's id)"),
            f("values", JSON, Req::No, "The values to change, as a JSON object by field key"),
        ],
    },
    Command {
        name: "rules.list",
        kind: CommandKind::Read,
        summary: "The check rules the mod and Studio's own folder declare (they run with `checks run`), and the measures a rule can use",
        args: &[],
    },
    Command {
        name: "script.run",
        kind: CommandKind::Edit,
        summary: "Run a pasted command line (as `history show --script` or the window's Copy as script line gives it) on the mod as one history step; only an edit runs, and only on this mod",
        args: &[f("line", TEXT, Req::Yes, "The command line")],
    },
    Command {
        name: "game.find",
        kind: CommandKind::Read,
        summary: "Show which game folder the tool uses and why (--game, NFSU2_ROOT or the launcher)",
        args: &[],
    },
    Command {
        name: "collision.show",
        kind: CommandKind::Read,
        summary: "What the collision layer shows in a mode (off, invisible barriers or all collision), counted as the World view draws it; with --mod the mod's removed and drawn collision applies",
        args: &[f("mode", TEXT, Req::No, "off, invisible or all (default all)")],
    },
    Command {
        name: "runs.list",
        kind: CommandKind::Read,
        summary: "The mod's kept runs (simulations and recordings), newest first, as the Runs workspace lists them",
        args: &[],
    },
    Command {
        name: "runs.show",
        kind: CommandKind::Read,
        summary: "Open a run: its race, seed, how it ended, the results, the problems it found, its replay check and its problem marks (\"is here\" with what should be there)",
        args: &[RUN_NAME],
    },
    Command {
        name: "runs.telemetry",
        kind: CommandKind::Read,
        summary: "One car's telemetry in a run: speed over time, distance from the racing line, its events, and the gear, rpm and pedals of a run recorded with the drive channels",
        args: &[RUN_NAME, f("car", U32, Req::No, "Car number (default: the player's slot, 0)")],
    },
    Command {
        name: "runs.ai",
        kind: CommandKind::Read,
        summary: "What an AI car did over a run written with the AI channel: its action and goal as spans of the timeline, how long each action ran, and the speed it aimed for (default: the first car that has them)",
        args: &[RUN_NAME, f("car", U32, Req::No, "Car number (default: the first car with AI records)")],
    },
    Command {
        name: "runs.perf",
        kind: CommandKind::Read,
        summary: "How a test run performed: its frame times (mean, median, 95th and 99th percentile, worst), the longest frames with the spans that ran in them, and the game's profiler spans by total time; a run has them when it was recorded with Profile test runs on (or with NFSU2_TRACE set)",
        args: &[RUN_NAME, f("worst", U32, Req::No, "How many of the longest frames to list (default 5)")],
    },
    Command {
        name: "runs.profile",
        kind: CommandKind::Run,
        summary: "Write a run's performance trace as a Chrome trace file for a profiler (Perfetto, chrome://tracing, Speedscope)",
        args: &[
            RUN_NAME,
            f("to", TEXT, Req::Yes, "The file to write (never inside the game's folder; an existing file is only replaced with --overwrite)"),
            f("overwrite", Ty::Bool, Req::No, "Replace the file when it is there"),
        ],
    },
    Command {
        name: "runs.findings",
        kind: CommandKind::Read,
        summary: "What went wrong over one or several runs, as the editor's What went wrong lists it: stuck cars, crashes (into a named prop, a car or a wall), wrong way, a route driven against the base track's direction (with the fix), missed checkpoints and trouble at the start, grouped by place with how many runs it happened in, each with its time, car and spot; the findings never change the mod (the roads need the game files, so leaving them is not checked here)",
        args: &[f("runs", TEXT, Req::Yes, "The run, or several runs separated by commas")],
    },
    Command {
        name: "runs.compare",
        kind: CommandKind::Read,
        summary: "Compare two runs: where they part and when a car is over a metre from where the first has it",
        args: &[RUN_NAME, f("with", TEXT, Req::Yes, "The run to compare it with"), f("car", U32, Req::No, "Car number (default 0)")],
    },
    Command {
        name: "runs.diff",
        kind: CommandKind::Read,
        summary: "Where two runs part ways: the first tick where any record differs (the player's inputs, every car's pose, speed, lap, wheels and drive channels, events, AI) with each value that differs, and the first tick whose state hash differs; two runs that match say so",
        args: &[RUN_NAME, f("with", TEXT, Req::Yes, "The run to compare it with")],
    },
    Command {
        name: "runs.diffstates",
        kind: CommandKind::Read,
        summary: "Every field that differs between two world state files (ob.state), each with its part of the world, its path and both values (the first 40 are listed, the count is complete); files of the same moment of a run match",
        args: &[
            f("state", TEXT, Req::Yes, "The first state file"),
            f("with", TEXT, Req::Yes, "The state file to compare it with"),
        ],
    },
    Command {
        name: "runs.check",
        kind: CommandKind::Read,
        summary: "Whether a run file is complete (header, end, every tick, every channel it says it has) and can be raced against as a ghost in a race of the mod, with every reason when it is not",
        args: &[RUN_NAME, f("race", TEXT, Req::No, "The race of the test (default: the run's own; `-` for free roam)")],
    },
    Command {
        name: "runs.replay",
        kind: CommandKind::Run,
        summary: "The cross-rate replay check: the game replays a run recorded with its inputs at 30, 60, 120 and 200 frames a second and compares the state hashes tick for tick; it says that the run passes or the rate and tick where it first differs, and keeps the verdict with the run (only a run that passes is offered as a ghost)",
        args: &[RUN_NAME],
    },
    Command {
        name: "runs.note",
        kind: CommandKind::Run,
        summary: "Write what should be at a run's problem mark (\"should be here\"), kept with the run; an empty text removes the note",
        args: &[
            RUN_NAME,
            f("tick", U32, Req::Yes, "The mark's tick, as `runs show` lists it"),
            f("text", TEXT, Req::Yes, "What should be there"),
        ],
    },
    Command {
        name: "runs.race",
        kind: CommandKind::Edit,
        summary: "Make a race from a run's driven line: the start, checkpoints at the road's junctions (or every --every metres) and the finish, in the direction the run went, as one step (the race is then edited like any other)",
        args: &[
            RUN_NAME,
            f("id", TEXT, Req::No, "Id (default from-<run>)"),
            f("name", TEXT, Req::No, "The race's name (default From <run>)"),
            f("track", U16, Req::No, "Base track (default: the run's race's)"),
            f("kind", RACE_KIND, Req::No, "Mode (default: a circuit when the run came back to its start, else a sprint)"),
            f("every", F32, Req::No, "A checkpoint every this many metres, 50 to 2000 (default: at the road's junctions)"),
        ],
    },
    Command {
        name: "runs.rename",
        kind: CommandKind::Run,
        summary: "Rename a run (never over another run)",
        args: &[RUN_NAME, f("to", TEXT, Req::Yes, "The new name")],
    },
    Command {
        name: "runs.delete",
        kind: CommandKind::Destructive,
        summary: "Delete a run file",
        args: &[RUN_NAME],
    },
    Command {
        name: "data.kinds",
        kind: CommandKind::Read,
        summary: "The kinds of records the Data grid shows, with their columns and how many rows the mod's view has",
        args: &[f("language", TEXT, Req::No, "Strings only: the language (default the one the game is set to)"),],
    },
    Command {
        name: "data.show",
        kind: CommandKind::Read,
        summary: "One kind's table as the Data grid shows it, with where each value comes from",
        args: &[
            f("kind", TEXT, Req::Yes, "The kind: placement, race, car (the game's car records) or strings (the game's texts)"),
            f("language", TEXT, Req::No, "Strings only: the language (default the one the game is set to)"),
            f("search", TEXT, Req::No, "Keep rows where any cell has all these words"),
            f("filter", TEXT, Req::No, "Keep rows whose column has the text: `column=text`"),
            f("columns", TEXT, Req::No, "Show only these columns, comma separated (a car has over 150)"),
            f("sort", TEXT, Req::No, "Sort by this column (smallest first)"),
            f("desc", Ty::Bool, Req::No, "Largest first"),
        ],
    },
    Command {
        name: "data.set",
        kind: CommandKind::Edit,
        summary: "Write one cell of the Data grid as one undo step (the cell as the grid takes it typed); a car value goes into the mod's record overlay, checked against the field's range",
        args: &[
            f("kind", TEXT, Req::Yes, "The kind: placement, race, car (the game's car records) or strings (the game's texts)"),
            f("language", TEXT, Req::No, "Strings only: the language (default the one the game is set to)"),
            f("row", TEXT, Req::Yes, "The row's key, as `data show` gives it (a string: its 0x hash, or a label the game lacks to add one)"),
            f("field", TEXT, Req::Yes, "The column's field"),
            f("value", TEXT, Req::Yes, "The value, as typed into the cell"),
        ],
    },
    Command {
        name: "bench.launch",
        kind: CommandKind::Read,
        summary: "One car's standing start as the game works it out (the garage's figures): 0-60 and 0-100 mph, the quarter mile and its speed, the gear changes; the car as the mod has it (held to the game's own range unless the mod opted in) or as the original",
        args: &[
            f("car", TEXT, Req::Yes, "The car type's name, as `data show --kind car` gives it (350Z)"),
            f("version", TEXT, Req::No, "mod (the default) or original"),
        ],
    },
    Command {
        name: "bench.compare",
        kind: CommandKind::Read,
        summary: "Two cars' numbers side by side with what changed in play, B read against A: the car as the original has it (A) and as the mod has it (B), or with `--with` the car as the mod has it (A) and another car (B)",
        args: &[
            f("car", TEXT, Req::Yes, "The car type's name (A)"),
            f("with", TEXT, Req::No, "Another car's name (B); without it B is the same car as the mod has it"),
        ],
    },
    Command {
        name: "bench.runs",
        kind: CommandKind::Read,
        summary: "Two recorded runs of the mod side by side, B read against A: time, best lap, top and average speed, distance, crashes, how far B's line runs from A's, the sector and lap times, where the runs part; `--prove` replays both at 30, 60, 120 and 200 frames a second and says whether the comparison is identical at each",
        args: &[
            f("run-a", TEXT, Req::Yes, "The first run's name, as `runs list` gives it"),
            f("run-b", TEXT, Req::Yes, "The second run's name (B)"),
            f("prove", Ty::Bool, Req::No, "Also replay both runs at every frame rate (needs the game)"),
        ],
    },
    Command {
        name: "bench.find",
        kind: CommandKind::Read,
        summary: "Find the broken mod: the player's mod packs are switched on and off in halves on a temporary stack and tested, until the one mod that causes the problem (or the smallest group that needs each other) is named; the player's own mods and order are never changed",
        args: &[
            f("problem", TEXT, Req::No, "check (a mod is refused by the stack's checks; the default), crash (the test game stops while it plays --run) or differs (the run played again is not the run)"),
            f("run", TEXT, Req::No, "The run to play for crash and differs"),
            f("mods", TEXT, Req::No, "The mods folder to search (default: the player's)"),
        ],
    },
    Command {
        name: "dyno.show",
        kind: CommandKind::Read,
        summary: "One car's engine and gearbox as the dyno shows them: the torque and power curves over rpm, the shift points and speeds per gear, the original's values beside the mod's, and the range each value may take",
        args: &[
            f("car", TEXT, Req::Yes, "The car type's name, as `data show --kind car` gives it (350Z)"),
            f("steps", Ty::Int { min: 4, max: 200 }, Req::No, "Points of the curve over idle to maximum rpm (default 16)"),
        ],
    },
    Command {
        name: "dyno.set",
        kind: CommandKind::Edit,
        summary: "Change one value of a car's engine or gearbox as one undo step, held to the range the game's own records use unless the mod opted in with `dyno beyond`; torque in N m, rpm, ratios as typed on the dyno page",
        args: &[
            f("car", TEXT, Req::Yes, "The car type's name"),
            f("field", TEXT, Req::Yes, "The value: engine.torque.0 to engine.torque.8, engine.idle_rpm, engine.redline_rpm, engine.max_rpm, gearbox.ratio.1 to gearbox.ratio.6, gearbox.final_drive_front, gearbox.final_drive_rear"),
            f("value", TEXT, Req::Yes, "The value in the field's own unit (a torque point in kN m), as `data set` takes it"),
        ],
    },
    Command {
        name: "dyno.beyond",
        kind: CommandKind::Edit,
        summary: "Turn the mod's opt-in to values beyond the original's limits on or off (one undo step); with it off, `dyno set` and the dyno page refuse values outside the range the game's own records use",
        args: &[f("state", TEXT, Req::Yes, "on or off")],
    },
    Command {
        name: "data.export",
        kind: CommandKind::Run,
        summary: "Write one kind's table as a CSV file, as `data show` narrows it: a `row` column with each row's key, then the columns by field",
        args: &[
            f("kind", TEXT, Req::Yes, "The kind: placement, race or car (the game's car records)"),
            f("to", TEXT, Req::Yes, "The CSV file to write (never inside the game's folder)"),
            f("search", TEXT, Req::No, "Keep rows where any cell has all these words"),
            f("filter", TEXT, Req::No, "Keep rows whose column has the text: `column=text`"),
            f("columns", TEXT, Req::No, "Show only these columns, comma separated (a car has over 150)"),
            f("sort", TEXT, Req::No, "Sort by this column (smallest first)"),
            f("desc", Ty::Bool, Req::No, "Largest first"),
        ],
    },
    Command {
        name: "data.import",
        kind: CommandKind::Edit,
        summary: "Bring a CSV file (as `data export` writes it) back as cell edits, each checked like `data set`, as one undo step; refuses the whole file when a cell is refused",
        args: &[
            f("kind", TEXT, Req::Yes, "The kind: placement, race or car (the game's car records)"),
            f("from", TEXT, Req::Yes, "The CSV file to read"),
        ],
    },
    Command {
        name: "strings.languages",
        kind: CommandKind::Read,
        summary: "The languages the game can start in: the game's own files and the languages mods add, which one the game is set to, and how many strings this mod gives in each",
        args: &[],
    },
    Command {
        name: "strings.addlanguage",
        kind: CommandKind::Edit,
        summary: "Add a language to the mod (one undo step): its manifest, so the launcher offers it; its strings start as the English ones and are changed with `data set --kind strings` or `strings import`",
        args: &[f("name", TEXT, Req::Yes, "The language's name: letters, digits and _, starting with a letter (Klingon)")],
    },
    Command {
        name: "strings.files",
        kind: CommandKind::Read,
        summary: "The game's credits and save texts as the files a mod changes them with (text/<language>/credits/<FILE>.toml, text/<language>/memcard.toml): their names, or one of them",
        args: &[
            f("file", TEXT, Req::No, "This file, as the list names it (default: list the names)"),
            f("to", TEXT, Req::No, "Write to this file (default: print it); never over an existing file"),
        ],
    },
    Command {
        name: "anim.list",
        kind: CommandKind::Read,
        summary: "What the game animates: the regions, cars and in-engine scenes, or one's files and channels",
        args: &[f("unit", TEXT, Req::No, "world/<REGION>, cars/<CAR>, scenes/<NAME> or global (default: list them)")],
    },
    Command {
        name: "anim.export",
        kind: CommandKind::Read,
        summary: "One of the game's animation channels, or a scene's own file, as the file a mod changes it with (docs/modding/animation.md)",
        args: &[
            f("unit", TEXT, Req::Yes, "world/<REGION>, cars/<CAR>, scenes/<NAME> or global"),
            f("channel", TEXT, Req::No, "This channel, as `anim list` names it"),
            f("file", TEXT, Req::No, "This file instead: scene.toml, events.toml, pivots.toml or scene-table.toml"),
            f("to", TEXT, Req::No, "Write to this file (default: print it); never over an existing file"),
        ],
    },
    Command {
        name: "anim.check",
        kind: CommandKind::Read,
        summary: "The mod's animation, scene, credits and save-text files as the game takes them: what is used and what is not, with the reason",
        args: &[],
    },
    Command {
        name: "strings.export",
        kind: CommandKind::Run,
        summary: "Write a language's strings as a translator's table: CSV (hash, label, original, text) or, for a `.po` file, PO; with the original's text beside the mod's",
        args: &[
            f("to", TEXT, Req::Yes, "The CSV or PO file to write (never inside the game's folder)"),
            f("language", TEXT, Req::No, "The language (default the one the game is set to)"),
            f("changed", Ty::Bool, Req::No, "Only the strings this mod gives (default every string)"),
        ],
    },
    Command {
        name: "strings.import",
        kind: CommandKind::Edit,
        summary: "Bring a translator's table (CSV or PO, as `strings export` writes it) back as the mod's texts, one undo step; a line with no text is untranslated and left out, a fuzzy PO entry too; refuses the whole file when a line is refused",
        args: &[
            f("from", TEXT, Req::Yes, "The CSV or PO file to read"),
            f("language", TEXT, Req::No, "The language (default the one the game is set to)"),
            f("keep-empty", Ty::Bool, Req::No, "Keep a line with no text as a blank string instead of leaving it out"),
        ],
    },
    Command {
        name: "browser.search",
        kind: CommandKind::Read,
        summary: "Search the region's models and textures by name, hash or `section:N`, as the Browser workspace does",
        args: &[
            f("text", TEXT, Req::No, "Words of the name, a hash (0x1A2B3C4D) or section:N"),
            f("kind", TEXT, Req::No, "all, models, textures, sounds or strings (default all)"),
            f("category", TEXT, Req::No, "Models only: knock-over, barriers, signs, street, trees or all"),
            f("textures", TEXT, Req::No, "Textures only: any, in-use, unused, animated or large"),
        ],
    },
    Command {
        name: "browser.sounds",
        kind: CommandKind::Read,
        summary: "List and search the game's sounds (sound bank events) by bank or name, as the Browser's Sounds chip does",
        args: &[f("text", TEXT, Req::No, "Words of the bank's path or the sound's name (all must be in it)")],
    },
    Command {
        name: "browser.strings",
        kind: CommandKind::Read,
        summary: "List and search a language file's lines by words, 0x hash or label, as the Browser's Strings chip does",
        args: &[
            f("text", TEXT, Req::No, "Words of the text, a hash (0x1A2B3C4D) or a label (IND_GRAPHICS_BODY)"),
            f("language", TEXT, Req::No, "The language file (default English)"),
        ],
    },
    Command {
        name: "browser.menus",
        kind: CommandKind::Read,
        summary: "List and search the game's menus (front-end screens) by name, with their objects, buttons and texts, as the Browser's Menus chip does",
        args: &[f("text", TEXT, Req::No, "Words of the screen's name or its line (all must be in it)")],
    },
    Command {
        name: "browser.fonts",
        kind: CommandKind::Read,
        summary: "List and search the front end's bitmap fonts by name, with their glyph counts and line height, as the Browser's Fonts chip does",
        args: &[f("text", TEXT, Req::No, "Words of the font's name (all must be in it)")],
    },
    Command {
        name: "browser.animations",
        kind: CommandKind::Read,
        summary: "List and search the region's world animations (self-playing ones and shop doors) by the model they move, as the Browser's Animations chip does",
        args: &[f("text", TEXT, Req::No, "Words of the model's name (all must be in it)")],
    },
    Command {
        name: "browser.magazines",
        kind: CommandKind::Read,
        summary: "List and search the magazine covers with the pictures each picks from, as the Browser's Magazines chip does",
        args: &[f("text", TEXT, Req::No, "Words of the cover's name (all must be in it)")],
    },
    Command {
        name: "browser.movies",
        kind: CommandKind::Read,
        summary: "List and search the game's movies with their length, size and sound and the rules the original plays them by (read from the header only; nothing is decoded), as the Browser's Movies chip does",
        args: &[f("text", TEXT, Req::No, "Words of the movie's name or line (all must be in it)")],
    },
    Command {
        name: "browser.speech",
        kind: CommandKind::Read,
        summary: "List and search the speech banks' lines (the records of each entry, with their keys), as the Browser's Speech chip does",
        args: &[f("text", TEXT, Req::No, "Words of the line's bank, entry or keys (all must be in it)")],
    },
    Command {
        name: "media.list",
        kind: CommandKind::Read,
        summary: "List the sounds, speech lines and movies in open formats the mod brings (audio/sounds, audio/speech, movies), what each is, and whether the game would use it",
        args: &[f("text", TEXT, Req::No, "Words of the place or file (all must be in it)")],
    },
    Command {
        name: "media.check",
        kind: CommandKind::Read,
        summary: "Check the mod's sound and movie files: each must play (format, size and length limits) and name a place the game has; the exit code says whether every file passes",
        args: &[f("text", TEXT, Req::No, "Words of the place or file (all must be in it)")],
    },
    Command {
        name: "media.add",
        kind: CommandKind::Run,
        summary: "Add a sound (WAV, FLAC, Ogg Vorbis, Ogg Opus, MP3), a speech line or a movie (AV1 in IVF, WebM or Matroska, or the original's VP6) in place of one of the game's, after reading it and checking the place in the game",
        args: &[
            f("file", TEXT, Req::Yes, "The file to add"),
            f("kind", TEXT, Req::Yes, "sound (a sound of a sound bank), speech (a line of a speech bank) or movie"),
            f("bank", TEXT, Req::No, "sound: the bank below SOUND as the Sounds chip shows it (IG_GLOBAL/FX_Rain_MB); speech: UG2_Speech or nisaudio"),
            f("slot", TEXT, Req::No, "sound: the sound's number in the bank"),
            f("entry", TEXT, Req::No, "speech: the entry's id (decimal or 0x…)"),
            f("record", TEXT, Req::No, "speech: the line's number in the entry"),
            f("name", TEXT, Req::No, "movie: the game's name for it (Scene01, ealogo)"),
            f("audio", TEXT, Req::No, "movie in IVF: the soundtrack file (WAV, FLAC, Ogg, Opus, MP3)"),
        ],
    },
    Command {
        name: "media.remove",
        kind: CommandKind::Run,
        summary: "Take one of the mod's sound or movie files out of the mod (an IVF movie's soundtrack file goes with it); it waits under .editor/media-removed and media restore puts it back",
        args: &[f("file", TEXT, Req::Yes, "The file as media list names it (audio/sounds/FE/FE_MB/3.wav)")],
    },
    Command {
        name: "media.restore",
        kind: CommandKind::Run,
        summary: "Put back the files the last media remove took out (refused while the mod has a file at one of their places)",
        args: &[],
    },
    Command {
        name: "media.export",
        kind: CommandKind::Run,
        summary: "Copy the mod's own sound and movie files into a folder, keeping their names under audio/ and movies/",
        args: &[f("to", TEXT, Req::Yes, "The folder to write")],
    },
    Command {
        name: "engine.list",
        kind: CommandKind::Read,
        summary: "List the engine recordings, the game's and the mod's, with their rpm range and the cars that play them, as the Browser's Engine sounds chip does",
        args: &[f("text", TEXT, Req::No, "Words of the recording's name or of a car that plays it (all must be in it)")],
    },
    Command {
        name: "engine.sweep",
        kind: CommandKind::Run,
        summary: "The sound bench: an rpm sweep of a recording through the game's own granular player, written as a WAV file with its loudness over time (marked as from the game files when it is the game's recording)",
        args: &[
            f("text", TEXT, Req::Yes, "The recording's name (GIN_Mazda_RX7), any case"),
            f("from", F32, Req::No, "The rpm the sweep starts at (default the recording's lowest)"),
            f("upto", F32, Req::No, "The rpm the sweep reaches (default the recording's highest)"),
            f("seconds", F32, Req::No, "How long the sweep lasts (default 6; up and down again)"),
            f("to", TEXT, Req::No, "The folder to write (default the mod's .editor/reference; never inside the game's folder)"),
        ],
    },
    Command {
        name: "engine.add",
        kind: CommandKind::Run,
        summary: "Add a GIN engine recording to the mod (audio/engine/recordings): a new name, or one of the game's names to replace that recording",
        args: &[
            f("file", TEXT, Req::Yes, "The GIN file (Gnsu20, as the community's engine sound tools write it)"),
            f("name", TEXT, Req::No, "The recording's name (default the file's name without .gin): letters, digits and _"),
        ],
    },
    Command {
        name: "engine.assign",
        kind: CommandKind::Run,
        summary: "Give a car type an engine recording in the mod (audio/engine/assign.toml): the accel layer at the engine levels given; without a recording the car plays the game's choice again",
        args: &[
            f("car", TEXT, Req::Yes, "The car type's name, as `data show --kind car` gives it (350Z)"),
            f("recording", TEXT, Req::No, "The recording's name, the game's or the mod's (none: the game's choice)"),
            f("decel", TEXT, Req::No, "The decel layer's recording (cars whose engine has one)"),
            f("levels", TEXT, Req::No, "The engine levels, 0 stock to 3 (default all: 0,1,2,3)"),
        ],
    },
    Command {
        name: "browser.wav",
        kind: CommandKind::Run,
        summary: "Write a sound as a WAV file (marked as from the game files, local-only)",
        args: &[
            f("text", TEXT, Req::Yes, "The sound's name (all words, any case), with words of its bank when two share a name"),
            f("to", TEXT, Req::No, "The folder to write (default the mod's .editor/reference; never inside the game's folder)"),
        ],
    },
    Command {
        name: "browser.mesh",
        kind: CommandKind::Read,
        summary: "A model's geometry in numbers (vertices, triangles, size, parts), as the Browser's model viewer shows it",
        args: &[f("text", TEXT, Req::Yes, "The model's name (all words, any case) or hash")],
    },
    Command {
        name: "browser.area",
        kind: CommandKind::Run,
        summary: "Write the area around a point (the camera) as one glTF reference (marked as from the game files, local-only)",
        args: &[
            f("at", TEXT, Req::Yes, "The centre as x,y,z in the game's metres (Z up), as the camera's place shows"),
            f("radius", F32, Req::No, "Metres around it, 1 to 300 (default 60)"),
            f("to", TEXT, Req::No, "The folder to write (default the mod's .editor/reference; never inside the game's folder)"),
        ],
    },
    Command {
        name: "browser.used",
        kind: CommandKind::Read,
        summary: "Where a model or texture is used: its placements, sections, textures or models (the Browser's used by)",
        args: &[f("text", TEXT, Req::Yes, "Its name (all words, any case) or hash")],
    },
    Command {
        name: "browser.export",
        kind: CommandKind::Run,
        summary: "Write a model as a glTF reference for an outside 3D program (marked as from the game files, local-only)",
        args: &[
            f("text", TEXT, Req::Yes, "The model's name (all words, any case) or hash"),
            f("to", TEXT, Req::No, "The folder to write (default the mod's .editor/reference; never inside the game's folder)"),
        ],
    },
    Command {
        name: "browser.import",
        kind: CommandKind::Run,
        summary: "Bring an edited glTF back as a mod model, mapped onto the original model's parts; refuses what cannot be mapped",
        args: &[
            f("file", TEXT, Req::Yes, "The edited .gltf (with its .bin beside it)"),
            f("model", TEXT, Req::No, "The model it is for (default the one the file says it was exported from)"),
            f("own", Ty::Bool, Req::No, "The model is entirely your own work: shared with the mod, without the game's pictures"),
        ],
    },
    Command {
        name: "browser.watch",
        kind: CommandKind::Run,
        summary: "Watch a model's exported glTF while you edit it in your own 3D program: each save is mapped onto the original model's parts and kept as one undo step; new objects are marked as your own",
        args: &[
            f("file", TEXT, Req::No, "The glTF to watch (default the model's export in the mod's .editor/reference)"),
            f("model", TEXT, Req::No, "The model it is for (default the one the file says it was exported from)"),
            f("seconds", F32, Req::No, "For how long (default: until Ctrl+C)"),
        ],
    },
    Command { name: "checks.run", kind: CommandKind::Read, summary: "Run the map checks on the pack", args: &[] },
    Command {
        name: "history.show",
        kind: CommandKind::Read,
        summary: "The pack's kept steps, with their authors; with --script each step's command line (the same edit as a command, to copy and run again)",
        args: &[f("script", Ty::Bool, Req::No, "Give each step's command line")],
    },
    Command { name: "schema.export", kind: CommandKind::Read, summary: "The kinds' and commands' schemas", args: &[] },
];

/// The command a map edit runs as.
pub fn command_of(op: &Op) -> &'static str {
    // Exhaustive on purpose: a new edit does not build until it has a command.
    match op {
        Op::Place { .. } => "props.move",
        Op::Delete { .. } => "props.delete",
        Op::Reset { .. } => "props.reset",
        Op::Add { .. } => "props.add",
        Op::Duplicate { .. } => "props.duplicate",
        Op::DropToGround { .. } => "props.drop",
        Op::StreamWith { .. } => "props.stream",
        Op::SwapTexture { .. } => "props.swap",
        Op::TintProp { .. } => "props.tint",
        Op::RevertLook { .. } => "props.look.reset",
        Op::PutLamp { .. } => "lamps.put",
        Op::RemoveLamp { .. } => "lamps.remove",
        Op::PutRoad { .. } => "roads.put",
        Op::EditRoadPoint { .. } => "roads.point.move",
        Op::InsertRoadPoint { .. } => "roads.point.add",
        Op::DeleteRoadPoint { .. } => "roads.point.delete",
        Op::SetRoadLanes { .. } => "roads.lanes",
        Op::SplitRoad { .. } => "roads.split",
        Op::JoinRoads { .. } => "roads.join",
        Op::SeparateRoads { .. } => "roads.separate",
        Op::DeleteRoad { .. } => "roads.delete",
        Op::ResetRoad { .. } => "roads.reset",
        Op::RemoveCollision { .. } => "collision.remove",
        Op::DrawWall { .. } => "collision.wall",
        Op::DrawGround { .. } => "collision.ground",
        Op::BuildMeshCollision { .. } => "collision.mesh",
        Op::NewRace { .. } => "race.create",
        Op::DeleteRace { .. } => "race.delete",
        Op::RenameRace { .. }
        | Op::SetRaceId { .. }
        | Op::SetTrack { .. }
        | Op::SetKind { .. }
        | Op::SetLaps { .. }
        | Op::SetDirection { .. } => "race.set",
        Op::AddPoint { .. } => "race.point.add",
        Op::MovePoint { .. } | Op::MoveCheckpoint { .. } => "race.point.move",
        Op::DeletePoint { .. } => "race.point.delete",
        Op::PutRace { .. } => "race.put",
        Op::Details { .. } => "pack.details",
        Op::PutMod { .. } => "pack.put",
        Op::Group { .. } => "edit.group",
    }
}

/// The command with this name.
pub fn command(name: &str) -> Option<&'static Command> {
    COMMANDS.iter().find(|c| c.name == name)
}

// ---- the schema export --------------------------------------------------------------------------------------------

fn req_word(r: Req) -> &'static str {
    match r {
        Req::Yes | Req::YesAs(_) => "yes",
        Req::OnAdd => "add",
        Req::OnMerge => "merge",
        Req::When(_) => "when",
        Req::No => "no",
    }
}

fn fields_json(fields: &[Field]) -> Json {
    Json::Array(
        fields
            .iter()
            .map(|x| {
                let mut o = Json::obj([
                    ("key", Json::str(x.key)),
                    ("type", Json::str(type_name(&x.ty))),
                    ("required", Json::str(req_word(x.req))),
                    ("merge", Json::Bool(x.merge)),
                ]);
                if !x.label.is_empty() {
                    o.push("label", Json::str(x.label));
                }
                if let Some(words) = enum_words(&x.ty) {
                    o.push("enum", Json::strs(words));
                }
                if let Some(sub) = sub_fields(&x.ty) {
                    o.push("fields", fields_json(sub));
                }
                o
            })
            .collect(),
    )
}

/// The registries as one JSON document (`"format": 1`): the kinds with their keys, fields and rules, the record
/// kinds with their records' fields, and the commands with their kinds and arguments.
pub fn export() -> Json {
    let kinds = KINDS
        .iter()
        .map(|k| {
            Json::obj([
                ("short", Json::str(k.short)),
                ("schema", Json::str(k.schema)),
                ("schema_file", Json::str(k.schema_file)),
                ("keys", Json::obj([("original", Json::str(k.keys[0].form)), ("added", Json::str(k.keys[1].form))])),
                (
                    "ops",
                    Json::strs(
                        [
                            ("merge", true),
                            ("add", k.rules.add),
                            ("replace", k.rules.replace),
                            ("disabled", k.rules.disable),
                        ]
                        .into_iter()
                        .filter(|p| p.1)
                        .map(|p| p.0),
                    ),
                ),
                ("fields", fields_json(k.fields)),
            ])
        })
        .collect();
    let commands = COMMANDS
        .iter()
        .map(|c| {
            Json::obj([
                ("name", Json::str(c.name)),
                ("kind", Json::str(c.kind.word())),
                ("summary", Json::str(c.summary)),
                ("args", fields_json(c.args)),
            ])
        })
        .collect();
    let records = RECORD_KINDS
        .iter()
        .map(|k| {
            let records = k
                .records
                .iter()
                .map(|r| Json::obj([("tag", Json::str(r.tag)), ("fields", fields_json(r.fields))]))
                .collect();
            Json::obj([
                ("short", Json::str(k.short)),
                ("schema", Json::str(k.schema)),
                ("schema_file", Json::str(k.schema_file)),
                ("records", Json::Array(records)),
            ])
        })
        .collect();
    Json::obj([
        ("format", Json::Int(1)),
        ("kinds", Json::Array(kinds)),
        ("records", Json::Array(records)),
        ("commands", Json::Array(commands)),
    ])
}

/// Where the export is kept, beside this crate's manifest.
pub const EXPORT_FILE: &str = "schema/studio.json";
