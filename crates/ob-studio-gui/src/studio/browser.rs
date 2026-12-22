//! The Browser workspace (docs/modding/studio.md, "Browser"; `ob://<mod>/@browser`, Ctrl+4): the game's models and
//! textures of the region the open mod is edited on, searched by name across kinds, each with where it is used.
//! The index and the search are `ob_studio::browser`; this is the page that shows them. It only reads: a result
//! is looked at here (a model's picture from the prop browser's thumbnail renderer, a texture's pixels as Looks
//! reads them) and taken to where it is worked on (a model to World, a texture to Looks on the Changes page).
//!
//! The focus runs over the page's lines: the kind chips, the filter chips of that kind, then the results.
//! ↑ ↓ / Tab move over them, ← → change a chip, Enter / A takes the result to its place; typing searches.

use std::collections::HashMap;

use egui::{Align2, Color32, Pos2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_studio::browse::{Filter, categories};
use ob_studio::browser::media::{self, GameMedia, Media};
use ob_studio::browser::views::AnimKind;
use ob_studio::browser::{Hit, Index, Kind, Query, Signature, TexFilter};

use super::changes::{small_button, thumb_image_at};
use super::draw;
use crate::editor::theme::{self, LABEL, TITLE, font, rgb, tokens};
use crate::editor::thumbs::Thumbs;
use ob_assets::world::World;
use super::words;

/// A result row's height (points).
pub const ROW_H: f32 = 34.0;
/// The picture in a row (points) and the preview in the viewer.
const PIC: f32 = 26.0;
const PREVIEW: f32 = 176.0;
/// The width from which a picture box has room for the words "No picture".
const NO_PICTURE_WORDS_MIN: f32 = 72.0;
/// Below this page width the viewer sits under the list, and the filters use their short names.
pub const WIDE_FROM: f32 = 820.0;
/// The most entries a "used by" list shows.
const LIST_MAX: usize = 6;
/// Texture pictures made per frame (the rest follow on the next).
const TEX_PER_FRAME: usize = 8;
/// A texture's thumbnail side (pixels) and its preview's.
const TEX_THUMB_PX: u32 = 48;
const TEX_PREVIEW_PX: u32 = 256;

/// What the window gives the page for a frame: the loaded region, and the prop thumbnails.
pub struct Source<'a> {
    pub region: &'a str,
    pub world: &'a World,
    /// The mod's own props (the index is made again when they change).
    pub mod_props: usize,
    /// The prop browser's pictures (None: models show no picture).
    pub thumbs: Option<&'a mut Thumbs>,
    /// The game folder, where the sounds and the language files are read from (None: they cannot be).
    pub game: Option<&'a std::path::Path>,
}

/// What the page asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Show a model in World: its first shown placement, when it has one (else it is chosen for Ctrl+D).
    ShowModel { solid: usize, name: String, placement: Option<usize> },
    /// Open a texture in Looks.
    OpenTexture { hash: u32, name: String },
    /// Export a model as a glTF reference for an outside 3D program (into the mod's `.editor/reference/`).
    ExportModel { solid: usize, name: String },
    /// Bring the model's exported file, edited outside, back as a mod model (from `.editor/reference/`).
    ImportModel { solid: usize, name: String },
    /// Watch the model's exported file while it is edited in an outside program: each save is one undo step.
    WatchModel { solid: usize, name: String },
    /// Play a sound's first sample on the audio output (only on a click or Enter: nothing plays by itself).
    PlaySound { bank: String, sample: u32, name: String },
    /// Write a sound as a WAV (into the mod's `.editor/reference/`, marked as from the game files).
    ExportSound { bank: String, sample: u32, name: String },
    /// Export the area around the World camera as one glTF reference.
    ExportArea,
    /// Play a world animation in the World view (only on a click or Enter; Esc or Stop puts the parts back).
    PlayAnimation { kind: AnimKind, index: usize, name: String },
    /// Play a speech line through the Browser's player (only on a click or Enter: nothing plays by itself).
    PlaySpeech { bank: String, entry: u32, record: usize, name: String },
    /// The sound bench: play an engine recording's rpm sweep (only on a click or Enter).
    PlayEngine { name: String },
    /// Write an engine recording's rpm sweep as a WAV (into the mod's `.editor/reference/`).
    ExportEngine { name: String },
    /// Give the Bench's car this engine recording in the mod (`audio/engine/assign.toml`).
    AssignEngine { name: String },
    /// Open Use for a car on this engine recording.
    UseEngine { name: String },
    /// Open Add a recording.
    AddEngine,
    /// Open Add a file (a sound, a speech line or a movie of the mod).
    AddMedia,
    /// Take the mod's media file out (`media remove`): it waits under `.editor/media-removed`.
    RemoveMedia { rel: String },
    /// Put back what was last taken out (`media restore`).
    RestoreMedia,
    /// Write all the mod's media files into a folder (`media export`).
    ExportMedia,
}

/// What the page drew where (the layout check).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub search: Option<Rect>,
    pub chips: Vec<Rect>,
    pub rows: Vec<Rect>,
    pub viewer: Option<Rect>,
    pub focus: Option<Rect>,
    pub buttons: Vec<Rect>,
    /// The title line's Export area button.
    pub area_button: Option<Rect>,
}

/// The first line the results have (lines 0 and 1 are the chip rows).
pub const FIRST_RESULT: usize = 2;

pub struct Page {
    pub query: Query,
    /// The focused line: 0 the kinds, 1 their filters, 2… the results.
    pub focus: usize,
    index: Option<(Signature, Index)>,
    hits: Vec<Hit>,
    hits_for: Option<(Signature, Query)>,
    scroll: f32,
    tex_thumbs: HashMap<u32, Option<egui::TextureHandle>>,
    preview: Option<(u32, Option<egui::TextureHandle>)>,
    pub last: Drawn,
    /// A "used by" link or a chip clicked in the last frame, taken at the start of the next.
    pick: Option<Pick>,
    /// The focus to keep when the results are made again for a picked result.
    pending_focus: Option<usize>,
    /// Where the sounds and language lines are read from, once known (the game folder, or a test's own).
    media: Option<Box<dyn Media>>,
    /// Why the chosen kind cannot be read (no game folder, a language the game has not).
    media_error: Option<String>,
    /// The language chosen for the Strings (empty: English).
    pub language: String,
    /// How many sounds and lines the words find, kept with the results.
    media_counts: (usize, usize),
    /// Drawn as a dock tab (the right dock of World, Races and Runs): no title line, the search field at the top.
    pub compact: bool,
    /// Front-end and magazine pictures as textures, by hash (menus, font sheets, covers); none: not readable.
    pub(super) fe_tex: HashMap<u32, Option<egui::TextureHandle>>,
    /// The speech line last measured: its key and length (s).
    pub(super) speech_len: Option<((String, u32, usize), Option<f32>)>,
    /// The animation playing in World, if one is (shown in the viewer; the editor steps it).
    pub playing: Option<(AnimKind, usize)>,
    /// The open mod's folder: its engine recordings and assignment join the game's in Engine sounds.
    pub mod_dir: Option<std::path::PathBuf>,
}

#[derive(Clone, Debug)]
enum Pick {
    Hit(Hit),
}

impl Default for Page {
    fn default() -> Page {
        Page::new()
    }
}

impl std::fmt::Debug for Page {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "browser::Page({:?}, focus {})", self.query.text, self.focus)
    }
}

impl Page {
    pub fn new() -> Page {
        Page {
            query: Query::default(),
            focus: FIRST_RESULT,
            index: None,
            hits: vec![],
            hits_for: None,
            scroll: 0.0,
            tex_thumbs: HashMap::new(),
            preview: None,
            last: Drawn::default(),
            pick: None,
            pending_focus: None,
            media: None,
            media_error: None,
            language: String::new(),
            media_counts: (0, 0),
            compact: false,
            fe_tex: HashMap::new(),
            speech_len: None,
            playing: None,
            mod_dir: None,
        }
    }

    /// What the viewers read of the game, once known.
    pub(super) fn media_ref(&self) -> Option<&dyn Media> {
        self.media.as_deref()
    }

    /// Read the sounds and the language lines from `m` instead of the game folder (tests).
    pub fn set_media(&mut self, m: Box<dyn Media>) {
        self.media = Some(m);
    }

    /// The index of the loaded region, once made.
    pub fn index(&self) -> Option<&Index> {
        self.index.as_ref().map(|i| &i.1)
    }

    /// The results of the current query.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    /// The query the results are for: the filters of a kind count only while that kind is chosen.
    fn effective(&self) -> Query {
        let mut q = self.query.clone();
        match q.kind {
            Kind::All => {
                q.models = Filter::All;
                q.textures = TexFilter::Any;
            }
            Kind::Models => q.textures = TexFilter::Any,
            Kind::Textures => q.models = Filter::All,
            _ => {
                q.models = Filter::All;
                q.textures = TexFilter::Any;
            }
        }
        q
    }

    /// Make the index and the results current for `src` and the query.
    pub fn ensure(&mut self, src: &Source) {
        let sig = Index::signature(src.region, src.world, src.mod_props);
        if self.index.as_ref().is_none_or(|i| i.0 != sig) {
            let mut fresh = Index::build(src.region, src.world);
            // What was read from the game's files is not the world's: it stays when the world changes.
            if let Some((_, old)) = self.index.take() {
                (fresh.sounds, fresh.lines, fresh.language, fresh.languages) =
                    (old.sounds, old.lines, old.language, old.languages);
            }
            self.index = Some((sig.clone(), fresh));
            self.hits_for = None;
            self.tex_thumbs.clear();
            self.preview = None;
        }
        let q = self.effective();
        self.load_media(src.game, q.kind);
        if self.hits_for.as_ref().is_none_or(|h| h.0 != sig || h.1 != q) {
            let first = self.hits_for.is_none();
            self.hits = self.index.as_ref().map_or(vec![], |i| i.1.search(&q));
            self.media_counts = self.index.as_ref().map_or((0, 0), |i| i.1.media_counts(&q.text));
            self.hits_for = Some((sig, q));
            if let Some(f) = self.pending_focus.take() {
                self.focus = f;
            } else if !first {
                // The search changed: back to the first result (a chip line keeps the focus).
                self.focus = self.focus.min(FIRST_RESULT);
                self.scroll = 0.0;
            }
        }
        self.focus = self.focus.min(FIRST_RESULT + self.hits.len().saturating_sub(1));
    }

    /// The mod's media files are read again on the next look (one was added, taken out or put back).
    pub fn reload_media(&mut self) {
        if let Some((_, ix)) = self.index.as_mut()
            && ix.items.remove(&Kind::Media).is_some()
        {
            self.hits_for = None;
        }
    }

    /// The engine recordings are read again on the next look (the mod's engine sounds changed).
    pub fn reload_engines(&mut self) {
        if let Some((_, ix)) = self.index.as_mut()
            && ix.items.remove(&Kind::Engines).is_some()
        {
            self.hits_for = None;
        }
    }

    /// Read what the chosen kind looks at when it is not read yet: the sounds, or the language's lines.
    fn load_media(&mut self, game: Option<&std::path::Path>, kind: Kind) {
        if kind == Kind::Media {
            // The open mod's own files, not the game's: read from the mod folder (the places are looked up in the game).
            let Some((_, ix)) = self.index.as_mut() else { return };
            match self.mod_dir.as_deref() {
                None => self.media_error = Some(words::t(words::MEDIA_NO_MOD).into()),
                Some(d) => {
                    self.media_error = None;
                    if !ix.items.contains_key(&kind) {
                        ix.items.insert(kind, ob_studio::browser::views::media(d, game));
                        self.hits_for = None;
                    }
                }
            }
            return;
        }
        let from_media = matches!(kind, Kind::Sounds | Kind::Strings)
            || (ob_studio::browser::views::is_view(kind) && kind != Kind::Animations);
        if !from_media {
            return;
        }
        if self.media.is_none() {
            self.media = game.map(|g| Box::new(GameMedia::new(g)) as Box<dyn Media>);
        }
        let (Some(m), Some((_, ix))) = (self.media.as_deref(), self.index.as_mut()) else {
            self.media_error = Some(words::t(words::GAME_FOLDER_NOT_SET).into());
            return;
        };
        let was = (ix.sounds.is_some(), ix.lines.is_some(), ix.language.clone(), ix.items.len());
        // Engine sounds with a mod open: the game's recordings and the mod's, with the mod's assignment (read once;
        // [`Page::reload_engines`] after the mod's engine sounds change).
        if kind == Kind::Engines
            && !ix.items.contains_key(&kind)
            && let (Some(g), Some(d)) = (game, self.mod_dir.as_deref())
        {
            let items = ob_studio::engine_sounds::list(Some(g), Some(d)).into_iter().map(ob_studio::browser::views::engine_item).collect();
            ix.items.insert(kind, items);
        }
        self.media_error = media::load(ix, m, kind, &self.language).err();
        if was != (ix.sounds.is_some(), ix.lines.is_some(), ix.language.clone(), ix.items.len()) {
            self.hits_for = None;
        }
    }

    /// The lines the focus runs over.
    pub fn lines(&self) -> usize {
        FIRST_RESULT + self.hits.len().max(1)
    }

    /// Move the focus by `d` lines; false past the ends.
    pub fn step_focus(&mut self, d: i32) -> bool {
        let last = self.lines().saturating_sub(1) as i32;
        let j = self.focus as i32 + d;
        if j < 0 || j > last {
            return false;
        }
        self.focus = j as usize;
        true
    }

    /// ← → on a chip line: the next or previous kind or filter.
    pub fn step_chip(&mut self, d: i32) -> bool {
        fn cycle<T: Copy + PartialEq>(all: &[T], cur: T, d: i32) -> T {
            let i = all.iter().position(|c| *c == cur).unwrap_or(0) as i32;
            all[(i + d).rem_euclid(all.len() as i32) as usize]
        }
        match self.focus {
            0 => self.query.kind = cycle(&Kind::ALL, self.query.kind, d),
            1 => match self.query.kind {
                Kind::Models => self.query.models = cycle(&Self::model_filters(), self.query.models, d),
                Kind::Textures => self.query.textures = cycle(&TexFilter::ALL, self.query.textures, d),
                Kind::Strings => {
                    let Some(ix) = self.index().filter(|i| !i.languages.is_empty()) else { return false };
                    let i = ix.languages.iter().position(|l| *l == ix.language).unwrap_or(0) as i32;
                    self.language = ix.languages[(i + d).rem_euclid(ix.languages.len() as i32) as usize].clone();
                }
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// The models' filters in the chips' order (All first).
    pub fn model_filters() -> [Filter; 6] {
        [Filter::All, Filter::KnockOver, Filter::Barriers, Filter::Signs, Filter::StreetFurniture, Filter::Trees]
    }

    /// The focused result.
    pub fn focused_hit(&self) -> Option<Hit> {
        self.hits.get(self.focus.checked_sub(FIRST_RESULT)?).copied()
    }

    /// What Enter / A does: on a chip line the next chip; on a result its action.
    pub fn activate(&mut self) -> Option<Act> {
        if self.focus < FIRST_RESULT {
            self.step_chip(1);
            return None;
        }
        self.focused_hit().and_then(|h| self.act_for(h))
    }

    pub(super) fn act_for_hit(&self, h: Hit) -> Option<Act> {
        self.act_for(h)
    }

    fn act_for(&self, h: Hit) -> Option<Act> {
        let idx = self.index()?;
        match h {
            Hit::Model(i) => {
                let m = idx.models.get(i)?;
                let placement = m.placements.iter().map(|&p| p as usize).next();
                Some(Act::ShowModel { solid: m.solid, name: m.name.clone(), placement })
            }
            Hit::Texture(i) => {
                let t = idx.textures.get(i)?;
                Some(Act::OpenTexture { hash: t.hash, name: t.name.clone() })
            }
            Hit::Sound(i) => {
                let s = idx.sounds.as_deref()?.get(i)?;
                Some(Act::PlaySound { bank: s.bank.clone(), sample: *s.samples.first()?, name: s.name.clone() })
            }
            // A line is read, not taken anywhere.
            Hit::Line(_) => None,
            Hit::Item(k, i) => {
                use ob_studio::browser::views::Data;
                let it = idx.item(k, i)?;
                match &it.data {
                    Data::Animation(a) => Some(Act::PlayAnimation { kind: a.kind, index: a.index, name: it.name.clone() }),
                    Data::Speech(s) => {
                        Some(Act::PlaySpeech { bank: s.bank.clone(), entry: s.entry, record: s.record, name: it.name.clone() })
                    }
                    Data::Engine(e) => Some(Act::PlayEngine { name: e.name.clone() }),
                    _ => None,
                }
            }
        }
    }

    /// What Ctrl+E / X does: export the focused result when it is a model (a texture has no glTF).
    pub fn export_act(&self) -> Option<Act> {
        // The Mod media chip exports all of the mod's files, whatever is focused.
        if self.query.kind == Kind::Media {
            return Some(Act::ExportMedia);
        }
        match self.focused_hit()? {
            Hit::Model(i) => {
                let m = self.index()?.models.get(i)?;
                Some(Act::ExportModel { solid: m.solid, name: m.name.clone() })
            }
            Hit::Sound(i) => {
                let s = self.index()?.sounds.as_deref()?.get(i)?;
                Some(Act::ExportSound { bank: s.bank.clone(), sample: *s.samples.first()?, name: s.name.clone() })
            }
            Hit::Item(k, i) => match &self.index()?.item(k, i)?.data {
                ob_studio::browser::views::Data::Engine(e) => Some(Act::ExportEngine { name: e.name.clone() }),
                _ => None,
            },
            Hit::Texture(_) | Hit::Line(_) => None,
        }
    }

    /// What Ctrl+I does: bring the focused model's exported file back.
    pub fn import_act(&self) -> Option<Act> {
        match self.export_act()? {
            Act::ExportModel { solid, name } => Some(Act::ImportModel { solid, name }),
            _ => None,
        }
    }

    /// What Ctrl+Shift+U does: give the focused engine recording to a car.
    pub fn engine_use_act(&self) -> Option<Act> {
        match self.export_act()? {
            Act::ExportEngine { name } => Some(Act::UseEngine { name }),
            _ => None,
        }
    }

    /// What Delete does on the Mod media chip: take the focused file out.
    pub fn media_remove_act(&self) -> Option<Act> {
        if self.query.kind != Kind::Media {
            return None;
        }
        match &self.index()?.item(Kind::Media, match self.focused_hit()? {
            Hit::Item(_, i) => i,
            _ => return None,
        })?.data {
            ob_studio::browser::views::Data::Media(m) => Some(Act::RemoveMedia { rel: m.rel.clone() }),
            _ => None,
        }
    }

    /// What Ctrl+Shift+W does: watch the focused model's exported file.
    pub fn watch_act(&self) -> Option<Act> {
        match self.export_act()? {
            Act::ExportModel { solid, name } => Some(Act::WatchModel { solid, name }),
            _ => None,
        }
    }

    /// What X on the pad does: on a chip line the area around the camera is exported, on a result that result.
    pub fn export_or_area_act(&self) -> Option<Act> {
        if self.focus < FIRST_RESULT { Some(Act::ExportArea) } else { self.export_act() }
    }

    /// The address of the focused result, as the shell copies it: `looks`' texture id or the model's name.
    pub fn focused_name(&self) -> Option<String> {
        let h = self.focused_hit()?;
        let ix = self.index()?;
        match h {
            Hit::Line(i) => ix.lines.as_deref()?.get(i).map(|l| format!("0x{:08X}", l.hash)),
            _ => Some(ix.name(h).to_string()),
        }
    }

    /// Look at `h`: the search narrows to its name and it is the focused result.
    pub fn select(&mut self, h: Hit) {
        let Some(name) = self.index().map(|i| i.name(h).to_string()) else { return };
        self.query.text = name;
        self.query.kind = match h {
            Hit::Sound(_) => Kind::Sounds,
            Hit::Line(_) => Kind::Strings,
            Hit::Item(k, _) => k,
            _ => Kind::All,
        };
        let q = self.effective();
        let hits = self.index().map(|i| i.search(&q)).unwrap_or_default();
        self.focus = FIRST_RESULT + hits.iter().position(|x| *x == h).unwrap_or(0);
        self.hits_for = None;
        self.pending_focus = Some(self.focus);
    }

    /// How the page says what it shows (the address bar's crumb after Browser).
    pub fn crumb(&self) -> Option<String> {
        self.focused_name()
    }

    fn tex_thumb(
        &mut self,
        ctx: &egui::Context,
        world: &World,
        hash: u32,
        budget: &mut usize,
    ) -> Option<egui::TextureId> {
        if let Some(t) = self.tex_thumbs.get(&hash) {
            return t.as_ref().map(|t| t.id());
        }
        if *budget == 0 {
            return None;
        }
        *budget -= 1;
        let t = world.textures.get(&hash).and_then(|t| {
            thumb_image_at(t.width, t.height, &t.decode_rgba(), TEX_THUMB_PX)
                .map(|i| ctx.load_texture(format!("brw-tex-{hash:08x}"), i, egui::TextureOptions::NEAREST))
        });
        let id = t.as_ref().map(|t| t.id());
        self.tex_thumbs.insert(hash, t);
        id
    }

    fn tex_preview(&mut self, ctx: &egui::Context, world: &World, hash: u32) -> Option<egui::TextureId> {
        if self.preview.as_ref().is_none_or(|p| p.0 != hash) {
            let t = world.textures.get(&hash).and_then(|t| {
                thumb_image_at(t.width, t.height, &t.decode_rgba(), TEX_PREVIEW_PX)
                    .map(|i| ctx.load_texture(format!("brw-preview-{hash:08x}"), i, egui::TextureOptions::NEAREST))
            });
            self.preview = Some((hash, t));
        }
        self.preview.as_ref().and_then(|p| p.1.as_ref()).map(|t| t.id())
    }

    /// Draw the page into the slab's `inner` rect. `focused`: the page has the keys' focus (its ring shows);
    /// `typing`: the search field takes the typed letters.
    pub fn draw(
        &mut self,
        ui: &mut egui::Ui,
        inner: Rect,
        focused: bool,
        typing: bool,
        mut src: Option<Source>,
    ) -> Option<Act> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut drawn = Drawn::default();
        let mut act = None;
        if let Some(Pick::Hit(h)) = self.pick.take() {
            self.select(h);
        }
        if let Some(s) = &src {
            self.ensure(s);
        }
        let mut clip = p.clone();
        clip.set_clip_rect(inner);

        // The title line: the name, and what is indexed.
        let sub = match (&src, self.index()) {
            (Some(_), Some(i)) => {
                let mut sub = format!("{} models · {} textures in {}", i.models.len(), i.textures.len(), i.region);
                if let Some(s) = &i.sounds {
                    sub.push_str(&format!(" · {} sounds", s.len()));
                }
                if let Some(l) = &i.lines {
                    sub.push_str(&format!(" · {} {} lines", l.len(), i.language));
                }
                sub
            }
            _ => String::new(),
        };
        // The buttons of the title line, right to left: on the Mod media chip Add a file, Put back and Export all; else the
        // area around the camera as one glTF reference (Ctrl+Shift+E; X on the pad's kind line).
        let mut buttons_left = inner.right();
        if src.is_some() && !self.compact {
            if self.query.kind == Kind::Media {
                for (label, what) in [
                    (words::t(words::MEDIA_EXPORT), Act::ExportMedia),
                    (words::t(words::MEDIA_UNDO), Act::RestoreMedia),
                    (words::t(words::MEDIA_ADD), Act::AddMedia),
                ] {
                    let w = clip.layout_no_wrap(label.to_string(), draw::label_font(14.0), rgb(t.ink)).size().x + 28.0;
                    let br = Rect::from_min_size(pos2(buttons_left - w, inner.top() + 2.0), vec2(w, 24.0));
                    if ui.put(br, small_button(label, false)).clicked() {
                        act = Some(what);
                    }
                    drawn.buttons.push(br);
                    buttons_left = br.left() - 8.0;
                }
            } else {
                let w = 110.0;
                let br = Rect::from_min_size(pos2(inner.right() - w, inner.top() + 2.0), vec2(w, 24.0));
                if ui.put(br, small_button(words::t(words::EXPORT_AREA), false)).clicked() {
                    act = Some(Act::ExportArea);
                }
                drawn.area_button = Some(br);
                buttons_left = br.left() - 8.0;
            }
        }
        if !self.compact {
            let tg = clip.layout_no_wrap(words::t(words::BROWSER).into(), font(TITLE, 24.0), rgb(t.lime));
            let tw = tg.size().x;
            clip.galley(pos2(inner.left(), inner.top() + 14.0 - tg.size().y / 2.0), tg, rgb(t.lime));
            // The line of what is indexed stops short of the buttons.
            let mut sub_clip = clip.clone();
            sub_clip.set_clip_rect(Rect::from_min_max(inner.left_top(), pos2(buttons_left.max(inner.left()), inner.top() + 30.0)).intersect(inner));
            sub_clip.text(
                pos2(inner.left() + tw + 16.0, inner.top() + 14.0),
                Align2::LEFT_CENTER,
                sub,
                font("body", 14.0),
                rgb(t.dim),
            );
        }
        let Some(mut src) = src.take() else {
            let g = clip.layout(
                words::t(words::NO_MOD_OPEN_OPEN_ONE_ON).to_string(),
                font("body", 15.0),
                rgb(t.dim),
                inner.width(),
            );
            clip.galley(pos2(inner.left(), inner.top() + if self.compact { 8.0 } else { 60.0 }), g, rgb(t.dim));
            self.last = drawn;
            return None;
        };

        // The search field.
        let narrow = inner.width() < WIDE_FROM;
        let search_y = if self.compact { 2.0 } else { 36.0 };
        let search =
            Rect::from_min_size(pos2(inner.left(), inner.top() + search_y), vec2(inner.width().min(520.0), 28.0));
        let field = ui.put(
            search,
            egui::TextEdit::singleline(&mut self.query.text)
                .hint_text(match self.query.kind {
                    Kind::Sounds => words::t(words::SEARCH_SOUNDS_BY_BANK_OR_NAME),
                    Kind::Strings => words::t(words::SEARCH_LINES_BY_WORDS),
                    Kind::Menus => words::t(words::SEARCH_MENUS),
                    Kind::Fonts => words::t(words::SEARCH_FONTS),
                    Kind::Animations => words::t(words::SEARCH_ANIMATIONS),
                    Kind::Magazines => words::t(words::SEARCH_MAGAZINES),
                    Kind::Movies => words::t(words::SEARCH_MOVIES),
                    Kind::Speech => words::t(words::SEARCH_SPEECH),
                    Kind::Engines => words::t(words::SEARCH_ENGINES),
                    Kind::Media => words::t(words::MEDIA_SEARCH),
                    _ => words::t(words::SEARCH_MODELS_AND_TEXTURES_BY_NAME),
                })
                .font(font("body", 15.0))
                .desired_width(search.width()),
        );
        if typing && !field.has_focus() {
            field.request_focus();
        }
        drawn.search = Some(search);
        let top = search.bottom() + 10.0;

        // The chip lines.
        let (nm, nt) = self.index().map_or((0, 0), |i| i.counts(&self.query.text));
        let (ns, nl) = self.media_counts;
        let (sounds_read, lines_read) = self.index().map_or((false, false), |i| (i.sounds.is_some(), i.lines.is_some()));
        let mut x = inner.left();
        let kinds: Vec<(String, bool, Kind)> = Kind::ALL
            .iter()
            .map(|&k| {
                let n = match k {
                    Kind::All => nm + nt,
                    Kind::Models => nm,
                    Kind::Textures => nt,
                    Kind::Sounds => ns,
                    Kind::Strings => nl,
                    k => self.index().map_or(0, |i| i.item_count(k, &self.query.text)),
                };
                // The sounds, lines and the other viewers' items are counted once they are read (the first look
                // at them reads them).
                let counted = match k {
                    Kind::Sounds => sounds_read,
                    Kind::Strings => lines_read,
                    Kind::All | Kind::Models | Kind::Textures | Kind::Animations => true,
                    k => self.index().is_some_and(|i| i.items.contains_key(&k)),
                };
                let label =
                    if counted && !self.compact { format!("{} {n}", k.name()) } else { k.name().to_string() };
                (label, self.query.kind == k, k)
            })
            .collect();
        // The kind chips run on to a second line when they do not fit one.
        let mut row = 0.0;
        for (label, cur, k) in kinds {
            if x > inner.left() && x + self.chip_width(&clip, &label) > inner.right() {
                x = inner.left();
                row += 1.0;
            }
            let at = Rect::from_min_size(pos2(inner.left(), top + row * 32.0), vec2(inner.width(), 28.0));
            let r = self.chip(ui, &clip, &mut x, at, &label, cur, focused && self.focus == 0);
            drawn.chips.push(r.0);
            if r.1 {
                self.query.kind = k;
            }
        }
        let line0 = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), 28.0 + row * 32.0));
        if focused && self.focus == 0 {
            drawn.focus = Some(line0);
        }
        // The language chips run on to more lines when they do not fit one, so every language shows.
        let mut lang_rows = 0.0;
        if self.query.kind == Kind::Strings {
            let mut lx = inner.left();
            for l in self.index().map(|i| i.languages.clone()).unwrap_or_default() {
                let w = self.chip_width(&clip, &l);
                if lx > inner.left() && lx + w > inner.right() {
                    lx = inner.left();
                    lang_rows += 1.0;
                }
                lx += w + if self.compact { 4.0 } else { 6.0 };
            }
        }
        let line1 =
            Rect::from_min_size(pos2(inner.left(), line0.bottom() + 4.0), vec2(inner.width(), 28.0 + lang_rows * 32.0));
        let mut x = inner.left();
        match self.query.kind {
            Kind::Models => {
                for f in Self::model_filters() {
                    let label = if narrow { f.short() } else { f.name() };
                    let r =
                        self.chip(ui, &clip, &mut x, line1, label, self.query.models == f, focused && self.focus == 1);
                    drawn.chips.push(r.0);
                    if r.1 {
                        self.query.models = f;
                    }
                }
            }
            Kind::Textures => {
                for f in TexFilter::ALL {
                    let r = self.chip(
                        ui,
                        &clip,
                        &mut x,
                        line1,
                        f.name(),
                        self.query.textures == f,
                        focused && self.focus == 1,
                    );
                    drawn.chips.push(r.0);
                    if r.1 {
                        self.query.textures = f;
                    }
                }
            }
            Kind::Strings => {
                let languages = self.index().map(|i| (i.languages.clone(), i.language.clone())).unwrap_or_default();
                let mut row = 0.0;
                for l in &languages.0 {
                    if x > inner.left() && x + self.chip_width(&clip, l) > inner.right() {
                        x = inner.left();
                        row += 1.0;
                    }
                    let at = Rect::from_min_size(pos2(inner.left(), line1.top() + row * 32.0), vec2(inner.width(), 28.0));
                    let r = self.chip(ui, &clip, &mut x, at, l, *l == languages.1, focused && self.focus == 1);
                    drawn.chips.push(r.0);
                    if r.1 {
                        self.language = l.clone();
                    }
                }
                if languages.0.is_empty() {
                    clip.text(
                        pos2(inner.left() + 4.0, line1.center().y),
                        Align2::LEFT_CENTER,
                        words::t(words::LANGUAGE_FILES_NEED_GAME),
                        font("body", 13.0),
                        rgb(t.dim),
                    );
                }
            }
            Kind::Sounds | Kind::All | Kind::Menus | Kind::Fonts | Kind::Animations | Kind::Magazines | Kind::Movies | Kind::Speech | Kind::Engines | Kind::Media => {
                let hint = match self.query.kind {
                    Kind::Sounds => words::t(words::ENTER_PLAYS_A_SOUND),
                    Kind::Menus => words::t(words::HINT_MENUS),
                    Kind::Fonts => words::t(words::HINT_FONTS),
                    Kind::Animations => words::t(words::HINT_ANIMATIONS),
                    Kind::Magazines => words::t(words::HINT_MAGAZINES),
                    Kind::Movies => words::t(words::HINT_MOVIES),
                    Kind::Speech => words::t(words::HINT_SPEECH),
                    Kind::Engines => words::t(words::HINT_ENGINES),
                    Kind::Media => words::t(words::MEDIA_HINT),
                    _ => words::t(words::CHOOSE_MODELS_OR_TEXTURES_TO_FILTER),
                };
                clip.text(
                    pos2(inner.left() + 4.0, line1.center().y),
                    Align2::LEFT_CENTER,
                    hint,
                    font("body", 13.0),
                    rgb(t.dim),
                );
            }
        }
        if focused && self.focus == 1 {
            drawn.focus = Some(line1);
        }

        // The list and the viewer.
        let body_top = line1.bottom() + 10.0;
        let (list, viewer) = if narrow {
            let vh = ((inner.bottom() - body_top) * 0.45).clamp(120.0, 200.0);
            (
                Rect::from_min_max(pos2(inner.left(), body_top), pos2(inner.right(), inner.bottom() - vh - 8.0)),
                Rect::from_min_max(pos2(inner.left(), inner.bottom() - vh), inner.max),
            )
        } else {
            let split = inner.left() + (inner.width() * 0.52).min(640.0);
            (
                Rect::from_min_max(pos2(inner.left(), body_top), pos2(split, inner.bottom())),
                Rect::from_min_max(pos2(split + 20.0, body_top), inner.max),
            )
        };
        self.list(ui, &list, focused, &mut src, &mut drawn, &mut act);
        self.viewer(ui, &viewer, &mut src, &mut drawn, &mut act);
        self.last = drawn;
        act
    }

    /// The width a chip with `label` takes (its text and padding, as [`Page::chip`] draws it) and the gap after it.
    fn chip_width(&self, clip: &egui::Painter, label: &str) -> f32 {
        let (size, pad) = if self.compact { (13.0, 10.0) } else { (15.0, 20.0) };
        clip.layout_no_wrap(label.to_string(), draw::label_font(size), rgb(tokens().ink)).size().x + pad
    }

    /// One chip at `*x` in `line`; returns its rect and whether it was clicked.
    fn chip(
        &self,
        ui: &mut egui::Ui,
        clip: &egui::Painter,
        x: &mut f32,
        line: Rect,
        label: &str,
        cur: bool,
        ring: bool,
    ) -> (Rect, bool) {
        let t = tokens();
        // In the dock the chips are snugger, so a line of them fits the dock's width.
        let (size, pad, gap) = if self.compact { (13.0, 10.0, 4.0) } else { (15.0, 20.0, 6.0) };
        let g = clip.layout_no_wrap(label.to_string(), draw::label_font(size), rgb(t.ink));
        let r = Rect::from_min_size(pos2(*x, line.top()), vec2(g.size().x + pad, line.height()));
        if cur {
            clip.rect_filled(r, 4.0, if ring { rgb(t.lime) } else { theme::over(t.pressed, t.slab.over(t.page)) });
        }
        let col = if cur && ring {
            rgb(t.on_play)
        } else if cur {
            rgb(t.lime)
        } else {
            rgb(t.ink)
        };
        clip.text(r.center(), Align2::CENTER_CENTER, label, draw::label_font(size), col);
        let clicked =
            super::draw::named(ui.interact(r, egui::Id::new(("brw-chip", label, line.top() as i32)), egui::Sense::click()), label).clicked();
        *x = r.right() + gap;
        (r, clicked)
    }

    fn list(
        &mut self,
        ui: &mut egui::Ui,
        list: &Rect,
        focused: bool,
        src: &mut Source,
        drawn: &mut Drawn,
        act: &mut Option<Act>,
    ) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(*list);
        if self.hits.is_empty() {
            let line: String = match (&self.media_error, self.query.kind) {
                (Some(e), Kind::Sounds | Kind::Strings) => e.clone(),
                (_, Kind::Sounds) if self.query.text.trim().is_empty() => words::t(words::GAME_HAS_NO_SOUND_BANKS).into(),
                (_, Kind::Sounds) => words::t(words::NO_SOUND_MATCHES).into(),
                (_, Kind::Strings) if self.query.text.trim().is_empty() => words::t(words::NO_LINES_IN_THIS_LANGUAGE).into(),
                (_, Kind::Strings) => words::t(words::NO_LINE_MATCHES).into(),
                (Some(e), k) if ob_studio::browser::views::is_view(k) && k != Kind::Animations => e.clone(),
                (_, k) if ob_studio::browser::views::is_view(k) && !self.query.text.trim().is_empty() => words::t(words::NO_VIEW_MATCH).into(),
                (_, Kind::Menus) => words::t(words::NO_MENUS).into(),
                (_, Kind::Fonts) => words::t(words::NO_FONTS).into(),
                (_, Kind::Animations) => words::t(words::NO_ANIMATIONS).into(),
                (_, Kind::Magazines) => words::t(words::NO_MAGAZINES).into(),
                (_, Kind::Movies) => words::t(words::NO_MOVIES).into(),
                (_, Kind::Speech) => words::t(words::NO_SPEECH).into(),
                (_, Kind::Engines) => words::t(words::NO_ENGINES).into(),
                (_, Kind::Media) => words::t(words::MEDIA_NONE).into(),
                _ if self.query.text.trim().is_empty() => words::t(words::NOTHING_IN_THIS_REGION).into(),
                _ => words::t(words::NO_MODEL_OR_TEXTURE_MATCHES).into(),
            };
            clip.text(
                pos2(list.left() + 4.0, list.top() + 8.0),
                Align2::LEFT_TOP,
                line,
                font("body", 15.0),
                rgb(t.dim),
            );
            if let Some(m) = self.did_you_mean() {
                clip.text(
                    pos2(list.left() + 4.0, list.top() + 32.0),
                    Align2::LEFT_TOP,
                    format!("{} `{m}`?", words::t(words::DID_YOU_MEAN)),
                    font("body", 14.0),
                    rgb(t.dim),
                );
            }
            return;
        }
        let rows_visible = (list.height() / ROW_H).floor().max(1.0);
        let content = self.hits.len() as f32 * ROW_H;
        if ui.rect_contains_pointer(*list) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        if self.focus >= FIRST_RESULT {
            let fi = (self.focus - FIRST_RESULT) as f32;
            if (fi + 1.0) * ROW_H - self.scroll > list.height() {
                self.scroll = (fi + 1.0) * ROW_H - list.height();
            }
            if fi * ROW_H < self.scroll {
                self.scroll = fi * ROW_H;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (content - list.height()).max(0.0));
        let first = (self.scroll / ROW_H).floor() as usize;
        let last = (first + rows_visible as usize + 2).min(self.hits.len());
        // The pictures the visible rows want.
        if let Some(th) = src.thumbs.as_deref_mut() {
            let want: Vec<usize> = self.hits[first..last]
                .iter()
                .filter_map(|h| match h {
                    Hit::Model(i) => {
                        self.index().and_then(|x| x.models.get(*i)).map(|m| m.solid).filter(|&s| drawable(src.world, s))
                    }
                    Hit::Texture(_) | Hit::Sound(_) | Hit::Line(_) | Hit::Item(..) => None,
                })
                .collect();
            th.request(src.region, src.world, want);
            if th.pending() > 0 {
                ui.ctx().request_repaint();
            }
        }
        let mut budget = TEX_PER_FRAME;
        for k in first..last {
            let h = self.hits[k];
            let y = list.top() + k as f32 * ROW_H - self.scroll;
            let row = Rect::from_min_size(pos2(list.left(), y), vec2(list.width(), ROW_H - 2.0));
            let is_focus = self.focus == FIRST_RESULT + k;
            let resp = super::draw::named(ui.interact(row.intersect(*list), egui::Id::new(("brw-row", k)), egui::Sense::click()), words::t(words::RESULT));
            if resp.hovered() {
                clip.rect_filled(row, 6.0, theme::over(t.hover, t.slab.over(t.page)));
            }
            if is_focus && focused {
                clip.rect_stroke(row, 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                drawn.focus = Some(row);
            } else if is_focus {
                clip.rect_filled(row, 6.0, theme::over(t.pressed, t.slab.over(t.page)));
            }
            if resp.clicked() {
                self.focus = FIRST_RESULT + k;
            }
            if resp.double_clicked() {
                *act = self.act_for(h);
            }
            let pic = Rect::from_min_size(pos2(row.left() + 6.0, row.center().y - PIC / 2.0), vec2(PIC, PIC));
            let (name, used, tag) = {
                let Some(idx) = self.index() else { return };
                match h {
                    Hit::Model(i) => (idx.models[i].name.clone(), short_used_model(idx, i), "model"),
                    Hit::Texture(i) => (idx.textures[i].name.clone(), short_used_texture(idx, i), "texture"),
                    Hit::Sound(i) => {
                        let s = &idx.sounds.as_deref().unwrap_or_default()[i];
                        // Many banks hold an event of one name: the bank's name tells them apart.
                        let bank = s.bank.rsplit('/').next().unwrap_or(&s.bank);
                        let bank = bank.strip_suffix(".abk").unwrap_or(bank);
                        (format!("{} · {bank}", s.name), format!("{:.1} s", s.seconds()), "sound")
                    }
                    Hit::Line(i) => {
                        let l = &idx.lines.as_deref().unwrap_or_default()[i];
                        (l.text.replace('\n', " "), format!("0x{:08X}", l.hash), "string")
                    }
                    Hit::Item(k, i) => match idx.item(k, i) {
                        Some(it) => (it.name.clone(), it.line.clone(), k.name()),
                        None => return,
                    },
                }
            };
            let tid = match h {
                Hit::Model(i) => {
                    let solid = self.index().map(|x| x.models[i].solid);
                    solid
                        .filter(|&s| drawable(src.world, s))
                        .and_then(|s| src.thumbs.as_deref_mut().and_then(|th| th.texture(ui.ctx(), s)))
                }
                Hit::Texture(i) => {
                    let hash = self.index().map(|x| x.textures[i].hash).unwrap_or(0);
                    self.tex_thumb(ui.ctx(), src.world, hash, &mut budget)
                }
                Hit::Sound(_) | Hit::Line(_) | Hit::Item(..) => None,
            };
            // A sound has a play mark where a picture would be; a line and the other viewers' items have none (the
            // text starts at the left).
            let text_x = match h {
                Hit::Line(_) | Hit::Item(..) => row.left() + 10.0,
                _ => pic.right() + 10.0,
            };
            if !matches!(h, Hit::Line(_) | Hit::Item(..)) {
                frame_picture(&clip, pic, tid, matches!(h, Hit::Model(_)));
                // A model that is no picture at all (a helper) wears the detail's "No picture" mark.
                if let Hit::Model(i) = h
                    && self.index().and_then(|x| x.models.get(i)).is_some_and(|m| !drawable(src.world, m.solid))
                {
                    no_picture_mark(&clip, pic, rgb(t.dim));
                }
            }
            if matches!(h, Hit::Sound(_)) {
                play_mark(&clip, pic, rgb(t.lime));
            }
            let used_w = clip.layout_no_wrap(used.clone(), font("body", 13.0), rgb(t.dim)).size().x;
            // A name longer than its room ends in "…"; the whole of it is in the detail and under the pointer.
            let room = row.right() - used_w - 70.0 - text_x;
            let short = super::draw::elide(&clip, &name, font("body", 15.0), room.max(0.0), false);
            if short != name {
                resp.clone().on_hover_text(&name);
            }
            let name = short;
            clip.text(
                pos2(text_x, row.center().y),
                Align2::LEFT_CENTER,
                name,
                font("body", 15.0),
                rgb(t.ink),
            );
            clip.text(
                pos2(row.right() - 8.0, row.center().y),
                Align2::RIGHT_CENTER,
                used,
                font("body", 13.0),
                rgb(t.dim),
            );
            clip.text(
                pos2(row.right() - 12.0 - used_w, row.center().y),
                Align2::RIGHT_CENTER,
                tag,
                font(LABEL, 12.0),
                rgb(t.dim),
            );
            if list.expand(1.0).contains_rect(row) {
                drawn.rows.push(row);
            }
        }
        if budget < TEX_PER_FRAME {
            ui.ctx().request_repaint();
        }
    }

    /// The nearest word of the search text among the names' words, when nothing matched.
    fn did_you_mean(&self) -> Option<String> {
        let idx = self.index()?;
        let names: Vec<&str> = match self.query.kind {
            // A line's words are the player's text, not names to correct a typo against.
            Kind::Strings => return None,
            Kind::Sounds => idx.sounds.as_deref().unwrap_or_default().iter().map(|s| s.name.as_str()).collect(),
            k if ob_studio::browser::views::is_view(k) => idx.items.get(&k).map_or(vec![], |v| v.iter().map(|i| i.name.as_str()).collect()),
            _ => idx.models.iter().map(|m| m.name.as_str()).chain(idx.textures.iter().map(|t| t.name.as_str())).collect(),
        };
        let words: Vec<String> = names
            .into_iter()
            .flat_map(|n| {
                n.split(|c: char| !c.is_ascii_alphanumeric()).map(str::to_ascii_lowercase).collect::<Vec<_>>()
            })
            .filter(|w| w.len() >= 3)
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect();
        let fixed: Vec<String> = self
            .query
            .text
            .split_whitespace()
            .map(|w| ob_studio::browse::did_you_mean(w, words.iter().map(String::as_str)).unwrap_or(w).to_string())
            .collect();
        let fixed = fixed.join(" ");
        (!fixed.is_empty() && !fixed.eq_ignore_ascii_case(self.query.text.trim())).then_some(fixed)
    }

    fn viewer(&mut self, ui: &mut egui::Ui, r: &Rect, src: &mut Source, drawn: &mut Drawn, act: &mut Option<Act>) {
        let t = tokens();
        let p = ui.painter().clone();
        p.rect_filled(*r, 8.0, theme::over(t.panel, t.slab.over(t.page)));
        let mut clip = p.clone();
        clip.set_clip_rect(r.shrink(1.0));
        drawn.viewer = Some(*r);
        let Some(h) = self.focused_hit() else {
            clip.text(
                r.left_top() + vec2(14.0, 14.0),
                Align2::LEFT_TOP,
                words::t(words::CHOOSE_A_RESULT_TO_SEE_IT),
                font("body", 14.0),
                rgb(t.dim),
            );
            return;
        };
        if matches!(h, Hit::Sound(_) | Hit::Line(_)) {
            return self.viewer_media(ui, r, &clip, h, drawn, act);
        }
        if let Hit::Item(k, i) = h {
            return self.viewer_item(ui, r, &clip, (k, i), drawn, act);
        }
        let wide = r.width() >= 420.0 || r.height() >= 300.0;
        let pad = 14.0;
        // The picture, at the left (the preview is smaller in a strip).
        let side = if r.height() < 260.0 { (r.height() - 2.0 * pad).clamp(64.0, PREVIEW) } else { PREVIEW };
        let pic = Rect::from_min_size(r.left_top() + vec2(pad, pad), vec2(side, side.min(r.height() - 2.0 * pad)));
        let (name, kind_line, lines, links, button): (String, String, Vec<String>, Vec<(String, Hit)>, &str) = {
            let Some(idx) = self.index() else { return };
            match h {
                Hit::Model(i) => {
                    let m = &idx.models[i];
                    let e = m.entry();
                    // The mesh viewer's numbers (`browser mesh` prints the same lines).
                    let facts = src.world.solids.get(m.solid).map(|s| ob_studio::browser::mesh::facts(s, &src.world.textures));
                    let mut lines = vec![idx.model_used(i)];
                    match &facts {
                        Some(f) if f.is_helper() => lines.push(words::t(words::NO_MESH_HELPER).to_string()),
                        Some(f) => {
                            let l = f.lines();
                            lines.extend(l.iter().take(2).cloned());
                            if f.parts.len() > 1 {
                                lines.push(format!(
                                    "Parts: {}",
                                    list_words(f.parts.iter().map(|p| format!("{} ({})", p.name, p.triangles)), f.parts.len())
                                ));
                            }
                        }
                        None => lines.push(format!("{} triangles", m.triangles)),
                    }
                    if m.as_lod > 0 && !m.placements.is_empty() {
                        lines.push(format!("Also the lower detail of {} placements", m.as_lod));
                    }
                    if !m.sections.is_empty() {
                        lines.push(format!(
                            "Sections: {}",
                            list_words(m.sections.iter().map(|s| format!("{} ×{}", s.0, s.1)), m.sections.len())
                        ));
                    }
                    let links: Vec<(String, Hit)> = m
                        .textures
                        .iter()
                        .take(LIST_MAX)
                        .filter_map(|&(hash, n)| {
                            let ti = idx.texture_of_hash(hash)?;
                            Some((format!("{} ×{n}", idx.textures[ti].name), Hit::Texture(ti)))
                        })
                        .collect();
                    (
                        m.name.clone(),
                        format!("Model · {} · {}", categories(&e), if m.knock_over { "knock-over" } else { "static" }),
                        lines,
                        links,
                        words::t(words::SHOW_IN_WORLD),
                    )
                }
                Hit::Texture(i) => {
                    let tx = &idx.textures[i];
                    let mut lines = vec![idx.texture_used(i)];
                    let secs = idx.texture_sections(i);
                    if !secs.is_empty() {
                        lines.push(format!(
                            "Seen in sections: {}",
                            list_words(secs.iter().map(|s| s.0.to_string()), secs.len())
                        ));
                    }
                    let links: Vec<(String, Hit)> = tx
                        .used_by
                        .iter()
                        .take(LIST_MAX)
                        .map(|&(m, n)| (format!("{} ×{n}", idx.models[m].name), Hit::Model(m)))
                        .collect();
                    (
                        tx.name.clone(),
                        format!(
                            "Texture · {}×{}{} · {}",
                            tx.width,
                            tx.height,
                            if tx.animated { " · animated" } else { "" },
                            tx.id()
                        ),
                        lines,
                        links,
                        words::t(words::OPEN_IN_LOOKS),
                    )
                }
                // Drawn by `viewer_media` and `viewer_item`, which return before this.
                Hit::Sound(_) | Hit::Line(_) | Hit::Item(..) => return,
            }
        };
        // The picture.
        let tid = match h {
            Hit::Model(i) => {
                let solid = self.index().map(|x| x.models[i].solid);
                solid.filter(|&s| drawable(src.world, s)).and_then(|s| {
                    src.thumbs.as_deref_mut().and_then(|th| {
                        th.request(src.region, src.world, [s]);
                        th.texture(ui.ctx(), s)
                    })
                })
            }
            Hit::Texture(i) => {
                let hash = self.index().map(|x| x.textures[i].hash).unwrap_or(0);
                self.tex_preview(ui.ctx(), src.world, hash)
            }
            Hit::Sound(_) | Hit::Line(_) | Hit::Item(..) => None,
        };
        frame_picture(&clip, pic, tid, matches!(h, Hit::Model(_)));
        if tid.is_none()
            && let Hit::Model(i) = h
        {
            match self.index().map(|x| x.models[i].solid) {
                Some(s) if drawable(src.world, s) => {
                    clip.text(pic.center(), Align2::CENTER_CENTER, words::t(words::DRAWING), font("body", 13.0), rgb(t.dim));
                }
                _ => no_picture_mark(&clip, pic, rgb(t.dim)),
            }
        }
        // The words, right of the picture (under it in a strip too narrow for both).
        let tx = pic.right() + 16.0;
        let text_w = (r.right() - pad - tx).max(40.0);
        let _ = wide;
        let mut y = r.top() + pad;
        let mut line = |clip: &egui::Painter, text: &str, size: f32, col: Color32, y: &mut f32| {
            let g = clip.layout(text.to_string(), font("body", size), col, text_w);
            let h = g.size().y;
            clip.galley(pos2(tx, *y), g, col);
            *y += h + 4.0;
        };
        {
            let g = clip.layout(name.clone(), draw::label_font(18.0), rgb(t.lime), text_w);
            let h = g.size().y;
            clip.galley(pos2(tx, y), g, rgb(t.lime));
            y += h + 4.0;
        }
        line(&clip, &kind_line, 13.0, rgb(t.dim), &mut y);
        for l in &lines {
            line(&clip, l, 14.0, rgb(t.ink), &mut y);
        }
        if !links.is_empty() && y + 20.0 < r.bottom() {
            let head = if matches!(h, Hit::Model(_)) { words::t(words::TEXTURES) } else { words::t(words::USED_BY_MODELS) };
            clip.text(pos2(tx, y), Align2::LEFT_TOP, head, font(LABEL, 13.0), rgb(t.dim));
            y += 18.0;
            for (label, to) in links {
                if y + 20.0 > r.bottom() - 34.0 {
                    break;
                }
                let lr = Rect::from_min_size(pos2(tx, y), vec2(text_w, 20.0));
                let resp = super::draw::named(ui.interact(lr, egui::Id::new(("brw-link", &label)), egui::Sense::click()), label.clone());
                let col = if resp.hovered() { rgb(t.lime) } else { rgb(t.ink) };
                let mut c = clip.clone();
                c.set_clip_rect(lr.intersect(r.shrink(1.0)));
                c.text(lr.left_center(), Align2::LEFT_CENTER, &label, font("body", 14.0), col);
                if resp.clicked() {
                    self.pick = Some(Pick::Hit(to));
                }
                y += 22.0;
            }
        }
        // The jump button, under the picture's column.
        let br = Rect::from_min_size(pos2(r.left() + pad, r.bottom() - 34.0), vec2(150.0, 24.0));
        if br.top() > pic.bottom() - 4.0 || br.left() > pic.right() {
            if ui.put(br, small_button(button, false)).clicked() {
                *act = self.act_for(h);
            }
            drawn.buttons.push(br);
            // A model also goes to an outside 3D program, as a reference marked as from the game files.
            let er = Rect::from_min_size(br.right_top() + vec2(8.0, 0.0), vec2(120.0, 24.0));
            if matches!(h, Hit::Model(_)) && er.right() <= r.right() - 4.0 {
                if ui.put(er, small_button(words::t(words::EXPORT_GLTF), false)).clicked() {
                    *act = self.export_act();
                }
                drawn.buttons.push(er);
                // And the edited file comes back as a mod model.
                let ir = Rect::from_min_size(er.right_top() + vec2(8.0, 0.0), vec2(120.0, 24.0));
                if ir.right() <= r.right() - 4.0 {
                    if ui.put(ir, small_button(words::t(words::BRING_BACK), false)).clicked() {
                        *act = self.import_act();
                    }
                    drawn.buttons.push(ir);
                    // And the file is watched while it is edited: each save one undo step.
                    let wr = Rect::from_min_size(ir.right_top() + vec2(8.0, 0.0), vec2(120.0, 24.0));
                    if wr.right() <= r.right() - 4.0 {
                        if ui.put(wr, small_button(words::t(words::WATCH_MODEL), false)).clicked() {
                            *act = self.watch_act();
                        }
                        drawn.buttons.push(wr);
                    }
                }
            }
        }
    }
}

impl Page {
    /// The viewer of a sound or a language line: its words, and for a sound the Play and Export WAV buttons.
    fn viewer_media(
        &mut self,
        ui: &mut egui::Ui,
        r: &Rect,
        clip: &egui::Painter,
        h: Hit,
        drawn: &mut Drawn,
        act: &mut Option<Act>,
    ) {
        let t = tokens();
        let pad = 14.0;
        let Some(idx) = self.index() else { return };
        let (title, kind_line, lines, play): (String, String, Vec<String>, bool) = match h {
            Hit::Sound(i) => {
                let Some(s) = idx.sounds.as_deref().and_then(|s| s.get(i)) else { return };
                let mut lines = vec![s.describe(), s.bank.clone()];
                if s.samples.len() > 1 {
                    lines.push(format!("Starts one of {} samples: {}", s.samples.len(), list_words(s.samples.iter().map(u32::to_string), s.samples.len())));
                }
                (s.name.clone(), words::t(words::SOUND).into(), lines, s.playable)
            }
            Hit::Line(i) => {
                let Some(l) = idx.lines.as_deref().and_then(|l| l.get(i)) else { return };
                (format!("0x{:08X}", l.hash), format!("String · {}", idx.language), vec![l.text.clone()], false)
            }
            _ => return,
        };
        let text_w = (r.width() - 2.0 * pad).max(40.0);
        let mut y = r.top() + pad;
        let g = clip.layout(title, draw::label_font(18.0), rgb(t.lime), text_w);
        let gh = g.size().y;
        clip.galley(pos2(r.left() + pad, y), g, rgb(t.lime));
        y += gh + 4.0;
        for (k, text) in std::iter::once(kind_line).chain(lines).enumerate() {
            let (size, col) = if k == 0 { (13.0, rgb(t.dim)) } else { (14.0, rgb(t.ink)) };
            let g = clip.layout(text, font("body", size), col, text_w);
            let gh = g.size().y;
            clip.galley(pos2(r.left() + pad, y), g, col);
            y += gh + 4.0;
        }
        if matches!(h, Hit::Sound(_)) {
            let br = Rect::from_min_size(pos2(r.left() + pad, r.bottom() - 34.0), vec2(150.0, 24.0));
            if br.top() > y - 4.0 {
                let play_act = self.act_for(h);
                if play && ui.put(br, small_button(words::t(words::PLAY), false)).clicked() {
                    *act = play_act;
                }
                if !play {
                    clip.text(br.left_center(), Align2::LEFT_CENTER, words::t(words::NOT_DECODABLE), font("body", 13.0), rgb(t.dim));
                } else {
                    drawn.buttons.push(br);
                    let er = Rect::from_min_size(br.right_top() + vec2(8.0, 0.0), vec2(120.0, 24.0));
                    if er.right() <= r.right() - 4.0 {
                        if ui.put(er, small_button(words::t(words::EXPORT_WAV), false)).clicked() {
                            *act = self.export_act();
                        }
                        drawn.buttons.push(er);
                    }
                }
            }
        }
    }
}

/// A play mark (a triangle) in the picture's frame, where a sound has no picture.
fn play_mark(p: &egui::Painter, r: Rect, col: Color32) {
    let c = r.center();
    let s = r.width() * 0.22;
    p.add(egui::Shape::convex_polygon(
        vec![pos2(c.x - s * 0.6, c.y - s), pos2(c.x - s * 0.6, c.y + s), pos2(c.x + s, c.y)],
        col,
        Stroke::NONE,
    ));
}

/// Whether the prop renderer can draw solid `i` (a model with no geometry has no picture, and a world of such
/// models cannot be drawn).
fn drawable(world: &World, i: usize) -> bool {
    world.solids.get(i).is_some_and(|s| !s.indices.is_empty() && !s.vertices.is_empty() && !s.materials.is_empty())
}

fn short_used_model(idx: &Index, i: usize) -> String {
    let m = &idx.models[i];
    if m.placements.is_empty() { "not placed".into() } else { format!("{} placed", m.placed()) }
}

fn short_used_texture(idx: &Index, i: usize) -> String {
    let n = idx.textures[i].used_by.len();
    if n == 0 { "unused".into() } else { format!("{n} models") }
}

/// The first few of `n` words joined, with how many more.
fn list_words(words: impl Iterator<Item = String>, n: usize) -> String {
    const SHOWN: usize = 6;
    let v: Vec<String> = words.take(SHOWN).collect();
    if n > SHOWN { format!("{} … (+{})", v.join(", "), n - SHOWN) } else { v.join(", ") }
}

/// A picture in `r`: framed; a model's on the page's colour, a texture's over a checker so its alpha shows.
/// The "No picture" mark of a model that cannot be drawn: the words in a picture-sized box, a struck-through square
/// (the same mark, small) in a list row's thumbnail where the words would not fit.
pub(super) fn no_picture_mark(p: &egui::Painter, r: Rect, col: Color32) {
    if r.width() >= NO_PICTURE_WORDS_MIN {
        p.text(r.center(), Align2::CENTER_CENTER, words::t(words::NO_PICTURE), font("body", 13.0), col);
    } else {
        let m = r.shrink(r.width() * 0.28);
        p.line_segment([m.left_bottom(), m.right_top()], Stroke::new(1.4, col));
    }
}

pub(super) fn frame_picture(p: &egui::Painter, r: Rect, t: Option<egui::TextureId>, model: bool) {
    let tk = tokens();
    p.rect_filled(r, 4.0, draw::page_fill());
    if let Some(id) = t {
        let _ = model;
        // A texture keeps its shape inside the square.
        p.image(id, r.shrink(1.0), Rect::from_min_max(Pos2::ZERO, pos2(1.0, 1.0)), Color32::WHITE);
    }
    p.rect_stroke(r, 4.0, Stroke::new(1.0, rgb(tk.outline)), StrokeKind::Inside);
}
