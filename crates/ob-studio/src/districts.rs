//! The districts of the free-roam map as Studio's World overlay shows and edits them (#183): the thirteen
//! neighbourhoods the game announces when the player drives into one, each with the name the game gives it and the
//! outline it tests the player's position against.
//!
//! A district is a **route trigger of kind 0x11** (docs/modding/asset-format/career.md §12.6, docs/formats/career-1.md
//! "Triggers"): its name (+0x30) is the bin hash of one of the thirteen names in the game's table (0x800C38), its ground
//! box (+0x20) and its polygon (+0x44, at most 16 points) are what 0x5D9C00 tests (the box, then the polygon by the
//! even-odd rule; no polygon: the box alone). The first record holding the point is the player's zone (0x5EB050). A
//! change of zone shows the district's name on screen (0x4A9E70) and may start a neighbourhood line of Rachel's
//! (0x525660, docs/formats/audio.md). Nothing else reads a district: no event, shop, stage, barrier, traffic or map
//! asks for one, so no district can lock the career ([`checks`] says so beside its findings).
//!
//! An edit is written as the `district` overlay of the game side (`records/district.toml`,
//! [`ob_assets::frontend::career::districts`]): the name, the number of corners and the corners that differ, each with
//! the original's value as its guard. [`District::with`] is a district as an overlay leaves it.

use std::path::Path;

use glam::Vec2;
use ob_asset_format::districts::{MAX_CORNERS, MIN_CORNERS, NAMES, corner_key, is_outline};
use ob_asset_format::records::{self as rec, File, Stack};
use ob_assets::frontend::career::districts as game;
use ob_assets::frontend::career::triggers::{NEIGHBOURHOODS, RouteTriggers, Trigger};
use ob_formats::formats::hash::bin_hash;

use crate::records;
use crate::session::Level;
use crate::validate::Check;

/// The overlay file of the edited districts, a document of the mod's history.
pub const FILE: &str = "records/district.toml";

/// The name of a district whose record names nothing (+0x30 is 0): the game's table has no entry for it, so it
/// announces nothing.
pub const UNNAMED: &str = game::UNNAMED;

/// One district.
#[derive(Clone, Debug, PartialEq)]
pub struct District {
    /// The name the overlay knows it by, from the game's own record (`JACKSON_HEIGHTS`); an edited name does not
    /// change it.
    pub record: String,
    /// The name the game uses for it: [`District::record`]'s, or the one the overlay gives.
    pub name: String,
    /// The name's hash (+0x30).
    pub hash: u32,
    /// Whether the name is one of the game's thirteen (only those announce anything).
    pub known: bool,
    /// The outline the game tests, closed (the first point is not repeated). With no polygon, the box's four corners.
    pub outline: Vec<Vec2>,
    /// Whether the outline is the record's polygon (false: its ground box).
    pub polygon: bool,
    /// The record's height (+0x14), where the layer draws the outline.
    pub z: f32,
    /// The ground box (+0x20, +0x28).
    pub min: Vec2,
    pub max: Vec2,
    /// The middle of the outline's area, where the layer writes the name.
    pub centre: Vec2,
    /// The area inside the outline, in square metres.
    pub area: f32,
    /// The bit the neighbourhood line is kept by (0x52573C), 0 for a name outside the table.
    pub bit: u32,
    /// The record the game builds for it unedited: what the overlay's guards are written against.
    pub original: Vec<u8>,
}

/// The middle and the size of the area inside `outline` (a degenerate one: the middle of its box, 0).
fn middle(outline: &[Vec2], min: Vec2, max: Vec2) -> (Vec2, f32) {
    let (mut a2, mut c) = (0.0f32, Vec2::ZERO);
    // Measured from a corner: far from the origin the products would lose the area's digits.
    let o = outline.first().copied().unwrap_or(min);
    for (i, p) in outline.iter().enumerate() {
        let (p, q) = (*p - o, outline[(i + 1) % outline.len()] - o);
        let w = p.perp_dot(q);
        a2 += w;
        c += (p + q) * w;
    }
    (if a2.abs() > 1e-3 { o + c / (3.0 * a2) } else { (min + max) * 0.5 }, a2.abs() * 0.5)
}

impl District {
    /// Whether the game's zone test (box, then polygon) holds the ground point `at`.
    pub fn contains(&self, at: Vec2) -> bool {
        in_outline(&self.outline, self.min, self.max, at)
    }

    /// What the game does with the district, in words (shown in the panel).
    pub fn effect(&self) -> &'static str {
        if self.known {
            "Driving in shows this name on the screen, and can start Rachel's line for the neighbourhood (career stage 2 on)."
        } else {
            "It carries no name from the game's table, so driving in shows and says nothing."
        }
    }

    /// The district as a built record gives it ([`game::original_record`]).
    fn of(name: &str, original: &[u8], record: &[u8], z: f32) -> District {
        let word = rec::read(rec::field(rec::DISTRICT, "name").expect("a district field"), record) as usize;
        // The game's name for it; a record without one keeps the overlay's word for it.
        let own = name.split('#').next().unwrap_or(name);
        let hash = match word {
            0 => own.strip_prefix("ZONE_").and_then(|h| u32::from_str_radix(h, 16).ok()).unwrap_or(0),
            w => bin_hash(NAMES[w]),
        };
        let outline = game::corners_of(record);
        let min = outline.iter().copied().reduce(Vec2::min).unwrap_or(Vec2::ZERO);
        let max = outline.iter().copied().reduce(Vec2::max).unwrap_or(Vec2::ZERO);
        let (centre, area) = middle(&outline, min, max);
        District {
            record: name.to_string(),
            name: match word {
                0 if NAMES.contains(&own) => UNNAMED.to_string(),
                0 => name.to_string(),
                w => NAMES[w].to_string(),
            },
            hash,
            known: word != 0,
            outline,
            polygon: true,
            z,
            min,
            max,
            centre,
            area,
            bit: NEIGHBOURHOODS.iter().find(|n| word != 0 && n.0 == NAMES[word]).map_or(0, |n| n.1),
            original: original.to_vec(),
        }
    }

    /// The district of a built record alone (the command line's; the height is not in it).
    pub fn of_record(record: &[u8]) -> District {
        District::of(&rec::record_name(rec::DISTRICT, record), record, record, 0.0)
    }

    /// The district as the overlay `file` leaves it (an entry whose guard does not match this install is left out,
    /// as the game does).
    pub fn with(&self, file: &File) -> District {
        let mut stack = Stack::new();
        stack.push("", file.clone());
        let mut record = self.original.clone();
        stack.apply(rec::DISTRICT, &mut record);
        if record == self.original {
            return self.clone();
        }
        let d = District::of(&self.record, &self.original, &record, self.z);
        // A changed name alone leaves the record's own shape.
        District { polygon: self.polygon || d.outline != self.outline, ..d }
    }

    /// Whether `file` says anything about the district.
    pub fn edited(&self, file: &File) -> bool {
        file.entries.iter().any(|e| e.record == self.record)
    }

    fn set(&self, file: &mut File, key: &str, value: f64) -> Result<(), String> {
        let f = rec::field(rec::DISTRICT, key).ok_or_else(|| format!("a district has no {key}"))?;
        file.set(&self.record, key, value, Some(rec::read(f, &self.original))).map_err(|r| r.message)
    }

    /// `file` with `corners` as the district's whole outline: only what differs from the original is in it.
    pub fn plan_outline(&self, file: &File, corners: &[Vec2]) -> Result<File, String> {
        if corners.len() < MIN_CORNERS {
            return Err(format!("A district needs at least {MIN_CORNERS} corners"));
        }
        if corners.len() > MAX_CORNERS {
            return Err(format!("The game reads at most {MAX_CORNERS} corners of a district"));
        }
        let mut out = file.clone();
        out.entries.retain(|e| e.record != self.record || !is_outline(&e.field));
        self.set(&mut out, "points", corners.len() as f64)?;
        for (k, p) in corners.iter().enumerate() {
            self.set(&mut out, &corner_key(k, 'x'), f64::from(p.x))?;
            self.set(&mut out, &corner_key(k, 'y'), f64::from(p.y))?;
        }
        Ok(out)
    }

    fn corner(&self, outline: &[Vec2], k: usize) -> Result<(), String> {
        if k < outline.len() {
            return Ok(());
        }
        Err(format!("{} has {} corners, no corner {}", self.record, outline.len(), k + 1))
    }

    /// `file` with corner `k` (from 0) at `to`.
    pub fn plan_move(&self, file: &File, k: usize, to: Vec2) -> Result<File, String> {
        let mut c = self.with(file).outline;
        self.corner(&c, k)?;
        c[k] = to;
        self.plan_outline(file, &c)
    }

    /// `file` with a new corner after corner `k`, at `at` (None: halfway to the next one).
    pub fn plan_insert(&self, file: &File, k: usize, at: Option<Vec2>) -> Result<File, String> {
        let mut c = self.with(file).outline;
        self.corner(&c, k)?;
        let next = c[(k + 1) % c.len()];
        c.insert(k + 1, at.unwrap_or_else(|| rounded((c[k] + next) * 0.5)));
        self.plan_outline(file, &c)
    }

    /// `file` without corner `k`.
    pub fn plan_remove(&self, file: &File, k: usize) -> Result<File, String> {
        let mut c = self.with(file).outline;
        self.corner(&c, k)?;
        c.remove(k);
        self.plan_outline(file, &c)
    }

    /// `file` with the name `name`: one of [`NAMES`] in any case, `none` for no name.
    pub fn plan_name(&self, file: &File, name: &str) -> Result<File, String> {
        let f = rec::field(rec::DISTRICT, "name").expect("a district field");
        let v = rec::parse_text(f, &name.trim().replace(' ', "_"))?;
        let mut out = file.clone();
        self.set(&mut out, "name", v)?;
        Ok(out)
    }

    /// `file` without the district's entries: it is the game's own again.
    pub fn plan_reset(&self, file: &File) -> File {
        let mut out = file.clone();
        out.entries.retain(|e| e.record != self.record);
        out
    }

    /// The district's name as people read it (`Jackson Heights` is the game's text; this is the record's word).
    pub fn title(&self) -> String {
        self.name.replace('_', " ")
    }
}

/// A position to the centimetre, as the window writes a dragged one.
pub fn rounded(p: Vec2) -> Vec2 {
    (p * 100.0).round() / 100.0
}

fn in_outline(outline: &[Vec2], min: Vec2, max: Vec2, at: Vec2) -> bool {
    if at.x < min.x || at.x > max.x || at.y < min.y || at.y > max.y {
        return false;
    }
    let mut inside = false;
    let Some(mut j) = outline.len().checked_sub(1) else { return true };
    for (i, a) in outline.iter().enumerate() {
        let b = outline[j];
        if (a.y > at.y) != (b.y > at.y) && at.x < (b.x - a.x) * (at.y - a.y) / (b.y - a.y) + a.x {
            inside = !inside;
        }
        j = i;
    }
    inside
}

/// The overlay as the mod's file has it (an empty or absent file is an empty overlay; an unreadable one says why).
pub fn read_overlay(text: &str) -> Result<File, String> {
    records::read(rec::DISTRICT, text)
}

/// The game's own districts of `root`'s free-roam region (no pack applied), in the file's order (the game takes the
/// first that holds a point).
pub fn load(root: &Path) -> Vec<District> {
    from(&RouteTriggers::original_zones(root))
}

/// The districts of kind-0x11 triggers.
pub fn from(zones: &[Trigger]) -> Vec<District> {
    game::names(zones)
        .iter()
        .zip(zones)
        .map(|(name, t)| {
            let record = game::original_record(t, name);
            let d = District::of(name, &record, &record, t.position.z);
            District { polygon: t.points > 0, min: t.min, max: t.max, ..d }
        })
        .collect()
}

/// How many points across its box a changed district is looked at with for what it covers.
const SAMPLES: usize = 72;
/// The smallest area (square metres) and share of the district a finding about what it covers is about.
const LEAST_AREA: f32 = 400.0;
const LEAST_SHARE: f32 = 0.01;

/// Whether the segments a-b and c-d cross between their ends.
fn cross(a: Vec2, b: Vec2, c: Vec2, d: Vec2) -> bool {
    let side = |p: Vec2, q: Vec2, r: Vec2| (q - p).perp_dot(r - p);
    side(a, b, c) * side(a, b, d) < 0.0 && side(c, d, a) * side(c, d, b) < 0.0
}

/// The first two edges of `outline` that cross, by the corner each starts at.
fn crossing(outline: &[Vec2]) -> Option<(usize, usize)> {
    let n = outline.len();
    let edge = |i: usize| (outline[i], outline[(i + 1) % n]);
    (0..n).flat_map(|i| (i + 1..n).map(move |j| (i, j))).find(|&(i, j)| {
        let ((a, b), (c, d)) = (edge(i), edge(j));
        cross(a, b, c, d)
    })
}

/// The points of a grid over the box `min`..`max`, with the area each stands for.
fn grid(min: Vec2, max: Vec2) -> (impl Iterator<Item = Vec2>, f32) {
    let step = (max - min) / SAMPLES as f32;
    let at = move |x: usize, y: usize| min + step * Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
    ((0..SAMPLES).flat_map(move |y| (0..SAMPLES).map(move |x| at(x, y))), step.x * step.y)
}

/// What is worth saying about the districts `file` edits, next to the game's own ones (`originals`, in the file's
/// order): an outline that crosses itself, ground two districts now share, ground that was in one and is in none, a
/// district that can no longer be entered, a name that is gone, and entries that do not fit this install. The game's
/// own overlaps and gaps are not findings. A file that edits no district has none.
pub fn checks(originals: &[District], file: &File) -> Vec<Check> {
    let mut out = Vec::new();
    let mut say = |level: Level, code: &'static str, at: Vec2, text: String| {
        out.push(Check { code: Some(code), ..Check::general(level, text, at) });
    };
    let mut stack = Stack::new();
    stack.push("this mod", file.clone());
    let names: Vec<String> = originals.iter().map(|d| d.record.clone()).collect();
    let zero = originals.first().map_or(Vec2::ZERO, |d| d.centre);
    for e in stack.unknown_records(&names) {
        say(
            Level::Warning,
            "district_unknown",
            zero,
            format!("The game has no district {}: its {} is left out", e.entry.record, e.entry.field),
        );
    }
    let now: Vec<District> = originals.iter().map(|d| d.with(file)).collect();
    let first = |list: &[District], p: Vec2| list.iter().position(|d| d.contains(p));
    let mut changed = false;
    for (i, (d, was)) in now.iter().zip(originals).enumerate() {
        if !was.edited(file) {
            continue;
        }
        changed = true;
        let title = d.title();
        let mut record = was.original.clone();
        if let Some(s) = stack.apply(rec::DISTRICT, &mut record).first() {
            say(Level::Warning, "district_stale", d.centre, format!("{}: {}", was.record, s.refusal.message));
        }
        if was.known && !d.known {
            say(
                Level::Info,
                "district_unnamed",
                d.centre,
                format!("{} has no name now: driving in shows and says nothing", was.record),
            );
        }
        if d.outline == was.outline {
            continue;
        }
        if let Some((a, b)) = crossing(&d.outline) {
            say(
                Level::Warning,
                "district_crossing",
                d.outline[a],
                format!(
                    "The outline of {title} crosses itself (the edges after corners {} and {}): the game leaves the part between out",
                    a + 1,
                    b + 1
                ),
            );
        }
        // What the new outline covers: the first district of the file that holds a point is the player's.
        let (points, cell) = grid(d.min, d.max);
        let mut shared: Vec<(usize, usize, Vec2)> = Vec::new();
        let (mut inside, mut taken) = (0usize, 0usize);
        for p in points.filter(|p| d.contains(*p)) {
            inside += 1;
            taken += usize::from(first(&now, p).is_some_and(|k| k < i));
            for (k, o) in now.iter().enumerate().filter(|(k, o)| *k != i && o.contains(p)) {
                // Shared in the game's own outlines too, or already said for the other one.
                if was.contains(p) && originals[k].contains(p) || k < i && o.outline != originals[k].outline {
                    continue;
                }
                match shared.iter_mut().find(|s| s.0 == k) {
                    Some(s) => s.1 += 1,
                    None => shared.push((k, 1, p)),
                }
            }
        }
        let least = LEAST_AREA.max(d.area * LEAST_SHARE);
        if d.area < 1.0 {
            say(
                Level::Warning,
                "district_empty",
                d.centre,
                format!("The outline of {title} encloses no ground: it can never be entered"),
            );
            continue;
        }
        if inside > 0 && taken == inside {
            say(
                Level::Warning,
                "district_covered",
                d.centre,
                format!("{title} lies wholly under districts the game looks at first: it can never be entered"),
            );
        }
        for (k, n, p) in shared.into_iter().filter(|s| s.1 as f32 * cell >= least) {
            let (a, b) = if k < i { (k, i) } else { (i, k) };
            say(
                Level::Warning,
                "district_overlap",
                p,
                format!(
                    "{} and {} share about {} of ground: the game takes {} there",
                    now[a].title(),
                    now[b].title(),
                    ground(n as f32 * cell),
                    now[a].title()
                ),
            );
        }
        let (points, cell) = grid(was.min, was.max);
        let lost: Vec<Vec2> = points.filter(|p| was.contains(*p) && first(&now, *p).is_none()).collect();
        if lost.len() as f32 * cell >= LEAST_AREA.max(was.area * LEAST_SHARE) {
            say(
                Level::Warning,
                "district_gap",
                lost[lost.len() / 2],
                format!(
                    "About {} that were in {} are in no district now: the name shown last stays",
                    ground(lost.len() as f32 * cell),
                    was.record.replace('_', " ")
                ),
            );
        }
    }
    if changed {
        let mut c = Check::general(Level::Info, CANNOT_LOCK.into(), zero);
        (c.ok, c.at, c.code) = (true, None, Some("district_locks_nothing"));
        out.push(c);
    }
    out
}

/// What a district cannot do, said beside the findings.
pub const CANNOT_LOCK: &str =
    "The edited districts cannot lock the career: no event, shop, stage or barrier of the game asks for a district";

/// An area in words: square metres, or square kilometres from a tenth of one on.
fn ground(m2: f32) -> String {
    if m2 >= 100_000.0 { format!("{:.1} km²", m2 / 1e6) } else { format!("{:.0} m²", (m2 / 100.0).round() * 100.0) }
}

/// A moved, added or removed corner's history step.
pub fn step_label(d: &District, what: &str) -> String {
    format!("District {}: {what}", d.record)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn zone(name: &str, points: &[(f32, f32)], min: (f32, f32), max: (f32, f32)) -> Trigger {
        let mut polygon = [Vec2::ZERO; ob_assets::frontend::career::triggers::TRIGGER_POINTS];
        for (i, p) in points.iter().enumerate() {
            polygon[i] = Vec2::new(p.0, p.1);
        }
        Trigger {
            name: bin_hash(name),
            position: glam::Vec3::ZERO,
            gps: glam::Vec3::ZERO,
            min: Vec2::new(min.0, min.1),
            max: Vec2::new(max.0, max.1),
            polygon,
            points: points.len() as u8,
        }
    }

    #[test]
    fn a_district_takes_the_games_name_outline_and_test() {
        // An L-shaped district: the box covers its notch, the polygon does not.
        let l = zone(
            "EL_NORTE",
            &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0)],
            (0.0, 0.0),
            (20.0, 20.0),
        );
        let box_only = zone("AIRPORT", &[], (100.0, 100.0), (140.0, 120.0));
        let odd = zone("NOT_A_DISTRICT", &[], (0.0, 0.0), (1.0, 1.0));
        let d = from(&[l, box_only, odd]);
        assert_eq!((d[0].name.as_str(), d[0].known, d[0].polygon, d[0].bit), ("EL_NORTE", true, true, 0x10));
        assert_eq!((d[1].name.as_str(), d[1].polygon, d[1].outline.len()), ("AIRPORT", false, 4));
        assert!(!d[2].known && d[2].name.starts_with("ZONE_") && d[2].bit == 0);
        assert!((d[0].area - 300.0).abs() < 1e-3, "{}", d[0].area);
        assert!((d[1].area - 800.0).abs() < 1e-3 && d[1].centre == Vec2::new(120.0, 110.0));
        // The test is the game's: inside the box, then the polygon (even-odd).
        assert!(d[0].contains(Vec2::new(5.0, 15.0)) && !d[0].contains(Vec2::new(15.0, 15.0)));
        assert!(d[1].contains(Vec2::new(100.0, 100.0)) && !d[1].contains(Vec2::new(141.0, 110.0)));
        // It agrees with the game's own test on a grid of points.
        let t = zone(
            "EL_NORTE",
            &[(0.0, 0.0), (20.0, 0.0), (20.0, 10.0), (10.0, 10.0), (10.0, 20.0), (0.0, 20.0)],
            (0.0, 0.0),
            (20.0, 20.0),
        );
        for x in -2..24 {
            for y in -2..24 {
                let p = Vec2::new(x as f32 + 0.5, y as f32 + 0.5);
                assert_eq!(d[0].contains(p), t.contains(p), "{p}");
            }
        }
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn the_free_roam_districts_are_the_games_thirteen() {
        let root = crate::testkit::game_root();
        let d = load(&root);
        assert!(!d.is_empty());
        let brief: Vec<_> =
            d.iter().map(|d| (d.name.clone(), d.known, d.polygon, d.outline.len(), d.area as i32)).collect();
        assert!(d.iter().all(|d| d.area > 0.0 && d.outline.len() >= 3), "{brief:?}");
        // Thirteen records: twelve carry a name of the game's table of thirteen (both Beacon Hill and Coal Harbour
        // halves among them), one carries none (+0x30 = 0), so the game's table entry El Norte has no record.
        assert_eq!(d.len(), 13, "{brief:?}");
        let named: Vec<&str> = d.iter().filter(|d| d.known).map(|d| d.name.as_str()).collect();
        assert_eq!(named.len(), 12, "{named:?}");
        assert!(NEIGHBOURHOODS.iter().filter(|n| n.0 != "EL_NORTE").all(|(name, _)| named.contains(name)), "{named:?}");
        assert_eq!(
            d.iter().filter(|d| !d.known).map(|d| (d.name.as_str(), d.hash)).collect::<Vec<_>>(),
            [(UNNAMED, 0)]
        );
        assert!(d.iter().all(|d| d.record == d.name));
        // The game's own zone lookup and the layer's agree at every district's middle.
        let routes = RouteTriggers::load(&root);
        for dist in &d {
            let at = dist.centre;
            if dist.contains(at) {
                let first = routes.zone_at(at).map(|i| routes.zone_name(i));
                let mine = d.iter().find(|o| o.contains(at)).map(|o| o.hash);
                assert_eq!(first, mine, "{}", dist.name);
            }
        }
    }

    /// Two squares side by side (A first in the file) and a third away from them.
    fn town() -> Vec<District> {
        let sq = |x: f32| [(x, 0.0), (x + 100.0, 0.0), (x + 100.0, 100.0), (x, 100.0)];
        from(&[
            zone("AIRPORT", &sq(0.0), (0.0, 0.0), (100.0, 100.0)),
            zone("HOTELS", &sq(100.0), (100.0, 0.0), (200.0, 100.0)),
            zone("STADIUM", &sq(500.0), (500.0, 0.0), (600.0, 100.0)),
        ])
    }

    fn codes(d: &[District], f: &File) -> Vec<&'static str> {
        checks(d, f).iter().filter_map(|c| c.code).collect()
    }

    #[test]
    fn an_edit_holds_only_what_differs_and_goes_back_to_nothing() {
        let d = town();
        let empty = File::new(rec::DISTRICT);
        let moved = d[0].plan_move(&empty, 2, Vec2::new(90.0, 80.0)).unwrap();
        let keys: Vec<(&str, f64, Option<f64>)> =
            moved.entries.iter().map(|e| (e.field.as_str(), e.value, e.guard)).collect();
        assert_eq!(keys, [("p.2.x", 90.0, Some(100.0)), ("p.2.y", 80.0, Some(100.0))]);
        assert_eq!(d[0].with(&moved).outline[2], Vec2::new(90.0, 80.0));
        assert_eq!(d[0].plan_move(&moved, 2, Vec2::new(100.0, 100.0)).unwrap(), empty, "moved back: no entry");
        // A corner added halfway and taken out again leaves nothing.
        let five = d[0].plan_insert(&empty, 0, None).unwrap();
        assert_eq!(d[0].with(&five).outline[..3], [Vec2::ZERO, Vec2::new(50.0, 0.0), Vec2::new(100.0, 0.0)]);
        assert_eq!(d[0].with(&five).area, 10_000.0);
        assert_eq!(d[0].plan_remove(&five, 1).unwrap(), empty);
        let three = d[0].plan_remove(&empty, 3).unwrap();
        assert!(d[0].plan_remove(&three, 0).unwrap_err().contains("at least 3"));
        assert!(d[0].plan_move(&empty, 4, Vec2::ZERO).unwrap_err().contains("no corner 5"));
        let mut many = empty.clone();
        for _ in 0..12 {
            many = d[0].plan_insert(&many, 0, None).unwrap();
        }
        assert!(d[0].plan_insert(&many, 0, None).unwrap_err().contains("at most 16"));
        // The name: any case, spaces for underscores; the record keeps its own name.
        let named = d[0].plan_name(&moved, "coal harbour east").unwrap();
        let e = d[0].with(&named);
        assert_eq!((e.name.as_str(), e.record.as_str(), e.bit), ("COAL_HARBOUR_EAST", "AIRPORT", 0x800_0000));
        assert!(d[0].plan_name(&empty, "Gotham").unwrap_err().contains("is not one of"));
        let none = d[0].with(&d[0].plan_name(&empty, "none").unwrap());
        assert_eq!((none.name.as_str(), none.known, none.hash), (UNNAMED, false, 0));
        assert_eq!(d[0].plan_reset(&named), empty);
        // The file reads back as it is written.
        assert_eq!(read_overlay(&records::write(&named)).unwrap(), named);
    }

    #[test]
    fn the_checks_name_crossings_overlaps_gaps_and_dead_districts() {
        let d = town();
        let empty = File::new(rec::DISTRICT);
        assert!(checks(&d, &empty).is_empty(), "no edit: nothing to say");
        let always = "district_locks_nothing";
        // Only a name: the outline is the game's, nothing to say about ground.
        assert_eq!(codes(&d, &d[2].plan_name(&empty, "FINANCE").unwrap()), [always]);
        assert_eq!(codes(&d, &d[2].plan_name(&empty, "none").unwrap()), ["district_unnamed", always]);
        // Grown over the neighbour, and the neighbour grown back over it: said once each way.
        let over = d[0]
            .plan_outline(&empty, &[(0.0, 0.0), (150.0, 0.0), (150.0, 100.0), (0.0, 100.0)].map(Vec2::from))
            .unwrap();
        assert_eq!(codes(&d, &over), ["district_overlap", always]);
        let text = &checks(&d, &over)[0].text;
        assert!(
            text.contains("AIRPORT and HOTELS share about 5000 m²") && text.contains("takes AIRPORT there"),
            "{text}"
        );
        let both = d[1]
            .plan_outline(&over, &[(40.0, 0.0), (200.0, 0.0), (200.0, 100.0), (40.0, 100.0)].map(Vec2::from))
            .unwrap();
        assert_eq!(codes(&d, &both), ["district_overlap", always]);
        // Wholly under an earlier one.
        let under = d[2].plan_outline(&empty, &[(10.0, 10.0), (60.0, 10.0), (60.0, 60.0)].map(Vec2::from)).unwrap();
        let c = codes(&d, &under);
        assert!(c.contains(&"district_covered") && c.contains(&"district_gap"), "{c:?}");
        // Shrunk: what it leaves is in no district.
        let small = d[2].plan_move(&empty, 2, Vec2::new(550.0, 50.0)).unwrap();
        assert_eq!(codes(&d, &small), ["district_gap", always]);
        // A bow tie, and an outline with no ground.
        let tie = d[2]
            .plan_outline(&empty, &[(500.0, 0.0), (600.0, 100.0), (600.0, 0.0), (500.0, 100.0)].map(Vec2::from))
            .unwrap();
        assert_eq!(codes(&d, &tie)[0], "district_crossing");
        let flat = d[2].plan_outline(&empty, &[(500.0, 0.0), (550.0, 0.0), (600.0, 0.0)].map(Vec2::from)).unwrap();
        assert!(codes(&d, &flat).contains(&"district_empty"));
        // An entry of another install.
        let mut stale = empty.clone();
        stale.set("AIRPORT", "p.0.x", 5.0, Some(1.0)).unwrap();
        stale.set("GOTHAM", "p.0.x", 5.0, None).unwrap();
        assert_eq!(codes(&d, &stale), ["district_unknown", "district_stale", always]);
    }

    #[test]
    #[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
    fn an_unchanged_outline_written_whole_is_no_edit_on_the_games_districts() {
        let d = load(&crate::testkit::game_root());
        for x in &d {
            let f = x.plan_outline(&File::new(rec::DISTRICT), &x.outline).unwrap();
            assert!(f.entries.is_empty(), "{}", x.record);
            assert_eq!(x.with(&f), *x);
            // A corner pulled a kilometre away is a finding on the real map, unless it goes over ground no district holds
            // (Fort Union's to the north-east): one of the four ways always is.
            let found = [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)].into_iter().any(|(e, n)| {
                let f = x.plan_move(&f, 0, x.outline[0] + Vec2::new(e, n) * 1000.0).unwrap();
                checks(&d, &f).iter().any(|c| c.level == Level::Warning)
            });
            assert!(found, "{}", x.record);
        }
    }
}
