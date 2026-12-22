//! The Changes page (docs/modding/studio.md, "Changes"; `ob://<mod>/@changes`, Ctrl+D): every value the open mod
//! gives, grouped by item, each with where the game's value comes from (the original's ring, yours' dot, another
//! mod's diamond) and the original beside it; a history step or a kept version compared with now; the clashes as
//! the stack in the game's order. Rows come from `ob_studio::changes` (the layering tables and the mod's history);
//! Reset writes one undoable step through the mod's history.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::{Context as _, Result, bail};
use egui::{Align2, Color32, CornerRadius, Painter, Pos2, Rect, RichText, Stroke, StrokeKind, pos2, vec2};
use ob_studio::changes::looks::{self as tex, Textures};
use ob_studio::changes::map::{self, Game};
use ob_studio::changes::world;
use ob_studio::changes::{self as model, Clash, From, Row, Show};
use ob_studio::looks::{Looks, Origin};

use crate::editor::theme::{self, LABEL, SEMI, TITLE, font, rgb, tokens};
use ob_studio::history;
use ob_studio::history::{History, Outcome};
use ob_studio::session::MapSession;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;

use super::draw::{self, Source};
use super::words;

/// What the page compares.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Your game without this mod → with it.
    ThisMod,
    /// One history step: before it → after it (the step's number).
    Step(u64),
    /// A kept version → now (the version's name).
    Version(String),
    /// The values another mod also gives, as the stack.
    Clashes,
}

impl Mode {
    pub fn name(&self) -> &'static str {
        match self {
            Mode::ThisMod => words::t(words::THIS_MOD),
            Mode::Step(_) => words::t(words::HISTORY_STEP),
            Mode::Version(_) => words::t(words::COMPARE_VERSIONS),
            Mode::Clashes => words::t(words::CLASHES),
        }
    }

    /// The address query for this mode (`?step=14`, `?version=beta`, `?mode=clashes`).
    pub fn query(&self) -> Vec<(String, String)> {
        match self {
            Mode::ThisMod => vec![],
            Mode::Step(n) => vec![("step".into(), n.to_string())],
            Mode::Version(v) => vec![("version".into(), v.clone())],
            Mode::Clashes => vec![("mode".into(), "clashes".into())],
        }
    }

    /// The mode an address query names (None: not one of the page's).
    pub fn from_query(q: &[(String, String)]) -> Option<Mode> {
        match q {
            [] => Some(Mode::ThisMod),
            [(k, v)] if k == "step" => v.parse().ok().map(Mode::Step),
            [(k, v)] if k == "version" => Some(Mode::Version(v.clone())),
            [(k, v)] if k == "mode" && v == "clashes" => Some(Mode::Clashes),
            [(k, v)] if k == "mode" && v == "mod" => Some(Mode::ThisMod),
            _ => None,
        }
    }
}

/// One kept step as the page lists it.
#[derive(Clone, Debug)]
pub struct StepInfo {
    pub seq: u64,
    pub label: String,
    pub at: u64,
    /// The items it changed, by kind and key.
    pub items: BTreeSet<(String, String)>,
    pub rows: Vec<Row>,
}

/// What the page shows of one mod, read through its history and the enabled mods.
#[derive(Clone, Debug)]
pub struct Data {
    pub folder: String,
    pub name: String,
    pub in_game: bool,
    /// The mods in the player's game (with this one), weakest first: (folder, name).
    pub stack: Vec<(String, String)>,
    pub rows: Vec<Row>,
    pub clashes: Vec<Clash>,
    /// Which values more than one mod changes (the Stack chip's counts), from `clashes`.
    pub index: super::stack::Index,
    pub steps: Vec<StepInfo>,
    pub versions: Vec<(String, Vec<Row>)>,
    /// The textures the rows name (by texture id): their names and where their pixels started.
    pub textures: BTreeMap<String, TexInfo>,
    /// The painted images the rows name (content hash → the PNG in its mod's image store).
    pub images: BTreeMap<String, PathBuf>,
}

/// A texture a row names.
#[derive(Clone, Debug, PartialEq)]
pub struct TexInfo {
    /// Its name in the game (the id when the list has none).
    pub name: String,
    /// `world`, `car`.
    pub domain: &'static str,
    /// Where this mod's pixels started (None: this mod does not paint it).
    pub origin: Option<Origin>,
    pub size: (u32, u32),
}

fn looks_of(h: &History) -> Looks {
    Looks::parse(h.doc(ob_studio::looks::FILE).unwrap_or_default()).unwrap_or_default()
}

fn read_doc(maps: &Path, folder: &str) -> Result<(MapMod, History)> {
    let dir = maps.join(folder);
    let edir = store::editor_dir(maps, folder);
    let h = History::open_read(&dir, &edir, &ob_studio::mod_docs(&dir), Arc::new(history::disk::Real))
        .with_context(|| format!("reading the history of {folder}"))?;
    let m = MapMod::parse(h.doc(store::FILE).unwrap_or_default()).map_err(|e| anyhow::anyhow!("{e}"))?;
    Ok((m, h))
}

fn mod_name(m: &MapMod, folder: &str) -> String {
    if m.name.trim().is_empty() { folder.to_string() } else { m.name.trim().to_string() }
}

/// Read the page's data for the mod in `maps/<folder>`: the enabled mods in their order, this one where the
/// game has it (on top, as turning it on puts it, while it is off).
pub fn load(maps: &Path, folder: &str) -> Result<Data> {
    let (m, h) = read_doc(maps, folder)?;
    let enabled = store::enabled(maps);
    let in_game = enabled.iter().any(|f| f == folder);
    let mut mods: Vec<(String, MapMod)> = Vec::new();
    let mut paints: Vec<(String, Looks)> = Vec::new();
    let mut names = Vec::new();
    let mine = looks_of(&h);
    // The moved places and edited districts of every enabled mod (one file a kind).
    let world_of = |h: &History| world::files(|d| h.doc(d).map(str::to_string));
    let mut worlds: Vec<(String, Vec<ob_asset_format::records::File>)> = Vec::new();
    for f in &enabled {
        if f == folder {
            mods.push((f.clone(), m.clone()));
            paints.push((f.clone(), mine.clone()));
            worlds.push((f.clone(), world_of(&h)));
            names.push((f.clone(), mod_name(&m, f)));
        } else if let Ok((o, oh)) = read_doc(maps, f) {
            names.push((f.clone(), mod_name(&o, f)));
            mods.push((f.clone(), o));
            paints.push((f.clone(), looks_of(&oh)));
            worlds.push((f.clone(), world_of(&oh)));
        }
    }
    if !in_game {
        mods.push((folder.into(), m.clone()));
        paints.push((folder.into(), mine.clone()));
        worlds.push((folder.into(), world_of(&h)));
        names.push((folder.into(), mod_name(&m, folder)));
    }
    let game = Game::new(&mods);
    let painted = Textures::new(&paints);
    // The textures and images the rows can name: every enabled mod's, this one's first.
    let mut textures = BTreeMap::new();
    let mut images = BTreeMap::new();
    for (f, l) in paints.iter().filter(|(f, _)| f == folder).chain(paints.iter().filter(|(f, _)| f != folder)) {
        let edir = store::editor_dir(maps, f);
        for e in l.entries.values() {
            images.entry(e.image.clone()).or_insert_with(|| ob_studio::looks::work::store_path(&edir, &e.image));
            textures.entry(e.id.to_string()).or_insert_with(|| TexInfo {
                name: if e.name.trim().is_empty() { e.id.to_string() } else { e.name.trim().to_string() },
                domain: e.id.domain.word(),
                origin: (f == folder).then_some(e.origin),
                size: (e.width, e.height),
            });
        }
    }
    let order = |mut rows: Vec<Row>| {
        for r in &mut rows {
            r.values.sort_by_key(|v| field_rank(&v.field));
        }
        rows
    };
    let parse = |s: &history::doc::State| s.get(store::FILE).and_then(|t| MapMod::parse(t).ok()).unwrap_or_default();
    let paint =
        |s: &history::doc::State| s.get(ob_studio::looks::FILE).and_then(|t| Looks::parse(t).ok()).unwrap_or_default();
    // Every image a step or a version names, for the thumbnails.
    let edir = store::editor_dir(maps, folder);
    let mut note = |l: &Looks| {
        for e in l.entries.values() {
            images.entry(e.image.clone()).or_insert_with(|| ob_studio::looks::work::store_path(&edir, &e.image));
            textures.entry(e.id.to_string()).or_insert_with(|| TexInfo {
                name: if e.name.trim().is_empty() { e.id.to_string() } else { e.name.trim().to_string() },
                domain: e.id.domain.word(),
                origin: None,
                size: (e.width, e.height),
            });
        }
    };
    for s in h.steps() {
        note(&paint(&s.before));
        note(&paint(&s.after));
    }
    for v in h.versions() {
        note(&paint(&v.docs));
    }
    let cars_in = |s: &history::doc::State| ob_studio::cars::read(s.get(ob_studio::cars::FILE).map(String::as_str)).unwrap_or_default();
    let world_in = |s: &history::doc::State| world::files(|d| s.get(d).cloned());
    let world_files = |a: &[ob_asset_format::records::File], b: &[ob_asset_format::records::File]| -> Vec<Row> {
        a.iter().zip(b).flat_map(|(a, b)| world::compare(a, b)).collect()
    };
    let world_steps = |a: &history::doc::State, b: &history::doc::State| world_files(&world_in(a), &world_in(b));
    let steps = h
        .steps()
        .iter()
        .map(|s| {
            let mut rows = map::compare_maps(&parse(&s.before), &parse(&s.after), folder);
            rows.extend(tex::compare_looks(&paint(&s.before), &paint(&s.after)));
            rows.extend(ob_studio::cars::compare(&cars_in(&s.before), &cars_in(&s.after)));
            rows.extend(world_steps(&s.before, &s.after));
            let rows = order(rows);
            StepInfo {
                seq: s.seq,
                label: history::step_words(&s.label),
                at: s.at,
                items: rows.iter().map(|r| (r.kind.to_string(), r.key.clone())).collect(),
                rows,
            }
        })
        .collect();
    let versions = h
        .versions()
        .iter()
        .map(|v| {
            let mut rows = map::compare_maps(&parse(&v.docs), &m, folder);
            rows.extend(tex::compare_looks(&paint(&v.docs), &mine));
            rows.extend(ob_studio::cars::compare(&cars_in(&v.docs), &ob_studio::cars::read(h.doc(ob_studio::cars::FILE)).unwrap_or_default()));
            rows.extend(world_files(&world_in(&v.docs), &world_of(&h)));
            (v.name.clone(), order(rows))
        })
        .collect();
    let mut rows = game.this_mod(folder);
    // A texture has one value, its image (a texture is never hidden).
    rows.extend(painted.this_mod(folder).into_iter().map(|mut r| {
        r.values.retain(|v| v.field == tex::IMAGE);
        r
    }));
    rows.extend(ob_studio::cars::rows(&ob_studio::cars::read(h.doc(ob_studio::cars::FILE)).unwrap_or_default()));
    let mut clashes = game.clashes(folder);
    clashes.extend(painted.clashes(folder));
    for (i, kind) in world_of(&h).iter().enumerate() {
        let layers: Vec<_> = worlds.iter().map(|(p, f)| (p.clone(), f[i].clone())).collect();
        let at = layers.iter().position(|l| l.0 == folder).map_or(layers.len(), |i| i + 1);
        rows.extend(world::rows(kind, &layers[at..]));
        clashes.extend(world::clashes(&layers, folder));
    }
    Ok(Data {
        folder: folder.into(),
        name: mod_name(&m, folder),
        in_game,
        stack: names,
        rows: order(rows),
        index: super::stack::Index::from_clashes(&clashes),
        clashes,
        steps,
        versions,
        textures,
        images,
    })
}

/// Give values back as one step in the mod's history (its writer's lock taken for the step and let go); the
/// step's name.
pub fn reset(maps: &Path, folder: &str, picks: &[(String, String, String)], label: &str) -> Result<String> {
    let mut h = open_write(maps, folder)?;
    let m = MapMod::parse(h.doc(store::FILE).unwrap_or_default()).map_err(|e| anyhow::anyhow!("{e}"))?;
    let docs = reset_docs(&m, &h, folder, picks)?;
    commit_docs(&mut h, maps, folder, label, docs)
}

/// The documents a Reset of `picks` writes: the map mod's when a prop or race is picked, the texture list's when
/// a texture is (a texture given back is taken out of the list).
fn reset_docs(
    m: &MapMod,
    h: &History,
    folder: &str,
    picks: &[(String, String, String)],
) -> Result<BTreeMap<String, Option<String>>> {
    let (cars_picked, picks): (Vec<_>, Vec<_>) = picks.iter().cloned().partition(|(k, _, _)| k == ob_studio::cars::KIND);
    let (worlds, picks): (Vec<_>, Vec<_>) = picks.into_iter().partition(|(k, _, _)| world::is(k));
    let (paints, edits): (Vec<_>, Vec<_>) = picks.iter().cloned().partition(|(k, _, _)| k == tex::TEXTURE);
    let mut docs = BTreeMap::new();
    for kind in world::KINDS {
        let of: Vec<(String, String)> =
            worlds.iter().filter(|p| p.0 == kind).map(|(_, k, f)| (k.clone(), f.clone())).collect();
        if of.is_empty() {
            continue;
        }
        let name = ob_studio::records::file_of(kind);
        let file = ob_studio::records::read(kind, h.doc(name).unwrap_or_default()).map_err(anyhow::Error::msg)?;
        let Some(left) = world::reset(&file, &of) else { bail!("nothing to reset: the mod no longer gives it") };
        docs.insert(name.to_string(), Some(ob_studio::records::write(&left)));
    }
    if !cars_picked.is_empty() {
        let mut list = ob_studio::cars::read(h.doc(ob_studio::cars::FILE)).map_err(anyhow::Error::msg)?;
        for (_, key, _) in &cars_picked {
            let name = key.strip_prefix("car:").unwrap_or(key);
            let Some((left, _)) = ob_studio::cars::remove(&list, name) else { bail!("nothing to reset: the mod no longer adds {name}") };
            list = left;
        }
        docs.insert(ob_studio::cars::FILE.to_string(), list.write());
    }
    if !edits.is_empty() {
        let Some(new) = map::reset_all(m, folder, &edits) else {
            bail!("nothing to reset: the mod no longer gives it")
        };
        docs.insert(store::FILE.to_string(), Some(new.write()));
    }
    if !paints.is_empty() {
        let keys: Vec<&str> = paints.iter().map(|(_, k, _)| k.as_str()).collect();
        let Some(l) = tex::reset(&looks_of(h), &keys) else { bail!("nothing to reset: the mod no longer paints it") };
        docs.insert(ob_studio::looks::FILE.to_string(), Some(l.write()));
    }
    Ok(docs)
}

/// One step of `docs` in the mod's history, saved; the pack data follows the texture list.
fn commit_docs(
    h: &mut History,
    maps: &Path,
    folder: &str,
    label: &str,
    docs: BTreeMap<String, Option<String>>,
) -> Result<String> {
    let looks = h.doc(ob_studio::looks::FILE).map(str::to_string);
    let models = h.doc(ob_studio::browser::model_loop::FILE).map(str::to_string);
    match h.commit(history::STUDIO, label, docs)? {
        Outcome::Made(_) => {}
        other => bail!("not reset: {other:?}"),
    }
    h.save()?;
    let (dir, edir) = (maps.join(folder), store::editor_dir(maps, folder));
    ob_studio::browser::model_loop::follow(&dir, &edir, models.as_deref(), h.doc(ob_studio::browser::model_loop::FILE)).map_err(anyhow::Error::msg)?;
    ob_studio::looks::work::follow(&dir, &edir, looks.as_deref(), h.doc(ob_studio::looks::FILE))
        .map_err(anyhow::Error::msg)?;
    Ok(label.to_string())
}

/// The editor session of this window that writes the mod `folder` (World or Races has it open): Changes makes
/// its steps there, since that session holds the mod's one write lock (a second writer in this process would be
/// refused as "has this mod open").
fn writer<'a>(session: Option<&'a mut MapSession>, folder: &str) -> Option<&'a mut MapSession> {
    session.filter(|s| s.folder == folder && s.history.as_ref().is_some_and(History::writable))
}

/// [`reset`] made in the session that writes the mod.
fn reset_in(
    s: &mut MapSession,
    maps: &Path,
    folder: &str,
    picks: &[(String, String, String)],
    label: &str,
) -> Result<String> {
    if picks.iter().any(|(k, _, _)| k == tex::TEXTURE || k == ob_studio::cars::KIND || world::is(k)) {
        // A texture, a car, a place or a district is not the session's map: the step goes into the history it keeps, then the session follows.
        let Some(h) = s.history.as_mut() else { bail!("not reset: the mod has no history") };
        let docs = reset_docs(&s.map, h, folder, picks)?;
        let done = commit_docs(h, maps, folder, label, docs)?;
        s.sync();
        return Ok(done);
    }
    let Some(new) = map::reset_all(&s.map, folder, picks) else {
        bail!("nothing to reset: the mod no longer gives it")
    };
    s.map = new;
    if !s.commit(label) {
        bail!("not reset: {}", s.note.take().unwrap_or_else(|| "nothing changed".into()));
    }
    Ok(label.to_string())
}

/// Undo (or redo) the mod's last step; its name.
pub fn undo(maps: &Path, folder: &str, redo: bool) -> Result<Option<String>> {
    let mut h = open_write(maps, folder)?;
    let looks = h.doc(ob_studio::looks::FILE).map(str::to_string);
    let models = h.doc(ob_studio::browser::model_loop::FILE).map(str::to_string);
    let r = if redo { h.redo(history::STUDIO)? } else { h.undo(history::STUDIO)? };
    h.save()?;
    // A paint taken back or made again: the pack data follows the texture list.
    let (dir, edir) = (maps.join(folder), store::editor_dir(maps, folder));
    ob_studio::browser::model_loop::follow(&dir, &edir, models.as_deref(), h.doc(ob_studio::browser::model_loop::FILE)).map_err(anyhow::Error::msg)?;
    ob_studio::looks::work::follow(&dir, &edir, looks.as_deref(), h.doc(ob_studio::looks::FILE))
        .map_err(anyhow::Error::msg)?;
    Ok(r)
}

/// The ends of the history of the mod in `maps/<folder>`, read from the disk.
fn read_ends(maps: &Path, folder: &str) -> Result<Ends> {
    let dir = maps.join(folder);
    let h = History::open_read(&dir, &store::editor_dir(maps, folder), &ob_studio::mod_docs(&dir), Arc::new(history::disk::Real))?;
    Ok(Ends::of(&h))
}

fn open_write(maps: &Path, folder: &str) -> Result<History> {
    let dir = maps.join(folder);
    let edir = store::editor_dir(maps, folder);
    let h = History::open(&dir, &edir, &ob_studio::mod_docs(&dir), history::STUDIO, Arc::new(history::disk::Real))?;
    if let Some(owner) = h.read_only_by() {
        let who = owner.map_or("another program".to_string(), |o| o.program.clone());
        bail!("{who} has this mod open; changes wait until it closes the mod");
    }
    Ok(h)
}

// ---- words ---------------------------------------------------------------------------------------------------

/// Where a field sits among an item's rows: where it is, how it turns, what it is, then the rest.
pub fn field_rank(field: &str) -> usize {
    const ORDER: [&str; 12] = [
        "name",
        "type",
        "position",
        "heading",
        "solid",
        "disabled",
        "track",
        "laps",
        "backward",
        "checkpoints",
        "ai_line",
        "grid",
    ];
    ORDER.iter().position(|f| *f == field).unwrap_or(ORDER.len())
}

/// Where a row's field name and its source mark start, from the list's left edge: a name has the room between them.
pub(super) const NAME_X: f32 = 22.0;
pub(super) const SOURCE_X: f32 = 130.0;

/// A field's name on a row.
pub fn field_name(field: &str) -> String {
    match field {
        "position" => words::t(words::POSITION).into(),
        "heading" => words::t(words::HEADING).into(),
        "disabled" => words::t(words::HIDDEN).into(),
        "solid" => words::t(words::PROP).into(),
        "name" => words::t(words::NAME).into(),
        "type" => words::t(words::RACE_TYPE).into(),
        "laps" => words::t(words::LAPS).into(),
        "track" => words::t(words::BASE_TRACK).into(),
        "backward" => words::t(words::BACKWARD).into(),
        "checkpoints" => words::t(words::CHECKPOINTS).into(),
        "grid" => words::t(words::START_GRID).into(),
        "ai_line" => words::t(words::AI_LINE).into(),
        "race" => words::t(words::RACE).into(),
        "image" => words::t(words::IMAGE).into(),
        "lanes_forward" => words::t(words::FORWARD_LANES).into(),
        "lanes_backward" => words::t(words::BACKWARD_LANES).into(),
        "speed" => words::t(words::TRAFFIC_SPEED).into(),
        "racers" => words::t(words::RACERS_ENTER).into(),
        "joins" => words::t(words::ROAD_JOINS).into(),
        "start" => words::t(words::ROAD_START_JOINS).into(),
        "end" => words::t(words::ROAD_END_JOINS).into(),
        "unlock" => words::t(words::CARS_UNLOCK).into(),
        "engine" => words::t(words::CARS_ENGINE).into(),
        "zero_60_factor" => words::t(words::CARS_ZERO_60).into(),
        "zero_100_factor" => words::t(words::CARS_ZERO_100).into(),
        other => {
            // A road's points by number, from 1 as the panels and the undo list name them.
            let road = [("point_", words::ROAD_POINT), ("width_", words::ROAD_WIDTH), ("split_", words::ROAD_SPLIT)];
            if let Some((name, n)) = road.iter().find_map(|(p, w)| Some((words::t(w), other.strip_prefix(p)?.parse::<u32>().ok()?))) {
                return format!("{name} {}", n + 1);
            }
            // A value without a word of its own: its key as words ("copy_of" is "Copy of").
            let other = other.replace('_', " ");
            let mut c = other.chars();
            c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect())
        }
    }
}

/// A value as a row shows it: numbers to one decimal, a heading in degrees, a list of points by its length.
pub fn value_text(field: &str, v: &toml::Value) -> String {
    use toml::Value as V;
    let num = |x: &V| match x {
        V::Float(f) => format!("{f:.1}"),
        V::Integer(i) => i.to_string(),
        other => format!("{other:?}"),
    };
    match v {
        V::Float(f) if field == "heading" => format!("{f:.1}°"),
        V::Boolean(b) if field == "disabled" => (if *b { "hidden" } else { "shown" }).into(),
        V::String(s) if field == tex::IMAGE => (if s == tex::GAME { "the game's texture" } else { "painted" }).into(),
        V::Boolean(b) => (if *b { "yes" } else { "no" }).into(),
        V::String(s) => s.clone(),
        V::Array(a) if a.iter().all(|x| x.is_float() || x.is_integer()) => {
            a.iter().map(num).collect::<Vec<_>>().join(", ")
        }
        V::Array(a) => home_plural(a.len(), "point", "points"),
        other => num(other),
    }
}

fn home_plural(n: usize, one: &str, many: &str) -> String {
    super::home::plural(n, one, many)
}

/// An item's title and its line under it ("XO_DOME", "Prop · L4RA · moved").
pub fn item_words(d: &Data, r: &Row) -> (String, String) {
    let field = |f: &str| r.values.iter().find(|v| v.field == f);
    if r.kind == tex::TEXTURE {
        let info = d.textures.get(&r.key);
        let name = info.map_or_else(|| r.key.clone(), |t| t.name.clone());
        let mut what = vec![format!("Texture · {}", info.map_or("world", |t| t.domain))];
        match info.and_then(|t| t.origin) {
            Some(Origin::Blank) => what.push("painted from blank".into()),
            Some(Origin::Game) => what.push("painted".into()),
            None => {}
        }
        if let Some((w, h)) = info.map(|t| t.size) {
            what.push(format!("{w}×{h}"));
        }
        if r.loses() {
            what.push("loses".into());
        }
        return (name, what.join(" · "));
    }
    if r.kind == map::ROAD {
        let (region, road) = r.key.split_once('/').unwrap_or(("", &r.key));
        let what = if r.added {
            "added"
        } else if field("disabled").is_some_and(|v| v.yours.is_some()) {
            "taken out"
        } else {
            "changed"
        };
        let name = road.split_once(':').map_or(road, |(_, id)| id);
        let loses = if r.loses() { ", loses" } else { "" };
        return (format!("Road {name}"), format!("Road · {region} · {what}{loses}"));
    }
    if r.kind == ob_studio::cars::KIND {
        let name = r.key.split_once(':').map_or(r.key.as_str(), |k| k.1).to_string();
        let mut what = vec![words::t(words::CARS_ONE), if r.added { "added" } else { "taken out" }];
        if r.loses() {
            what.push("loses");
        }
        return (name, what.join(" · "));
    }
    if world::is(r.kind) {
        let name = r.key.split_once(':').map_or(r.key.as_str(), |k| k.1).to_string();
        let mut what = vec![if r.kind == world::KINDS[0] { words::t(words::WORLD_PLACE) } else { words::t(words::WORLD_DISTRICT) }];
        if r.loses() {
            what.push("loses");
        }
        return (name, what.join(" · "));
    }
    if r.kind == map::RACE {
        let name = field("name")
            .and_then(|v| v.game.clone().or(v.yours.clone()))
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| r.key.clone());
        return (name, words::t(words::RACE_ADDED_BY_YOU).into());
    }
    let parts: Vec<&str> = r.key.split('/').collect();
    let region = parts.first().copied().unwrap_or_default();
    let solid = if r.added {
        field("solid")
            .and_then(|v| v.yours.clone().or(v.game.clone()))
            .and_then(|v| v.as_str().map(str::to_string))
            .unwrap_or_else(|| r.key.clone())
    } else {
        parts.get(2).map_or_else(|| r.key.clone(), |s| s.to_string())
    };
    let mut what = vec![];
    if r.added {
        what.push("added");
    } else if r.values.iter().any(|v| v.field == "disabled" && v.yours.is_some()) {
        what.push("hidden");
    } else if r.values.iter().any(|v| v.yours.is_some()) {
        what.push("moved");
    }
    if r.loses() {
        what.push("loses");
    }
    (solid, format!("Prop · {region} · {}", what.join(", ")))
}

fn source(f: &From) -> Source {
    match f {
        From::Original => Source::Original,
        From::Yours => Source::Yours,
        From::Other(_) => Source::AnotherMod,
    }
}

// ---- the page --------------------------------------------------------------------------------------------------

/// A row's action, as its button says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    Reset,
    Remove,
    ShowInClashes,
    /// Give the whole item to the mod that wins it: this mod's edit of it is taken out.
    TakeTheirs,
    /// Let this mod win: it moves below no mod that beats it (the load order changes).
    KeepYours,
}

impl Action {
    /// The button's word.
    pub fn word(&self) -> &'static str {
        match self {
            Action::Reset => words::t(words::RESET),
            Action::Remove => words::t(words::REMOVE),
            Action::ShowInClashes => words::t(words::SHOW_IN_CLASHES),
            Action::TakeTheirs => words::t(words::TAKE_THEIRS),
            Action::KeepYours => words::t(words::KEEP_YOURS),
        }
    }
}

/// A change of the load order made from the page (`enabled.txt`'s text before and after, kept as it was so undo
/// restores the file byte for byte). It belongs to no mod, so it is no step of a mod's history; `seq` is the last
/// step the mod had then, which is its place among the steps Ctrl+Z takes back.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Order {
    folder: String,
    seq: u64,
    before: Option<Vec<u8>>,
    after: Option<Vec<u8>>,
    label: String,
}

/// The ends of a mod's history: the step Ctrl+Z takes back and the one Ctrl+Y makes again (number, name).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Ends {
    pub last: Option<(u64, String)>,
    pub next: Option<(u64, String)>,
}

impl Ends {
    pub fn of(h: &History) -> Ends {
        let end = |s: Option<&history::Step>| s.map(|s| (s.seq, history::plain(&s.label).to_string()));
        Ends { last: end(h.steps().last()), next: end(h.undone().last()) }
    }

    /// The number of the last step (0: none).
    fn seq(&self) -> u64 {
        self.last.as_ref().map_or(0, |s| s.0)
    }
}

/// What the page asks the shell to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Go to an item's address (Show in World / Races).
    Go(String),
    /// The page's own mode changed: the window's address changes.
    Moved,
    /// Take theirs on value row (group, value): made by the shell in the editor session that writes the mod.
    TakeTheirs(usize, usize),
    /// Keep yours on value row (group, value).
    KeepYours(usize, usize),
}

/// The page's state in one window.
#[derive(Debug)]
pub struct Page {
    pub mode: Mode,
    pub show: Show,
    pub data: Option<std::result::Result<Data, String>>,
    maps: PathBuf,
    /// The focused value row (an index into [`Page::lines`]).
    pub focus: usize,
    /// The value rows picked for one Reset (Shift+↓, pad A).
    pub picked: BTreeSet<usize>,
    /// The last Reset's or undo's outcome.
    pub note: Option<String>,
    scroll: f32,
    /// The Inspector drawer is open (narrow windows).
    pub inspector_open: bool,
    /// What the last frame drew where.
    pub last: Drawn,
    /// The textures' thumbnails, loaded once.
    thumbs: Thumbs,
    /// The changes of the load order made here, oldest first, and those taken back (redo).
    orders: Vec<Order>,
    orders_undone: Vec<Order>,
    /// The city's section lists, for what an item touches (from the region World has loaded).
    vis: Option<std::sync::Arc<ob_formats::formats::visibility_data::Visibility>>,
}

/// Thumbnails by name (`<image hash>` for a painted image, `game:<texture id>` for the game's own): None when
/// the image could not be read.
#[derive(Default)]
struct Thumbs(HashMap<String, Option<egui::TextureHandle>>);

impl std::fmt::Debug for Thumbs {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Thumbs({})", self.0.len())
    }
}

/// The largest side of a thumbnail, in pixels.
const THUMB_PX: u32 = 96;

/// `rgba` (w × h) scaled down to at most [`THUMB_PX`] a side (nearest pixel).
fn thumb_image(w: u32, h: u32, rgba: &[u8]) -> Option<egui::ColorImage> {
    thumb_image_at(w, h, rgba, THUMB_PX)
}

/// `rgba` (w × h) scaled down to at most `max` pixels a side (nearest pixel): Looks' thumbnails, and the
/// Browser's texture pictures.
pub(super) fn thumb_image_at(w: u32, h: u32, rgba: &[u8], max: u32) -> Option<egui::ColorImage> {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return None;
    }
    let k = (w.max(h) as f32 / max as f32).max(1.0);
    let (tw, th) = (((w as f32 / k) as u32).max(1), ((h as f32 / k) as u32).max(1));
    let mut px = Vec::with_capacity((tw * th * 4) as usize);
    for y in 0..th {
        for x in 0..tw {
            let (sx, sy) = (((x as f32 + 0.5) * k) as u32, ((y as f32 + 0.5) * k) as u32);
            let i = ((sy.min(h - 1) * w + sx.min(w - 1)) * 4) as usize;
            px.extend_from_slice(&rgba[i..i + 4]);
        }
    }
    Some(egui::ColorImage::from_rgba_unmultiplied([tw as usize, th as usize], &px))
}

impl Thumbs {
    fn get(&self, name: &str) -> Option<egui::TextureId> {
        self.0.get(name).and_then(|t| t.as_ref()).map(|t| t.id())
    }

    /// A painted image's thumbnail, read from its mod's image store the first time.
    fn image(&mut self, ctx: &egui::Context, hash: &str, path: Option<&PathBuf>) -> Option<egui::TextureId> {
        if !self.0.contains_key(hash) {
            let img = path
                .and_then(|p| std::fs::read(p).ok())
                .and_then(|b| ob_studio::looks::decode_png(&b).ok())
                .and_then(|(w, h, px)| thumb_image(w, h, &px));
            let t = img.map(|i| ctx.load_texture(format!("chg-thumb-{hash}"), i, egui::TextureOptions::LINEAR));
            self.0.insert(hash.to_string(), t);
        }
        self.get(hash)
    }
}

impl Page {
    pub fn new(maps: PathBuf) -> Page {
        Page {
            mode: Mode::ThisMod,
            show: Show::Mine,
            data: None,
            maps,
            focus: 0,
            picked: BTreeSet::new(),
            note: None,
            scroll: 0.0,
            inspector_open: false,
            last: Drawn::default(),
            thumbs: Thumbs::default(),
            orders: vec![],
            orders_undone: vec![],
            vis: None,
        }
    }

    /// Read (again) the mod `folder`'s data.
    pub fn load(&mut self, folder: &str) {
        self.data = Some(load(&self.maps, folder).map_err(|e| format!("{e:#}")));
        let n = self.lines().len();
        self.focus = self.focus.min(n.saturating_sub(1));
        self.picked.retain(|i| *i < n);
    }

    /// Make sure the data is the open mod's.
    pub fn ensure(&mut self, folder: Option<&str>) {
        match folder {
            None => self.data = None,
            Some(f) => {
                if !matches!(&self.data, Some(Ok(d)) if d.folder == f) {
                    self.focus = 0;
                    self.picked.clear();
                    self.load(f);
                }
            }
        }
    }

    pub fn data(&self) -> Option<&Data> {
        self.data.as_ref().and_then(|d| d.as_ref().ok())
    }

    /// How many thumbnails the page holds (the tests).
    pub fn thumbs_loaded(&self) -> usize {
        self.thumbs.0.values().filter(|t| t.is_some()).count()
    }

    /// How many guides (the outline of a blank-painted texture's original) the page holds (the tests).
    pub fn guides_loaded(&self) -> usize {
        self.thumbs.0.iter().filter(|(k, t)| k.starts_with("guide:") && t.is_some()).count()
    }

    /// The city's section lists (kept once): the neighbours that draw an item's sections.
    pub fn feed_visibility(&mut self, v: &ob_formats::formats::visibility_data::Visibility) {
        if self.vis.is_none() && !v.lists.is_empty() {
            self.vis = Some(std::sync::Arc::new(v.clone()));
        }
    }

    /// What the item `r` touches (its regions and sections, the neighbours that draw them, "affects play").
    pub fn touches(&self, r: &Row) -> ob_studio::changes::touches::Touches {
        ob_studio::changes::touches::touches(r, self.vis.as_deref())
    }

    /// The game's own textures the rows name, as thumbnails, from the region World has loaded (each read once).
    pub fn feed_originals(&mut self, ctx: &egui::Context, game: &dyn ob_studio::looks::Textures) {
        let Some(d) = self.data() else { return };
        let keys: Vec<String> =
            d.textures.keys().filter(|k| !self.thumbs.0.contains_key(&format!("game:{k}"))).cloned().collect();
        for k in keys {
            let Ok(id) = k.parse::<ob_studio::looks::TextureId>() else { continue };
            // Not in this region: asked again when another region is loaded.
            let Some(o) = game.original(id) else { continue };
            let img = thumb_image(o.width, o.height, &o.rgba);
            // The guide for a texture painted from blank: the outline of this thumbnail's layout, only ever drawn.
            let guide = img.as_ref().and_then(|i| {
                let px: Vec<u8> = i.pixels.iter().flat_map(|c| c.to_srgba_unmultiplied()).collect();
                let g = ob_studio::looks::guide::outline(i.size[0] as u32, i.size[1] as u32, &px)?;
                Some(egui::ColorImage::from_rgba_unmultiplied(i.size, &g))
            });
            let t = img.map(|i| ctx.load_texture(format!("chg-thumb-game-{k}"), i, egui::TextureOptions::LINEAR));
            self.thumbs.0.insert(format!("game:{k}"), t);
            let g = guide.map(|i| ctx.load_texture(format!("chg-guide-{k}"), i, egui::TextureOptions::LINEAR));
            self.thumbs.0.insert(format!("guide:{k}"), g);
        }
    }

    /// The thumbnail of a texture row's value: the game's texture or a painted image.
    fn thumb(&mut self, ctx: &egui::Context, d: &Data, key: &str, v: Option<&toml::Value>) -> Option<egui::TextureId> {
        match v.and_then(|v| v.as_str())? {
            tex::GAME => self.thumbs.get(&format!("game:{key}")),
            h => self.thumbs.image(ctx, h, d.images.get(h)),
        }
    }

    /// The modes with content, in the tabs' order.
    pub fn modes(&self) -> Vec<Mode> {
        let mut v = vec![Mode::ThisMod];
        if let Some(d) = self.data() {
            if let Some(s) = d.steps.last() {
                v.push(match &self.mode {
                    Mode::Step(n) => Mode::Step(*n),
                    _ => Mode::Step(s.seq),
                });
            }
            if let Some((name, _)) = d.versions.last() {
                v.push(match &self.mode {
                    Mode::Version(n) => Mode::Version(n.clone()),
                    _ => Mode::Version(name.clone()),
                });
            }
            if !d.clashes.is_empty() {
                v.push(Mode::Clashes);
            }
        }
        v
    }

    /// The groups the current mode lists.
    pub fn rows(&self) -> Vec<Row> {
        let Some(d) = self.data() else { return vec![] };
        match &self.mode {
            Mode::ThisMod if self.show == Show::All => model::filter(&d.rows, self.show),
            Mode::ThisMod => model::filter(&d.rows, self.show).into_iter().map(race_as_one).collect(),
            Mode::Clashes => {
                let keys: BTreeSet<(&str, &str)> = d.clashes.iter().map(|c| (c.kind, c.key.as_str())).collect();
                let rows: Vec<Row> =
                    d.rows.iter().filter(|r| keys.contains(&(r.kind, r.key.as_str()))).cloned().collect();
                model::filter(&rows, Show::Mine)
            }
            Mode::Step(n) => d.steps.iter().find(|s| s.seq == *n).map(|s| s.rows.clone()).unwrap_or_default(),
            Mode::Version(v) => d.versions.iter().find(|(n, _)| n == v).map(|(_, r)| r.clone()).unwrap_or_default(),
        }
    }

    /// The value rows in order: (group, value).
    pub fn lines(&self) -> Vec<(usize, usize)> {
        self.rows().iter().enumerate().flat_map(|(g, r)| (0..r.values.len()).map(move |v| (g, v))).collect()
    }

    /// The actions a value row offers.
    pub fn actions(&self, r: &Row, v: &model::Value) -> Vec<Action> {
        let mut a = vec![];
        if self.mode != Mode::ThisMod && self.mode != Mode::Clashes {
            return a;
        }
        if r.added {
            if v.yours.is_some() {
                a.push(Action::Remove);
            }
        } else if v.yours.is_some() && !v.loses() {
            a.push(Action::Reset);
        }
        if v.loses() {
            if self.data().is_some_and(|d| d.in_game) {
                a.push(Action::TakeTheirs);
                a.push(Action::KeepYours);
            }
            // The Stack chip is where a value several mods change is shown in Clashes; the button stays for a value
            // the chip does not count.
            let chipped = self.data().is_some_and(|d| d.index.count(r.kind, &r.key, &v.field).is_some());
            if self.mode != Mode::Clashes && !chipped {
                a.push(Action::ShowInClashes);
            }
        }
        a
    }

    pub fn set_mode(&mut self, m: Mode) {
        if self.mode != m {
            self.mode = m;
            self.focus = 0;
            self.picked.clear();
            self.scroll = 0.0;
        }
    }

    /// ↑ / ↓ (pad D-pad); `extend` (Shift) picks the rows passed over.
    pub fn step_focus(&mut self, by: i32, extend: bool) {
        let n = self.lines().len();
        if n == 0 {
            return;
        }
        if extend {
            self.picked.insert(self.focus);
        }
        self.focus = (self.focus as i32 + by).clamp(0, n as i32 - 1) as usize;
        if extend {
            self.picked.insert(self.focus);
        }
    }

    /// Enter / pad A: pick the focused row or take it back out.
    pub fn toggle_pick(&mut self) {
        if !self.lines().is_empty() && !self.picked.remove(&self.focus) {
            self.picked.insert(self.focus);
        }
    }

    /// The rows Reset takes: the picked ones, else the focused one; (kind, key, field) of those with a Reset or
    /// Remove.
    pub fn reset_picks(&self) -> Vec<(String, String, String)> {
        let rows = self.rows();
        let lines = self.lines();
        let which: Vec<usize> =
            if self.picked.is_empty() { vec![self.focus] } else { self.picked.iter().copied().collect() };
        which
            .into_iter()
            .filter_map(|i| lines.get(i))
            .filter_map(|(g, v)| {
                let (r, val) = (&rows[*g], &rows[*g].values[*v]);
                let a = self.actions(r, val);
                (a.contains(&Action::Reset) || a.contains(&Action::Remove))
                    .then(|| (r.kind.to_string(), r.key.clone(), val.field.clone()))
            })
            .collect()
    }

    /// Reset the picked (or focused) rows as one step.
    pub fn reset(&mut self) {
        self.reset_with(None);
    }

    /// [`reset`](Self::reset), made in `session` when it is the one that writes the mod (the editor hosted in
    /// this window).
    pub fn reset_with(&mut self, session: Option<&mut MapSession>) {
        let picks = self.reset_picks();
        self.reset_picks_with(session, picks, None);
    }

    /// "Return to original" for one object (group `g`): every value of it that is yours goes back in one step,
    /// so a moved prop is where it was and an added one is gone.
    pub fn reset_object(&mut self, g: usize, session: Option<&mut MapSession>) {
        let rows = self.rows();
        let Some(r) = rows.get(g) else { return };
        let picks: Vec<(String, String, String)> = r
            .values
            .iter()
            .filter(|v| {
                let a = self.actions(r, v);
                a.contains(&Action::Reset) || a.contains(&Action::Remove)
            })
            .map(|v| (r.kind.to_string(), r.key.clone(), v.field.clone()))
            .collect();
        let label = self.data().map(|d| format!("Returned {} to the original", item_words(d, full(d, r)).0));
        self.reset_picks_with(session, picks, label);
    }

    /// The Reset of `picks` as one step named `label` (else named from the picks).
    fn reset_picks_with(
        &mut self,
        session: Option<&mut MapSession>,
        picks: Vec<(String, String, String)>,
        label: Option<String>,
    ) {
        let Some(d) = self.data() else { return };
        let folder = d.folder.clone();
        if picks.is_empty() {
            self.note = Some(words::t(words::NOTHING_TO_RESET_HERE_PICK_A).into());
            return;
        }
        let rows = self.rows();
        let label = if let Some(l) = label {
            l
        } else if picks.len() == 1 {
            let r = rows.iter().find(|r| r.key == picks[0].1).cloned();
            let item =
                r.map_or(picks[0].1.clone(), |r| self.data().map_or(r.key.clone(), |d| item_words(d, full(d, &r)).0));
            format!("Reset {} of {item}", field_name(&picks[0].2))
        } else {
            format!("Reset {} values", picks.len())
        };
        let done = match writer(session, &folder) {
            Some(s) => reset_in(s, &self.maps, &folder, &picks, &label),
            None => reset(&self.maps, &folder, &picks, &label),
        };
        self.note = Some(match done {
            Ok(l) => {
                format!("{l} · Ctrl+Z takes it back")
            }
            Err(e) => format!("{e:#}"),
        });
        self.picked.clear();
        self.load(&folder);
    }

    /// "Take theirs" for the item of value row `(g, v)`: the mod that wins it gets it whole, this mod's edit of it
    /// is taken out in one step.
    pub fn take_theirs(&mut self, g: usize, v: usize, session: Option<&mut MapSession>) {
        let rows = self.rows();
        let Some(r) = rows.get(g) else { return };
        let Some(val) = r.values.get(v) else { return };
        if !val.loses() || !self.data().is_some_and(|d| d.in_game) {
            return;
        }
        let who = self.data().map_or(String::new(), |d| who_text(&val.from, &d.stack));
        let item = self.data().map_or(r.key.clone(), |d| item_words(d, full(d, r)).0);
        let picks = vec![(r.kind.to_string(), r.key.clone(), "*".to_string())];
        self.reset_picks_with(session, picks, Some(format!("Took {item} from {who}")));
    }

    /// "Keep yours" for value row `(g, v)`: this mod goes just above the mod that wins the value in the load order,
    /// so its values win. One undoable change of `enabled.txt`.
    pub fn keep_yours(&mut self, g: usize, v: usize) {
        let rows = self.rows();
        let Some(val) = rows.get(g).and_then(|r| r.values.get(v)) else { return };
        let (From::Other(other), Some(d)) = (&val.from, self.data()) else { return };
        let (folder, other) = (d.folder.clone(), other.clone());
        let name = who_text(&val.from, &d.stack);
        let mine = d.name.clone();
        let before = std::fs::read(self.maps.join("enabled.txt")).ok();
        let mut order = store::enabled(&self.maps);
        let (Some(i), Some(j)) = (order.iter().position(|f| *f == folder), order.iter().position(|f| *f == other))
        else {
            return;
        };
        if i > j {
            return;
        }
        let me = order.remove(i);
        order.insert(j, me);
        let label = format!("{mine} now loads after {name}");
        self.note = Some(match store::set_order(&self.maps, &order) {
            Ok(()) => {
                let after = std::fs::read(self.maps.join("enabled.txt")).ok();
                let seq = self.data().and_then(|d| d.steps.last()).map_or(0, |s| s.seq);
                self.orders.push(Order { folder: folder.clone(), seq, before, after, label: label.clone() });
                self.orders_undone.clear();
                format!("{label} · Ctrl+Z takes it back")
            }
            Err(e) => format!("{e:#}"),
        });
        self.load(&folder);
    }

    /// Put `enabled.txt` back to `text` (None: no file).
    fn write_order(&self, text: Option<&[u8]>) -> std::io::Result<()> {
        let path = self.maps.join("enabled.txt");
        match text {
            Some(t) => std::fs::write(path, t),
            None => match std::fs::remove_file(path) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(e),
                _ => Ok(()),
            },
        }
    }

    /// A cell of the Data page written as one undo step: in `session` when it is the one that writes the mod, else
    /// (a race; a prop needs World's loaded city) in the mod's own history. The step's name.
    pub fn edit_cell(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        kind: &str,
        key: &str,
        field: &str,
        text: &str,
    ) -> std::result::Result<String, String> {
        self.write_cells(session, folder, kind, |s| ob_studio::data::edit(s, folder, kind, key, field, text))
    }

    /// Several cells written as one undo step named `label`, all or none (the Data grid's fill, paste and import).
    pub fn edit_cells(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        kind: &str,
        edits: &[ob_studio::data::CellEdit],
        label: &str,
    ) -> std::result::Result<String, String> {
        self.write_cells(session, folder, kind, |s| ob_studio::data::edit_cells(s, folder, kind, edits, label))
    }

    /// Record cells of `kind` written as one step of the mod's history (the overlay file `records/<kind>.toml`), all
    /// or none: in the history the editor session writes through when it has the mod, else in the mod's own.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_records(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        kind: &str,
        originals: &[Vec<u8>],
        edits: &[ob_studio::data::CellEdit],
        label: &str,
    ) -> std::result::Result<String, String> {
        self.write_records(session, folder, kind, originals, edits, label, false)
    }

    /// The dyno's edits: [`edit_records`](Self::edit_records), each value also held to the range the game's own
    /// records use unless the mod opted in to going beyond it.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_dyno(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        originals: &[Vec<u8>],
        edits: &[ob_studio::data::CellEdit],
        label: &str,
    ) -> std::result::Result<String, String> {
        self.write_records(session, folder, ob_studio::records::CAR, originals, edits, label, true)
    }

    /// The mod's opt-in to values beyond the original's limits, turned on or off as one step.
    pub fn set_beyond_limits(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        on: bool,
    ) -> std::result::Result<String, String> {
        let label = crate::studio::words::t(if on { crate::studio::words::DYNO_STEP_ON } else { crate::studio::words::DYNO_STEP_OFF });
        let kind = ob_studio::records::CAR;
        let apply = |h: &mut History| -> std::result::Result<String, String> {
            let file_name = ob_studio::records::file_of(kind);
            let mine = ob_studio::records::read(kind, h.doc(file_name).unwrap_or_default())?;
            let file = ob_studio::dyno::set_beyond(&mine, on);
            Self::commit_records(h, file_name, &file, label)
        };
        if let Some(h) = writer(session, folder).and_then(|s| s.history.as_mut()) {
            return apply(h);
        }
        let mut h = open_write(&self.maps, folder).map_err(|e| format!("{e:#}"))?;
        apply(&mut h)
    }

    /// Strings written as one step of the mod's history (`text/<language>/strings.toml`), all or none.
    #[allow(clippy::too_many_arguments)]
    pub fn edit_strings(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        language: &str,
        originals: &[ob_studio::strings::Original],
        edits: &[ob_studio::data::CellEdit],
        label: &str,
    ) -> std::result::Result<String, String> {
        let sets = [(language.to_string(), originals.to_vec(), edits.to_vec())];
        self.edit_strings_in(session, folder, &sets, label)
    }

    /// Strings of several languages (each: its name, the game's strings of it, the edits) as one step, all or none.
    pub fn edit_strings_in(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        sets: &[(String, Vec<ob_studio::strings::Original>, Vec<ob_studio::data::CellEdit>)],
        label: &str,
    ) -> std::result::Result<String, String> {
        let apply = |h: &mut History| -> std::result::Result<String, String> {
            let mut docs = BTreeMap::new();
            for (language, originals, edits) in sets {
                let file_name = ob_studio::strings::file_of(language);
                let mine = ob_studio::strings::read(h.doc(&file_name).unwrap_or_default())?;
                let table = ob_studio::strings::plan(&mine, originals, edits)
                    .map_err(|r| format!("{language}: {}", ob_studio::data::refusals_sentence(&r)))?;
                docs.insert(file_name, Some(ob_studio::strings::write(&table)));
            }
            Self::commit_docs_step(h, &docs, label)
        };
        self.with_history(session, folder, apply)
    }

    /// Documents of the mod written as one step of its history (a document of `None` is taken away).
    pub fn edit_docs(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        docs: &BTreeMap<String, Option<String>>,
        label: &str,
    ) -> std::result::Result<String, String> {
        self.with_history(session, folder, |h| Self::commit_docs_step(h, docs, label))
    }

    /// A language the mod adds (its manifest, as `strings addlanguage` writes it) as one step.
    pub fn add_language(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        added: &ob_studio::strings::NewLanguage,
        label: &str,
    ) -> std::result::Result<String, String> {
        // The history knows a language's documents when its folder has them (the command line does the same).
        std::fs::create_dir_all(self.maps.join(folder).join("text").join(&added.key)).map_err(|e| e.to_string())?;
        let docs = BTreeMap::from([(added.file.clone(), Some(added.text.clone()))]);
        self.with_history(session, folder, |h| Self::commit_docs_step(h, &docs, label))
    }

    fn with_history(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        apply: impl FnOnce(&mut History) -> std::result::Result<String, String>,
    ) -> std::result::Result<String, String> {
        if let Some(h) = writer(session, folder).and_then(|s| s.history.as_mut()) {
            return apply(h);
        }
        let mut h = open_write(&self.maps, folder).map_err(|e| format!("{e:#}"))?;
        apply(&mut h)
    }

    fn commit_docs_step(
        h: &mut History,
        docs: &BTreeMap<String, Option<String>>,
        label: &str,
    ) -> std::result::Result<String, String> {
        // A session's history opened before this language existed: it keeps its documents too.
        docs.keys().for_each(|d| h.add_doc(d));
        match h.transact(history::STUDIO, label, None, docs, None) {
            Ok(Outcome::Made(_) | Outcome::Unchanged) => {}
            Ok(Outcome::Refused(why)) => return Err(why),
            Ok(o) => return Err(format!("{o:?}")),
            Err(e) => return Err(e.to_string()),
        }
        h.save().map_err(|e| e.to_string())?;
        Ok(label.to_string())
    }

    fn commit_records(
        h: &mut History,
        file_name: &str,
        file: &ob_asset_format::records::File,
        label: &str,
    ) -> std::result::Result<String, String> {
        let docs = BTreeMap::from([(file_name.to_string(), Some(ob_studio::records::write(file)))]);
        match h.transact(history::STUDIO, label, None, &docs, None) {
            Ok(Outcome::Made(_) | Outcome::Unchanged) => {}
            Ok(Outcome::Refused(why)) => return Err(why),
            Ok(o) => return Err(format!("{o:?}")),
            Err(e) => return Err(e.to_string()),
        }
        h.save().map_err(|e| e.to_string())?;
        Ok(label.to_string())
    }

    #[allow(clippy::too_many_arguments)]
    fn write_records(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        kind: &str,
        originals: &[Vec<u8>],
        edits: &[ob_studio::data::CellEdit],
        label: &str,
        limited: bool,
    ) -> std::result::Result<String, String> {
        let apply = |h: &mut History| -> std::result::Result<String, String> {
            let file_name = ob_studio::records::file_of(kind);
            let mine = ob_studio::records::read(kind, h.doc(file_name).unwrap_or_default())?;
            if limited {
                ob_studio::dyno::within(&mine, originals, edits).map_err(|r| ob_studio::data::refusals_sentence(&r))?;
            }
            let file = ob_studio::records::plan(&mine, originals, edits)
                .map_err(|r| ob_studio::data::refusals_sentence(&r))?;
            Self::commit_records(h, file_name, &file, label)
        };
        if let Some(h) = writer(session, folder).and_then(|s| s.history.as_mut()) {
            return apply(h);
        }
        let mut h = open_write(&self.maps, folder).map_err(|e| format!("{e:#}"))?;
        apply(&mut h)
    }

    /// `f` run in the session that writes the mod, or (races only) in the mod's history.
    fn write_cells(
        &mut self,
        session: Option<&mut MapSession>,
        folder: &str,
        kind: &str,
        f: impl FnOnce(&mut MapSession) -> std::result::Result<ob_map::tools::map::ops::Change, String>,
    ) -> std::result::Result<String, String> {
        if let Some(s) = writer(session, folder) {
            return f(s).map(|c| c.label);
        }
        if kind != map::RACE {
            return Err("props are edited with World open: open World first".into());
        }
        let h = open_write(&self.maps, folder).map_err(|e| format!("{e:#}"))?;
        let m = MapMod::parse(h.doc(store::FILE).unwrap_or_default()).map_err(|e| e.to_string())?;
        let mut s = MapSession::new("L4RA", folder, m, ob_assets::world::World::default());
        s.keep_in(h);
        let done = f(&mut s).map(|c| c.label);
        if let Some(h) = s.history.as_mut() {
            h.save().map_err(|e| e.to_string())?;
        }
        done
    }

    /// Ctrl+Z / Ctrl+Y on the page.
    pub fn undo(&mut self, redo: bool) {
        self.undo_with(redo, None);
    }

    /// [`undo`](Self::undo), made in `session` when it is the one that writes the mod.
    pub fn undo_with(&mut self, redo: bool, session: Option<&mut MapSession>) {
        let Some(folder) = self.data().map(|d| d.folder.clone()) else { return };
        self.note = Some(match self.step_back(&folder, redo, session) {
            Ok(l) | Err(l) => l,
        });
        self.load(&folder);
    }

    /// The change of the load order Ctrl+Z (`redo`: Ctrl+Y) takes next on `folder`, when it is newer than every
    /// step the mod's history would take back.
    fn next_order(&self, folder: &str, redo: bool, ends: &Ends) -> Option<&Order> {
        if redo {
            // A step made since the change was taken back ends its redo; a step to make again came before it.
            let o = self.orders_undone.last().filter(|o| o.folder == folder && ends.seq() == o.seq)?;
            ends.next.as_ref().is_none_or(|(n, _)| *n > o.seq).then_some(o)
        } else {
            self.orders.last().filter(|o| o.folder == folder && ends.seq() <= o.seq)
        }
    }

    /// The name of what Ctrl+Z (`redo`: Ctrl+Y) takes next on `folder`, whose history ends at `ends`.
    pub fn next_words(&self, folder: &str, redo: bool, ends: &Ends) -> Option<String> {
        if let Some(o) = self.next_order(folder, redo, ends) {
            return Some(o.label.clone());
        }
        let end = if redo { &ends.next } else { &ends.last };
        end.as_ref().map(|(_, l)| l.clone())
    }

    /// Take back (`redo`: make again) the last thing done to `folder`, from any page: a step of its history, made
    /// in `session` when that one writes the mod, or a change of the load order. What it says; Err when nothing
    /// was done. The pages' data are the caller's to read again.
    pub fn step_back(
        &mut self,
        folder: &str,
        redo: bool,
        session: Option<&mut MapSession>,
    ) -> std::result::Result<String, String> {
        let mut session = writer(session, folder);
        let ends = match session.as_deref().and_then(|s| s.history.as_ref()) {
            Some(h) => Ends::of(h),
            None => read_ends(&self.maps, folder).map_err(|e| format!("{e:#}"))?,
        };
        let word = if redo { words::t(words::REDONE) } else { words::t(words::UNDONE) };
        if let Some(o) = self.next_order(folder, redo, &ends).cloned() {
            let (from, to) = if redo { (&o.before, &o.after) } else { (&o.after, &o.before) };
            let list = if redo { &mut self.orders_undone } else { &mut self.orders };
            if std::fs::read(self.maps.join("enabled.txt")).ok() != *from {
                // The launcher changed the list since: putting the old text back would take that away too.
                list.pop();
                return Err(words::t(words::ORDER_CHANGED_SINCE).into());
            }
            self.write_order(to.as_deref()).map_err(|e| e.to_string())?;
            let (list, other) = if redo {
                (&mut self.orders_undone, &mut self.orders)
            } else {
                (&mut self.orders, &mut self.orders_undone)
            };
            list.pop();
            let line = format!("{word}: {}", o.label);
            other.push(o);
            return Ok(line);
        }
        let done = match session.as_mut() {
            Some(s) => {
                let looks = s.history.as_ref().and_then(|h| h.doc(ob_studio::looks::FILE).map(str::to_string));
                let models = s.history.as_ref().and_then(|h| h.doc(ob_studio::browser::model_loop::FILE).map(str::to_string));
                let r = if redo { s.redo() } else { s.undo() };
                if let Some(h) = s.history.as_mut() {
                    // The pages read the mod's files: written now, not at the next quiet point.
                    if r.is_some()
                        && let Err(e) = h.save()
                    {
                        log::warn!("undo: not written yet: {e}");
                    }
                    let (dir, edir) = (self.maps.join(folder), store::editor_dir(&self.maps, folder));
                    if let Err(e) = ob_studio::browser::model_loop::follow(&dir, &edir, models.as_deref(), h.doc(ob_studio::browser::model_loop::FILE)) {
                        log::warn!("undo: models not written: {e}");
                    }
                    if let Err(e) =
                        ob_studio::looks::work::follow(&dir, &edir, looks.as_deref(), h.doc(ob_studio::looks::FILE))
                    {
                        log::warn!("undo: textures not written: {e}");
                    }
                }
                match s.note.take() {
                    Some(n) if r.is_none() => Err(anyhow::anyhow!(n)),
                    _ => Ok(r),
                }
            }
            None => undo(&self.maps, folder, redo),
        };
        match done {
            Ok(Some(l)) => Ok(format!("{word}: {}", history::plain(&l))),
            Ok(None) => Err(words::t(words::NOTHING_TO_TAKE_BACK).into()),
            Err(e) => Err(format!("{e:#}")),
        }
    }

    /// The focused value row's group and value, when it loses to another mod (what Take theirs and Keep yours act on).
    pub fn focused_loser(&self) -> Option<(usize, usize)> {
        let (g, v) = *self.lines().get(self.focus)?;
        let rows = self.rows();
        let val = rows.get(g)?.values.get(v)?;
        (self.actions(&rows[g], val).contains(&Action::TakeTheirs)).then_some((g, v))
    }

    /// The focused item's address (Show in World / Races; a texture's: the step that last painted it).
    pub fn focused_address(&self) -> Option<String> {
        let rows = self.rows();
        let (g, v) = *self.lines().get(self.focus)?;
        jump(self.data()?, &rows[g], Some(&rows[g].values[v].field))
    }

    /// The focused row's item: (kind, key).
    pub fn focused_item(&self) -> Option<(String, String)> {
        let rows = self.rows();
        let (g, _) = *self.lines().get(self.focus)?;
        Some((rows[g].kind.to_string(), rows[g].key.clone()))
    }

    /// What the focused row shows in the 3D view: a moved, added or hidden prop's original beside it, a race's
    /// route against the original's, another mod's version where it wins ([`super::preview`]). None for a row that
    /// changes nothing against the original, and for a texture.
    pub fn focused_preview(&self) -> Option<super::preview::Preview> {
        let rows = self.rows();
        let (g, _) = *self.lines().get(self.focus)?;
        let row = &rows[g];
        let whole = if matches!(self.mode, Mode::ThisMod | Mode::Clashes) { full(self.data()?, row) } else { row };
        super::preview::of_row(whole)
    }

    /// The focused row's Show action: its word ("Show in World", "Show in Races", "Show in History") and where it
    /// leads. None: the row has nowhere to go (a texture no kept step painted).
    pub fn focused_jump(&self) -> Option<(&'static str, String)> {
        let rows = self.rows();
        let (g, _) = *self.lines().get(self.focus)?;
        let a = self.focused_address()?;
        Some((jump_word(&rows[g]), a))
    }

    /// Show the rows of one value that several mods change: the Clashes mode, the value's row focused (the item's
    /// first value row when it has no row of its own); false when the item is not on the page.
    pub fn focus_value(&mut self, kind: &str, key: &str, field: &str) -> bool {
        self.show = Show::Mine;
        self.set_mode(Mode::Clashes);
        let rows = self.rows();
        let at = self.lines().iter().position(|(g, v)| {
            rows[*g].kind == kind && rows[*g].key == key && rows[*g].values[*v].field == field
        });
        match at {
            Some(i) => {
                self.focus = i;
                self.picked.clear();
                true
            }
            None => self.focus_item(kind, key),
        }
    }

    /// The focused value row's stack: (kind, key, field, mods), when several mods change it.
    pub fn focused_stack(&self) -> Option<(String, String, String, usize)> {
        let rows = self.rows();
        let (g, v) = *self.lines().get(self.focus)?;
        let (r, val) = (&rows[g], &rows[g].values[v]);
        let n = self.data()?.index.count(r.kind, &r.key, &val.field)?;
        Some((r.kind.to_string(), r.key.clone(), val.field.clone(), n))
    }

    /// Focus the first value row of item `key` (an item address that leads to Changes); false when it has none.
    pub fn focus_item(&mut self, kind: &str, key: &str) -> bool {
        self.set_mode(Mode::ThisMod);
        self.show = Show::Mine;
        let rows = self.rows();
        match self.lines().iter().position(|(g, _)| rows[*g].kind == kind && rows[*g].key == key) {
            Some(i) => {
                self.focus = i;
                true
            }
            None => false,
        }
    }
}

/// The item with every value (a row shown as one keeps its name there).
fn full<'a>(d: &'a Data, r: &'a Row) -> &'a Row {
    d.rows.iter().find(|x| x.kind == r.kind && x.key == r.key).unwrap_or(r)
}

/// A race of the mod's own as one row ("Sprint · 3 checkpoints · base track 4001"): it is all yours, so its
/// values one by one say nothing more until "All values".
fn race_as_one(r: Row) -> Row {
    if r.kind != map::RACE || !r.added || r.loses() {
        return r;
    }
    let get = |f: &str| r.values.iter().find(|v| v.field == f).and_then(|v| v.yours.clone().or(v.game.clone()));
    let mut parts = vec![];
    if let Some(toml::Value::String(k)) = get("type") {
        let mut c = k.chars();
        parts.push(c.next().map_or(String::new(), |f| f.to_uppercase().chain(c).collect()));
    }
    if let Some(toml::Value::Integer(n)) = get("laps")
        && n > 1
    {
        parts.push(format!("{n} laps"));
    }
    if let Some(toml::Value::Array(a)) = get("checkpoints") {
        parts.push(home_plural(a.len(), "checkpoint", "checkpoints"));
    }
    if let Some(toml::Value::Array(a)) = get("ai_line") {
        parts.push(format!("AI line of {}", home_plural(a.len(), "point", "points")));
    }
    if let Some(toml::Value::Integer(n)) = get("track") {
        parts.push(format!("base track {n}"));
    }
    let summary = toml::Value::String(parts.join(" · "));
    let v = model::Value {
        field: "race".into(),
        from: From::Yours,
        game: Some(summary.clone()),
        yours: Some(summary),
        original: None,
    };
    Row { values: vec![v], ..r }
}

/// The last step of the mod's history that changed an item.
pub fn last_step<'a>(d: &'a Data, r: &Row) -> Option<&'a StepInfo> {
    d.steps.iter().rev().find(|s| s.items.contains(&(r.kind.to_string(), r.key.clone())))
}

/// Where a row's Show button leads: a prop or a race to its place in World or Races; a texture (Studio has no
/// texture view yet) to the step that last painted it. None: nowhere to go.
pub fn jump(d: &Data, r: &Row, field: Option<&str>) -> Option<String> {
    if r.kind == tex::TEXTURE {
        return last_step(d, r).map(|s| format!("ob://{}/@changes?step={}", d.folder, s.seq));
    }
    if r.kind == ob_studio::cars::KIND {
        return Some(format!("ob://{}/@cars", d.folder));
    }
    if world::is(r.kind) {
        return Some(format!("ob://{}/@data?kind={}&row={}", d.folder, r.kind, r.key));
    }
    Some(item_address(&d.folder, r, field))
}

/// The Show button's word for a row.
pub fn jump_word(r: &Row) -> &'static str {
    match r.kind {
        map::RACE => words::t(words::SHOW_IN_RACES),
        tex::TEXTURE => words::t(words::SHOW_IN_HISTORY),
        ob_studio::cars::KIND => words::t(words::SHOW_IN_CARS),
        k if world::is(k) => words::t(words::SHOW_IN_DATA),
        _ => super::words::t(words::SHOW_IN_WORLD),
    }
}

/// An item's address (`ob://<mod>/placement/<key>#<field>`); a field that is not a plain name is left out.
pub fn item_address(folder: &str, r: &Row, field: Option<&str>) -> String {
    let mut a = format!("ob://{folder}/{}/{}", r.kind, r.key);
    if let Some(f) = field.filter(|f| f.bytes().all(|c| c.is_ascii_lowercase() || c == b'_')) {
        a.push('#');
        a.push_str(f);
    }
    a
}

// ---- drawing ---------------------------------------------------------------------------------------------------

const GROUP_H: f32 = 32.0;
const ROW_H: f32 = 30.0;
const NOTE_H: f32 = 22.0;
/// The Inspector beside the list from this page width; a strip with a drawer below it.
const INSPECTOR_FROM_W: f32 = 1100.0;
const INSPECTOR_W: f32 = 300.0;

pub(super) fn small_button(text: &str, on: bool) -> egui::Button<'static> {
    let t = tokens();
    let b = egui::Button::new(RichText::new(text.to_string()).font(font(LABEL, 14.0)).color(if on {
        rgb(t.lime)
    } else {
        rgb(t.ink)
    }))
    .stroke(Stroke::new(1.0, rgb(t.outline)))
    .corner_radius(CornerRadius::same(4))
    .wrap_mode(egui::TextWrapMode::Extend)
    .min_size(vec2(0.0, 22.0));
    if on { b.fill(theme::over(t.pressed, t.slab.over(t.page))) } else { b.fill(Color32::TRANSPARENT) }
}

/// A texture's thumbnail in `r`, framed; without one (the game's texture while no region is loaded, an image not
/// found), the value's source mark in the frame.
fn draw_thumb(p: &Painter, r: Rect, t: Option<egui::TextureId>, src: Source) {
    let tk = tokens();
    p.rect_filled(r, 3.0, draw::page_fill());
    match t {
        Some(id) => {
            p.image(id, r.shrink(1.0), Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)), Color32::WHITE);
        }
        None => draw::source_mark(p, r.center(), (r.height() * 0.3).min(10.0), src),
    }
    p.rect_stroke(r, 3.0, Stroke::new(1.0, rgb(tk.outline)), StrokeKind::Inside);
}

fn who_text(f: &From, stack: &[(String, String)]) -> String {
    match f {
        From::Original => "original".into(),
        From::Yours => "yours".into(),
        From::Other(p) => stack.iter().find(|(id, _)| id == p).map_or(p.clone(), |(_, n)| n.clone()),
    }
}

fn who_color(f: &From) -> Color32 {
    let t = tokens();
    match f {
        From::Original => rgb(t.dim),
        From::Yours => rgb(t.lime),
        From::Other(_) => rgb(t.streak),
    }
}

/// What the page drew where (for the tests' clip check): the list's rows and the Inspector.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub inspector: Option<Rect>,
    pub focus: Option<Rect>,
}

impl Page {
    /// Draw the page into the slab's `inner` rect; returns what the shell must do and what was drawn where.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> (Option<Ask>, Drawn) {
        let (ask, drawn) = self.draw_page(ui, inner, focused, time);
        self.last = drawn.clone();
        (ask, drawn)
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, time: f32) -> (Option<Ask>, Drawn) {
        let _ = time;
        let t = tokens();
        let p = ui.painter().clone();
        let mut ask = None;
        let mut drawn = Drawn::default();
        let wide = inner.width() >= INSPECTOR_FROM_W;
        let (list, insp) = if wide {
            let l = Rect::from_min_max(inner.min, pos2(inner.right() - INSPECTOR_W - 20.0, inner.bottom()));
            (l, Some(Rect::from_min_max(pos2(l.right() + 20.0, inner.top()), inner.max)))
        } else {
            (Rect::from_min_max(inner.min, pos2(inner.right() - 34.0, inner.bottom())), None)
        };

        // The title line: back crumb, title, the modes with content.
        let y0 = list.top();
        p.text(pos2(list.left(), y0 + 14.0), Align2::LEFT_CENTER, words::t(words::WORLD), draw::label_font(16.0), rgb(t.dim));
        let after_back = list.left() + 84.0;
        let kx = draw::glyph(&p, ob_look::legends::Glyph::Key(words::t(words::ESC)), after_back, y0 + 14.0);
        let title_x = after_back + kx + 16.0;
        let tg = p.layout_no_wrap(words::t(words::CHANGES).into(), font(TITLE, 24.0), rgb(t.lime));
        let tw = tg.size().x;
        p.galley(pos2(title_x, y0 + 14.0 - tg.size().y / 2.0), tg, rgb(t.lime));
        if super::draw::named(ui
            .interact(
                Rect::from_min_size(pos2(list.left(), y0), vec2(80.0, 28.0)),
                egui::Id::unique("chg-back"),
                egui::Sense::click(),
            ), words::BACK)
            .clicked()
        {
            ask = Some(Ask::Go("back".into()));
        }
        let mut x = title_x + tw + 18.0;
        let clash_n = self.data().map_or(0, |d| d.clashes.len());
        for m in self.modes() {
            let label = if m == Mode::Clashes { format!("Clashes {clash_n}") } else { m.name().to_string() };
            let g = p.layout_no_wrap(label.clone(), draw::label_font(16.0), rgb(t.ink));
            let r = Rect::from_min_size(pos2(x, y0), vec2(g.size().x + 20.0, 28.0));
            if r.right() > list.right() {
                break;
            }
            let cur = std::mem::discriminant(&m) == std::mem::discriminant(&self.mode);
            if cur {
                p.rect_filled(r, 4.0, if focused { rgb(t.lime) } else { theme::over(t.pressed, t.slab.over(t.page)) });
            }
            let col = if cur && focused {
                rgb(t.on_play)
            } else if cur {
                rgb(t.lime)
            } else {
                rgb(t.ink)
            };
            p.text(r.center(), Align2::CENTER_CENTER, label, draw::label_font(16.0), col);
            if super::draw::named(ui.interact(r, egui::Id::unique(("chg-mode", m.name())), egui::Sense::click()), m.name()).clicked() {
                self.set_mode(m);
                ask = Some(Ask::Moved);
            }
            x = r.right() + 6.0;
        }

        let Some(d) = self.data().cloned() else {
            let line = match &self.data {
                Some(Err(e)) => e.clone(),
                _ => words::t(words::NO_MOD_OPEN_OPEN_ONE_ON_2).into(),
            };
            p.text(pos2(list.left(), y0 + 60.0), Align2::LEFT_TOP, line, font("body", 15.0), rgb(t.dim));
            return (ask, drawn);
        };

        // The header line: what is compared and what the buttons do.
        let head = Rect::from_min_size(pos2(list.left(), y0 + 38.0), vec2(list.width(), 30.0));
        p.rect_filled(head, 6.0, theme::over(t.panel, t.slab.over(t.page)));
        draw::lamp(&p, pos2(head.left() + 16.0, head.center().y), 10.0, ob_look::lamp::Mark::Info, 0.0);
        let compared = match &self.mode {
            Mode::ThisMod | Mode::Clashes => format!("Comparing your game without {} → with it", d.name),
            Mode::Step(n) => {
                let s = d.steps.iter().find(|s| s.seq == *n);
                format!("Comparing before step {n} → after it · {}", s.map_or("", |s| s.label.as_str()))
            }
            Mode::Version(v) => format!("Comparing version {v} → now"),
        };
        let what = match &self.mode {
            Mode::ThisMod | Mode::Clashes => " · Reset puts one value back to the original; nothing else changes.",
            _ => " · Reset is on This mod.",
        };
        let mut clip = p.clone();
        clip.set_clip_rect(head.shrink(2.0));
        let g = clip.layout_no_wrap(compared, font(SEMI, 14.0), rgb(t.ink));
        let cw = g.size().x;
        clip.galley(pos2(head.left() + 30.0, head.center().y - g.size().y / 2.0), g, rgb(t.ink));
        clip.text(
            pos2(head.left() + 30.0 + cw, head.center().y),
            Align2::LEFT_CENTER,
            what,
            font("body", 14.0),
            rgb(t.dim),
        );

        // The filter line (This mod only).
        let mut top = head.bottom() + 8.0;
        let rows = self.rows();
        if self.mode == Mode::ThisMod {
            let fl = Rect::from_min_size(pos2(list.left(), top), vec2(list.width(), 26.0));
            p.text(pos2(fl.left(), fl.center().y), Align2::LEFT_CENTER, words::t(words::SHOW), font("body", 14.0), rgb(t.dim));
            let mut bx = fl.left() + 44.0;
            for (s, word) in [
                (Show::Mine, words::t(words::EVERYTHING_THIS_MOD_CHANGES)),
                (Show::Losing, words::t(words::ONLY_WHAT_LOSES)),
                (Show::Edited, words::t(words::ONLY_EDITED)),
                (Show::All, words::t(words::ALL_VALUES)),
            ] {
                let g = p.layout_no_wrap(word.into(), font(LABEL, 14.0), rgb(t.ink));
                let r = Rect::from_min_size(pos2(bx, fl.top() + 1.0), vec2(g.size().x + 28.0, 24.0));
                if ui.put(r, small_button(word, self.show == s)).clicked() {
                    self.show = s;
                    self.focus = 0;
                    self.picked.clear();
                }
                bx = r.right() + 6.0;
            }
            let n_values: usize = rows.iter().map(|r| r.values.len()).sum();
            let count = format!(
                "{} in {} · in your game: {} · {}",
                home_plural(n_values, "value", "values"),
                home_plural(rows.len(), "item", "items"),
                if d.in_game { "on" } else { "off" },
                home_plural(d.stack.len(), "mod", "mods"),
            );
            let g = p.layout_no_wrap(count, font("body", 13.0), rgb(t.dim));
            if fl.right() - g.size().x > bx + 8.0 {
                p.galley(pos2(fl.right() - g.size().x, fl.center().y - g.size().y / 2.0), g, rgb(t.dim));
            }
            top = fl.bottom() + 8.0;
        }
        if let Some(n) = &self.note {
            p.text(pos2(list.left(), top + 8.0), Align2::LEFT_CENTER, n, font("body", 13.0), rgb(t.lime));
            top += 20.0;
        }

        // The groups and their value rows, scrolled so the focused row is in view.
        let body = Rect::from_min_max(pos2(list.left() - 4.0, top), pos2(list.right() + 4.0, list.bottom()));
        let lines = self.lines();
        let mut heights = vec![];
        for (gi, r) in rows.iter().enumerate() {
            heights.push((gi, None, GROUP_H));
            for (vi, v) in r.values.iter().enumerate() {
                heights.push((gi, Some(vi), ROW_H + if v.loses() { NOTE_H } else { 0.0 }));
            }
            heights.push((gi, None, 8.0));
        }
        let clash_rows = if matches!(self.mode, Mode::ThisMod | Mode::Clashes) { d.clashes.len() } else { 0 };
        let clash_h = if clash_rows > 0 { 30.0 + 28.0 * (clash_rows as f32 + 1.0) + 8.0 } else { 0.0 };
        // Where the focused row lies in the content.
        let mut y = 0.0;
        let mut focus_span = (0.0, 0.0);
        let mut li = 0;
        for (_, v, h) in &heights {
            if v.is_some() {
                if li == self.focus {
                    focus_span = (y, y + h);
                }
                li += 1;
            }
            y += h;
        }
        let content_h = y + clash_h;
        if ui.rect_contains_pointer(body) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if focus_span.1 - self.scroll > body.height() {
            self.scroll = focus_span.1 - body.height();
        }
        if focus_span.0 < self.scroll {
            self.scroll = focus_span.0;
        }
        self.scroll = self.scroll.clamp(0.0, (content_h - body.height()).max(0.0));
        let mut clip = p.clone();
        clip.set_clip_rect(body);
        let mut y = body.top() - self.scroll;
        let mut li = 0;
        let value_x = list.left() + (list.width() * 0.3).clamp(220.0, 260.0);
        let src_x = list.left() + SOURCE_X;
        for (gi, vi, h) in heights {
            let r = &rows[gi];
            let rr = Rect::from_min_size(pos2(list.left(), y), vec2(list.width(), h));
            let visible = rr.bottom() > body.top() && rr.top() < body.bottom();
            match vi {
                None if h == GROUP_H => {
                    if visible {
                        let (title, sub) = item_words(&d, full(&d, r));
                        draw::source_mark(&clip, pos2(rr.left() + 8.0, rr.center().y), 9.0, source(&r.from()));
                        let g = clip.layout_no_wrap(title, draw::label_font(17.0), rgb(t.ink));
                        let w = g.size().x;
                        clip.galley(pos2(rr.left() + 22.0, rr.center().y - g.size().y / 2.0), g, rgb(t.ink));
                        clip.text(
                            pos2(rr.left() + 32.0 + w, rr.center().y),
                            Align2::LEFT_CENTER,
                            sub,
                            font("body", 13.0),
                            rgb(t.dim),
                        );
                        let br = Rect::from_min_size(pos2(rr.right() - 120.0, rr.top() + 4.0), vec2(116.0, 24.0));
                        if let Some(to) = jump(&d, r, None)
                            && br.top() >= body.top()
                            && br.bottom() <= body.bottom()
                            && ui.put(br, small_button(jump_word(r), false)).clicked()
                        {
                            ask = Some(Ask::Go(to));
                        }
                        if body.expand(1.0).contains_rect(rr) {
                            drawn.rows.push(rr);
                        }
                    }
                }
                None => {
                    clip.line_segment(
                        [rr.left_top() + vec2(0.0, 4.0), rr.right_top() + vec2(0.0, 4.0)],
                        Stroke::new(1.0, draw::rule()),
                    );
                }
                Some(vi) => {
                    let v = &r.values[vi];
                    let line = Rect::from_min_size(rr.min, vec2(rr.width(), ROW_H));
                    let is_focus = li == self.focus;
                    let picked = self.picked.contains(&li);
                    if visible {
                        if picked {
                            clip.rect_filled(
                                line.expand2(vec2(2.0, 0.0)),
                                6.0,
                                theme::over(t.pressed, t.slab.over(t.page)),
                            );
                        }
                        if is_focus && focused {
                            clip.rect_stroke(
                                line.expand2(vec2(2.0, 1.0)),
                                6.0,
                                Stroke::new(2.0, rgb(t.lime)),
                                StrokeKind::Inside,
                            );
                            drawn.focus = Some(line);
                        }
                        clip.text(
                            pos2(line.left() + NAME_X, line.center().y),
                            Align2::LEFT_CENTER,
                            field_name(&v.field),
                            font("body", 15.0),
                            rgb(t.ink),
                        );
                        draw::source_mark(&clip, pos2(src_x + 6.0, line.center().y), 8.0, source(&v.from));
                        clip.text(
                            pos2(src_x + 16.0, line.center().y),
                            Align2::LEFT_CENTER,
                            who_text(&v.from, &d.stack),
                            font(SEMI, 13.0),
                            who_color(&v.from),
                        );
                        let shown = v.game.as_ref().or(v.yours.as_ref());
                        let main = shown.map_or("-".to_string(), |x| value_text(&v.field, x));
                        let acts = self.actions(r, v);
                        let chip_n = d.index.count(r.kind, &r.key, &v.field).filter(|_| self.mode != Mode::Clashes);
                        let act_w = if acts.is_empty() {
                            0.0
                        } else {
                            acts.iter().map(|a| a.word().chars().count() as f32 * 7.5 + 34.0).sum::<f32>().max(124.0)
                        } + chip_n.map_or(0.0, |n| super::stack::chip_width(ui, n) + 6.0);
                        let mut vclip = clip.clone();
                        vclip.set_clip_rect(clip.clip_rect().intersect(Rect::from_min_max(
                            pos2(value_x, line.top()),
                            pos2(line.right() - act_w, line.bottom()),
                        )));
                        // A texture's value: its thumbnail first.
                        let is_tex = r.kind == tex::TEXTURE;
                        let vx = if is_tex {
                            let th = self.thumb(ui.ctx(), &d, &r.key, shown);
                            let tr = Rect::from_min_size(pos2(value_x, line.center().y - 12.0), vec2(24.0, 24.0));
                            draw_thumb(&vclip, tr, th, source(&v.from));
                            value_x + 30.0
                        } else {
                            value_x
                        };
                        let g = vclip.layout_no_wrap(main, font(SEMI, 15.0), rgb(t.ink));
                        let w = g.size().x;
                        vclip.galley(pos2(vx, line.center().y - g.size().y / 2.0), g, rgb(t.ink));
                        let beside = match (&v.from, &v.original) {
                            (From::Original, _) => None,
                            (_, Some(_)) if is_tex => Some(" · original".to_string()),
                            (_, Some(o)) => Some(format!(
                                " · {} {}",
                                if self.mode == Mode::ThisMod || self.mode == Mode::Clashes {
                                    "original"
                                } else {
                                    "before"
                                },
                                value_text(&v.field, o)
                            )),
                            (_, None) if !r.added && !map::original_known(r.kind, &v.field) => {
                                Some(" · original in the game's files".into())
                            }
                            _ => None,
                        };
                        if let Some(b) = beside {
                            let bg = vclip.layout_no_wrap(b, font("body", 14.0), rgb(t.dim));
                            let bw = bg.size().x;
                            vclip.galley(pos2(vx + w, line.center().y - bg.size().y / 2.0), bg, rgb(t.dim));
                            if is_tex {
                                let th = self.thumb(ui.ctx(), &d, &r.key, v.original.as_ref());
                                let tr = Rect::from_min_size(
                                    pos2(vx + w + bw + 6.0, line.center().y - 12.0),
                                    vec2(24.0, 24.0),
                                );
                                draw_thumb(&vclip, tr, th, Source::Original);
                            }
                        }
                        let mut chip: Option<(Rect, usize)> = None;
                        let mut bx = line.right() - 4.0;
                        for a in acts.iter().rev() {
                            let word = a.word();
                            let g = p.layout_no_wrap(word.into(), font(LABEL, 14.0), rgb(t.ink));
                            let br = Rect::from_min_size(
                                pos2(bx - g.size().x - 28.0, line.top() + 3.0),
                                vec2(g.size().x + 28.0, 24.0),
                            );
                            if br.top() >= body.top()
                                && br.bottom() <= body.bottom()
                                && ui.put(br, small_button(word, false)).clicked()
                            {
                                self.focus = li;
                                match a {
                                    Action::Reset | Action::Remove => {
                                        self.picked.clear();
                                        self.reset();
                                        return (Some(Ask::Moved), drawn);
                                    }
                                    Action::ShowInClashes => {
                                        self.set_mode(Mode::Clashes);
                                        ask = Some(Ask::Moved);
                                    }
                                    Action::TakeTheirs => {
                                        self.picked.clear();
                                        return (Some(Ask::TakeTheirs(gi, vi)), drawn);
                                    }
                                    Action::KeepYours => return (Some(Ask::KeepYours(gi, vi)), drawn),
                                }
                            }
                            bx = br.left() - 6.0;
                        }
                        // The Stack chip: how many mods change this value; it opens it in Clashes.
                        if self.mode != Mode::Clashes
                            && let Some(n) = d.index.count(r.kind, &r.key, &v.field)
                        {
                            let w = super::stack::chip_width(ui, n);
                            let br = Rect::from_min_size(pos2(bx - w, line.top() + 3.0), vec2(w, 24.0));
                            if br.top() >= body.top() && br.bottom() <= body.bottom() {
                                chip = Some((br, n));
                            }
                        }
                        if v.loses() {
                            let yours = v.yours.as_ref().map_or(String::new(), |x| value_text(&v.field, x));
                            let other = who_text(&v.from, &d.stack);
                            let ny = line.bottom() + NOTE_H / 2.0 - 4.0;
                            let g = clip.layout_no_wrap(format!("yours: {yours}"), font(SEMI, 13.0), rgb(t.lime));
                            let mut w = g.size().x;
                            clip.galley(pos2(value_x, ny - g.size().y / 2.0), g, rgb(t.lime));
                            if is_tex {
                                let th = self.thumb(ui.ctx(), &d, &r.key, v.yours.as_ref());
                                let tr = Rect::from_min_size(pos2(value_x + w + 4.0, ny - 8.0), vec2(16.0, 16.0));
                                draw_thumb(&clip, tr, th, Source::Yours);
                                w += 22.0;
                            }
                            clip.text(
                                pos2(value_x + w, ny),
                                Align2::LEFT_CENTER,
                                format!(
                                    " · not used: {other} is above yours in your game. Editing this value edits yours."
                                ),
                                font("body", 13.0),
                                rgb(t.dim),
                            );
                        }
                        if super::draw::named(ui.interact(line, egui::Id::unique(("chg-row", li)), egui::Sense::click()), words::t(words::VALUE)).clicked() {
                            let shift = ui.input(|i| i.modifiers.shift);
                            if shift {
                                self.picked.insert(self.focus);
                                self.picked.insert(li);
                            }
                            self.focus = li;
                        }
                        // The chip after the row's own click, so a click on it is the chip's.
                        if let Some((br, n)) = chip
                            && super::stack::chip_in(ui, br, n).clicked()
                        {
                            self.focus = li;
                            super::stack::open(ui.ctx(), r.kind, &r.key, &v.field);
                        }
                        if body.expand(1.0).contains_rect(line) {
                            drawn.rows.push(line);
                        }
                    }
                    li += 1;
                }
            }
            y += h;
        }
        let _ = lines;
        if rows.is_empty() {
            let line = match &self.mode {
                Mode::ThisMod if self.show == Show::Losing => {
                    words::t(words::NOTHING_OF_YOURS_LOSES_EVERY_VALUE)
                }
                Mode::ThisMod => words::t(words::NOTHING_CHANGED_YET_THE_ORIGINAL_EVERYWHERE),
                _ => words::t(words::NO_VALUES_DIFFER),
            };
            clip.text(pos2(list.left(), y + 10.0), Align2::LEFT_TOP, line, font("body", 15.0), rgb(t.dim));
        }

        // The clashes: the stack as columns in the game's order, the winner last.
        if clash_rows > 0 {
            let packs: Vec<String> = {
                let mut v: Vec<String> = vec![];
                for (id, _) in &d.stack {
                    if d.clashes.iter().any(|c| c.stack.iter().any(|(p, _)| p == id)) {
                        v.push(id.clone());
                    }
                }
                v
            };
            let ty = y + 6.0;
            let g = clip.layout_no_wrap(words::t(words::CLASHES).into(), font(TITLE, 19.0), rgb(t.lime));
            let w = g.size().x;
            clip.galley(pos2(list.left(), ty), g, rgb(t.lime));
            clip.text(
                pos2(list.left() + w + 6.0, ty + 12.0),
                Align2::LEFT_CENTER,
                words::t(words::THE_STACK_AS_COLUMNS_IN_YOUR),
                font("body", 13.0),
                rgb(t.dim),
            );
            let cols = packs.len() + 3;
            let first_w = (list.width() * 0.22).max(160.0);
            let cw = (list.width() - first_w) / (cols - 1) as f32;
            let col_x = |i: usize| if i == 0 { list.left() + 8.0 } else { list.left() + first_w + cw * (i - 1) as f32 };
            let mut ry = ty + 30.0;
            let head_y = ry + 14.0;
            clip.text(pos2(col_x(0), head_y), Align2::LEFT_CENTER, words::t(words::VALUE), font("body", 12.0), rgb(t.dim));
            draw::source_mark(&clip, pos2(col_x(1) + 4.0, head_y), 8.0, Source::Original);
            clip.text(pos2(col_x(1) + 12.0, head_y), Align2::LEFT_CENTER, "original", font("body", 12.0), rgb(t.dim));
            for (i, id) in packs.iter().enumerate() {
                let f = if *id == d.folder { From::Yours } else { From::Other(id.clone()) };
                draw::source_mark(&clip, pos2(col_x(i + 2) + 4.0, head_y), 8.0, source(&f));
                clip.text(
                    pos2(col_x(i + 2) + 12.0, head_y),
                    Align2::LEFT_CENTER,
                    who_text(&f, &d.stack).replace("yours", &d.name),
                    font("body", 12.0),
                    rgb(t.dim),
                );
            }
            clip.text(
                pos2(col_x(cols - 1), head_y),
                Align2::LEFT_CENTER,
                words::t(words::IN_YOUR_GAME),
                font("body", 12.0),
                rgb(t.dim),
            );
            ry += 28.0;
            for c in &d.clashes {
                let cy = ry + 14.0;
                clip.line_segment([pos2(list.left(), ry), pos2(list.right(), ry)], Stroke::new(1.0, draw::rule()));
                let item = d.rows.iter().find(|r| r.key == c.key).map_or(c.key.clone(), |r| item_words(&d, r).0);
                clip.text(
                    pos2(col_x(0), cy),
                    Align2::LEFT_CENTER,
                    format!("{item} · {}", field_name(&c.field)),
                    font("body", 14.0),
                    rgb(t.ink),
                );
                let orig =
                    c.stack.first().and_then(|(_, v)| v.as_ref()).map_or("-".into(), |v| value_text(&c.field, v));
                clip.text(pos2(col_x(1), cy), Align2::LEFT_CENTER, orig, font("body", 14.0), rgb(t.ink));
                for (i, id) in packs.iter().enumerate() {
                    let cell = c.stack.iter().find(|(p, _)| p == id).and_then(|(_, v)| v.as_ref());
                    let won = match &c.winner {
                        From::Yours => *id == d.folder,
                        From::Other(o) => o == id,
                        From::Original => false,
                    };
                    let text = cell.map_or("-".into(), |v| value_text(&c.field, v));
                    let col = if cell.is_none() { rgb(t.dim) } else { rgb(t.ink) };
                    let mut cc = clip.clone();
                    cc.set_clip_rect(
                        clip.clip_rect().intersect(Rect::from_min_size(pos2(col_x(i + 2), ry), vec2(cw - 6.0, 28.0))),
                    );
                    let g = cc.layout_no_wrap(text, font("body", 14.0), col);
                    let gw = g.size().x;
                    cc.galley(pos2(col_x(i + 2), cy - g.size().y / 2.0), g, col);
                    if cell.is_some() && !won {
                        // Not used: struck through.
                        cc.line_segment(
                            [pos2(col_x(i + 2), cy), pos2(col_x(i + 2) + gw, cy)],
                            Stroke::new(1.0, rgb(t.dim)),
                        );
                    }
                }
                clip.text(
                    pos2(col_x(cols - 1), cy),
                    Align2::LEFT_CENTER,
                    who_text(&c.winner, &d.stack).replace("yours", &d.name),
                    font(SEMI, 14.0),
                    rgb(t.ink),
                );
                ry += 28.0;
            }
            clip.line_segment([pos2(list.left(), ry), pos2(list.right(), ry)], Stroke::new(1.0, draw::rule()));
        }

        // The Inspector: beside the list, or a strip opening a drawer.
        let insp_rect = match insp {
            Some(r) => Some(r),
            None => {
                let strip = Rect::from_min_max(pos2(inner.right() - 26.0, inner.top()), inner.max);
                p.rect_filled(strip, 4.0, theme::over(t.panel, t.slab.over(t.page)));
                let g = p.layout_no_wrap(words::t(words::INSPECTOR).into(), draw::label_font(14.0), rgb(t.ink));
                let pos = Pos2::new(strip.center().x - g.size().y / 2.0, strip.top() + 16.0 + g.size().x);
                p.add(egui::epaint::TextShape::new(pos, g, rgb(t.ink)).with_angle(-std::f32::consts::FRAC_PI_2));
                if super::draw::named(ui.interact(strip, egui::Id::unique("chg-insp-strip"), egui::Sense::click()), words::INSPECTOR).clicked() {
                    self.inspector_open = !self.inspector_open;
                }
                self.inspector_open.then(|| {
                    Rect::from_min_max(
                        pos2(strip.left() - INSPECTOR_W - 8.0, inner.top()),
                        pos2(strip.left() - 6.0, inner.bottom()),
                    )
                })
            }
        };
        if let Some(ir) = insp_rect {
            if insp.is_none() {
                p.rect_filled(ir, 6.0, rgb(t.dialog));
            }
            if let Some(a) = self.inspector(ui, &p, ir, &d, &rows) {
                ask = Some(a);
            }
            drawn.inspector = Some(ir);
        }
        (ask, drawn)
    }

    fn inspector(&mut self, ui: &mut egui::Ui, p: &Painter, r: Rect, d: &Data, rows: &[Row]) -> Option<Ask> {
        let t = tokens();
        let mut ask = None;
        p.line_segment([r.left_top(), r.left_bottom()], Stroke::new(1.0, draw::rule()));
        let body = r.shrink2(vec2(14.0, 6.0));
        let mut clip = p.clone();
        clip.set_clip_rect(r);
        clip.text(body.left_top(), Align2::LEFT_TOP, words::t(words::INSPECTOR), draw::label_font(16.0), rgb(t.lime));
        let Some(&(g, vi)) = self.lines().get(self.focus) else {
            clip.text(
                body.left_top() + vec2(0.0, 34.0),
                Align2::LEFT_TOP,
                words::t(words::NOTHING_SELECTED),
                font(TITLE, 19.0),
                rgb(t.ink),
            );
            return None;
        };
        let row = &rows[g];
        let v = &row.values[vi];
        let (item, _) = item_words(d, full(d, row));
        let mut y = body.top() + 32.0;
        clip.text(
            pos2(body.left(), y),
            Align2::LEFT_TOP,
            format!("{item} · {}", field_name(&v.field)),
            font(TITLE, 19.0),
            rgb(t.lime),
        );
        y += 32.0;
        // A position's ghost: the original place dashed, yours solid (top-down).
        if v.field == "position"
            && let (Some(o), Some(n)) =
                (v.original.as_ref().and_then(xy), v.game.as_ref().or(v.yours.as_ref()).and_then(xy))
        {
            let bx = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), 110.0));
            clip.rect_filled(bx, 6.0, draw::page_fill());
            let span = ((n.0 - o.0).abs().max((n.1 - o.1).abs()) as f32).max(1.0);
            let scale = (bx.width().min(bx.height()) * 0.35) / span;
            let c = bx.center();
            let mid = ((o.0 + n.0) / 2.0, (o.1 + n.1) / 2.0);
            let at = |q: (f64, f64)| pos2(c.x + (q.0 - mid.0) as f32 * scale, c.y - (q.1 - mid.1) as f32 * scale);
            let size = vec2(34.0, 24.0);
            let ro = Rect::from_center_size(at(o), size);
            for s in egui::Shape::dashed_line(
                &[ro.left_top(), ro.right_top(), ro.right_bottom(), ro.left_bottom(), ro.left_top()],
                Stroke::new(1.5, rgb(t.streak)),
                5.0,
                4.0,
            ) {
                clip.add(s);
            }
            clip.rect_stroke(
                Rect::from_center_size(at(n), size),
                2.0,
                Stroke::new(1.5, rgb(t.lime)),
                StrokeKind::Inside,
            );
            clip.text(
                bx.left_bottom() + vec2(8.0, -10.0),
                Align2::LEFT_CENTER,
                "dashed: original place · solid: in your game",
                font("body", 12.0),
                rgb(t.dim),
            );
            y = bx.bottom() + 8.0;
        }
        // A texture: the original against yours (and the mod whose paint the game draws), side by side.
        if row.kind == tex::TEXTURE {
            let mut cells =
                vec![(Source::Original, "original", v.original.clone()), (Source::Yours, "yours", v.yours.clone())];
            if let From::Other(_) = &v.from {
                cells.push((Source::AnotherMod, "in your game", v.game.clone()));
            }
            let n = cells.len() as f32;
            let side = ((body.width() - 8.0 * (n - 1.0)) / n).min(96.0);
            for (i, (src, word, val)) in cells.into_iter().enumerate() {
                let x = body.left() + i as f32 * (side + 8.0);
                let tr = Rect::from_min_size(pos2(x, y), vec2(side, side));
                let th = self.thumb(ui.ctx(), d, &row.key, val.as_ref());
                draw_thumb(&clip, tr, th, src);
                // A texture painted from blank: the original's layout as a faint guide over the canvas (drawn
                // here only; the texture file never holds it).
                if src == Source::Yours && d.textures.get(&row.key).and_then(|t| t.origin) == Some(Origin::Blank) {
                    if let Some(g) = self.thumbs.get(&format!("guide:{}", row.key)) {
                        clip.image(
                            g,
                            tr.shrink(1.0),
                            Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                            Color32::WHITE,
                        );
                    }
                }
                clip.text(pos2(x, tr.bottom() + 9.0), Align2::LEFT_CENTER, word, font("body", 12.0), rgb(t.dim));
            }
            y += side + 24.0;
        }
        let line = |clip: &Painter, y: &mut f32, mark: Option<Source>, k: &str, val: String| {
            if let Some(s) = mark {
                draw::source_mark(clip, pos2(body.left() + 6.0, *y + 10.0), 9.0, s);
            }
            clip.text(pos2(body.left() + 20.0, *y + 10.0), Align2::LEFT_CENTER, k, font("body", 14.0), rgb(t.dim));
            // A long value wraps under its label's column instead of running past the dock's edge.
            let wrap = (body.right() - (body.left() + 112.0)).max(40.0);
            let g = clip.layout(val, font(SEMI, 14.0), rgb(t.ink), wrap);
            let h = g.size().y;
            clip.galley(pos2(body.left() + 112.0, *y + 10.0 - 8.5), g, rgb(t.ink));
            *y += h.max(17.0).max(14.0) + 7.0;
        };
        let txt = |x: Option<&toml::Value>| x.map_or("-".to_string(), |x| value_text(&v.field, x));
        let orig = if v.original.is_none() && !row.added && !map::original_known(row.kind, &v.field) {
            "in the game's files".to_string()
        } else {
            txt(v.original.as_ref())
        };
        line(
            &clip,
            &mut y,
            Some(Source::Original),
            words::t(words::ORIGINAL),
            if row.added { "none: you added it".into() } else { orig },
        );
        line(&clip, &mut y, Some(Source::Yours), words::t(words::YOURS), txt(v.yours.as_ref()));
        if let From::Other(_) = &v.from {
            line(
                &clip,
                &mut y,
                Some(Source::AnotherMod),
                words::t(words::IN_YOUR_GAME),
                format!("{} · {}", txt(v.game.as_ref()), who_text(&v.from, &d.stack)),
            );
        }
        if row.kind != tex::TEXTURE {
            line(&clip, &mut y, None, words::t(words::TOUCHES), self.touches(row).line());
        }
        let step = last_step(d, row);
        if let Some(s) = step {
            line(&clip, &mut y, None, words::t(words::CHANGED_IN), format!("step {} · {}", s.seq, s.label));
        }
        y += 6.0;
        let acts = self.actions(row, v);
        let br = Rect::from_min_size(pos2(body.left(), y), vec2(body.width(), 26.0));
        let mut bx = br.left();
        let mut button = |word: &str, bx: &mut f32| {
            let g = p.layout_no_wrap(word.into(), font(LABEL, 14.0), rgb(t.ink));
            let r = Rect::from_min_size(pos2(*bx, br.top()), vec2(g.size().x + 28.0, 24.0));
            *bx = r.right() + 6.0;
            r.right() <= body.right() && ui.put(r, small_button(word, false)).clicked()
        };
        if (acts.contains(&Action::Reset) || acts.contains(&Action::Remove))
            && button(if acts.contains(&Action::Remove) { words::t(words::REMOVE) } else { words::t(words::RESET) }, &mut bx)
        {
            self.reset();
            ask = Some(Ask::Moved);
        }
        if row.edited()
            && !row.loses()
            && self.mode == Mode::ThisMod
            && button(words::t(words::RETURN_TO_ORIGINAL), &mut bx)
        {
            self.reset_object(g, None);
            ask = Some(Ask::Moved);
        }
        if let Some(s) = step
            && button(words::t(words::SHOW_IN_HISTORY), &mut bx)
        {
            self.set_mode(Mode::Step(s.seq));
            ask = Some(Ask::Moved);
        }
        if row.kind != tex::TEXTURE && button(jump_word(row), &mut bx) {
            ask = Some(Ask::Go(item_address(&d.folder, row, Some(&v.field))));
        }
        y += 36.0;
        let hint = words::t(words::PICK_SEVERAL_ROWS_SHIFT_OR_A);
        let g = clip.layout(hint.into(), font("body", 13.0), rgb(t.dim), body.width());
        clip.galley(pos2(body.left(), y), g, rgb(t.dim));
        let _ = SEMI;
        ask
    }
}

#[cfg(test)]
#[path = "changes_tests.rs"]
mod tests;

fn xy(v: &toml::Value) -> Option<(f64, f64)> {
    let a = v.as_array()?;
    let f = |i: usize| a.get(i).and_then(|x| x.as_float().or(x.as_integer().map(|n| n as f64)));
    Some((f(0)?, f(1)?))
}
