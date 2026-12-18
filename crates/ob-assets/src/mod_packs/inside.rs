//! "Look inside" (the launcher's Mods page): what a mod pack changes, read from its `pack.toml`, its map data and the
//! layer stack. Read only: nothing is mounted, written or switched on.

use std::collections::BTreeSet;

use ob_asset_format::modpack::{self, BaseId};

use ob_map::tools::map::format::PropEdit;

/// What a pack holds and how it stands among the packs that are on.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Inside {
    pub id: String,
    pub name: String,
    pub version: String,
    pub authors: Vec<String>,
    pub licence: Option<String>,
    pub description: String,
    /// The base sets it was made for ("any copy of the game" when it names none).
    pub made_for: String,
    /// The packs it needs.
    pub needs: Vec<String>,
    pub races: usize,
    pub moved: usize,
    pub deleted: usize,
    pub added: usize,
    /// The map regions its prop edits are in.
    pub regions: Vec<String>,
    pub textures: usize,
    /// Collision edits (walls and grounds drawn, faces taken out).
    pub collision: usize,
    /// Edits of the roads and their lanes.
    pub roads: usize,
    /// The cars it adds (`cars/added.toml`), each a copy of another car: `NAME (copy of CAR)`.
    pub added_cars: Vec<String>,
    /// The record overlays it brings (`records/<kind>.toml`): the kind, the records it changes and the values.
    pub overlays: Vec<(String, usize, usize)>,
    /// Each prop edit in words (for the edit report).
    pub prop_lines: Vec<String>,
    /// Each race in words.
    pub race_lines: Vec<String>,
    /// The textures it replaces, as `world:0x1A2B3C4D` / `car:…`.
    pub texture_ids: Vec<String>,
    /// Who made third-party assets in it (the credits in its provenance).
    pub credits: Vec<super::credits::Credit>,
    /// Where a converted pack came from (its provenance), when it was made by `modpack convert`.
    pub converted_from: Option<String>,
    /// It changes something a saved game depends on (the "affects play" tag; textures and looks alone do not).
    pub affects_play: bool,
    /// Why it cannot be used with the base set in use.
    pub refused: Option<String>,
    /// What it overrules or is overruled by among the packs that are on: (pack, it wins, values).
    pub clashes: Vec<(String, bool, usize)>,
    /// The pack's per-item fingerprints against its files (format 3 packs; None for older packs, which have none).
    pub items: Option<modpack::ItemReport>,
}

/// The tag lines of Look inside.
pub const AFFECTS_PLAY: &str = "Affects play: your saves record that it was on";
pub const LOOKS_ONLY: &str = "Looks only: your saves do not depend on it";

fn n(c: usize, one: &str, many: &str) -> String {
    if c == 1 { format!("1 {one}") } else { format!("{c} {many}") }
}

impl Inside {
    /// The lines the page shows.
    pub fn lines(&self) -> Vec<String> {
        let mut v = vec![format!("Version {}{}", self.version, if self.authors.is_empty() { String::new() } else { format!(" by {}", self.authors.join(", ")) })];
        if let Some(l) = &self.licence {
            v.push(format!("Licence {l}"));
        }
        if !self.description.trim().is_empty() {
            v.push(self.description.trim().to_string());
        }
        v.push(format!("Made for {}", self.made_for));
        v.push(if self.affects_play { AFFECTS_PLAY.into() } else { LOOKS_ONLY.into() });
        for c in &self.credits {
            v.push(format!("Credit: {}", c.line()));
        }
        if let Some(f) = &self.converted_from {
            v.push(format!("Provenance: converted from {f}"));
        }
        if let Some(r) = &self.items {
            if r.is_clean() {
                v.push(format!("Fingerprints: all {} items match", r.listed));
            } else {
                v.push(format!(
                    "Fingerprints: {} changed, {} missing, {} not listed",
                    r.changed.len(),
                    r.missing.len(),
                    r.added.len()
                ));
                v.extend(r.lines());
            }
        }
        if !self.needs.is_empty() {
            v.push(format!("Needs {}", self.needs.join(", ")));
        }
        let kinds: Vec<String> = [
            (self.races, "race", "races"),
            (self.moved, "moved prop", "moved props"),
            (self.deleted, "deleted prop", "deleted props"),
            (self.collision, "collision edit", "collision edits"),
            (self.roads, "road edit", "road edits"),
            (self.added, "added prop", "added props"),
            (self.textures, "texture", "textures"),
        ]
        .into_iter()
        .filter(|(c, ..)| *c > 0)
        .map(|(c, a, b)| n(c, a, b))
        .collect();
        let mut kinds = kinds;
        if !self.added_cars.is_empty() {
            kinds.push(n(self.added_cars.len(), "added car", "added cars"));
        }
        for (kind, records, values) in &self.overlays {
            kinds.push(format!(
                "{} {} on {} {kind} {}",
                values,
                if *values == 1 { "value" } else { "values" },
                records,
                if *records == 1 { "record" } else { "records" }
            ));
        }
        v.push(if kinds.is_empty() { "Changes nothing the game reads".into() } else { format!("Changes {}", kinds.join(", ")) });
        for c in &self.added_cars {
            v.push(format!("Adds car {c}"));
        }
        if !self.regions.is_empty() {
            v.push(format!("Regions {}", self.regions.join(", ")));
        }
        for (other, wins, c) in &self.clashes {
            v.push(format!("{} {other} ({})", if *wins { "Overrules" } else { "Overruled by" }, n(*c, "value", "values")));
        }
        if self.clashes.is_empty() {
            v.push("No clash with the packs that are on".into());
        }
        if let Some(r) = &self.refused {
            v.push(format!("Not usable: {r}"));
        }
        v
    }
}

/// The report for pack `id` against `base`; None when it is not installed.
pub fn inside(id: &str, base: Option<&BaseId>) -> Option<Inside> {
    let dir = super::mods_dir();
    let scan = modpack::scan(&dir);
    let p = scan.packs.iter().find(|p| p.id == id)?;
    Some(inside_of(p, base, true))
}

/// The report for the pack `p`, installed in the mods folder or not (a file the player was given: no order, so no
/// clashes with the packs that are on).
pub fn inside_of(p: &modpack::Installed, base: Option<&BaseId>, installed: bool) -> Inside {
    let (id, dir) = (p.id.as_str(), super::mods_dir());
    let m = &p.manifest;
    let mut out = Inside {
        id: id.into(),
        name: m.name.clone(),
        version: m.version.to_string(),
        authors: m.authors.clone(),
        licence: m.licence.clone(),
        description: m.description.clone(),
        needs: m.dependencies.keys().cloned().collect(),
        ..Default::default()
    };
    let bases: Vec<&str> = m.game_bases.iter().flatten().map(String::as_str).filter(|b| *b != "*").collect();
    out.made_for = if !bases.is_empty() {
        format!("base set {}", bases.join(", "))
    } else if m.game_fingerprint.as_ref().is_some_and(|f| !f.is_empty()) {
        "one copy of the game".into()
    } else {
        "any copy of the game".into()
    };
    out.refused = if installed {
        modpack::plan_with(&dir, base, &super::engine(), Some(id)).refused.into_iter().find(|(r, _)| r == id).map(|(_, why)| why)
    } else {
        modpack::check_base(m, base).err()
    };
    out.items = modpack::verify_items(p).ok().flatten();
    let prov = provenance_text(p);
    out.converted_from = prov.as_deref().and_then(converted_from);
    out.credits = prov.as_deref().map(super::credits::parse).unwrap_or_default();
    if let Ok(root) = super::materialize(p) {
        if let Ok(Some(map)) = super::content::read(&root) {
            out.races = map.races.len();
            out.collision = map.collision.len();
            out.roads = map.roads.len();
            out.race_lines = map
                .races
                .iter()
                .map(|r| {
                    let laps = if r.kind.loops() { format!(", {}", n(r.laps as usize, "lap", "laps")) } else { String::new() };
                    format!("{} ({}{laps}, {})", if r.name.trim().is_empty() { &r.id } else { r.name.trim() }, r.kind.name(), n(r.checkpoints.len(), "checkpoint", "checkpoints"))
                })
                .collect();
            let mut regions: BTreeSet<String> = ob_map::tools::map::roads::regions(&map.roads).into_iter().collect();
            for e in &map.props {
                match e {
                    PropEdit::Move { target, position, .. } => {
                        out.moved += 1;
                        out.prop_lines.push(format!(
                            "Moves {} in {} by {:.1} m",
                            target.solid,
                            target.region,
                            position.distance(target.at)
                        ));
                        regions.insert(target.region.clone());
                    }
                    PropEdit::Delete { target } => {
                        out.deleted += 1;
                        out.prop_lines.push(format!("Removes {} in {}", target.solid, target.region));
                        regions.insert(target.region.clone());
                    }
                    PropEdit::Add { region, solid, .. } => {
                        out.added += 1;
                        out.prop_lines.push(format!("Adds {solid} in {region}"));
                        regions.insert(region.clone());
                    }
                }
            }
            out.regions = regions.into_iter().collect();
        }
        out.affects_play = root_affects_play(m, super::content::read(&root).ok().flatten().as_ref(), &root);
        (out.added_cars, out.overlays) = cars_and_overlays(&root);
        let mut seen = BTreeSet::new();
        for car in [false, true] {
            for d in super::content::texture_dirs(&root, car) {
                for e in ob_core::dir_order::read_dir(d).into_iter().flatten().flatten() {
                    let path = e.path();
                    if path.extension().is_some_and(|x| x.eq_ignore_ascii_case("png"))
                        && let Some(stem) = path.file_stem().and_then(|n| n.to_str())
                    {
                        seen.insert((car, stem.to_ascii_lowercase()));
                    }
                }
            }
        }
        out.textures = seen.len();
        out.texture_ids = seen.iter().map(|(car, s)| format!("{}:{s}", if *car { "car" } else { "world" })).collect();
    }
    if installed {
        out.clashes = super::clash_pairs_with(base, Some(id))
        .into_iter()
        .filter_map(|(weaker, stronger, c)| {
            if stronger == id {
                Some((weaker, true, c))
            } else if weaker == id {
                Some((stronger, false, c))
            } else {
                None
            }
        })
        .collect();
    }
    out
}

/// Whether the pack in `root` (manifest `m`, map data `map`) changes something a saved game depends on: what its
/// manifest or map data say ([`super::sidecar::affects_play`]), or the files it brings that change what a profile
/// can own or how the game plays: add-on parts, added cars, record overlays and engine tables. The one check for the
/// save sidecar and Look inside, so a pack without the manifest flag is still tagged by what it holds.
pub(super) fn root_affects_play(
    m: &ob_asset_format::manifest::Manifest,
    map: Option<&ob_map::tools::map::format::MapMod>,
    root: &std::path::Path,
) -> bool {
    if super::sidecar::affects_play(m, map) || root.join(crate::car::addon_parts::FILE).is_file() || root.join(crate::car::addon_vinyls::FILE).is_file() {
        return true;
    }
    let (cars, overlays) = cars_and_overlays(root);
    !cars.is_empty()
        || !overlays.is_empty()
        || !ob_asset_format::engine_tables::load(&[(String::new(), root.to_path_buf())]).0.is_empty()
}

/// The cars a pack root adds and the record overlays it brings (those that read; a file that does not is left out).
fn cars_and_overlays(root: &std::path::Path) -> (Vec<String>, Vec<(String, usize, usize)>) {
    let cars = std::fs::read_to_string(root.join(crate::car::added::FILE))
        .ok()
        .and_then(|t| crate::car::added::read_declarations(&t, "").ok())
        .unwrap_or_default()
        .into_iter()
        .map(|c| format!("{} (copy of {})", c.name, c.copy_of))
        .collect();
    let mut overlays = Vec::new();
    for kind in ob_asset_format::records::KINDS {
        let Ok(bytes) = std::fs::read(root.join(format!("records/{kind}.toml"))) else { continue };
        let Ok(file) = ob_asset_format::records::parse(kind, &bytes) else { continue };
        let records: BTreeSet<&str> = file.entries.iter().map(|e| e.record.as_str()).collect();
        if !file.entries.is_empty() {
            overlays.push((kind.to_string(), records.len(), file.entries.len()));
        }
    }
    (cars, overlays)
}

/// The text of a pack's `provenance.toml` (a folder's file, or the entry in the pack file).
pub(super) fn provenance_text(p: &modpack::Installed) -> Option<String> {
    use ob_asset_format::bundle::{self, Bundle};
    let name = ob_map::tools::map::share::PROVENANCE;
    match &p.source {
        modpack::Source::Folder(d) => std::fs::read_to_string(d.join(name)).ok(),
        modpack::Source::File(f) => {
            let b = Bundle::open(f, bundle::Kind::PackFile).ok()?;
            let e = b.get(name)?;
            String::from_utf8(b.read(e).ok()?.into_owned()).ok()
        }
    }
}

/// `converted_from` of a `provenance.toml`: set when `modpack convert` made the pack.
fn converted_from(text: &str) -> Option<String> {
    let t: toml::Table = text.parse().ok()?;
    if t.get("converted").and_then(toml::Value::as_bool) != Some(true) {
        return None;
    }
    Some(t.get("converted_from").and_then(toml::Value::as_str).unwrap_or("an older mod").to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pack_root_reports_its_added_cars_and_record_overlays() {
        let d = std::env::temp_dir().join(format!("ob-inside-{}", std::process::id()));
        std::fs::create_dir_all(d.join("cars")).unwrap();
        std::fs::create_dir_all(d.join("records")).unwrap();
        std::fs::write(d.join("cars/added.toml"), "[[added]]\nname = \"OBCAR\"\ncopy_of = \"PEUGOT\"\n").unwrap();
        let set = |r: &str, f: &str, v: &str| format!("[[set]]\nrecord = \"{r}\"\nfield = \"{f}\"\nvalue = {v}\n\n");
        let head = |k: &str| format!("schema = \"ob.record-overlay/1.0\"\nkind = \"{k}\"\n\n");
        std::fs::write(d.join("records/car.toml"), head("car") + &set("OBCAR", "tyre.front.grip", "1.6") + &set("OBCAR", "tyre.rear.grip", "1.6")).unwrap();
        std::fs::write(d.join("records/event.toml"), head("event") + &set("S2_CIRCUIT_3", "purse", "450")).unwrap();
        let (cars, overlays) = cars_and_overlays(&d);
        assert_eq!(cars, ["OBCAR (copy of PEUGOT)"]);
        assert_eq!(overlays, [("car".to_string(), 1, 2), ("event".to_string(), 1, 1)]);
        let i = Inside { added_cars: cars, overlays, affects_play: true, made_for: "any".into(), ..Default::default() };
        let text = i.lines().join("\n");
        assert!(text.contains("Changes 1 added car, 2 values on 1 car record, 1 value on 1 event record"), "{text}");
        assert!(text.contains("Adds car OBCAR (copy of PEUGOT)") && text.contains(AFFECTS_PLAY) && !text.contains("nothing the game reads"), "{text}");
        let _ = std::fs::remove_dir_all(&d);
    }
}
