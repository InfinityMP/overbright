//! A Studio map mod as a mod pack file (`<id>-<version>.obpk`, layout.md §4): `pack.toml` first (manifest.md), then
//! the mod's content as kind files (placements, races, texture images: [`super::content`]) and the provenance the
//! `.zip` export writes too.

use std::path::{Path, PathBuf};

use ob_asset_format::manifest::{Container, Manifest};
use ob_asset_format::modpack::{self, BaseId};

use super::content;
use ob_map::tools::map::{share, store};

/// What the author chose for an export.
pub struct ExportOpts<'a> {
    pub version: semver::Version,
    /// An SPDX expression; without one the pack is `local-only` (a public pack needs a licence, `MAN.4`).
    pub licence: Option<&'a str>,
    /// The author said yes to textures made from the original game's pixels (the pack is then local-only).
    pub derived_ok: bool,
    /// The build line for the provenance.
    pub build: String,
}

/// What an export wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Exported {
    pub to: PathBuf,
    pub id: String,
    pub files: usize,
    pub bytes: u64,
}

pub fn q(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// What a pack file is made of (the parts the two writers, the export and the conversion, differ in).
pub struct Build<'a> {
    pub id: &'a str,
    pub name: &'a str,
    pub authors: &'a str,
    pub description: &'a str,
    pub origin: &'a str,
    pub share: &'a str,
    pub contents: Vec<&'static str>,
    pub affects_play: bool,
    /// The files other than `pack.toml` (logical path, bytes).
    pub files: Vec<(String, Vec<u8>)>,
    pub provenance: String,
}

/// Writes `b` to `to` (a `.obpk` path, or a folder in which `<id>-<version>.obpk` is made; an existing file is replaced).
pub fn write_pack(b: Build, to: &Path, base: Option<&BaseId>, o: &ExportOpts) -> Result<Exported, String> {
    // Per-item fingerprints (format 3, manifest.md §4.2): an items file beside the pack's files.
    // A file the game would not unpack from the installed pack is a writer's mistake, not a pack to ship.
    if let Some((path, _)) = b.files.iter().find(|f| !super::is_unpacked(&f.0)) {
        return Err(format!("{path}: the game does not read this file of a pack"));
    }
    let mut rest: Vec<(String, Vec<u8>)> = b.files;
    rest.push((share::PROVENANCE.into(), b.provenance.into_bytes()));
    let items = modpack::items_text(&rest);
    rest.push((modpack::ITEMS_FILE.into(), items.into_bytes()));
    let mut t = format!(
        "format = 3\nkind = \"mod\"\nid = {}\nname = {}\nversion = {}\n",
        q(b.id),
        q(b.name),
        q(&o.version.to_string())
    );
    if !b.authors.trim().is_empty() {
        t += &format!("authors = [{}]\n", q(b.authors.trim()));
    }
    if !b.description.trim().is_empty() {
        t += &format!("description = {}\n", q(b.description.trim()));
    }
    if let Some(l) = o.licence {
        t += &format!("licence = {}\n", q(l));
    }
    let env = crate::mod_packs::engine();
    t += &format!(
        "overbright = {}\norigin = \"{}\"\nshare = \"{}\"\n",
        q(&format!(">={}.{}", env.major, env.minor)),
        b.origin,
        b.share
    );
    t += &format!("contents = [{}]\n", b.contents.iter().map(|c| q(c)).collect::<Vec<_>>().join(", "));
    t += &format!("affects_play = {}\nitems = {}\n", b.affects_play, q(modpack::ITEMS_FILE));
    if let Some(x) = base {
        t += &format!("\n[game]\nbases = [{}]\nfingerprint = [{}]\n", q(&x.id), q(&x.identity));
    }
    Manifest::parse(t.as_bytes(), Container::Unknown).map_err(|e| format!("pack.toml: {e}"))?;
    let mut files: Vec<(String, Vec<u8>)> = vec![("pack.toml".into(), t.into_bytes())];
    files.extend(rest);
    let bytes = modpack::pack_file_bytes(&files).map_err(|e| e.to_string())?;
    let out = if to.extension().is_some_and(|e| e.eq_ignore_ascii_case(modpack::EXTENSION)) {
        to.to_path_buf()
    } else {
        to.join(modpack::file_name(b.id, &o.version))
    };
    if let Some(p) = out.parent() {
        std::fs::create_dir_all(p).map_err(|e| format!("{}: {e}", p.display()))?;
    }
    ob_core::platform::fs::write_atomic(&out, &bytes, true).map_err(|e| format!("{}: {e}", out.display()))?;
    Ok(Exported { to: out, id: b.id.to_string(), files: files.len(), bytes: bytes.len() as u64 })
}

/// `provenance.toml`: the export's, and for a converted legacy mod where it came from.
pub fn provenance_text(
    build: &str,
    derived: &[share::Derived],
    converted_from: Option<&str>,
    credits: &[super::credits::Credit],
) -> String {
    let mut t = share::provenance(build, derived);
    t.push_str(&super::credits::toml(credits));
    match converted_from {
        Some(from) => {
            t.replacen("\nformat = ", &format!("\nconverted = true\nconverted_from = {}\nformat = ", q(from)), 1)
        }
        None => t,
    }
}

/// The pack's texture images of a map mod's folder: `textures/<world|car>/<hash>.png` as image-only entries.
pub fn texture_files(dir: &Path) -> Result<Vec<(String, Vec<u8>)>, String> {
    let mut out = Vec::new();
    for d in ["world", "car"] {
        let Ok(rd) = ob_core::dir_order::read_dir(dir.join(store::TEXTURES).join(d)) else { continue };
        let mut names: Vec<_> = rd.flatten().collect();
        names.sort_by_key(|e| e.file_name());
        for e in names {
            let n = e.file_name().to_string_lossy().to_string();
            let Some(stem) = n.strip_suffix(".png").or_else(|| n.strip_suffix(".PNG")) else { continue };
            if let Some(path) = content::texture_path(d, stem)
                && e.file_type().is_ok_and(|t| t.is_file())
            {
                out.push((path, std::fs::read(e.path()).map_err(|x| format!("{n}: {x}"))?));
            }
        }
    }
    Ok(out)
}

/// Exports the map mod `<maps>/<folder>` to `to`: a `.obpk` path, or a folder in which `<id>-<version>.obpk` is
/// written (an existing file is replaced). `base`: the base set the pack is made for (its id and the copy of the game
/// it came from go into `[game]`), None for a pack that runs on any.
pub fn export_map_mod(
    maps: &Path,
    folder: &str,
    to: &Path,
    base: Option<&BaseId>,
    o: &ExportOpts,
) -> Result<Exported, String> {
    export_dir(&maps.join(folder), folder, to, base, o, None)
}

/// [`export_map_mod`] for the mod in `dir` (its pack id is `folder`).
pub fn export_mod_dir(
    dir: &Path,
    folder: &str,
    to: &Path,
    base: Option<&BaseId>,
    o: &ExportOpts,
) -> Result<Exported, String> {
    export_dir(dir, folder, to, base, o, None)
}

/// [`export_mod_dir`] with `converted_from`: where a legacy mod came from (the
/// provenance says so).
pub fn export_dir(
    dir: &Path,
    folder: &str,
    to: &Path,
    base: Option<&BaseId>,
    o: &ExportOpts,
    converted_from: Option<&str>,
) -> Result<Exported, String> {
    if !ob_asset_format::names::is_pack_id(folder) {
        return Err(format!("{folder} is not a pack id (a-z, 0-9, - and _)"));
    }
    let map = store::read_file(&dir.join(store::FILE)).map_err(|e| format!("{e:#}"))?;
    let derived = share::derived(dir);
    if !derived.is_empty() && !o.derived_ok {
        return Err(share::derived_warning(derived.len()));
    }
    let list = share::files(dir).map_err(|e| format!("{}: {e}", dir.display()))?;
    if list.len() >= share::MAX_FILES || list.iter().map(|f| f.size).sum::<u64>() > share::MAX_BYTES {
        return Err(format!("{folder} is too large to share"));
    }
    let name = if map.name.trim().is_empty() { folder } else { map.name.trim() };
    let mut files = content::write(&map);
    files.extend(texture_files(dir)?);
    // The HUD layout the mod carries (Studio's HUD view): the pack format's own file, kept when it reads.
    let hud = match std::fs::read_to_string(dir.join(crate::hud_layout::FILE)) {
        Ok(t) if crate::hud_layout::parse(&t).is_ok() => Some(t),
        _ => None,
    };
    if let Some(t) = &hud {
        files.push((crate::hud_layout::FILE.to_string(), t.clone().into_bytes()));
    }
    // The car builds the mod carries (docs/modding/car-builds.md): the format's own files, kept when they read.
    let builds = super::car_builds::build_files(dir, folder);
    let has_builds = !builds.is_empty();
    files.extend(builds);
    // The engine sounds the mod carries (Studio's Browser, Engine sounds): its recordings with their GINs and its
    // assignment, the format's own files, kept when they read (audio.md §3.3).
    let mut audio = engine_sound_files(dir);
    audio.extend(super::pack_carry::sound_files(dir));
    let has_audio = !audio.is_empty();
    files.extend(audio);
    // The added cars and record overlays the mod carries (Studio's Cars workspace and Data page).
    let (kept, has_cars, has_career) = car_and_record_files(dir);
    files.extend(kept);
    // The strings the mod changes or adds (Studio's Strings table, docs/modding/translations.md).
    let text = string_files(dir);
    let has_text = !text.is_empty();
    files.extend(text);
    let fonts = super::pack_carry::language_font_files(dir);
    // The animation files and the credits and save texts.
    let anim = super::pack_carry::anim_and_text_files(dir);
    let has_anim = anim.iter().any(|f| !f.0.starts_with("text/"));
    let has_text = has_text || !fonts.is_empty() || anim.iter().any(|f| f.0.starts_with("text/"));
    files.extend(anim);
    files.extend(fonts);
    // The engine table overrides (`tables/<name>.toml`) and the UI art (texture images, shared fonts) of the mod.
    let tables = super::pack_carry::table_files(dir);
    let has_tables = !tables.is_empty();
    files.extend(tables);
    let ui_art = super::pack_carry::ui_art_files(dir);
    let has_ui_art = !ui_art.is_empty();
    files.extend(ui_art);
    let movies = super::pack_carry::movie_files(dir);
    let has_movies = !movies.is_empty();
    files.extend(movies);
    let world = super::pack_carry::world_files(dir);
    let has_world = !world.is_empty();
    files.extend(world);
    let textures = files.iter().filter(|f| f.0.contains("/textures/images/")).count();
    let mut contents = Vec::new();
    if !map.props.is_empty() || !map.collision.is_empty() || !map.lamps.is_empty() || has_world {
        contents.push("world");
    }
    if !map.roads.is_empty() {
        contents.push("routes");
    }
    if !map.races.is_empty() {
        contents.push("races");
    }
    if textures > 0 {
        contents.push("textures");
    }
    if hud.is_some() || has_ui_art {
        contents.push("ui");
    }
    if has_audio {
        contents.push("audio");
    }
    if has_cars {
        contents.push("cars");
    }
    if has_career {
        contents.push("career");
    }
    if has_text {
        contents.push("text");
    }
    if has_anim {
        contents.push("anim");
    }
    if has_tables {
        contents.push("tables");
    }
    if has_movies {
        contents.push("movies");
    }
    let (origin, share_as) = if !derived.is_empty() {
        ("from-game-files", "local-only")
    } else if o.licence.is_some() {
        ("own-work", "public")
    } else {
        ("own-work", "local-only")
    };
    // Builds are of the cars family; a mod that adds its car names it once.
    if has_builds && !contents.contains(&"cars") {
        contents.push("cars");
    }
    let provenance = provenance_text(&o.build, &derived, converted_from, &super::credits::of_dir(dir));
    write_pack(
        Build {
            id: folder,
            name,
            authors: &map.author,
            description: &map.description,
            origin,
            share: share_as,
            contents,
            affects_play: !map.props.is_empty()
                || !map.races.is_empty()
                || !map.collision.is_empty()
                || !map.roads.is_empty()
                || has_audio
                || has_cars
                || has_career
                || has_tables,
            files,
            provenance,
        },
        to,
        base,
        o,
    )
}

/// The mod folder's added cars and record overlays that read, by logical path: `cars/added.toml` with the files of
/// each declared car's unit (`cars/<NAME>/`), and `records/<kind>.toml` for every kind the game applies. Returns the
/// files, whether the mod adds a car, and whether it changes career values. A file that does not read is left out
/// (Studio's checks name it); a declared car with no unit is kept as declared.
fn car_and_record_files(dir: &Path) -> (Vec<(String, Vec<u8>)>, bool, bool) {
    let mut out = Vec::new();
    let (mut cars, mut career) = (false, false);
    if let Ok(text) = std::fs::read_to_string(dir.join(crate::car::added::FILE))
        && let Ok(declared) = crate::car::added::read_declarations(&text, "export")
        && !declared.is_empty()
    {
        cars = true;
        out.push((crate::car::added::FILE.to_string(), text.into_bytes()));
        for car in &declared {
            // Only the unit's own files: sub-folders are not part of it.
            if !car.name.bytes().all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'_') {
                continue;
            }
            // The unit's folder is found as the game finds it when mounting: its name in any case. The pack names it
            // as declared.
            let unit = format!("cars/{}", car.name);
            let Some(folder) = unit_folder(&dir.join("cars"), &car.name) else { continue };
            let Ok(rd) = ob_core::dir_order::read_dir(&folder) else { continue };
            let mut names: Vec<_> = rd.flatten().filter(|e| e.path().is_file()).map(|e| e.file_name()).collect();
            names.sort();
            for n in names {
                let Some(n) = n.to_str().map(str::to_string) else { continue };
                if let Ok(b) = std::fs::read(folder.join(&n)) {
                    out.push((format!("{unit}/{n}"), b));
                }
            }
        }
    }
    // The add-on parts (docs/modding/add-on-parts.md): `cars/parts.toml`, kept when it reads and declares one.
    if let Ok(text) = std::fs::read_to_string(dir.join(crate::car::addon_parts::FILE))
        && crate::car::addon_parts::read_declarations(&text, "export").is_ok_and(|d| !d.is_empty())
    {
        cars = true;
        out.push((crate::car::addon_parts::FILE.to_string(), text.into_bytes()));
    }
    // The add-on vinyls (docs/modding/add-on-vinyls.md): `vinyls/vinyls.toml` with the pictures it can use.
    if let Ok(text) = std::fs::read_to_string(dir.join(crate::car::addon_vinyls::FILE))
        && let Ok(decls) = crate::car::addon_vinyls::read_declarations(&text, "export", dir)
        && !decls.is_empty()
    {
        cars = true;
        out.push((crate::car::addon_vinyls::FILE.to_string(), text.into_bytes()));
        for v in &decls {
            let Some(folder) = ob_core::dir_order::read_dir(dir.join(crate::car::addon_vinyls::IMAGES))
                .ok()
                .into_iter()
                .flatten()
                .flatten()
                .find(|e| e.file_name().to_string_lossy().eq_ignore_ascii_case(&v.id) && e.path().is_dir())
                .map(|e| e.path())
            else {
                continue;
            };
            let mut names: Vec<_> =
                ob_core::dir_order::read_dir(&folder).into_iter().flatten().flatten().filter(|e| e.path().is_file()).collect();
            names.sort_by_key(|e| e.file_name());
            for e in names {
                let n = e.file_name().to_string_lossy().to_string();
                if n.to_ascii_lowercase().ends_with(".png")
                    && let Ok(b) = std::fs::read(e.path())
                {
                    out.push((format!("{}/{}/{n}", crate::car::addon_vinyls::IMAGES, v.id.to_ascii_uppercase()), b));
                }
            }
        }
    }
    for kind in ob_asset_format::records::KINDS {
        let rel = format!("records/{kind}.toml");
        let Ok(bytes) = std::fs::read(dir.join(&rel)) else { continue };
        if ob_asset_format::records::parse(kind, &bytes).is_err() {
            continue;
        }
        match *kind {
            ob_asset_format::records::CAR | ob_asset_format::records::PART | ob_asset_format::records::PRESET => cars = true,
            _ => career = true,
        }
        out.push((rel, bytes));
    }
    (out, cars, career)
}

/// The folder of the added car `name`'s unit in `cars`: `cars/<name>` in any case (the exact name first).
fn unit_folder(cars: &Path, name: &str) -> Option<PathBuf> {
    let exact = cars.join(name);
    if exact.is_dir() {
        return Some(exact);
    }
    let mut found: Vec<PathBuf> = ob_core::dir_order::read_dir(cars)
        .ok()?
        .flatten()
        .filter(|e| e.file_name().to_str().is_some_and(|n| n.eq_ignore_ascii_case(name)) && e.path().is_dir())
        .map(|e| e.path())
        .collect();
    found.sort();
    found.into_iter().next()
}

/// The mod folder's string files that read, by logical path: `text/<language>/strings.toml` and
/// `text/<language>/language.toml` for each language folder whose key is a pack folder's (lower case). A file that
/// does not read is left out (Studio's checks name it); a language's fonts are not carried yet.
fn string_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    let Ok(rd) = ob_core::dir_order::read_dir(dir.join("text")) else { return Vec::new() };
    let mut keys: Vec<String> = rd
        .flatten()
        .filter(|e| e.path().is_dir())
        .filter_map(|e| e.file_name().to_str().map(str::to_string))
        .filter(|k| ob_asset_format::strings::valid_language_key(k))
        .collect();
    keys.sort();
    let mut out = Vec::new();
    for k in keys {
        if let Ok(t) = std::fs::read_to_string(super::strings::file_of(dir, &k))
            && ob_asset_format::strings::parse(&t).is_ok()
        {
            out.push((format!("text/{k}/strings.toml"), t.into_bytes()));
        }
        if let Ok(t) = std::fs::read_to_string(super::strings::language_file_of(dir, &k))
            && ob_asset_format::strings::parse_language(&t).is_ok()
        {
            out.push((format!("text/{k}/language.toml"), t.into_bytes()));
        }
    }
    out
}

/// The mod folder's engine-sound files that read (`ob_asset_format::engine_sounds`): each recording's TOML and GIN
/// and the assignment, by logical path. A file that does not read is left out (Studio's checks name it).
fn engine_sound_files(dir: &Path) -> Vec<(String, Vec<u8>)> {
    use ob_asset_format::engine_sounds as es;
    let (loaded, _) = es::load(&[(String::new(), dir.to_path_buf())]);
    let mut out = Vec::new();
    for (_, r, gin) in &loaded.recordings {
        if let (Ok(t), Ok(g)) = (std::fs::read(dir.join(es::RECORDINGS_DIR).join(format!("{}.toml", r.name))), std::fs::read(gin)) {
            out.push((format!("{}/{}.toml", es::RECORDINGS_DIR, r.name), t));
            out.push((format!("{}/{}", es::RECORDINGS_DIR, r.file), g));
        }
    }
    if !loaded.assignments.is_empty()
        && let Ok(t) = std::fs::read(dir.join(es::ASSIGNMENT_FILE))
    {
        out.push((es::ASSIGNMENT_FILE.to_string(), t));
    }
    out
}
