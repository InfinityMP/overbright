//! The map mod file (`map.obmap`): a versioned, line-based text format
//! (docs/modding/map-editor.md, "File format").
//!
//! ```text
//! overbright-map 1
//! name = Docks
//! [prop.move]
//! region = L4RA
//! section = 1407
//! solid = XO_CONE_01
//! at = 10 20 3
//! nth = 1
//! position = 11 20 3
//! rotation = 1 0 0 0 1 0 0 0 1
//! [race]
//! id = docks-sprint
//! track = 4001
//! mode = sprint
//! checkpoint = 100 200
//! checkpoint = 300 400
//! ```
//!
//! The first line names the format and its version; a file of a newer
//! version, an unknown section or key, a missing key, a number that does
//! not parse or lies out of range is refused with its line number, and
//! nothing of the file is used. Numbers are written in Rust's shortest
//! round-trip form, so writing and reading again gives the same values.
//!
//! Two keys are written only when they differ from their default, so a
//! file without them reads and writes byte for byte as before: `nth` on a
//! move or delete (which of several original placements at exactly the
//! same place it names, default 0) and `id` on an add (its name within
//! the mod, default `a<n>` for the mod's n-th add).

use glam::{Mat3, Vec2, Vec3};
use serde::{Deserialize, Serialize};

use super::ops::glam_json;

/// The first word of every map mod file.
pub const MAGIC: &str = "overbright-map";
/// The version this build writes and the newest it reads.
pub const VERSION: u32 = 1;
/// A larger file is refused before it is read.
pub const MAX_FILE_BYTES: u64 = 8 << 20;
/// At most this many prop edits and races in one mod.
pub const MAX_PROPS: usize = 50_000;
pub const MAX_RACES: usize = 256;
/// A race's checkpoints: at most this many (2 or more to be raced).
pub const MAX_CHECKPOINTS: usize = 64;
/// A race's AI line (the racing line the opponents drive, `ai` keys): at most this many points.
pub const MAX_AI_LINE: usize = 256;
/// A race's start grid holds at most 8 slots (two rows of four, as the
/// game's markers).
pub const MAX_GRID: usize = 8;
pub const MAX_LAPS: u32 = 20;
/// Coordinates further from the origin than this are refused (the game's
/// regions lie within a few kilometres).
pub const MAX_COORD: f32 = 100_000.0;
/// A name, author, description or race name: at most this many characters.
pub const MAX_TEXT: usize = 200;

/// A whole map mod. Its JSON form (serde, [`super::ops`]) has the same
/// fields; vectors are arrays and rotations their three rows.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MapMod {
    pub name: String,
    pub author: String,
    pub description: String,
    pub props: Vec<PropEdit>,
    pub races: Vec<CustomRace>,
    /// Static collision taken out or drawn ([`CollisionEdit`]); left out of
    /// the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub collision: Vec<CollisionEdit>,
    /// Textures swapped and colours tinted on single props ([`PropLook`]); left out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub looks: Vec<PropLook>,
    /// Lamps the mod places ([`PlacedLamp`]); left out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lamps: Vec<PlacedLamp>,
    /// The road network's edits ([`super::roads`]); left out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub roads: Vec<super::roads::RoadChange>,
}

/// At most this many placed lamps in one mod.
pub const MAX_LAMPS: usize = 2_000;
/// A placed lamp's outer radius, metres (the original's street lamps have 30; the moon 9999).
pub const MIN_LAMP_RADIUS: f32 = 1.0;
pub const MAX_LAMP_RADIUS: f32 = 200.0;
/// A placed lamp's intensity: the factor of its colour, 0 (off) to this.
pub const MAX_LAMP_INTENSITY: f32 = 4.0;

/// A lamp the mod places: one new point-light record of the region's light packs (the kind the original's street
/// lamps are, docs/modding/asset-format/world.md "Light pack"), which lights the cars as they are lit by any lamp and
/// lights the props the mod added or moved around it at night (docs/modding/map-editor.md "Placed lamps").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PlacedLamp {
    /// Names the lamp within the mod (a-z 0-9 - _).
    pub id: String,
    pub region: String,
    #[serde(with = "super::ops::glam_json::vec3")]
    pub position: Vec3,
    /// Red, green, blue (0 to 255) as the light record has them.
    pub colour: [u8; 3],
    /// The outer radius in metres: the light's reach.
    pub radius: f32,
    /// The radius inside which the light is at full strength, metres (0 to `radius`).
    pub inner: f32,
    /// The light's strength: its colour's factor (0 to [`MAX_LAMP_INTENSITY`]); 1 takes the colour as it is (the
    /// original's lamps have colours near (110, 110, 125), so a colour of 255 wants about 0.45).
    pub intensity: f32,
}

impl PlacedLamp {
    /// A warm street lamp of the original's brightness: sodium orange at half strength (the colour the game's car
    /// light sees is about (128, 95, 55), near the original lamps' (110, 110, 125)), 30 m reach, full strength
    /// within 10 m.
    pub fn new(id: &str, region: &str, position: Vec3) -> PlacedLamp {
        PlacedLamp { id: id.into(), region: region.into(), position, colour: [255, 190, 110], radius: 30.0, inner: 10.0, intensity: 0.5 }
    }

    /// Whether the lamp holds values the file can hold (the reader and every op check this one rule).
    pub fn check(&self) -> Result<(), String> {
        if !valid_region(&self.region) {
            return Err(format!("`{}` is not a region name", self.region));
        }
        if !valid_id(&self.id) {
            return Err(format!("`{}` is not an id (a-z, 0-9, - and _, at most 40)", self.id));
        }
        if !self.position.is_finite() || self.position.abs().max_element() > MAX_COORD {
            return Err("a lamp must stand on the map".into());
        }
        if !self.radius.is_finite() || !(MIN_LAMP_RADIUS..=MAX_LAMP_RADIUS).contains(&self.radius) {
            return Err(format!("a lamp reaches {MIN_LAMP_RADIUS} to {MAX_LAMP_RADIUS} m"));
        }
        if !self.inner.is_finite() || !(0.0..=self.radius).contains(&self.inner) {
            return Err("a lamp's full-strength radius is between 0 and its reach".into());
        }
        if !self.intensity.is_finite() || !(0.0..=MAX_LAMP_INTENSITY).contains(&self.intensity) {
            return Err(format!("a lamp's strength is 0 to {MAX_LAMP_INTENSITY}"));
        }
        Ok(())
    }

    /// The light's strength at distance `d` metres: 1 within `inner`, falling straight to 0 at `radius` (the
    /// game's own weight for a light on a car, 0x4893A0, squared distances: 1 - (d² - in²) / (out² - in²)).
    pub fn weight_at(&self, d: f32) -> f32 {
        if d >= self.radius {
            return 0.0;
        }
        if d <= self.inner {
            return 1.0;
        }
        let (d2, i2, o2) = (d * d, self.inner * self.inner, self.radius * self.radius);
        (1.0 - (d2 - i2) / (o2 - i2)).clamp(0.0, 1.0)
    }
}

/// At most this many props with a changed look in one mod.
pub const MAX_LOOKS: usize = 50_000;
/// At most this many swapped textures on one prop.
pub const MAX_SWAPS: usize = 8;
/// A tint's channels lie between 0 and this (1 leaves the prop's colour as it is; the result is cut at white).
pub const MAX_TINT: f32 = 2.0;

/// One texture of a prop put on another: `from` is a texture the prop's model uses, `to` one of the region's own
/// textures (both by the name the game's files give them, as the Browser shows it).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct TextureSwap {
    pub from: String,
    pub to: String,
}

/// The look of one prop of a mod: its textures swapped and/or its colours multiplied by a tint. It belongs to a
/// prop the mod names (an original placement or one the mod added) and changes that prop only; its model, mapping
/// and edges stay as they are. Stored as names and numbers: the mod ships no picture for it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropLook {
    pub region: String,
    pub key: super::ops::PropKey,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub swaps: Vec<TextureSwap>,
    /// Red, green and blue factors (0 to [`MAX_TINT`]) the prop's colours are multiplied by.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tint: Option<[f32; 3]>,
}

impl PropLook {
    /// Whether the look changes nothing (no swap and no tint, or a tint of 1).
    pub fn is_plain(&self) -> bool {
        self.swaps.is_empty() && self.tint.is_none_or(|t| t == [1.0; 3])
    }

    /// Whether the look holds values the file can hold (the reader and every op check this one rule).
    pub fn check(&self) -> Result<(), String> {
        if !valid_region(&self.region) {
            return Err(format!("`{}` is not a region name", self.region));
        }
        if self.swaps.len() > MAX_SWAPS {
            return Err(format!("at most {MAX_SWAPS} swapped textures on one prop"));
        }
        for (k, w) in self.swaps.iter().enumerate() {
            if !valid_texture(&w.from) || !valid_texture(&w.to) {
                return Err("a texture name is printable letters and digits without spaces".into());
            }
            if self.swaps[..k].iter().any(|o| o.from == w.from) {
                return Err(format!("`{}` is swapped twice", w.from));
            }
        }
        if let Some(t) = self.tint
            && !t.iter().all(|c| c.is_finite() && (0.0..=MAX_TINT).contains(c))
        {
            return Err(format!("a tint's red, green and blue are 0 to {MAX_TINT}"));
        }
        Ok(())
    }
}

/// A texture name: printable ASCII without spaces.
pub fn valid_texture(s: &str) -> bool {
    valid_solid(s)
}

/// At most this many collision edits in one mod.
pub const MAX_COLLISION: usize = 10_000;
/// A drawn ground's outline: 3 to this many points.
pub const MAX_OUTLINE: usize = 32;
/// A drawn wall's height, metres.
pub const MIN_WALL_HEIGHT: f32 = 0.5;
pub const MAX_WALL_HEIGHT: f32 = 50.0;
/// A drawn wall's length (its foot, metres).
pub const MIN_WALL_LENGTH: f32 = 0.5;
pub const MAX_WALL_LENGTH: f32 = 500.0;
/// A drawn ground's size across (metres).
pub const MAX_GROUND_SIZE: f32 = 500.0;

/// One change to a region's static collision (docs/modding/map-editor.md
/// "Removed and drawn collision").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum CollisionEdit {
    /// A face of the original's static collision (barrier group 0) taken
    /// out of every pack that holds it, named by its corners as the packs
    /// store them (3 or 4).
    Remove {
        region: String,
        #[serde(with = "glam_json::vec3s")]
        corners: Vec<Vec3>,
    },
    /// A drawn wall: a closed box along `from` → `to` ([`super::draw`]),
    /// standing on their heights, `height` metres tall.
    Wall {
        id: String,
        region: String,
        #[serde(with = "glam_json::vec3")]
        from: Vec3,
        #[serde(with = "glam_json::vec3")]
        to: Vec3,
        height: f32,
        surface: u8,
    },
    /// Drawn ground: a floor over the outline (its points' heights).
    Ground {
        id: String,
        region: String,
        #[serde(with = "glam_json::vec3s")]
        outline: Vec<Vec3>,
        surface: u8,
    },
    /// The walls and floors built from an added prop's mesh (docs/modding/map-editor.md "Collision from a mesh"):
    /// `object` is the add's id, `faces` the 32-byte face records (hex) the build wrote for it, the record the
    /// builder takes back to rebuild without a trace of the old placement. `surface`, `levels` and `flip` are
    /// how it was built, kept for the next rebuild.
    Mesh {
        id: String,
        region: String,
        object: String,
        surface: u8,
        levels: bool,
        flip: bool,
        faces: Vec<String>,
    },
}

/// At most this many faces in one object's mesh collision.
pub const MAX_MESH_FACES: usize = 8_192;

/// The face records of a mesh edit's hex lines (None when a line is not 64 hex digits).
pub fn mesh_records(faces: &[String]) -> Option<Vec<[u8; 32]>> {
    faces
        .iter()
        .map(|h| {
            let b = h.as_bytes();
            if b.len() != 64 || !b.iter().all(u8::is_ascii_hexdigit) {
                return None;
            }
            let mut r = [0u8; 32];
            for (i, o) in r.iter_mut().enumerate() {
                *o = u8::from_str_radix(&h[i * 2..i * 2 + 2], 16).ok()?;
            }
            Some(r)
        })
        .collect()
}

/// A face record as the hex line a mesh edit keeps.
pub fn mesh_hex(r: &[u8; 32]) -> String {
    r.iter().map(|b| format!("{b:02x}")).collect()
}

impl CollisionEdit {
    pub fn region(&self) -> &str {
        match self {
            CollisionEdit::Remove { region, .. }
            | CollisionEdit::Wall { region, .. }
            | CollisionEdit::Ground { region, .. }
            | CollisionEdit::Mesh { region, .. } => region,
        }
    }

    /// A drawn wall's or ground's id (None for a removal).
    pub fn id(&self) -> Option<&str> {
        match self {
            CollisionEdit::Wall { id, .. } | CollisionEdit::Ground { id, .. } | CollisionEdit::Mesh { id, .. } => Some(id),
            CollisionEdit::Remove { .. } => None,
        }
    }

    /// Whether the edit holds values the file can hold and the game can
    /// build (the reader and every op check this one rule).
    pub fn check(&self) -> Result<(), String> {
        let fine = |v: &Vec3| v.is_finite() && v.abs().max_element() <= MAX_COORD;
        if !valid_region(self.region()) {
            return Err(format!("`{}` is not a region name", self.region()));
        }
        if let Some(id) = self.id()
            && !valid_id(id)
        {
            return Err(format!("`{id}` is not an id (a-z, 0-9, - and _, at most 40)"));
        }
        match self {
            CollisionEdit::Remove { corners, .. } => {
                if !(3..=4).contains(&corners.len()) || !corners.iter().all(fine) {
                    return Err("a removed face has 3 or 4 corners".into());
                }
            }
            CollisionEdit::Wall { from, to, height, .. } => {
                if !fine(from) || !fine(to) || !height.is_finite() {
                    return Err("a wall's ends must be on the map".into());
                }
                let l = from.truncate().distance(to.truncate());
                if !(MIN_WALL_LENGTH..=MAX_WALL_LENGTH).contains(&l) {
                    return Err(format!("a wall is {MIN_WALL_LENGTH} to {MAX_WALL_LENGTH} m long"));
                }
                if !(MIN_WALL_HEIGHT..=MAX_WALL_HEIGHT).contains(height) {
                    return Err(format!("a wall is {MIN_WALL_HEIGHT} to {MAX_WALL_HEIGHT} m high"));
                }
                if (from.z - to.z).abs() > 100.0 {
                    return Err("a wall's ends are at most 100 m apart in height".into());
                }
            }
            CollisionEdit::Ground { outline, .. } => {
                if !(3..=MAX_OUTLINE).contains(&outline.len()) || !outline.iter().all(fine) {
                    return Err(format!("a ground's outline has 3 to {MAX_OUTLINE} points"));
                }
                let (lo, hi) = outline.iter().fold((Vec3::MAX, Vec3::MIN), |(l, h), p| (l.min(*p), h.max(*p)));
                if (hi - lo).truncate().max_element() > MAX_GROUND_SIZE || hi.z - lo.z > 100.0 {
                    return Err(format!("a ground is at most {MAX_GROUND_SIZE} m across"));
                }
                if super::draw::triangulate(outline).is_none() {
                    return Err("a ground's outline must not cross itself".into());
                }
            }
            CollisionEdit::Mesh { object, faces, .. } => {
                if !valid_id(object) {
                    return Err(format!("`{object}` is not an id (a-z, 0-9, - and _, at most 40)"));
                }
                if faces.is_empty() || faces.len() > MAX_MESH_FACES {
                    return Err(format!("a mesh's collision has 1 to {MAX_MESH_FACES} faces"));
                }
                if mesh_records(faces).is_none() {
                    return Err("a mesh's face is 32 bytes as 64 hex digits".into());
                }
            }
        }
        Ok(())
    }
}

/// An original placement, named by where the original data has it: its
/// region, its streaming section, its solid's name and its position, and
/// `nth` among the original placements of that section and solid at
/// exactly that position (in the original's order; 0 for the first or
/// only one).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PropRef {
    pub region: String,
    pub section: u32,
    pub solid: String,
    #[serde(with = "glam_json::vec3")]
    pub at: Vec3,
    #[serde(default, skip_serializing_if = "is_zero")]
    pub nth: u32,
}

/// One change to a region's scenery.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "edit", rename_all = "snake_case", deny_unknown_fields)]
pub enum PropEdit {
    /// An original placement put somewhere else (`rotation`'s rows are
    /// its local x, y and z axes in world coordinates, the game's Z-up
    /// row-vector convention).
    Move {
        target: PropRef,
        #[serde(with = "glam_json::vec3")]
        position: Vec3,
        #[serde(with = "glam_json::mat3")]
        rotation: Mat3,
    },
    /// An original placement hidden.
    Delete { target: PropRef },
    /// A new placement of a solid the region has loaded; `id` names it
    /// within the mod (unique, kept through save and load).
    Add {
        id: String,
        region: String,
        solid: String,
        #[serde(with = "glam_json::vec3")]
        position: Vec3,
        #[serde(with = "glam_json::mat3")]
        rotation: Mat3,
        /// The stream section the prop loads and draws with; none: the section of the nearest placement.
        #[serde(default, skip_serializing_if = "Option::is_none")]
        section: Option<u32>,
    },
}

impl PropEdit {
    pub fn region(&self) -> &str {
        match self {
            PropEdit::Move { target, .. } | PropEdit::Delete { target } => &target.region,
            PropEdit::Add { region, .. } => region,
        }
    }

    /// The original placement it changes (None for an added one).
    pub fn target(&self) -> Option<&PropRef> {
        match self {
            PropEdit::Move { target, .. } | PropEdit::Delete { target } => Some(target),
            PropEdit::Add { .. } => None,
        }
    }

    /// An added placement's id (None for a move or delete).
    pub fn add_id(&self) -> Option<&str> {
        match self {
            PropEdit::Add { id, .. } => Some(id),
            _ => None,
        }
    }
}

fn is_zero(n: &u32) -> bool {
    *n == 0
}

/// The id the mod's `n`-th add (1-based) has when the file gives none.
pub fn default_add_id(n: usize) -> String {
    format!("a{n}")
}

/// At most this `nth` (no original has more placements at one place).
pub const MAX_NTH: u32 = 65_535;

/// The race types a custom race can be (in JSON by [`RaceKind::name`]).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum RaceKind {
    Circuit,
    Sprint,
    StreetX,
    Drift,
}

impl RaceKind {
    pub const ALL: [RaceKind; 4] = [RaceKind::Circuit, RaceKind::Sprint, RaceKind::StreetX, RaceKind::Drift];

    pub fn name(self) -> &'static str {
        match self {
            RaceKind::Circuit => "circuit",
            RaceKind::Sprint => "sprint",
            RaceKind::StreetX => "streetx",
            RaceKind::Drift => "drift",
        }
    }

    pub fn parse(s: &str) -> Option<RaceKind> {
        RaceKind::ALL.into_iter().find(|k| k.name() == s)
    }

    /// Whether the race runs laps on a closed route.
    pub fn loops(self) -> bool {
        matches!(self, RaceKind::Circuit | RaceKind::StreetX)
    }
}

/// A marker: a position and a heading (degrees around +z from +x, the
/// game's convention).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spot {
    #[serde(with = "glam_json::vec3")]
    pub position: Vec3,
    pub heading: f32,
}

/// A race of the player's own on a base track's road network.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct CustomRace {
    /// Unique within the mod: `a-z`, `0-9`, `-`, `_`.
    pub id: String,
    pub name: String,
    /// The base track: its region, road network (Paths<track>.bin), race
    /// barriers, AI lanes and traffic.
    pub track: u16,
    /// The base track's backward barriers and lanes.
    pub backward: bool,
    pub kind: RaceKind,
    pub laps: u32,
    /// The checkpoints in driving order (world x, y). A circuit closes the
    /// loop from the last back to the first.
    #[serde(with = "glam_json::vec2s")]
    pub checkpoints: Vec<Vec2>,
    /// The start grid, pole first.
    pub grid: Vec<Spot>,
    pub start: Option<Spot>,
    pub finish: Option<Spot>,
    /// The racing line the opponents drive (world x, y, in driving order; a circuit closes it back to the first
    /// point). Empty: the base track's own racing line (native). Two or more points make the line
    /// ([`super::ai_line`]); left out of the JSON when empty.
    #[serde(default, skip_serializing_if = "Vec::is_empty", with = "glam_json::vec2s")]
    pub ai_line: Vec<Vec2>,
}

impl CustomRace {
    pub fn new(id: &str, track: u16, kind: RaceKind) -> CustomRace {
        CustomRace {
            id: id.into(),
            name: id.into(),
            track,
            backward: false,
            kind,
            laps: if kind.loops() { 2 } else { 1 },
            checkpoints: Vec::new(),
            grid: Vec::new(),
            start: None,
            finish: None,
            ai_line: Vec::new(),
        }
    }
}

/// Why a file was refused: the line (1-based, 0 for the file as a whole)
/// and the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FormatError {
    pub line: usize,
    pub message: String,
}

impl std::fmt::Display for FormatError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self.line {
            0 => write!(f, "{}", self.message),
            n => write!(f, "line {n}: {}", self.message),
        }
    }
}

impl std::error::Error for FormatError {}

pub(super) fn err<T>(line: usize, message: impl Into<String>) -> Result<T, FormatError> {
    Err(FormatError { line, message: message.into() })
}

/// One `[section]` being read: its keys in file order.
pub(super) struct Block {
    pub(super) kind: String,
    pub(super) line: usize,
    keys: Vec<(String, String, usize)>,
}

impl Block {
    pub(super) fn one(&self, key: &str) -> Result<Option<(&str, usize)>, FormatError> {
        let mut found = self.keys.iter().filter(|(k, ..)| k == key);
        let first = found.next();
        if let Some((_, _, line)) = found.next() {
            return err(*line, format!("`{key}` given twice in [{}]", self.kind));
        }
        Ok(first.map(|(_, v, l)| (v.as_str(), *l)))
    }

    pub(super) fn need(&self, key: &str) -> Result<(&str, usize), FormatError> {
        self.one(key)?.ok_or_else(|| FormatError { line: self.line, message: format!("[{}] needs `{key}`", self.kind) })
    }

    pub(super) fn all(&self, key: &str) -> impl Iterator<Item = (&str, usize)> {
        self.keys.iter().filter(move |(k, ..)| k == key).map(|(_, v, l)| (v.as_str(), *l))
    }

    pub(super) fn check_keys(&self, allowed: &[&str]) -> Result<(), FormatError> {
        match self.keys.iter().find(|(k, ..)| !allowed.contains(&k.as_str())) {
            Some((k, _, line)) => err(*line, format!("unknown key `{k}` in [{}]", self.kind)),
            None => Ok(()),
        }
    }
}

pub(super) fn floats<const N: usize>(v: &str, line: usize) -> Result<[f32; N], FormatError> {
    let parts: Vec<&str> = v.split_whitespace().collect();
    if parts.len() != N {
        return err(line, format!("expected {N} numbers, found {}", parts.len()));
    }
    let mut out = [0.0; N];
    for (o, p) in out.iter_mut().zip(parts) {
        let x: f32 = p.parse().map_err(|_| FormatError { line, message: format!("`{p}` is not a number") })?;
        if !x.is_finite() || x.abs() > MAX_COORD {
            return err(line, format!("`{p}` is out of range"));
        }
        *o = x;
    }
    Ok(out)
}

fn vec3(v: &str, line: usize) -> Result<Vec3, FormatError> {
    floats::<3>(v, line).map(Vec3::from_array)
}

fn rotation(v: &str, line: usize) -> Result<Mat3, FormatError> {
    let r = floats::<9>(v, line)?;
    let m = Mat3::from_cols_array(&r).transpose();
    check_rotation(&m).or_else(|e| err(line, e))?;
    Ok(m)
}

/// Whether the file holds rotation `m` (rows: local axes): each row a unit axis (a scaled or degenerate
/// rotation is refused; mirrored ones, as the game's race-only barriers have, are kept). The reader and every
/// edit check this one rule, so an edit never writes a rotation the reader refuses.
pub fn check_rotation(m: &Mat3) -> Result<(), &'static str> {
    if !m.is_finite() {
        return Err("rotation is not a number");
    }
    for row in [m.row(0), m.row(1), m.row(2)] {
        if (row.length() - 1.0).abs() > 1e-2 {
            return Err("rotation rows must be unit axes");
        }
    }
    if m.determinant().abs() < 0.9 {
        return Err("rotation is degenerate");
    }
    Ok(())
}

/// Whether a race of type `kind` runs `laps` laps: a loop 1 to [`MAX_LAPS`], any other type exactly one. The
/// reader and every edit check this one rule.
pub fn check_laps(kind: RaceKind, laps: u32) -> Result<(), String> {
    if !(1..=MAX_LAPS).contains(&laps) {
        return Err(format!("laps must be 1 to {MAX_LAPS}"));
    }
    if !kind.loops() && laps != 1 {
        return Err(format!("a {} race runs one lap", kind.name()));
    }
    Ok(())
}

fn spot(v: &str, line: usize) -> Result<Spot, FormatError> {
    let [x, y, z, h] = floats::<4>(v, line)?;
    Ok(Spot { position: Vec3::new(x, y, z), heading: h })
}

pub(super) fn yes_no(v: &str, line: usize) -> Result<bool, FormatError> {
    match v {
        "yes" | "true" => Ok(true),
        "no" | "false" => Ok(false),
        _ => err(line, format!("`{v}` is not yes or no")),
    }
}

fn text(v: &str, line: usize) -> Result<String, FormatError> {
    if v.chars().count() > MAX_TEXT {
        return err(line, format!("text longer than {MAX_TEXT} characters"));
    }
    Ok(v.to_string())
}

/// A region name as the game's files have it (`L4RA`).
pub fn valid_region(s: &str) -> bool {
    (2..=8).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_alphanumeric())
}

/// A solid name: printable ASCII without spaces.
pub fn valid_solid(s: &str) -> bool {
    (1..=64).contains(&s.len()) && s.bytes().all(|b| b.is_ascii_graphic())
}

/// A race id or a mod's folder name: `a-z`, `0-9`, `-`, `_`, 1–40 long.
pub fn valid_id(s: &str) -> bool {
    (1..=40).contains(&s.len())
        && s.bytes().all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-' || b == b'_')
}

pub(super) fn region(v: &str, line: usize) -> Result<String, FormatError> {
    if !valid_region(v) {
        return err(line, format!("`{v}` is not a region name"));
    }
    Ok(v.to_string())
}

fn solid(v: &str, line: usize) -> Result<String, FormatError> {
    if !valid_solid(v) {
        return err(line, format!("`{v}` is not a solid name"));
    }
    Ok(v.to_string())
}

fn prop_ref(b: &Block) -> Result<PropRef, FormatError> {
    let (r, rl) = b.need("region")?;
    let (s, sl) = b.need("section")?;
    let (so, sol) = b.need("solid")?;
    let (at, atl) = b.need("at")?;
    let nth = match b.one("nth")? {
        Some((v, l)) => v
            .parse()
            .ok()
            .filter(|n| *n <= MAX_NTH)
            .ok_or_else(|| FormatError { line: l, message: format!("`{v}` is not a count (0 to {MAX_NTH})") })?,
        None => 0,
    };
    Ok(PropRef {
        region: region(r, rl)?,
        section: s.parse().map_err(|_| FormatError { line: sl, message: format!("`{s}` is not a section number") })?,
        solid: solid(so, sol)?,
        at: vec3(at, atl)?,
        nth,
    })
}

impl MapMod {
    /// The mod without the prop edits that name `keys` (a test layer for one run: the rows are left out, the
    /// original or nothing is there instead; the mod itself is not changed).
    pub fn without(&self, keys: &[super::ops::PropKey]) -> MapMod {
        use super::ops::PropKey;
        let named = |e: &PropEdit| {
            keys.iter().any(|k| match k {
                PropKey::Original(r) => e.target() == Some(r),
                PropKey::Added(id) => e.add_id() == Some(id.as_str()),
            })
        };
        MapMod { props: self.props.iter().filter(|e| !named(e)).cloned().collect(), ..self.clone() }
    }

    /// The index in `props` of the add named `id`.
    pub fn add_index(&self, id: &str) -> Option<usize> {
        self.props.iter().position(|e| e.add_id() == Some(id))
    }

    /// An id no add of this mod has: the default of the next add when it
    /// is free (so it is not written), else one above the largest in use.
    pub fn fresh_add_id(&self) -> String {
        let ids: std::collections::HashSet<&str> = self.props.iter().filter_map(PropEdit::add_id).collect();
        let next = default_add_id(ids.len() + 1);
        if !ids.contains(next.as_str()) {
            return next;
        }
        let top = ids.iter().filter_map(|i| i.strip_prefix('a')?.parse::<usize>().ok()).max().unwrap_or(0);
        (top + 1..).map(default_add_id).find(|i| !ids.contains(i.as_str())).unwrap_or(next)
    }

    /// Read a map mod file's text; anything wrong refuses the whole file.
    pub fn parse(src: &str) -> Result<MapMod, FormatError> {
        Self::parse_with(src, None)
    }

    /// Read a file [`parse`](Self::parse) refuses for a reason that has one safe repair, the repairs made:
    /// a sprint or drift race with more than one lap (older tools wrote it) runs its one lap. Anything else
    /// wrong refuses the file as `parse` does. An empty list: the file reads as it is.
    pub fn parse_repairing(src: &str) -> Result<(MapMod, Vec<String>), FormatError> {
        let mut fixes = Vec::new();
        let m = Self::parse_with(src, Some(&mut fixes))?;
        Ok((m, fixes))
    }

    fn parse_with(src: &str, mut fixes: Option<&mut Vec<String>>) -> Result<MapMod, FormatError> {
        let mut lines = src.lines().enumerate().map(|(i, l)| (i + 1, l.trim()));
        let head = lines.by_ref().find(|(_, l)| !l.is_empty() && !l.starts_with('#'));
        let Some((hl, head)) = head else { return err(0, "the file is empty") };
        let mut words = head.split_whitespace();
        if words.next() != Some(MAGIC) {
            return err(hl, format!("not a map mod (the first line must be `{MAGIC} {VERSION}`)"));
        }
        let version: u32 = match words.next().and_then(|v| v.parse().ok()) {
            Some(v) => v,
            None => return err(hl, "the format version is missing"),
        };
        if version == 0 || version > VERSION {
            return err(hl, format!("format version {version} is newer than this Overbright reads ({VERSION})"));
        }
        if words.next().is_some() {
            return err(hl, "unexpected text after the version");
        }
        let mut head_block = Block { kind: "header".into(), line: hl, keys: Vec::new() };
        let mut blocks: Vec<Block> = Vec::new();
        for (n, l) in lines {
            if l.is_empty() || l.starts_with('#') {
                continue;
            }
            if let Some(kind) = l.strip_prefix('[') {
                let Some(kind) = kind.strip_suffix(']') else { return err(n, "a section name must end with `]`") };
                if !["prop.move", "prop.delete", "prop.add", "look", "race", "collision.remove", "collision.wall", "collision.ground", "collision.mesh", "lamp"]
                    .contains(&kind)
                    && !super::roads::SECTIONS.contains(&kind)
                {
                    return err(n, format!("unknown section [{kind}]"));
                }
                blocks.push(Block { kind: kind.into(), line: n, keys: Vec::new() });
                continue;
            }
            let Some((k, v)) = l.split_once('=') else { return err(n, "expected `key = value`") };
            let (k, v) = (k.trim(), v.trim());
            if k.is_empty() {
                return err(n, "a key is missing before `=`");
            }
            blocks.last_mut().unwrap_or(&mut head_block).keys.push((k.into(), v.into(), n));
        }
        head_block.check_keys(&["name", "author", "description"])?;
        let get =
            |k| -> Result<String, FormatError> { head_block.one(k)?.map_or(Ok(String::new()), |(v, l)| text(v, l)) };
        let mut m = MapMod {
            name: get("name")?,
            author: get("author")?,
            description: get("description")?,
            ..Default::default()
        };
        for b in &blocks {
            match b.kind.as_str() {
                "prop.move" => {
                    b.check_keys(&["region", "section", "solid", "at", "nth", "position", "rotation"])?;
                    let (p, pl) = b.need("position")?;
                    let (r, rl) = b.need("rotation")?;
                    m.props.push(PropEdit::Move {
                        target: prop_ref(b)?,
                        position: vec3(p, pl)?,
                        rotation: rotation(r, rl)?,
                    });
                }
                "prop.delete" => {
                    b.check_keys(&["region", "section", "solid", "at", "nth"])?;
                    m.props.push(PropEdit::Delete { target: prop_ref(b)? });
                }
                "prop.add" => {
                    b.check_keys(&["id", "region", "solid", "position", "rotation", "section"])?;
                    // No `id`: the default, given once all adds are read.
                    let id = match b.one("id")? {
                        Some((v, _)) if valid_id(v) => v.to_string(),
                        Some((v, l)) => return err(l, format!("`{v}` is not an id (a-z, 0-9, - and _, at most 40)")),
                        None => String::new(),
                    };
                    let (r, rl) = b.need("region")?;
                    let (s, sl) = b.need("solid")?;
                    let (p, pl) = b.need("position")?;
                    let (ro, rol) = b.need("rotation")?;
                    m.props.push(PropEdit::Add {
                        id,
                        region: region(r, rl)?,
                        solid: solid(s, sl)?,
                        position: vec3(p, pl)?,
                        rotation: rotation(ro, rol)?,
                        section: match b.one("section")? {
                            Some((v, l)) => Some(v.parse().map_err(|_| FormatError { line: l, message: format!("`{v}` is not a section number") })?),
                            None => None,
                        },
                    });
                }
                "look" => {
                    m.looks.push(Self::parse_look(b)?);
                    if m.looks.len() > MAX_LOOKS {
                        return err(b.line, format!("more than {MAX_LOOKS} looks"));
                    }
                }
                "lamp" => {
                    m.lamps.push(Self::parse_lamp(b)?);
                    if m.lamps.len() > MAX_LAMPS {
                        return err(b.line, format!("more than {MAX_LAMPS} lamps"));
                    }
                }
                k if k.starts_with("road.") => m.roads.push(super::roads::parse(b)?),
                k if k.starts_with("collision.") => {
                    let e = Self::parse_collision(b)?;
                    e.check().or_else(|e| err(b.line, e))?;
                    m.collision.push(e);
                    if m.collision.len() > MAX_COLLISION {
                        return err(b.line, format!("more than {MAX_COLLISION} collision edits"));
                    }
                }
                _ => m.races.push(Self::parse_race(b, fixes.as_deref_mut())?),
            }
            if m.props.len() > MAX_PROPS {
                return err(b.line, format!("more than {MAX_PROPS} prop edits"));
            }
            if m.races.len() > MAX_RACES {
                return err(b.line, format!("more than {MAX_RACES} races"));
            }
        }
        // A placement changed by two edits is ambiguous; an add's id names
        // one add.
        let mut seen = std::collections::HashSet::new();
        let mut add_ids = std::collections::HashSet::new();
        let mut adds = 0;
        for (b, p) in blocks.iter().filter(|b| b.kind.starts_with("prop.")).zip(&mut m.props) {
            if let PropEdit::Add { id, .. } = p {
                adds += 1;
                if id.is_empty() {
                    *id = default_add_id(adds);
                }
                if !add_ids.insert(id.clone()) {
                    return err(b.line, format!("add id `{id}` used twice"));
                }
            }
            if let Some(t) = p.target()
                && !seen.insert((
                    t.region.clone(),
                    t.section,
                    t.solid.clone(),
                    t.at.to_array().map(f32::to_bits),
                    t.nth,
                ))
            {
                return err(b.line, "this placement is already changed by an earlier edit");
            }
        }
        let mut looked = Vec::new();
        for (b, l) in blocks.iter().filter(|b| b.kind == "look").zip(&m.looks) {
            let k = (l.region.to_ascii_lowercase(), l.key.clone());
            if looked.contains(&k) {
                return err(b.line, "this prop already has a look in an earlier [look]");
            }
            looked.push(k);
        }
        let mut lamp_ids = std::collections::HashSet::new();
        for (b, l) in blocks.iter().filter(|b| b.kind == "lamp").zip(&m.lamps) {
            if !lamp_ids.insert(l.id.clone()) {
                return err(b.line, format!("lamp id `{}` used twice", l.id));
            }
        }
        let mut ids = std::collections::HashSet::new();
        for (b, r) in blocks.iter().filter(|b| b.kind == "race").zip(&m.races) {
            if !ids.insert(r.id.clone()) {
                return err(b.line, format!("race id `{}` used twice", r.id));
            }
        }
        if let Err((k, why)) = super::roads::check(&m.roads) {
            let line = blocks.iter().filter(|b| b.kind.starts_with("road.")).nth(k).map_or(0, |b| b.line);
            return err(line, why);
        }
        let mut drawn = std::collections::HashSet::new();
        for (b, e) in blocks.iter().filter(|b| b.kind.starts_with("collision.")).zip(&m.collision) {
            if let Some(id) = e.id()
                && !drawn.insert(id.to_string())
            {
                return err(b.line, format!("collision id `{id}` used twice"));
            }
        }
        Ok(m)
    }

    fn parse_look(b: &Block) -> Result<PropLook, FormatError> {
        b.check_keys(&["id", "region", "section", "solid", "at", "nth", "swap", "tint"])?;
        let (r, rl) = b.need("region")?;
        let region = region(r, rl)?;
        let key = match b.one("id")? {
            Some((v, l)) => {
                if !valid_id(v) {
                    return err(l, format!("`{v}` is not an id (a-z, 0-9, - and _, at most 40)"));
                }
                if let Some((_, l)) = ["section", "solid", "at", "nth"].iter().find_map(|k| b.one(k).ok().flatten()) {
                    return err(l, "a look of an added prop is named by its `id` alone");
                }
                super::ops::PropKey::Added(v.to_string())
            }
            None => super::ops::PropKey::Original(prop_ref(b)?),
        };
        let mut swaps = Vec::new();
        for (v, l) in b.all("swap") {
            let mut w = v.split_whitespace();
            match (w.next(), w.next(), w.next()) {
                (Some(from), Some(to), None) => swaps.push(TextureSwap { from: from.into(), to: to.into() }),
                _ => return err(l, "`swap` is two texture names: the one the prop has, the one it gets"),
            }
        }
        let tint = match b.one("tint")? {
            Some((v, l)) => {
                let [x, y, z] = floats::<3>(v, l)?;
                Some([x, y, z])
            }
            None => None,
        };
        let look = PropLook { region, key, swaps, tint };
        look.check().or_else(|e| err(b.line, e))?;
        if look.swaps.is_empty() && look.tint.is_none() {
            return err(b.line, "a [look] needs a `swap` or a `tint`");
        }
        Ok(look)
    }

    fn parse_lamp(b: &Block) -> Result<PlacedLamp, FormatError> {
        b.check_keys(&["id", "region", "position", "colour", "radius", "inner", "intensity"])?;
        let (i, il) = b.need("id")?;
        if !valid_id(i) {
            return err(il, format!("`{i}` is not an id (a-z, 0-9, - and _, at most 40)"));
        }
        let (r, rl) = b.need("region")?;
        let (p, pl) = b.need("position")?;
        let (c, cl) = b.need("colour")?;
        let num = |key: &str, default: f32| -> Result<f32, FormatError> {
            match b.one(key)? {
                Some((v, l)) => v.parse().map_err(|_| FormatError { line: l, message: format!("`{v}` is not a number") }),
                None => Ok(default),
            }
        };
        let colour = {
            let mut w = c.split_whitespace().map(str::parse::<u8>);
            match (w.next(), w.next(), w.next(), w.next()) {
                (Some(Ok(r)), Some(Ok(g)), Some(Ok(b)), None) => [r, g, b],
                _ => return err(cl, "`colour` is red, green and blue, each 0 to 255"),
            }
        };
        let radius = num("radius", 30.0)?;
        let lamp = PlacedLamp {
            id: i.to_string(),
            region: region(r, rl)?,
            position: vec3(p, pl)?,
            colour,
            radius,
            inner: num("inner", radius / 3.0)?,
            intensity: num("intensity", 1.0)?,
        };
        lamp.check().or_else(|e| err(b.line, e))?;
        Ok(lamp)
    }

    fn parse_collision(b: &Block) -> Result<CollisionEdit, FormatError> {
        let (r, rl) = b.need("region")?;
        let region = region(r, rl)?;
        let surface = |b: &Block| -> Result<u8, FormatError> {
            let (v, l) = b.need("surface")?;
            v.parse().map_err(|_| FormatError { line: l, message: format!("`{v}` is not a surface id (0 to 255)") })
        };
        let id = |b: &Block| -> Result<String, FormatError> {
            let (v, l) = b.need("id")?;
            if !valid_id(v) {
                return err(l, format!("`{v}` is not an id (a-z, 0-9, - and _, at most 40)"));
            }
            Ok(v.to_string())
        };
        let points = |key: &str| b.all(key).map(|(v, l)| vec3(v, l)).collect::<Result<Vec<_>, _>>();
        Ok(match b.kind.as_str() {
            "collision.remove" => {
                b.check_keys(&["region", "corner"])?;
                CollisionEdit::Remove { region, corners: points("corner")? }
            }
            "collision.wall" => {
                b.check_keys(&["id", "region", "from", "to", "height", "surface"])?;
                let (f, fl) = b.need("from")?;
                let (t, tl) = b.need("to")?;
                let (h, hl) = b.need("height")?;
                let height = h.parse().map_err(|_| FormatError { line: hl, message: format!("`{h}` is not a number") })?;
                CollisionEdit::Wall { id: id(b)?, region, from: vec3(f, fl)?, to: vec3(t, tl)?, height, surface: surface(b)? }
            }
            "collision.mesh" => {
                b.check_keys(&["id", "region", "object", "surface", "levels", "flip", "face"])?;
                let (o, ol) = b.need("object")?;
                if !valid_id(o) {
                    return err(ol, format!("`{o}` is not an id (a-z, 0-9, - and _, at most 40)"));
                }
                let flag = |k: &str| -> Result<bool, FormatError> {
                    b.one(k)?.map_or(Ok(false), |(v, l)| yes_no(v, l))
                };
                CollisionEdit::Mesh {
                    id: id(b)?,
                    region,
                    object: o.to_string(),
                    surface: surface(b)?,
                    levels: flag("levels")?,
                    flip: flag("flip")?,
                    faces: b.all("face").map(|(v, _)| v.to_ascii_lowercase()).collect(),
                }
            }
            _ => {
                b.check_keys(&["id", "region", "point", "surface"])?;
                CollisionEdit::Ground { id: id(b)?, region, outline: points("point")?, surface: surface(b)? }
            }
        })
    }

    /// An id no drawn wall or ground of this mod has: `<kind>-<n>`, the
    /// first free.
    pub fn fresh_collision_id(&self, kind: &str) -> String {
        let ids: std::collections::HashSet<&str> = self.collision.iter().filter_map(CollisionEdit::id).collect();
        (1..).map(|n| format!("{kind}-{n}")).find(|i| !ids.contains(i.as_str())).unwrap_or_default()
    }

    fn parse_race(b: &Block, fixes: Option<&mut Vec<String>>) -> Result<CustomRace, FormatError> {
        b.check_keys(&["id", "name", "track", "backward", "mode", "laps", "checkpoint", "grid", "start", "finish", "ai"])?;
        let (id, il) = b.need("id")?;
        if !valid_id(id) {
            return err(il, format!("`{id}` is not a race id (a-z, 0-9, - and _, at most 40)"));
        }
        let (t, tl) = b.need("track")?;
        let track: u16 =
            t.parse().map_err(|_| FormatError { line: tl, message: format!("`{t}` is not a track number") })?;
        let (k, kl) = b.need("mode")?;
        let kind = RaceKind::parse(k).ok_or_else(|| FormatError {
            line: kl,
            message: format!("`{k}` is not a race mode (circuit, sprint, streetx, drift)"),
        })?;
        let mut r = CustomRace::new(id, track, kind);
        if let Some((v, l)) = b.one("name")? {
            r.name = text(v, l)?;
        }
        if let Some((v, l)) = b.one("backward")? {
            r.backward = yes_no(v, l)?;
        }
        if let Some((v, l)) = b.one("laps")? {
            let laps = v.parse().unwrap_or(0);
            match (check_laps(kind, laps), fixes) {
                (Ok(()), _) => r.laps = laps,
                // Only the lap count of a one-lap type: the race runs as the game always ran it.
                (Err(_), Some(fixes)) if !kind.loops() && (1..=MAX_LAPS).contains(&laps) => {
                    fixes.push(format!(
                        "line {l}: race `{id}` is a {} race, which runs one lap: laps {laps} becomes 1",
                        kind.name()
                    ));
                }
                (Err(e), _) => return err(l, e),
            }
        }
        for (v, l) in b.all("checkpoint") {
            r.checkpoints.push(Vec2::from_array(floats::<2>(v, l)?));
        }
        // Fewer than 2 is a race still being made: kept, not raceable
        // (`race::check`).
        if r.checkpoints.len() > MAX_CHECKPOINTS {
            return err(
                b.line,
                format!("a race has at most {MAX_CHECKPOINTS} checkpoints, it has {}", r.checkpoints.len()),
            );
        }
        for (v, l) in b.all("ai") {
            if r.ai_line.len() == MAX_AI_LINE {
                return err(l, format!("an AI line has at most {MAX_AI_LINE} points"));
            }
            r.ai_line.push(Vec2::from_array(floats::<2>(v, l)?));
        }
        for (v, l) in b.all("grid") {
            if r.grid.len() == MAX_GRID {
                return err(l, format!("at most {MAX_GRID} grid slots"));
            }
            r.grid.push(spot(v, l)?);
        }
        if let Some((v, l)) = b.one("start")? {
            r.start = Some(spot(v, l)?);
        }
        if let Some((v, l)) = b.one("finish")? {
            r.finish = Some(spot(v, l)?);
        }
        Ok(r)
    }

    /// The file's text ([`MapMod::parse`] reads it back to the same mod).
    pub fn write(&self) -> String {
        use std::fmt::Write;
        let mut s = format!("{MAGIC} {VERSION}\n");
        let line = |s: &mut String, k: &str, v: &str| {
            if !v.is_empty() {
                let _ = writeln!(s, "{k} = {}", one_line(v));
            }
        };
        line(&mut s, "name", &self.name);
        line(&mut s, "author", &self.author);
        line(&mut s, "description", &self.description);
        let v3 = |v: Vec3| format!("{} {} {}", v.x, v.y, v.z);
        let rot = |m: Mat3| m.transpose().to_cols_array().map(|x| x.to_string()).join(" ");
        let target = |s: &mut String, t: &PropRef| {
            let _ =
                writeln!(s, "region = {}\nsection = {}\nsolid = {}\nat = {}", t.region, t.section, t.solid, v3(t.at));
            if t.nth > 0 {
                let _ = writeln!(s, "nth = {}", t.nth);
            }
        };
        let mut adds = 0;
        for p in &self.props {
            match p {
                PropEdit::Move { target: t, position, rotation } => {
                    s.push_str("\n[prop.move]\n");
                    target(&mut s, t);
                    let _ = writeln!(s, "position = {}\nrotation = {}", v3(*position), rot(*rotation));
                }
                PropEdit::Delete { target: t } => {
                    s.push_str("\n[prop.delete]\n");
                    target(&mut s, t);
                }
                PropEdit::Add { id, region, solid, position, rotation, section } => {
                    adds += 1;
                    s.push_str("\n[prop.add]\n");
                    if *id != default_add_id(adds) {
                        let _ = writeln!(s, "id = {id}");
                    }
                    let _ = writeln!(
                        s,
                        "region = {region}\nsolid = {solid}\nposition = {}\nrotation = {}",
                        v3(*position),
                        rot(*rotation)
                    );
                    if let Some(n) = section {
                        let _ = writeln!(s, "section = {n}");
                    }
                }
            }
        }
        for l in &self.looks {
            s.push_str("\n[look]\n");
            match &l.key {
                super::ops::PropKey::Original(t) => target(&mut s, t),
                super::ops::PropKey::Added(id) => {
                    let _ = writeln!(s, "region = {}\nid = {id}", l.region);
                }
            }
            for w in &l.swaps {
                let _ = writeln!(s, "swap = {} {}", w.from, w.to);
            }
            if let Some([x, y, z]) = l.tint {
                let _ = writeln!(s, "tint = {x} {y} {z}");
            }
        }
        let spot = |p: &Spot| format!("{} {}", v3(p.position), p.heading);
        for r in &self.races {
            let _ = writeln!(s, "\n[race]\nid = {}", r.id);
            line(&mut s, "name", &r.name);
            let _ = writeln!(
                s,
                "track = {}\nbackward = {}\nmode = {}\nlaps = {}",
                r.track,
                if r.backward { "yes" } else { "no" },
                r.kind.name(),
                r.laps
            );
            for c in &r.checkpoints {
                let _ = writeln!(s, "checkpoint = {} {}", c.x, c.y);
            }
            for g in &r.grid {
                let _ = writeln!(s, "grid = {}", spot(g));
            }
            if let Some(p) = &r.start {
                let _ = writeln!(s, "start = {}", spot(p));
            }
            if let Some(p) = &r.finish {
                let _ = writeln!(s, "finish = {}", spot(p));
            }
            for a in &r.ai_line {
                let _ = writeln!(s, "ai = {} {}", a.x, a.y);
            }
        }
        for e in &self.collision {
            match e {
                CollisionEdit::Remove { region, corners } => {
                    let _ = writeln!(s, "\n[collision.remove]\nregion = {region}");
                    for c in corners {
                        let _ = writeln!(s, "corner = {}", v3(*c));
                    }
                }
                CollisionEdit::Wall { id, region, from, to, height, surface } => {
                    let _ = writeln!(
                        s,
                        "\n[collision.wall]\nid = {id}\nregion = {region}\nfrom = {}\nto = {}\nheight = {height}\nsurface = {surface}",
                        v3(*from),
                        v3(*to)
                    );
                }
                CollisionEdit::Ground { id, region, outline, surface } => {
                    let _ = writeln!(s, "\n[collision.ground]\nid = {id}\nregion = {region}");
                    for p in outline {
                        let _ = writeln!(s, "point = {}", v3(*p));
                    }
                    let _ = writeln!(s, "surface = {surface}");
                }
                CollisionEdit::Mesh { id, region, object, surface, levels, flip, faces } => {
                    let yn = |b: &bool| if *b { "yes" } else { "no" };
                    let _ = writeln!(
                        s,
                        "\n[collision.mesh]\nid = {id}\nregion = {region}\nobject = {object}\nsurface = {surface}\nlevels = {}\nflip = {}",
                        yn(levels),
                        yn(flip)
                    );
                    for f in faces {
                        let _ = writeln!(s, "face = {f}");
                    }
                }
            }
        }
        for l in &self.lamps {
            let [r, g, b] = l.colour;
            let _ = writeln!(
                s,
                "\n[lamp]\nid = {}\nregion = {}\nposition = {}\ncolour = {r} {g} {b}\nradius = {}\ninner = {}\nintensity = {}",
                l.id,
                l.region,
                v3(l.position),
                l.radius,
                l.inner,
                l.intensity
            );
        }
        super::roads::write(&self.roads, &mut s);
        s
    }
}

/// Text kept on one line (a line break would start a new key).
fn one_line(v: &str) -> String {
    v.chars().map(|c| if c.is_control() { ' ' } else { c }).collect::<String>().trim().to_string()
}

#[cfg(test)]
mod look_tests {
    use super::*;
    use super::super::ops::PropKey;

    const ORIGINAL: &str = "region = L4RA\nsection = 1407\nsolid = XO_CONE_01\nat = 10 20 3\n";

    fn parse(look: &str) -> Result<MapMod, FormatError> {
        MapMod::parse(&format!("overbright-map 1\nname = T\n\n[look]\n{look}"))
    }

    #[test]
    fn a_look_reads_and_writes_back_byte_for_byte() {
        let text = format!(
            "overbright-map 1\nname = T\n\n[prop.move]\n{ORIGINAL}position = 11 20 3\nrotation = 1 0 0 0 1 0 0 0 1\n\n[look]\n{ORIGINAL}nth = 2\nswap = CONE_01 CONE_02\nswap = BASE_01 ASPHALT_03\ntint = 1 0.3 0.125\n\n[look]\nregion = L4RA\nid = kiosk-7\ntint = 0 2 0.1\n"
        );
        let m = MapMod::parse(&text).unwrap();
        assert_eq!(m.looks.len(), 2);
        assert_eq!(m.looks[0].key, PropKey::Original(PropRef { region: "L4RA".into(), section: 1407, solid: "XO_CONE_01".into(), at: Vec3::new(10.0, 20.0, 3.0), nth: 2 }));
        assert_eq!(m.looks[1].key, PropKey::Added("kiosk-7".into()));
        assert_eq!(m.write(), text);
        // The JSON form carries them too, and leaves the field out without any.
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<MapMod>(&json).unwrap(), m);
        assert!(!serde_json::to_string(&MapMod::default()).unwrap().contains("looks"));
    }

    #[test]
    fn a_mod_without_looks_is_as_it_was() {
        let text = format!("overbright-map 1\nname = T\n\n[prop.delete]\n{ORIGINAL}");
        let m = MapMod::parse(&text).unwrap();
        assert!(m.looks.is_empty());
        assert_eq!(m.write(), text);
    }

    #[test]
    fn a_bad_look_refuses_the_file_with_its_line() {
        let line = |r: Result<MapMod, FormatError>| r.unwrap_err();
        // Nothing to change; both name kinds; a swap of one name; a tint out of range; a texture twice; no region.
        assert!(line(parse(ORIGINAL)).message.contains("needs a `swap` or a `tint`"));
        assert!(line(parse(&format!("{ORIGINAL}id = a1\ntint = 1 1 1\n"))).message.contains("`id` alone"));
        assert!(line(parse(&format!("{ORIGINAL}swap = ONLY\n"))).message.contains("two texture names"));
        assert!(line(parse(&format!("{ORIGINAL}tint = 1 1 2.5\n"))).message.contains("0 to 2"));
        assert!(line(parse(&format!("{ORIGINAL}tint = 1 -1 1\n"))).message.contains("0 to 2"));
        assert!(line(parse(&format!("{ORIGINAL}swap = A B\nswap = A C\n"))).message.contains("swapped twice"));
        assert!(line(parse("section = 1\nsolid = X\nat = 0 0 0\ntint = 1 1 1\n")).message.contains("needs `region`"));
        assert!(line(parse(&format!("{ORIGINAL}swap = A B\nflavour = 1\n"))).message.contains("unknown key"));
        let twice = format!("overbright-map 1\n\n[look]\n{ORIGINAL}tint = 1 1 1\n\n[look]\n{ORIGINAL}tint = 0.5 1 1\n");
        let e = MapMod::parse(&twice).unwrap_err();
        assert_eq!(e.line, 10, "{e}");
        assert!(e.message.contains("already has a look"));
        let nine = (0..=MAX_SWAPS).map(|k| format!("swap = A{k} B{k}\n")).collect::<String>();
        assert!(line(parse(&format!("{ORIGINAL}{nine}"))).message.contains("at most 8"));
    }
}

#[cfg(test)]
mod lamp_tests {
    use super::*;

    const LAMP: &str = "\n[lamp]\nid = corner\nregion = L4RA\nposition = 10 -20.5 3\ncolour = 255 190 110\nradius = 30\ninner = 10\nintensity = 0.5\n";

    #[test]
    fn a_lamp_reads_and_writes_back_byte_for_byte() {
        let text = format!("overbright-map 1\nname = T\n{LAMP}\n[lamp]\nid = blue\nregion = L4RA\nposition = 0 0 5\ncolour = 0 40 255\nradius = 12.5\ninner = 0\nintensity = 2.5\n");
        let m = MapMod::parse(&text).unwrap();
        assert_eq!(m.lamps.len(), 2);
        assert_eq!(m.lamps[0], PlacedLamp::new("corner", "L4RA", Vec3::new(10.0, -20.5, 3.0)));
        assert_eq!((m.lamps[1].colour, m.lamps[1].radius, m.lamps[1].inner, m.lamps[1].intensity), ([0, 40, 255], 12.5, 0.0, 2.5));
        assert_eq!(m.write(), text);
        let json = serde_json::to_string(&m).unwrap();
        assert_eq!(serde_json::from_str::<MapMod>(&json).unwrap(), m);
    }

    #[test]
    fn the_keys_left_out_take_their_defaults_and_a_mod_without_lamps_is_as_it_was() {
        let m = MapMod::parse("overbright-map 1\n[lamp]\nid = a\nregion = L4RA\nposition = 1 2 3\ncolour = 1 2 3\nradius = 21\n").unwrap();
        assert_eq!((m.lamps[0].inner, m.lamps[0].intensity), (7.0, 1.0));
        let plain = MapMod::default();
        assert!(!plain.write().contains("lamp") && plain.lamps.is_empty());
        assert!(!serde_json::to_string(&plain).unwrap().contains("lamps"));
    }

    #[test]
    fn a_bad_lamp_refuses_the_file_with_its_line() {
        let t = |body: &str| MapMod::parse(&format!("overbright-map 1\nname = T\n\n[lamp]\n{body}")).unwrap_err();
        let ok = "id = a\nregion = L4RA\nposition = 0 0 0\ncolour = 1 2 3\n";
        assert!(MapMod::parse(&format!("overbright-map 1\n[lamp]\n{ok}")).is_ok());
        assert_eq!(t(&format!("{ok}radius = 0.5\n")).line, 4);
        assert!(t(&format!("{ok}radius = 20\ninner = 21\n")).message.contains("full-strength"));
        assert!(t(&format!("{ok}intensity = 9\n")).message.contains("strength"));
        assert!(t("id = a\nregion = L4RA\nposition = 0 0 0\ncolour = 1 2 256\n").message.contains("colour"));
        assert!(t("id = A\nregion = L4RA\nposition = 0 0 0\ncolour = 1 2 3\n").message.contains("not an id"));
        assert!(t(&format!("{ok}shade = 1\n")).message.contains("shade"));
        assert!(t(&format!("{ok}\n[lamp]\n{ok}")).message.contains("used twice"));
        assert_eq!(t("id = a\nregion = L4RA\nposition = 0 0 9999999\ncolour = 1 2 3\n").line, 7);
    }
}
