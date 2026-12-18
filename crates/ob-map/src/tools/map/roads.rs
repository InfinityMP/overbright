//! A map mod's road edits (docs/modding/map-editor.md "Roads and lanes"):
//! the `[road.*]` sections of the mod file, the edits of several mods as
//! one list ([`merge`]), and the network the game reads while mods that
//! edit roads are on ([`RoadNetwork`]).
//!
//! The game reads every route file through `ob_core::game_fs::read_route`.
//! [`install`] puts the mods' edits behind that one reader, so the
//! opponents, the traffic, the GPS and everything else that follows the
//! network follows the edited one without knowing. Nothing is installed in
//! Studio: it reads the original's files and applies the edits itself.

use std::collections::HashMap;
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, OnceLock, RwLock};

use serde::{Deserialize, Serialize};

use super::format::{Block, FormatError, MapMod, err, floats, region, yes_no};
use ob_formats::formats::road_data::RoadNet;
use ob_formats::formats::route_edit::graph::{Lines, Moves, extend, lines};
use ob_formats::formats::route_edit::network::{Applied, Use, apply};
use ob_formats::formats::route_edit::{Lanes, RoadEdit, RoadKey, RoadPoint, check_list};

/// One edit of a region's roads. JSON: the edit with its `region` beside it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct RoadChange {
    pub region: String,
    #[serde(flatten)]
    pub edit: RoadEdit,
}

/// The sections of the mod file that hold road edits.
pub const SECTIONS: [&str; 7] =
    ["road.add", "road.point", "road.insert", "road.split", "road.lanes", "road.remove", "road.join"];

fn parsed<T: std::str::FromStr>(b: &Block, key: &str, what: &str) -> Result<T, FormatError> {
    let (v, l) = b.need(key)?;
    v.parse().map_err(|_| FormatError { line: l, message: format!("`{v}` is not {what}") })
}

fn place<const N: usize>(b: &Block, key: &str) -> Result<[f32; N], FormatError> {
    let (v, l) = b.need(key)?;
    floats::<N>(v, l)
}

fn id(b: &Block) -> Result<String, FormatError> {
    b.need("id").map(|v| v.0.to_string())
}

fn lanes(b: &Block) -> Result<Lanes, FormatError> {
    let list = |key: &str| -> Result<Vec<f32>, FormatError> {
        let Some((v, line)) = b.one(key)? else { return Ok(Vec::new()) };
        v.split_whitespace()
            .map(|w| w.parse().map_err(|_| FormatError { line, message: format!("`{w}` is not a number") }))
            .collect()
    };
    Ok(Lanes {
        forward: list("forward")?,
        backward: list("backward")?,
        speed: match b.one("speed")? {
            Some((v, l)) => Some(floats::<1>(v, l)?[0]),
            None => None,
        },
        racers: match b.one("racers")? {
            Some((v, l)) => Some(yes_no(v, l)?),
            None => None,
        },
    })
}

/// Reads one `[road.*]` section.
pub(super) fn parse(b: &Block) -> Result<RoadChange, FormatError> {
    let (r, rl) = b.need("region")?;
    let region = region(r, rl)?;
    let road = |key: &str| parsed::<RoadKey>(b, key, "a road (its number, or the id of an added one)");
    let edit = match b.kind.as_str() {
        "road.add" => {
            b.check_keys(&["id", "region", "point", "forward", "backward", "speed", "racers", "start", "end"])?;
            let mut points = Vec::new();
            for (v, l) in b.all("point") {
                let [x, y, z, left, right] = floats::<5>(v, l)?;
                points.push(RoadPoint { position: [x, y, z], width: [left, right] });
            }
            let end = |key: &str| -> Result<Option<RoadKey>, FormatError> {
                if b.one(key)?.is_some() { road(key).map(Some) } else { Ok(None) }
            };
            RoadEdit::Road { id: id(b)?, points, lanes: lanes(b)?, start: end("start")?, end: end("end")? }
        }
        "road.point" => {
            b.check_keys(&["region", "road", "point", "at", "position", "width", "remove"])?;
            RoadEdit::Point {
                road: parsed(b, "road", "an original road's number")?,
                point: parsed(b, "point", "a road point's number")?,
                at: place(b, "at")?,
                position: if b.one("position")?.is_some() { Some(place(b, "position")?) } else { None },
                width: if b.one("width")?.is_some() { Some(place(b, "width")?) } else { None },
                remove: match b.one("remove")? {
                    Some((v, l)) => yes_no(v, l)?,
                    None => false,
                },
            }
        }
        "road.insert" => {
            b.check_keys(&["id", "region", "road", "after", "at", "position", "width"])?;
            RoadEdit::Insert {
                id: id(b)?,
                road: parsed(b, "road", "an original road's number")?,
                after: parsed(b, "after", "a road point's number")?,
                at: place(b, "at")?,
                position: place(b, "position")?,
                width: place(b, "width")?,
            }
        }
        "road.split" => {
            b.check_keys(&["id", "region", "road", "point", "at"])?;
            RoadEdit::Split {
                id: id(b)?,
                road: parsed(b, "road", "an original road's number")?,
                point: parsed(b, "point", "a road point's number")?,
                at: place(b, "at")?,
            }
        }
        "road.lanes" => {
            b.check_keys(&["region", "road", "at", "forward", "backward", "speed", "racers"])?;
            RoadEdit::Lanes { road: road("road")?, at: place(b, "at")?, lanes: lanes(b)? }
        }
        "road.remove" => {
            b.check_keys(&["region", "road", "at"])?;
            RoadEdit::Remove { road: road("road")?, at: place(b, "at")? }
        }
        _ => {
            b.check_keys(&["id", "region", "a", "b", "at"])?;
            RoadEdit::Join { id: id(b)?, a: road("a")?, b: road("b")?, at: place(b, "at")? }
        }
    };
    edit.check().or_else(|e| err(b.line, e))?;
    Ok(RoadChange { region, edit })
}

/// The edits of one region of a mod, in its order.
pub fn of_region(list: &[RoadChange], region: &str) -> Vec<RoadEdit> {
    list.iter().filter(|c| c.region.eq_ignore_ascii_case(region)).map(|c| c.edit.clone()).collect()
}

/// The regions a mod edits roads in, each once, upper case.
pub fn regions(list: &[RoadChange]) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    for c in list {
        let r = c.region.to_ascii_uppercase();
        if !out.contains(&r) {
            out.push(r);
        }
    }
    out
}

/// Whether the mod's road edits fit together: the first that does not, by its place in `list`.
pub fn check(list: &[RoadChange]) -> Result<(), (usize, String)> {
    for r in regions(list) {
        let at: Vec<usize> = (0..list.len()).filter(|&k| list[k].region.eq_ignore_ascii_case(&r)).collect();
        check_list(&of_region(list, &r)).map_err(|(k, m)| (at.get(k).copied().unwrap_or(0), m))?;
    }
    Ok(())
}

/// After edits were taken out of `list`: what named a road that is gone lets go of it (an end is joined to nothing, a
/// join or the lanes of a split-off part go), so that the list fits together again.
pub fn let_go(list: &mut Vec<RoadChange>) {
    for r in regions(list) {
        let makes: std::collections::HashSet<String> = of_region(list, &r)
            .iter()
            .filter(|e| matches!(e, RoadEdit::Road { .. } | RoadEdit::Split { .. }))
            .filter_map(|e| e.id().map(str::to_string))
            .collect();
        let gone = |k: &RoadKey| matches!(k, RoadKey::Added(id) if !makes.contains(id));
        list.retain_mut(|c| {
            if !c.region.eq_ignore_ascii_case(&r) {
                return true;
            }
            match &mut c.edit {
                RoadEdit::Road { start, end, .. } => {
                    for k in [start, end] {
                        if k.as_ref().is_some_and(gone) {
                            *k = None;
                        }
                    }
                    true
                }
                RoadEdit::Join { a, b, .. } => !gone(a) && !gone(b),
                RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. } => !gone(road),
                _ => true,
            }
        });
    }
}

/// Writes the edits' sections.
pub(super) fn write(list: &[RoadChange], s: &mut String) {
    use std::fmt::Write;
    let nums = |v: &[f32]| v.iter().map(f32::to_string).collect::<Vec<_>>().join(" ");
    for c in list {
        let mut put = |section: &str, keys: &[(&str, String)]| {
            let _ = writeln!(s, "\n[road.{section}]");
            for (k, v) in keys.iter().filter(|(_, v)| !v.is_empty()) {
                let _ = writeln!(s, "{k} = {v}");
            }
        };
        let region = ("region", c.region.clone());
        let lane_keys = |l: &Lanes| {
            [
                ("forward", nums(&l.forward)),
                ("backward", nums(&l.backward)),
                ("speed", l.speed.map_or(String::new(), |v| v.to_string())),
                ("racers", l.racers.map_or(String::new(), |v| if v { "yes".into() } else { "no".into() })),
            ]
        };
        match &c.edit {
            RoadEdit::Road { id, points, lanes, start, end } => {
                let mut keys = vec![("id", id.clone()), region];
                keys.extend(points.iter().map(|p| ("point", format!("{} {}", nums(&p.position), nums(&p.width)))));
                keys.extend(lane_keys(lanes));
                keys.push(("start", start.as_ref().map_or(String::new(), RoadKey::to_string)));
                keys.push(("end", end.as_ref().map_or(String::new(), RoadKey::to_string)));
                put("add", &keys);
            }
            RoadEdit::Point { road, point, at, position, width, remove } => put(
                "point",
                &[
                    region,
                    ("road", road.to_string()),
                    ("point", point.to_string()),
                    ("at", nums(at)),
                    ("position", position.map_or(String::new(), |p| nums(&p))),
                    ("width", width.map_or(String::new(), |w| nums(&w))),
                    ("remove", if *remove { "yes".into() } else { String::new() }),
                ],
            ),
            RoadEdit::Insert { id, road, after, at, position, width } => put(
                "insert",
                &[
                    ("id", id.clone()),
                    region,
                    ("road", road.to_string()),
                    ("after", after.to_string()),
                    ("at", nums(at)),
                    ("position", nums(position)),
                    ("width", nums(width)),
                ],
            ),
            RoadEdit::Split { id, road, point, at } => {
                put(
                    "split",
                    &[
                        ("id", id.clone()),
                        region,
                        ("road", road.to_string()),
                        ("point", point.to_string()),
                        ("at", nums(at)),
                    ],
                );
            }
            RoadEdit::Lanes { road, at, lanes } => {
                let mut keys = vec![region, ("road", road.to_string()), ("at", nums(at))];
                keys.extend(lane_keys(lanes));
                put("lanes", &keys);
            }
            RoadEdit::Remove { road, at } => put("remove", &[region, ("road", road.to_string()), ("at", nums(at))]),
            RoadEdit::Join { id, a, b, at } => {
                put(
                    "join",
                    &[("id", id.clone()), region, ("a", a.to_string()), ("b", b.to_string()), ("at", nums(at))],
                );
            }
        }
    }
}

/// Two mods that edit one thing: what, whose edit is taken, whose is not.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub region: String,
    pub what: String,
    pub kept: String,
    pub dropped: String,
}

impl std::fmt::Display for Clash {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(
            f,
            "{}: {} is changed by both {} and {}; {} is used",
            self.region, self.what, self.dropped, self.kept, self.kept
        )
    }
}

/// The road edits of several mods in one region as one list, the weakest
/// mod first: where two change one thing the stronger one's edit is taken
/// (a [`Clash`]), everything else adds up. The ids of each mod stay its
/// own: two mods may both have a road `road-1`.
pub fn merge(mods: &[(&str, &[RoadChange])], in_region: &str) -> (Vec<RoadEdit>, Vec<Clash>) {
    let with: Vec<(usize, &str, Vec<RoadEdit>)> = mods
        .iter()
        .enumerate()
        .map(|(k, (n, l))| (k, *n, of_region(l, in_region)))
        .filter(|m| !m.2.is_empty())
        .collect();
    if let [(_, _, one)] = &with[..] {
        return (one.clone(), Vec::new());
    }
    // A mod's own ids get its place in front; `/` is in no id a file can hold.
    let own = |k: usize, id: &str| format!("{k}/{id}");
    // A road both split at one point is cut once: both ids name the part.
    let mut cuts: HashMap<(u16, u16), String> = HashMap::new();
    for (k, _, l) in &with {
        for e in l {
            if let RoadEdit::Split { id, road, point, .. } = e {
                cuts.insert((*road, *point), own(*k, id));
            }
        }
    }
    let mut out: Vec<(String, RoadEdit, &str)> = Vec::new();
    let mut clashes = Vec::new();
    for (k, name, l) in &with {
        let alias: HashMap<String, String> = l
            .iter()
            .filter_map(|e| match e {
                RoadEdit::Split { id, road, point, .. } => Some((id.clone(), cuts[&(*road, *point)].clone())),
                _ => None,
            })
            .collect();
        let key = |r: &RoadKey| match r {
            RoadKey::Added(i) => RoadKey::Added(alias.get(i).cloned().unwrap_or_else(|| own(*k, i))),
            o => o.clone(),
        };
        for e in l {
            let mut e = e.clone();
            match &mut e {
                RoadEdit::Road { id, start, end, .. } => {
                    *id = own(*k, id);
                    for r in [start, end].into_iter().flatten() {
                        *r = key(r);
                    }
                }
                RoadEdit::Insert { id, .. } => *id = own(*k, id),
                RoadEdit::Split { id, .. } => *id = alias[id].clone(),
                RoadEdit::Lanes { road, .. } | RoadEdit::Remove { road, .. } => *road = key(road),
                RoadEdit::Join { id, a, b, .. } => {
                    *id = own(*k, id);
                    (*a, *b) = (key(a), key(b));
                }
                RoadEdit::Point { .. } => {}
            }
            let what = e.key();
            match out.iter_mut().find(|o| o.0 == what) {
                Some(o) => {
                    if o.1 != e && !matches!(e, RoadEdit::Split { .. }) {
                        clashes.push(Clash {
                            region: in_region.to_string(),
                            what: plain(&what),
                            kept: (*name).to_string(),
                            dropped: o.2.to_string(),
                        });
                    }
                    (o.1, o.2) = (e, name);
                }
                None => out.push((what, e, name)),
            }
        }
    }
    // A road one mod takes out and another builds on.
    for (_, e, by) in &out {
        let RoadEdit::Remove { road, .. } = e else { continue };
        for (_, o, other) in out.iter().filter(|o| o.2 != *by) {
            let uses = match o {
                RoadEdit::Road { start, end, .. } => [start, end].into_iter().flatten().any(|r| r == road),
                RoadEdit::Join { a, b, .. } => a == road || b == road,
                RoadEdit::Lanes { road: r, .. } => r == road,
                RoadEdit::Point { road: r, .. }
                | RoadEdit::Insert { road: r, .. }
                | RoadEdit::Split { road: r, .. } => RoadKey::Original(*r) == *road,
                _ => false,
            };
            let clash = Clash {
                region: in_region.to_string(),
                what: format!("road {road} (taken out by one, used by the other)"),
                kept: (*by).to_string(),
                dropped: (*other).to_string(),
            };
            if uses && !clashes.contains(&clash) {
                clashes.push(clash);
            }
        }
    }
    (out.into_iter().map(|o| o.1).collect(), clashes)
}

/// An edit's key without the place of its mod in front of an id.
fn plain(key: &str) -> String {
    key.split(' ').map(|w| w.split_once('/').map_or(w, |x| x.1)).collect::<Vec<_>>().join(" ")
}

/// The region and the kind of a route file, by its path: `TRACKS/ROUTES<R>/…`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RouteFileKind {
    OpenWorld,
    Race,
    Paths,
}

pub fn file_kind(path: &Path) -> Option<(String, RouteFileKind)> {
    let name = path.file_name()?.to_str()?.to_ascii_uppercase();
    let folder = path.parent()?.file_name()?.to_str()?.to_ascii_uppercase();
    let region = folder.strip_prefix("ROUTES").filter(|r| !r.is_empty())?.to_string();
    let stem = name.strip_suffix(".BIN")?;
    let kind = match stem {
        "ROUTESFREEROAM" => RouteFileKind::OpenWorld,
        s if s.starts_with("ROUTES") => RouteFileKind::Race,
        s if s.starts_with("PATHS") => RouteFileKind::Paths,
        _ => return None,
    };
    Some((region, kind))
}

/// Reads a game file as the original has it.
pub type Read<'a> = &'a dyn Fn(&Path) -> std::io::Result<Vec<u8>>;

struct Region {
    edits: Vec<RoadEdit>,
    /// Made from the region's open-world file on first use.
    open: OnceLock<(Moves, Lines)>,
}

/// The road network as the mods in use have it: their edits by region.
#[derive(Default)]
pub struct RoadNetwork {
    regions: HashMap<String, Region>,
}

impl RoadNetwork {
    /// The network of `mods`, the weakest first; None when none edits a
    /// road. The clashes between them are logged.
    pub fn new(mods: &[(&str, &[RoadChange])]) -> Option<RoadNetwork> {
        let mut regions_of: Vec<String> = mods.iter().flat_map(|m| regions(m.1)).collect();
        regions_of.sort();
        regions_of.dedup();
        let mut out = RoadNetwork::default();
        for r in regions_of {
            let (edits, clashes) = merge(mods, &r);
            for c in clashes {
                log::warn!("map mods: {c}");
            }
            out.regions.insert(r, Region { edits, open: OnceLock::new() });
        }
        (!out.regions.is_empty()).then_some(out)
    }

    /// The edits made in `region`.
    pub fn edits(&self, region: &str) -> &[RoadEdit] {
        self.regions.get(&region.to_ascii_uppercase()).map_or(&[], |r| &r.edits)
    }

    fn open<'a>(r: &'a Region, folder: &Path, read: Read) -> &'a (Moves, Lines) {
        r.open.get_or_init(|| {
            let data = read(&ob_core::game_fs::path(folder, "RoutesFreeRoam.bin")).unwrap_or_default();
            (Moves::new(&data, &r.edits), lines(&data))
        })
    }

    /// The route file at `path` with the edits in it; None when no edit touches it.
    pub fn file(&self, path: &Path, data: &[u8], read: Read) -> Option<Vec<u8>> {
        let (region, kind) = file_kind(path)?;
        let r = self.regions.get(&region)?;
        match kind {
            RouteFileKind::Paths => {
                let (moves, _) = Self::open(r, path.parent()?, read);
                (!moves.is_empty()).then(|| moves.paths(data))
            }
            kind => {
                let mode = if kind == RouteFileKind::Race { Use::Race } else { Use::OpenWorld };
                let done: Applied = apply(data, &r.edits, mode);
                for (k, t) in &done.troubles {
                    log::warn!("map mods: {region} {}: {t:?}", r.edits[*k].key());
                }
                done.changed.then_some(done.bytes)
            }
        }
    }

    /// The race graph `net` of a track in `region` (its moved roads already
    /// in it) with the new roads in it and the removed ones closed. `folder`:
    /// the region's route folder.
    pub fn extend(&self, region: &str, folder: &Path, net: &mut RoadNet, read: Read) {
        if let Some(r) = self.regions.get(&region.to_ascii_uppercase()) {
            extend(net, &r.edits, &Self::open(r, folder, read).1);
        }
    }
}

/// Where the network in use comes from: the enabled mods, which the crate above knows.
pub type Source = fn() -> Option<Arc<RoadNetwork>>;
static SOURCE: RwLock<Option<Source>> = RwLock::new(None);
static VERSION: AtomicU64 = AtomicU64::new(0);

/// From now on every route file the game reads has the edits of `source`'s
/// network in it. The game's start calls it once; calling it again changes
/// nothing.
pub fn install(source: Source) {
    let mut s = SOURCE.write().unwrap_or_else(std::sync::PoisonError::into_inner);
    if s.replace(source).is_none() {
        ob_core::game_fs::add_route_filter(|path, data| {
            let net = in_use()?;
            net.file(path, data, &ob_core::game_fs::read_original_route)
        });
    }
}

/// The network of the mods in use, once [`install`]ed and when one edits a road.
pub fn in_use() -> Option<Arc<RoadNetwork>> {
    let source = *SOURCE.read().unwrap_or_else(std::sync::PoisonError::into_inner);
    source.and_then(|s| s())
}

/// Counts the changes of the network in use: what keeps route data keeps it for one number.
pub fn version() -> u64 {
    // The source says so when the mods in use are others than at the last look.
    let _ = in_use();
    VERSION.load(Ordering::Acquire)
}

/// The network in use is another one ([`version`]).
pub fn changed() {
    VERSION.fetch_add(1, Ordering::AcqRel);
}

impl MapMod {
    /// An id no road, road point or join of this mod has: `<kind>-<n>`, the first free.
    pub fn fresh_road_id(&self, kind: &str) -> String {
        let ids: std::collections::HashSet<&str> = self.roads.iter().filter_map(|c| c.edit.id()).collect();
        (1..).map(|n| format!("{kind}-{n}")).find(|i| !ids.contains(i.as_str())).unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn road(id: &str, start: Option<RoadKey>) -> RoadEdit {
        let p = |x: f32| RoadPoint { position: [x, 2.5, 1.0], width: [7.0, 6.5] };
        RoadEdit::Road {
            id: id.into(),
            points: vec![p(0.0), p(40.0)],
            lanes: Lanes { racers: Some(false), ..Lanes::two_way() },
            start,
            end: None,
        }
    }

    fn all() -> Vec<RoadChange> {
        let o = RoadKey::Original(469);
        [
            road("by-pass", Some(o.clone())),
            RoadEdit::Point {
                road: 469,
                point: 3,
                at: [1.5, 2.0],
                position: Some([1.5, 4.0, 0.0]),
                width: None,
                remove: false,
            },
            RoadEdit::Point {
                road: 469,
                point: 4,
                at: [9.5, 2.0],
                position: None,
                width: Some([4.0, 4.5]),
                remove: false,
            },
            RoadEdit::Point { road: 469, point: 5, at: [19.5, 2.0], position: None, width: None, remove: true },
            RoadEdit::Insert {
                id: "bend".into(),
                road: 469,
                after: 6,
                at: [30.0, 2.0],
                position: [35.0, 3.0, 0.5],
                width: [5.0, 5.0],
            },
            RoadEdit::Split { id: "east".into(), road: 469, point: 8, at: [50.0, 2.0] },
            RoadEdit::Lanes {
                road: RoadKey::Added("east".into()),
                at: [50.0, 2.0],
                lanes: Lanes { forward: vec![2.0, 5.5], ..Default::default() },
            },
            RoadEdit::Remove { road: RoadKey::Original(12), at: [0.0, 0.0] },
            RoadEdit::Join { id: "x".into(), a: RoadKey::Added("by-pass".into()), b: o, at: [20.0, 2.0] },
        ]
        .into_iter()
        .map(|edit| RoadChange { region: "L4RA".into(), edit })
        .collect()
    }

    #[test]
    fn every_edit_reads_back_from_the_file_and_from_json() {
        let m = MapMod { roads: all(), ..Default::default() };
        let text = m.write();
        assert_eq!(MapMod::parse(&text).unwrap(), m, "{text}");
        assert_eq!(serde_json::from_str::<MapMod>(&serde_json::to_string(&m).unwrap()).unwrap(), m);
        let plain = MapMod::default();
        assert!(
            !plain.write().contains("road") && !serde_json::to_string(&plain).unwrap().contains("roads"),
            "no edit, nothing written"
        );
        for (bad, why) in [
            ("[road.add]\nid = a\nregion = L4RA\npoint = 0 0 0 7 7\n", "2 to"),
            ("[road.point]\nregion = L4RA\nroad = 4\npoint = 1\nat = 0 0\n", "moved, given a width"),
            ("[road.remove]\nregion = L4RA\nroad = nowhere\nat = 0 0\n", "no road `nowhere`"),
            ("[road.lanes]\nregion = L4RA\nroad = 4\nat = 0 0\nforward = 1 2 3 4 5\n", "at most 4"),
            ("[road.lanes]\nregion = L4RA\nroad = 4\nat = 0 0\nlane = 1\n", "unknown key"),
        ] {
            let e = MapMod::parse(&format!("overbright-map 1\n{bad}")).unwrap_err();
            assert!(e.message.contains(why), "{bad}: {e}");
        }
        let twice = format!("{text}\n[road.remove]\nregion = L4RA\nroad = 12\nat = 0 0\n");
        assert!(MapMod::parse(&twice).unwrap_err().message.contains("edited twice"));
    }

    #[test]
    fn several_mods_add_up_and_the_stronger_wins_where_they_meet() {
        let (a, mut b) = (all(), all());
        let RoadEdit::Point { position, .. } = &mut b[1].edit else { unreachable!() };
        *position = Some([1.5, 9.0, 0.0]);
        b.remove(7);
        b.push(RoadChange {
            region: "L4RA".into(),
            edit: RoadEdit::Remove { road: RoadKey::Original(469), at: [0.0, 0.0] },
        });
        let (list, clashes) = merge(&[("Docks", &a), ("Hills", &b)], "L4RA");
        let roads: Vec<&str> =
            list.iter().filter_map(|e| matches!(e, RoadEdit::Road { .. }).then(|| e.id().unwrap())).collect();
        assert_eq!(roads, ["0/by-pass", "1/by-pass"], "both roads, each its own");
        let moved: Vec<&RoadEdit> = list.iter().filter(|e| e.key() == "road 469 point 3").collect();
        assert!(
            matches!(moved[..], [RoadEdit::Point { position: Some([_, y, _]), .. }] if *y == 9.0),
            "the stronger's place"
        );
        assert_eq!(list.iter().filter(|e| matches!(e, RoadEdit::Split { .. })).count(), 1, "cut once");
        assert!(check_list(&list.iter().map(strip).collect::<Vec<_>>()).is_ok());
        let said: Vec<String> = clashes.iter().map(Clash::to_string).collect();
        assert!(said[0].contains("road 469 point 3 is changed by both Docks and Hills; Hills is used"), "{said:?}");
        assert!(said.iter().any(|s| s.contains("road 469 (taken out by one, used by the other)")), "{said:?}");
        // One mod alone is taken as it is.
        assert_eq!(merge(&[("Docks", &a), ("Empty", &[])], "L4RA").0, of_region(&a, "L4RA"));
        assert!(RoadNetwork::new(&[("Empty", &[])]).is_none());
    }

    /// The merged ids as ids a file could hold, to check the list.
    fn strip(e: &RoadEdit) -> RoadEdit {
        serde_json::from_str(&serde_json::to_string(e).unwrap().replace('/', "-x-")).unwrap()
    }

    #[test]
    fn route_files_are_known_by_their_names() {
        let k = |p: &str| file_kind(Path::new(p));
        assert_eq!(k("/g/TRACKS/ROUTESL4RA/Routes4001F.bin"), Some(("L4RA".into(), RouteFileKind::Race)));
        assert_eq!(k("/g/Tracks/RoutesL4RA/ROUTESFREEROAM.BIN"), Some(("L4RA".into(), RouteFileKind::OpenWorld)));
        assert_eq!(k("/g/TRACKS/ROUTESL4RA/Paths4001.bin"), Some(("L4RA".into(), RouteFileKind::Paths)));
        assert_eq!(k("/g/TRACKS/ROUTESL4RA/TrackPosMarkersAll.bin"), None);
    }
}
