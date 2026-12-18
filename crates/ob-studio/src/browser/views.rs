//! The Browser's other viewers: the game's menus, fonts, animations, magazine covers, movies and speech lines,
//! listed and searched by name. The window's Browser chips and `browser menus|fonts|animations|magazines|movies|
//! speech` on the command line read the same [`Item`]s, so the same words give the same answer.
//!
//! * A **menu** is a front-end screen (an FEng package: `UI_Main`, `HUD_Drag` …) with its objects, resources and
//!   texts, and a preview: its quads laid out at the start of the screen's scripts, back to front.
//! * A **font** is a bitmap font of the language files: its glyph sheet and the glyphs' metrics, with a sample text
//!   set the way the game sets a string.
//! * An **animation** is a world animation of the loaded region: a shop door, a crane, a searchlight, a plane. The
//!   window plays one in the World view; the list says what it is made of.
//! * A **magazine cover** is a setup of the magazine screen: the backgrounds, mastheads, models and extras it
//!   picks from, and its cameras.
//! * A **movie** is a file of the game's MOVIES folder with its size, length and sound, and the rules the original
//!   plays it by (when it is asked for, which file it opens, how it is skipped). Nothing is decoded beyond the
//!   header.
//! * A **speech line** is one record of an entry of the speech banks (`SDATA/sdat.viv`), with its keys; the window
//!   plays one through the Browser's player on a click.
//!
//! What is read comes through [`super::media::Media`], so the tests give their own items and the game's files are
//! read by `GameMedia`.

use glam::Vec3;
use ob_formats::formats::fe_font_data::Font;

use super::Kind;

/// One thing the viewers list.
#[derive(Clone, Debug)]
pub struct Item {
    pub kind: Kind,
    /// The name shown and searched.
    pub name: String,
    /// The one line a row says under the name (also searched).
    pub line: String,
    /// What the detail shows: a label (a plain English word the window translates) and its value.
    pub facts: Vec<(&'static str, String)>,
    pub data: Data,
}

/// What an item is made of, for the viewer.
#[derive(Clone, Debug)]
pub enum Data {
    Menu(Menu),
    Font(FontSheet),
    Animation(Anim),
    Cover(Cover),
    Movie(Movie),
    Speech(Speech),
    Engine(Engine),
    Media(MediaFile),
}

/// A menu's preview: its quads on the 640 × 480 canvas, back to front.
#[derive(Clone, Debug, Default)]
pub struct Menu {
    pub quads: Vec<MenuQuad>,
    /// The texts the screen shows (an object's text or its label's line), in order.
    pub texts: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct MenuQuad {
    /// Upper left and lower right corners on the canvas.
    pub rect: [f32; 4],
    pub uv: [f32; 4],
    pub color: [f32; 4],
    /// The texture's hash (none: a flat colour).
    pub texture: Option<u32>,
    pub angle: f32,
}

/// A font: its glyphs and the texture they are cut from.
#[derive(Clone, Debug)]
pub struct FontSheet {
    pub font: Font,
    /// The texture of the glyph sheet (a hash the front end's textures hold).
    pub texture: Option<u32>,
}

impl FontSheet {
    /// The sample text's pen steps in font pixels: per character its glyph (none: no glyph in the font), the pen
    /// position it is drawn at and its offset, as the game sets a string (advance plus kerning after the previous
    /// character).
    pub fn set(&self, text: &str) -> Vec<(char, f32)> {
        let mut pen = 0.0;
        let mut previous = None;
        let mut out = Vec::new();
        for c in text.chars() {
            if let Some(g) = self.font.glyphs.get(&(c as u32)) {
                pen += previous.map_or(0.0, |p| g.kerning(p));
                out.push((c, pen));
                pen += g.advance;
            }
            previous = Some(c);
        }
        out
    }
}

/// Which kind of world animation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum AnimKind {
    /// Plays by itself (`World::loops`).
    Loop,
    /// A shop door: opens and closes with its shop (`World::doors`).
    Door,
}

#[derive(Clone, Debug)]
pub struct Anim {
    pub kind: AnimKind,
    /// Its index in the world's loops or doors.
    pub index: usize,
    pub parts: usize,
    /// The longest part's length in frames (30 frames a second at speed 1).
    pub frames: f32,
    /// Where it stands (x, y, z).
    pub origin: Vec3,
    /// The placements of its parts.
    pub placements: Vec<usize>,
}

/// A magazine cover's picks.
#[derive(Clone, Debug, Default)]
pub struct Cover {
    /// Each layer's choices: the layer's name and (texture hash, texture name).
    pub layers: Vec<(&'static str, Vec<(u32, String)>)>,
    pub cameras: usize,
    pub envmaps: Vec<String>,
}

/// A movie file.
#[derive(Clone, Debug, Default)]
pub struct Movie {
    pub file: Option<String>,
    pub how: String,
    pub bytes: u64,
    pub size: (u16, u16),
    pub frames: u32,
    pub fps: f32,
    /// (channels, rate Hz, samples) of its sound.
    pub audio: Option<(u8, u32, u32)>,
    /// The original's playback rules: a label and the rule.
    pub rules: Vec<(&'static str, String)>,
}

impl Movie {
    pub fn seconds(&self) -> f32 {
        if self.fps > 0.0 { self.frames as f32 / self.fps } else { 0.0 }
    }
}

/// A speech line: one record of an entry of a speech bank.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Speech {
    pub bank: String,
    /// The entry's id (low word of its key) and selector.
    pub entry: u32,
    pub selector: u16,
    pub record: usize,
    pub keys: Vec<u8>,
    pub bytes: u32,
}

/// An engine recording: what the bench plays and the rpm table the viewer draws.
#[derive(Clone, Debug, PartialEq)]
pub struct Engine {
    pub name: String,
    pub min_rpm: f32,
    pub max_rpm: f32,
    /// The rpm table: the sample position at each rpm step (the GIN's `rpm_positions`).
    pub positions: Vec<u32>,
    pub frames: u32,
}

/// One sound or movie file of the open mod.
#[derive(Clone, Debug, PartialEq)]
pub struct MediaFile {
    /// Relative to the mod folder (what `media remove --file` takes).
    pub rel: String,
    /// `sound`, `speech` or `movie`.
    pub kind: &'static str,
    /// The file plays and names a place the game has.
    pub plays: bool,
}

/// The open mod's sound and movie files ([`crate::media_files::list`]), checked against the game folder when there is one.
pub fn media(mod_dir: &std::path::Path, game: Option<&std::path::Path>) -> Vec<Item> {
    crate::media_files::list(mod_dir, game).iter().map(media_item).collect()
}

/// One file as a viewer item.
pub fn media_item(f: &crate::media_files::Item) -> Item {
    // The row says what the file holds, or that the game would not use it; its file name is in the facts (and searched).
    let line = match &f.problem {
        None => f.what.clone(),
        Some(_) => "the game would not use it".to_string(),
    };
    let mut facts = vec![
        ("Replaces", f.place.describe()),
        ("File", f.rel.clone()),
        ("Size", format!("{} bytes", f.bytes)),
        ("Holds", if f.what.is_empty() { "nothing that plays".into() } else { f.what.clone() }),
    ];
    facts.push(("Check", f.problem.clone().map_or_else(|| "plays; the game uses it".to_string(), |p| format!("the game would not use it: {p}"))));
    // A short name for the row (the facts and the commands say the long one).
    let name = match &f.place {
        crate::media_files::Place::Sound(ob_assets::mod_packs::sounds::Target::Bank(key, slot)) => format!("{key} #{slot}"),
        crate::media_files::Place::Sound(ob_assets::mod_packs::sounds::Target::Line(bank, e, r)) => format!("{bank} {e:#x} line {r}"),
        crate::media_files::Place::Movie(n) => format!("movie {n}"),
    };
    Item {
        kind: Kind::Media,
        name,
        line,
        facts,
        data: Data::Media(MediaFile { rel: f.rel.clone(), kind: f.place.kind(), plays: f.problem.is_none() }),
    }
}

/// The engine recordings of the game folder with the cars that play them ([`crate::engine_sounds::list`]).
pub fn engines(root: &std::path::Path) -> Vec<Item> {
    crate::engine_sounds::list(Some(root), None).into_iter().map(engine_item).collect()
}

/// One recording as a viewer item.
pub fn engine_item(r: crate::engine_sounds::Recording) -> Item {
    let h = &r.header;
    let used = crate::engine_sounds::cars_words(&r.used_by);
    let mut facts = vec![
        ("Rpm range", format!("{:.0}–{:.0} rpm", h.min_rpm, h.max_rpm)),
        ("Sample rate", format!("{} Hz", h.rate_hz)),
        ("Length", format!("{:.1} s", r.seconds())),
        ("Cycles", (h.cycle_starts.len().saturating_sub(1)).to_string()),
        ("Played by", if used.is_empty() { "no car (the game's choice)".into() } else { used.clone() }),
    ];
    if !r.assigned.is_empty() {
        facts.push(("Given by the mod to", crate::engine_sounds::cars_words(&r.assigned)));
    }
    Item {
        kind: Kind::Engines,
        name: r.name.clone(),
        line: format!("{:.0}–{:.0} rpm · {:.1} s", h.min_rpm, h.max_rpm, r.seconds()),
        facts,
        data: Data::Engine(Engine { name: r.name, min_rpm: h.min_rpm, max_rpm: h.max_rpm, positions: h.rpm_positions.clone(), frames: h.frames }),
    }
}

/// The items whose name or line holds every word of `text` (case ignored), in order.
pub fn find(all: &[Item], text: &str) -> Vec<usize> {
    let w: Vec<String> = text.split_whitespace().map(str::to_ascii_lowercase).collect();
    all.iter()
        .enumerate()
        .filter(|(_, it)| {
            // An engine recording is also found by the cars that play it (its facts).
            let cars = if matches!(it.kind, Kind::Engines | Kind::Media) { it.facts.iter().map(|f| f.1.as_str()).collect::<Vec<_>>().join(" ") } else { String::new() };
            let hay = format!("{} {} {cars}", it.name, it.line).to_ascii_lowercase();
            w.iter().all(|x| hay.contains(x.as_str()))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Whether `kind` is one of these viewers.
pub fn is_view(kind: Kind) -> bool {
    matches!(kind, Kind::Menus | Kind::Fonts | Kind::Animations | Kind::Magazines | Kind::Movies | Kind::Speech | Kind::Engines | Kind::Media)
}

// ---- menus -----------------------------------------------------------------------------------------------------

/// The menus of the front end's packages, by name. A package's preview is laid out with its scripts at their
/// starts (the zero-length INIT chained on) at `now` ms.
pub fn menus(assets: &ob_assets::frontend::assets::Assets, now: f32) -> Vec<Item> {
    use ob_assets::frontend::feng::state::ScreenState;
    use ob_menus::frontend::feng::Kind as FKind;
    use ob_menus::frontend::feng::layout::layout;
    let mut names: Vec<&String> = assets.packages.keys().collect();
    names.sort_by_key(|n| n.to_ascii_lowercase());
    names
        .into_iter()
        .map(|name| {
            let p = &assets.packages[name];
            let state = ScreenState { chain_init: true, ..Default::default() };
            let quads = layout(assets, p, &state, now);
            let mut texts: Vec<String> = Vec::new();
            for o in &p.objects {
                let t = o.label.and_then(|l| assets.strings.map.get(&l).cloned()).unwrap_or_else(|| o.text.clone());
                let t = t.replace('\n', " ");
                if !t.trim().is_empty() && !texts.contains(&t) {
                    texts.push(t);
                }
            }
            let images = p.objects.iter().filter(|o| matches!(o.kind, FKind::Image | FKind::ColoredImage | FKind::SimpleImage | FKind::MultiImage | FKind::AnimImage)).count();
            let strings = p.objects.iter().filter(|o| o.kind == FKind::String).count();
            let scripts: usize = p.objects.iter().map(|o| o.scripts.len()).sum();
            let line = format!("{} objects · {} buttons", p.objects.len(), p.buttons.len());
            let facts = vec![
                ("Package", p.name.clone()),
                ("File", p.path.clone()),
                ("Objects", p.objects.len().to_string()),
                ("Images", images.to_string()),
                ("Strings", strings.to_string()),
                ("Buttons", p.buttons.len().to_string()),
                ("Scripts", scripts.to_string()),
                ("Resources", p.resources.iter().map(|r| r.name.clone()).take(6).collect::<Vec<_>>().join(", ")),
            ];
            let quads = quads
                .iter()
                .map(|q| MenuQuad {
                    rect: [q.rect[0].x, q.rect[0].y, q.rect[1].x, q.rect[1].y],
                    uv: [q.uv[0].x, q.uv[0].y, q.uv[1].x, q.uv[1].y],
                    color: q.color,
                    texture: q.texture,
                    angle: q.angle,
                })
                .collect();
            Item { kind: Kind::Menus, name: name.clone(), line, facts, data: Data::Menu(Menu { quads, texts }) }
        })
        .collect()
}

// ---- fonts -----------------------------------------------------------------------------------------------------

/// The front end's fonts, by name.
pub fn fonts(assets: &ob_assets::frontend::assets::Assets) -> Vec<Item> {
    let mut v: Vec<&Font> = assets.fonts.values().collect();
    v.sort_by_key(|f| f.name.to_ascii_lowercase());
    v.into_iter()
        .map(|f| {
            let texture = assets.texture_for(&f.texture);
            let line = format!("{} glyphs · line {} px", f.glyphs.len(), f.line_height);
            let facts = vec![
                ("Name", f.name.clone()),
                ("Glyph sheet", f.texture.clone()),
                ("Glyphs", f.glyphs.len().to_string()),
                ("Line height", format!("{} px", f.line_height)),
                ("Sheet size", format!("{} × {}", f.texture_size[0], f.texture_size[1])),
            ];
            Item { kind: Kind::Fonts, name: f.name.clone(), line, facts, data: Data::Font(FontSheet { font: f.clone(), texture }) }
        })
        .collect()
}

// ---- animations ------------------------------------------------------------------------------------------------

/// The world animations of the loaded region: the self-playing ones and the shop doors.
pub fn animations(world: &ob_assets::world::World) -> Vec<Item> {
    let model = |placement: usize| -> Option<String> {
        let p = world.placements.get(placement)?;
        world.solids.get(p.solid).map(|s| s.name.clone())
    };
    let mut out = Vec::new();
    for (i, l) in world.loops.iter().enumerate() {
        let placements: Vec<usize> = l.pieces.iter().map(|p| p.placement).filter(|&p| p != usize::MAX).collect();
        let first = placements.iter().find_map(|&p| model(p)).unwrap_or_else(|| format!("animation {:#x}", l.id));
        let frames = l.pieces.iter().map(|p| p.length).fold(0.0, f32::max);
        let speed = if l.player.speed > 0.0 { l.player.speed } else { 1.0 };
        let secs = frames / 30.0 / speed;
        let origin = l.transform.w_axis.truncate();
        let line = format!("plays by itself · {} parts · {secs:.1} s", l.pieces.len());
        let facts = vec![
            ("Kind", "Plays by itself".to_string()),
            ("Id", format!("{:#x}", l.id)),
            ("Parts", l.pieces.len().to_string()),
            ("Length", format!("{frames:.0} frames · {secs:.1} s")),
            ("Stands at", format!("{:.0}, {:.0}, {:.0}", origin.x, origin.y, origin.z)),
            ("In this track", if l.active { "yes" } else { "not for this track" }.to_string()),
        ];
        out.push(Item {
            kind: Kind::Animations,
            name: first,
            line,
            facts,
            data: Data::Animation(Anim { kind: AnimKind::Loop, index: i, parts: l.pieces.len(), frames, origin, placements }),
        });
    }
    for (i, d) in world.doors.iter().enumerate() {
        let placements: Vec<usize> = d.pieces.iter().map(|p| p.0).collect();
        let first = placements.iter().find_map(|&p| model(p)).unwrap_or_else(|| "shop door".to_string());
        let origin = d.transform.w_axis.truncate();
        let secs = d.state.length / 30.0;
        let line = format!("shop door · {} slats · {secs:.1} s", d.pieces.len());
        let facts = vec![
            ("Kind", "Shop door: opens and closes with its shop".to_string()),
            ("Keys", format!("{:#x}, {:#x}", d.keys[0], d.keys[1])),
            ("Parts", d.pieces.len().to_string()),
            ("Length", format!("{:.0} frames · {secs:.1} s", d.state.length)),
            ("Stands at", format!("{:.0}, {:.0}, {:.0}", origin.x, origin.y, origin.z)),
        ];
        out.push(Item {
            kind: Kind::Animations,
            name: format!("{first} (door)"),
            line,
            facts,
            data: Data::Animation(Anim { kind: AnimKind::Door, index: i, parts: d.pieces.len(), frames: d.state.length, origin, placements }),
        });
    }
    out.sort_by(|a, b| a.name.cmp(&b.name));
    out
}

// ---- magazine covers -------------------------------------------------------------------------------------------

/// The cover names the streaming textures tell (`<MAG>_MASTHEAD_nn` → `MAG`), by the hash of the setup name
/// (`MAGAZINE_SETUP_<MAG>`).
pub fn cover_names<'a>(texture_names: impl Iterator<Item = &'a str>) -> Vec<(u32, String)> {
    let mut v: Vec<(u32, String)> = texture_names
        .filter_map(|n| {
            let up = n.to_ascii_uppercase();
            let mag = up.split("_MASTHEAD_").next().filter(|m| m.len() < up.len())?;
            Some((ob_formats::formats::hash::bin_hash(&format!("MAGAZINE_SETUP_{mag}")), mag.to_string()))
        })
        .collect();
    v.sort();
    v.dedup();
    v
}

/// The magazine covers of the front end's setups; `texture_name` gives a texture's name by hash.
pub fn covers(
    mags: &ob_formats::formats::magazines::Magazines,
    names: &[(u32, String)],
    texture_name: &dyn Fn(u32) -> Option<String>,
) -> Vec<Item> {
    mags.setups
        .iter()
        .map(|s| {
            let name = names.iter().find(|n| n.0 == s.hash).map_or_else(|| format!("{:#010x}", s.hash), |n| n.1.clone());
            let layer = |title: &'static str, hashes: &[u32], count: u32| {
                let list: Vec<(u32, String)> = hashes
                    .iter()
                    .take(count.max(1) as usize)
                    .filter(|&&h| h != 0)
                    .map(|&h| (h, texture_name(h).unwrap_or_else(|| format!("{h:#010x}"))))
                    .collect();
                (title, list)
            };
            let layers = vec![
                layer("Backgrounds", &s.layers[0], s.counts[0]),
                layer("Mastheads", &s.layers[1], s.counts[1]),
                layer("Models", &s.layers[2], s.counts[2]),
                layer("Extras", &s.layers[3], s.counts[3]),
            ];
            let envmaps: Vec<String> = s
                .envmaps
                .iter()
                .map(|h| mags.envmap(*h).map_or_else(|| format!("{h:#010x}"), |e| e.name.clone()))
                .collect();
            let n: usize = layers.iter().map(|l| l.1.len()).sum();
            let line = format!("{n} pictures · {} {}", s.cameras.len(), if s.cameras.len() == 1 { "camera" } else { "cameras" });
            let mut facts = vec![("Setup", format!("{:#010x}", s.hash))];
            for (t, l) in &layers {
                facts.push((*t, l.len().to_string()));
            }
            facts.push(("Cameras", s.cameras.len().to_string()));
            facts.push(("Environment maps", envmaps.join(", ")));
            Item {
                kind: Kind::Magazines,
                name,
                line,
                facts,
                data: Data::Cover(Cover { layers, cameras: s.cameras.len(), envmaps }),
            }
        })
        .collect()
}

// ---- movies ----------------------------------------------------------------------------------------------------

/// Where the original asks for a movie, by its name (docs/formats/movies-replays.md).
pub fn movie_when(name: &str) -> &'static str {
    use ob_assets::game_assets::{BOOT_MOVIES, Group};
    if BOOT_MOVIES.iter().any(|b| b.eq_ignore_ascii_case(name)) {
        return "At the game's start, one after the other: blank, ealogo, THX_logo_fr, PSA, FMVOpening";
    }
    match name.to_ascii_lowercase().as_str() {
        "scene01" => "A new career's start (UI_StartCareer), once; D-Day starts after it",
        "scene05" | "scene06" => "The first visit to a shop",
        "drifttut" => "After Scene20 when the career asks for a tutorial (queue mode 1)",
        "upperclass" => "After Scene07 (queue mode 4), a neighbourhood's flyby",
        _ => match Group::of_movie(name) {
            Group::Story => "A career event's movie (the race dialog's or Return to Explore Mode's)",
            Group::Tutorials => "An event's tutorial, from the career event's record",
            Group::Neighbourhoods => "A neighbourhood's flyby (queue mode 4)",
            _ => "Where the game asks for it",
        },
    }
}

/// The movies the game asks for (`game_assets::wanted_movies`) and what the installed MOVIES folder holds for
/// each, in the language `language`.
pub fn movies(root: &std::path::Path, language: &str) -> Vec<Item> {
    use ob_assets::game_assets::{how_words, resolve_movie_for};
    let sub = |name: &str| -> Option<usize> {
        let dir = ob_core::game_fs::find(root, &format!("SUBTITLES/{name}"))?;
        ob_asset_format::text_files::cue_count(&dir)
    };
    ob_assets::game_assets::wanted_movies()
        .into_iter()
        .map(|name| {
            let r = resolve_movie_for(root, name, language);
            let mut m = Movie { how: how_words(&r.how), ..Movie::default() };
            if let Some(path) = &r.file {
                m.file = path.file_name().map(|n| n.to_string_lossy().into_owned());
                m.bytes = std::fs::metadata(path).map(|d| d.len()).unwrap_or(0);
                if let Some(h) = read_header(path) {
                    m.size = (h.0.width, h.0.height);
                    m.frames = h.0.frames;
                    m.fps = h.0.fps();
                    m.audio = h.1.map(|a| (a.channels, a.rate, a.samples));
                }
            }
            let built = ob_assets::movie::file_name(name);
            m.rules = vec![
                ("Plays", movie_when(name).to_string()),
                (
                    "Opens",
                    format!(
                        "{built} (the name the original builds); {}",
                        match r.file_name() {
                            Some(f) if f.eq_ignore_ascii_case(&built) => "the file is there".to_string(),
                            Some(f) => format!("not there: this game opens {f} instead, the original would skip the movie"),
                            None => "no file: the original ends the screen at once and plays nothing".to_string(),
                        }
                    ),
                ),
                ("Skip", "Enter or the Start key skips it once the screen has run 0.5 s; Back does nothing".to_string()),
                (
                    "Subtitles",
                    match sub(name) {
                        Some(n) => format!("{n} lines in SUBTITLES, none shown: this edition's region does not show subtitles"),
                        None => "none shown".to_string(),
                    },
                ),
                ("Picture", "VP6 video drawn on the movie object, 640 × 432 at the centre of the screen; sound EA-XA".to_string()),
            ];
            let line = match &m.file {
                Some(_) => format!("{:.1} s · {} × {}", m.seconds(), m.size.0, m.size.1),
                None => "not in this game folder".to_string(),
            };
            let mut facts = vec![("Group", ob_assets::game_assets::Group::of_movie(name).words().to_string()), ("File", m.file.clone().unwrap_or_else(|| "none".into()))];
            if m.file.is_some() {
                facts.push(("Length", format!("{:.1} s · {} frames at {:.2} a second", m.seconds(), m.frames, m.fps)));
                facts.push(("Picture size", format!("{} × {}", m.size.0, m.size.1)));
                facts.push(("File size", format!("{:.1} MB", m.bytes as f64 / 1048576.0)));
                if let Some((c, r, s)) = m.audio {
                    facts.push(("Sound", format!("{c} channel(s) · {r} Hz · {:.1} s", s as f32 / r.max(1) as f32)));
                }
            }
            Item { kind: Kind::Movies, name: name.to_string(), line, facts, data: Data::Movie(m) }
        })
        .collect()
}

/// A movie file's header and its sound's, read from the first chunks only.
fn read_header(path: &std::path::Path) -> Option<(ob_formats::formats::movie::Header, Option<ob_formats::formats::movie::AudioHeader>)> {
    use std::io::Read;
    let mut f = std::fs::File::open(path).ok()?;
    let mut head = Vec::new();
    // The header and the sound header come before the first frames.
    f.by_ref().take(64 * 1024).read_to_end(&mut head).ok()?;
    ob_formats::formats::movie::read_headers(&head)
}

// ---- speech ----------------------------------------------------------------------------------------------------

/// The speech lines of a bank (`bank` its name: `UG2_Speech`, `nisaudio`).
pub fn speech(name: &str, bank: &ob_audio::audio::speech::Bank) -> Vec<Item> {
    let mut out = Vec::new();
    for e in &bank.entries {
        for (r, (_, keys)) in e.records.iter().enumerate() {
            let size = e.range(r).map_or(0, |x| x.1);
            let s = Speech { bank: name.to_string(), entry: u32::from(e.id), selector: e.selector, record: r, keys: keys.clone(), bytes: size };
            let key_words = keys.iter().map(|k| format!("{k:02x}")).collect::<Vec<_>>().join(" ");
            let facts = vec![
                ("Bank", name.to_string()),
                ("Entry", format!("{:#06x}", e.id)),
                ("Selector", e.selector.to_string()),
                ("Line", format!("{} of {}", r + 1, e.records.len())),
                ("Keys", key_words.clone()),
                ("Size", format!("{size} bytes")),
            ];
            out.push(Item {
                kind: Kind::Speech,
                name: format!("{name} {:04X} · line {}", e.id, r + 1),
                line: format!("{size} bytes · keys {key_words}"),
                facts,
                data: Data::Speech(s),
            });
        }
    }
    out
}

/// Items made by hand for the tests of the command line and the window (not part of any program): two menus, a
/// font, two covers, two movies and three speech lines, with the pictures [`sample_pictures`] gives them.
#[doc(hidden)]
pub fn sample(kind: Kind) -> Vec<Item> {
    let quad = |rect: [f32; 4], color: [f32; 4], texture: Option<u32>| MenuQuad { rect, uv: [0.0, 0.0, 1.0, 1.0], color, texture, angle: 0.0 };
    match kind {
        Kind::Menus => ["UI_Main", "HUD_Drag"]
            .into_iter()
            .enumerate()
            .map(|(n, name)| Item {
                kind,
                name: name.into(),
                line: format!("{} objects · {} buttons", 4 + n, 2),
                facts: vec![("Package", format!("{name}.fng")), ("Objects", (4 + n).to_string()), ("Buttons", "2".into())],
                data: Data::Menu(Menu {
                    quads: vec![
                        quad([0.0, 0.0, 640.0, 480.0], [0.1, 0.1, 0.2, 1.0], None),
                        quad([80.0, 120.0, 400.0, 260.0], [1.0, 1.0, 1.0, 1.0], Some(0xA1)),
                        quad([420.0, 300.0, 600.0, 340.0], [0.9, 0.7, 0.1, 1.0], None),
                    ],
                    texts: vec!["Race".into(), "Garage".into()],
                }),
            })
            .collect(),
        Kind::Fonts => {
            let glyph = |x: f32| ob_formats::formats::fe_font_data::Glyph { width: 8.0, height: 12.0, x, y: 0.0, x_offset: 0.0, y_offset: 0.0, advance: 9.0, kerning: vec![] };
            let glyphs = [('T', 0.0), ('H', 10.0), ('E', 20.0), (' ', 30.0)].into_iter().map(|(c, x)| (c as u32, glyph(x))).collect();
            let font = Font { name: "ConduitMdITC_TT21i".into(), texture: "conduit".into(), line_height: 14.0, texture_size: [64.0, 32.0], glyphs };
            vec![Item {
                kind,
                name: font.name.clone(),
                line: "4 glyphs · line 14 px".into(),
                facts: vec![("Name", font.name.clone()), ("Glyphs", "4".into())],
                data: Data::Font(FontSheet { font, texture: Some(0xB1) }),
            }]
        }
        Kind::Magazines => ["FHM", "ZOOM"]
            .into_iter()
            .map(|name| Item {
                kind,
                name: name.into(),
                line: "3 pictures · 2 cameras".into(),
                facts: vec![("Setup", "0x00001234".into()), ("Cameras", "2".into())],
                data: Data::Cover(Cover {
                    layers: vec![
                        ("Backgrounds", vec![(0xC1, format!("{name}_BG_01"))]),
                        ("Mastheads", vec![(0xC2, format!("{name}_MASTHEAD_01"))]),
                        ("Models", vec![(0xC3, format!("{name}_240SX_01"))]),
                    ],
                    cameras: 2,
                    envmaps: vec!["Showroom".into()],
                }),
            })
            .collect(),
        Kind::Movies => vec![
            Item {
                kind,
                name: "Scene01".into(),
                line: "4.0 s · 512 × 256".into(),
                facts: vec![("Group", "Story movies".into()), ("File", "Scene01_en.vp6".into())],
                data: Data::Movie(Movie {
                    file: Some("Scene01_en.vp6".into()),
                    how: "the English file".into(),
                    bytes: 1_500_000,
                    size: (512, 256),
                    frames: 100,
                    fps: 25.0,
                    audio: Some((2, 32000, 128_000)),
                    rules: vec![("Plays", movie_when("Scene01").into()), ("Skip", "Enter or the Start key skips it once the screen has run 0.5 s".into())],
                }),
            },
            Item {
                kind,
                name: "DragTut".into(),
                line: "not in this game folder".into(),
                facts: vec![("Group", "Tutorial movies".into()), ("File", "none".into())],
                data: Data::Movie(Movie { how: "no file".into(), rules: vec![("Plays", movie_when("DragTut").into())], ..Default::default() }),
            },
        ],
        Kind::Speech => (0..3)
            .map(|r| Item {
                kind,
                name: format!("UG2_Speech 1234 · line {}", r + 1),
                line: format!("{} bytes · keys 0{r} 04", 2048 + r * 512),
                facts: vec![("Bank", "UG2_Speech".into()), ("Entry", "0x1234".into())],
                data: Data::Speech(Speech { bank: "UG2_Speech".into(), entry: 0x1234, selector: 2, record: r, keys: vec![r as u8, 4], bytes: 2048 + r as u32 * 512 }),
            })
            .collect(),
        Kind::Media => [
            ("audio/sounds/FE/FE_MB/3.wav", "sound FE/FE_MB #3", "WAV, 22050 Hz, 1 channel, 0.3 s", None),
            ("movies/ealogo.webm", "movie ealogo", "AV1 1280x720, 25.00 fps, 2.0 s, sound opus 48000 Hz", None),
            ("audio/speech/nisaudio/0x4024_9.ogg", "speech nisaudio 0x4024 line 9", "", Some("the game has no speech bank `nisaudio` line 9")),
        ]
        .into_iter()
        .map(|(rel, place, what, bad)| {
            let f = crate::media_files::Item {
                place: crate::media_files::Place::Movie(place.into()),
                rel: rel.into(),
                path: rel.into(),
                bytes: 4096,
                what: what.into(),
                problem: bad.map(String::from),
            };
            let mut it = media_item(&f);
            it.name = place.into();
            it
        })
        .collect(),
        Kind::Engines => [("GIN_Mazda_RX7", 1597.0, 7239.0, "RX7, RX8"), ("GIN_Hummer", 900.0, 5600.0, "HUMMER")]
            .into_iter()
            .map(|(name, lo, hi, cars)| Item {
                kind,
                name: name.into(),
                line: format!("{lo:.0}–{hi:.0} rpm · 3.0 s"),
                facts: vec![("Rpm range", format!("{lo:.0}–{hi:.0} rpm")), ("Played by", cars.into())],
                data: Data::Engine(Engine {
                    name: name.into(),
                    min_rpm: lo,
                    max_rpm: hi,
                    positions: (0..=50).map(|i| i * 1900).collect(),
                    frames: 96_000,
                }),
            })
            .collect(),
        _ => Vec::new(),
    }
}

/// The pictures of [`sample`]: a flat colour for each hash it mentions.
#[doc(hidden)]
pub fn sample_pictures() -> Vec<(u32, super::media::Picture)> {
    [(0xA1u32, [200u8, 60, 60, 255]), (0xB1, [240, 240, 240, 255]), (0xC1, [40, 120, 200, 255]), (0xC2, [200, 160, 40, 255]), (0xC3, [60, 160, 90, 255])]
        .into_iter()
        .map(|(h, c)| (h, super::media::Picture { width: 4, height: 4, rgba: c.into_iter().cycle().take(64).collect() }))
        .collect()
}

#[cfg(test)]
mod tests;
