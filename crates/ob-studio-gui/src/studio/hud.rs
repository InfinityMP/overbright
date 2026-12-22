//! The HUD workspace (docs/modding/studio-hud.md; `ob://<mod>/@hud`, Ctrl+8): the in-game HUD of a race mode drawn
//! on a screen of every common shape, with the mod's HUD layout (`frontend/ui/hud-layout.toml`) applied: each
//! top-level element's box, where it sticks to the screen's edges (its anchor), and the edits that change it, each
//! one step of the mod's history. The pictures are outlines, not the game's textures; what each box holds is the
//! element's name.
//!
//! The focus runs over the rows: the race mode and the screen size (← → change them), Start from the native layout,
//! then the elements. Enter / A on an element opens its fields (X, Y, Size, Shown, Anchor, Reset); there ▲ ▼ choose a
//! field and ← → change it (Shift: ten at a time); Esc / B goes back to the list.

use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, channel};

use egui::{Align2, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, pos2, vec2};
use glam::Vec2;
use ob_assets::frontend::assets::Assets;
use ob_assets::hud_layout::{self, ANCHORS, HudLayout};
use ob_core::draw::ui_frame::{Place, UiFrame, canvas_rect};
use ob_menus::frontend::hud::preview::{self, MODES, Part};
use ob_studio::hud::Edit;

use super::draw;
use super::words;
use crate::editor::theme::{LABEL, TITLE, font, rgb, tokens};

const ROW_H: f32 = 26.0;

/// The screen sizes the view draws: the window matrix's six, and the two shapes it lacks (4:3 and 32:9).
pub const SIZES: [(u32, u32); 8] =
    [(640, 480), (960, 600), (1280, 800), (1366, 768), (1920, 1080), (2560, 1080), (3840, 1080), (3840, 2160)];

/// The fields of an element, in the order ▲ ▼ walk them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Field {
    X,
    Y,
    Size,
    Shown,
    Anchor,
    Reset,
}

pub const FIELDS: [Field; 6] = [Field::X, Field::Y, Field::Size, Field::Shown, Field::Anchor, Field::Reset];

/// What the page asks the window to do.
#[derive(Clone, Debug, PartialEq)]
pub enum Act {
    /// Change one element's entry (one step of the mod's history).
    Edit { package: String, guid: u32, edit: Edit },
    /// Start the layout from the native HUD (one step).
    Start,
}

/// What the window gives the page for a frame.
pub struct Source<'a> {
    pub game: Option<&'a Path>,
    /// The open mod's folder (its UI textures and fonts are listed from it).
    pub dir: Option<&'a Path>,
    /// The mod's layout file as its history holds it now.
    pub text: Option<&'a str>,
}

enum Load {
    Idle,
    Reading(Receiver<Result<Assets, String>>),
    Ready(Box<Assets>),
    Failed(String),
}

/// What was drawn where (tests and the shot check).
#[derive(Clone, Debug, Default)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub preview: Option<Rect>,
    /// Each size's picture, in [`SIZES`] order.
    pub thumbs: Vec<Rect>,
    /// The boxes of the elements in the big picture, by object id.
    pub boxes: Vec<(u32, Rect)>,
}

/// The mod's UI art counts, read again at most once a second (a plain folder listing, nothing decoded).
#[derive(Default)]
pub struct ArtCount {
    at: Option<std::time::Instant>,
    dir: PathBuf,
    counts: (usize, usize, usize),
}

impl ArtCount {
    /// (UI textures, fonts, menu packages) in `dir`.
    pub fn get(&mut self, dir: &Path) -> (usize, usize, usize) {
        if self.dir != dir || self.at.is_none_or(|t| t.elapsed() > std::time::Duration::from_secs(1)) {
            self.counts = ob_assets::mod_packs::ui_art::counts(dir, ob_assets::game_assets::text_language());
            self.dir = dir.to_path_buf();
            self.at = Some(std::time::Instant::now());
        }
        self.counts
    }
}

pub struct Page {
    art_count: ArtCount,
    art_list: Option<(PathBuf, std::time::Instant, Vec<ob_assets::mod_packs::ui_art::Item>)>,
    load: Load,
    /// The race mode (index into [`MODES`]) and the screen (index into [`SIZES`]).
    pub mode: usize,
    pub size: usize,
    /// The focused row: 0 mode, 1 size, 2 start, then the elements.
    pub focus: usize,
    /// The fields of the selected element are walked (not the list).
    pub inside: bool,
    pub field: usize,
    /// The selected element's object id.
    pub selected: Option<u32>,
    parts: Vec<Part>,
    parts_for: Option<(usize, String)>,
    pub layout: HudLayout,
    scroll: f32,
    pub note: Option<String>,
    pub last: Drawn,
}

impl Default for Page {
    fn default() -> Self {
        Page::new()
    }
}

/// A canvas rectangle as pixels of a `size` screen placed by `place`.
fn to_screen(frame: &UiFrame, lo: Vec2, hi: Vec2, place: Place) -> (Vec2, Vec2) {
    (frame.to_pixels(lo, place), frame.to_pixels(hi, place))
}

impl Page {
    pub fn new() -> Page {
        Page {
            art_count: ArtCount::default(),
            art_list: None,
            load: Load::Idle,
            mode: 0,
            size: 4,
            focus: 0,
            inside: false,
            field: 0,
            selected: None,
            parts: Vec::new(),
            parts_for: None,
            layout: HudLayout::default(),
            scroll: 0.0,
            note: None,
            last: Drawn::default(),
        }
    }

    /// A page with the game's HUD already read (tests).
    #[cfg(test)]
    pub fn with_assets(a: Assets) -> Page {
        Page { load: Load::Ready(Box::new(a)), ..Page::new() }
    }

    /// The elements shown, by object id.
    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The rows the focus runs over.
    pub fn lines(&self) -> usize {
        3 + self.parts.len()
    }

    pub fn step_focus(&mut self, d: i32) -> bool {
        if self.inside {
            let j = self.field as i32 + d;
            if j < 0 || j >= FIELDS.len() as i32 {
                return false;
            }
            self.field = j as usize;
            return true;
        }
        let j = self.focus as i32 + d;
        if j < 0 || j >= self.lines() as i32 {
            return false;
        }
        self.focus = j as usize;
        self.select_focused();
        true
    }

    /// Puts the focus on row `i` (the shot's `--select`).
    pub fn focus_row(&mut self, i: usize) {
        self.focus = i.min(self.lines().saturating_sub(1));
        self.select_focused();
    }

    fn select_focused(&mut self) {
        if let Some(i) = self.focus.checked_sub(3) {
            self.selected = self.parts.get(i).map(|p| p.guid);
        }
    }

    /// The selected element.
    pub fn selected_part(&self) -> Option<&Part> {
        let g = self.selected?;
        self.parts.iter().find(|p| p.guid == g)
    }

    /// Enter / A on the focused row.
    pub fn activate(&mut self) -> Option<Act> {
        match self.focus {
            0 => {
                self.mode = (self.mode + 1) % MODES.len();
                None
            }
            1 => {
                self.size = (self.size + 1) % SIZES.len();
                None
            }
            2 => Some(Act::Start),
            _ if !self.inside => {
                self.select_focused();
                self.inside = self.selected_part().is_some();
                self.field = 0;
                None
            }
            _ => self.change(0, false),
        }
    }

    /// Esc / B: leave the fields. False when the list was already shown.
    pub fn back(&mut self) -> bool {
        std::mem::replace(&mut self.inside, false)
    }

    /// ← → (`d` = -1 / 1; `big`: ten steps) on the focused row or field.
    pub fn change(&mut self, d: i32, big: bool) -> Option<Act> {
        if !self.inside {
            match self.focus {
                0 => self.mode = (self.mode as i32 + d).rem_euclid(MODES.len() as i32) as usize,
                1 => self.size = (self.size as i32 + d).rem_euclid(SIZES.len() as i32) as usize,
                _ => {}
            }
            return None;
        }
        let part = self.selected_part()?.clone();
        let a = self.layout.of(&part.package).and_then(|m| m.get(&part.guid)).copied().unwrap_or_default();
        let step = if big { 10.0 } else { 1.0 };
        let edit = match FIELDS[self.field] {
            Field::X => Edit::Dx(a.dx + d as f32 * step),
            Field::Y => Edit::Dy(a.dy + d as f32 * step),
            Field::Size => Edit::Scale(((a.scale + d as f32 * step * 0.05) * 100.0).round() / 100.0),
            Field::Shown => Edit::Hidden(!a.hidden),
            Field::Anchor => {
                let at = a.anchor.and_then(|w| ANCHORS.iter().position(|x| *x == w));
                // None (native) sits before the first and after the last.
                let i = match (at, d) {
                    (None, d) if d >= 0 => Some(0),
                    (None, _) => Some(ANCHORS.len() - 1),
                    (Some(i), d) => {
                        let j = i as i32 + d;
                        (0..ANCHORS.len() as i32).contains(&j).then_some(j as usize)
                    }
                };
                Edit::Anchor(i.map(|i| ANCHORS[i]))
            }
            Field::Reset => Edit::Reset,
        };
        Some(Act::Edit { package: part.package, guid: part.guid, edit })
    }

    fn start_loading(&mut self, root: &Path) {
        let (tx, rx) = channel();
        let root: PathBuf = root.to_path_buf();
        std::thread::spawn(move || {
            let _ = tx.send(Assets::load(&root).map_err(|e| format!("{e:#}")));
        });
        self.load = Load::Reading(rx);
    }

    /// Wait (at most `limit`) for a read of the game's HUD that is under way to end, so a headless frame after it
    /// draws the read page whatever the speed of the disk; true when one ended here. (The tests and `--shot`
    /// draw a fixed number of frames: without this the page they see depends on how fast the read ran.)
    pub fn wait_read(&mut self, limit: std::time::Duration) -> bool {
        let Load::Reading(rx) = &self.load else { return false };
        let r = match rx.recv_timeout(limit) {
            Ok(r) => r,
            Err(std::sync::mpsc::RecvTimeoutError::Timeout) => return false,
            Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => Err("the HUD did not load".to_string()),
        };
        self.load = match r {
            Ok(a) => Load::Ready(Box::new(a)),
            Err(e) => Load::Failed(e),
        };
        self.parts_for = None;
        true
    }

    fn poll(&mut self, ctx: &egui::Context) {
        let done = match &self.load {
            Load::Reading(rx) => match rx.try_recv() {
                Ok(r) => Some(r),
                Err(std::sync::mpsc::TryRecvError::Empty) => {
                    ctx.request_repaint_after(std::time::Duration::from_millis(200));
                    None
                }
                Err(_) => Some(Err("the HUD did not load".to_string())),
            },
            _ => None,
        };
        if let Some(r) = done {
            self.load = match r {
                Ok(a) => Load::Ready(Box::new(a)),
                Err(e) => Load::Failed(e),
            };
            self.parts_for = None;
        }
    }

    /// The elements again when the mode or the layout changed.
    fn refresh(&mut self, text: Option<&str>) {
        let key = (self.mode, text.unwrap_or_default().to_string());
        if self.parts_for.as_ref() == Some(&key) {
            return;
        }
        self.layout = ob_studio::hud::read(text).unwrap_or_default();
        if let Load::Ready(a) = &self.load {
            self.parts = preview::parts(a, MODES[self.mode], &self.layout);
        }
        self.parts_for = Some(key);
        if self.selected.is_some_and(|g| !self.parts.iter().any(|p| p.guid == g)) {
            self.selected = None;
            self.inside = false;
        }
        self.focus = self.focus.min(self.lines().saturating_sub(1));
    }

    /// The native HUD as a layout file's text, for Start from the native layout (None until the game's HUD is read).
    pub fn native_text(&self) -> Option<String> {
        let Load::Ready(a) = &self.load else { return None };
        let packages: Vec<_> = hud_layout::HUD_PACKAGES.iter().filter_map(|n| a.package(n)).collect();
        (!packages.is_empty()).then(|| hud_layout::native_template(packages.iter().copied()))
    }

    pub fn crumb(&self) -> Option<String> {
        Some(format!("{} {}", words::t(words::RACE_MODES[self.mode]), size_text(SIZES[self.size])))
    }

    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool, src: Option<Source>) -> Option<Act> {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(inner);
        let mut drawn = Drawn::default();
        let mut act = None;
        let tg = clip.layout_no_wrap(words::t(words::HUD).into(), font(TITLE, 24.0), rgb(t.lime));
        let tw = tg.size().x;
        clip.galley(pos2(inner.left(), inner.top() + 14.0 - tg.size().y / 2.0), tg, rgb(t.lime));
        let line = |clip: &egui::Painter, s: &str| {
            clip.text(pos2(inner.left(), inner.top() + 60.0), Align2::LEFT_TOP, s, font("body", 15.0), rgb(t.dim));
        };
        let Some(src) = src else {
            line(&clip, words::t(words::NO_MOD_OPEN_OPEN_ONE_FOR_HUD));
            self.last = drawn;
            return None;
        };
        let Some(game) = src.game else {
            line(&clip, words::t(words::THE_HUD_NEEDS_THE_GAME_FOLDER));
            self.last = drawn;
            return None;
        };
        if matches!(self.load, Load::Idle) {
            self.start_loading(game);
        }
        self.poll(ui.ctx());
        match &self.load {
            Load::Reading(_) | Load::Idle => {
                line(&clip, words::t(words::READING_THE_GAME_S_HUD));
                self.last = drawn;
                return None;
            }
            Load::Failed(e) => {
                line(&clip, &format!("{} {e}", words::t(words::THE_GAME_S_HUD_DID_NOT_LOAD)));
                self.last = drawn;
                return None;
            }
            Load::Ready(_) => {}
        }
        self.refresh(src.text);
        let sub = words::hud_sub(self.layout.objects.values().flat_map(|m| m.values()).filter(|a| !a.is_identity()).count());
        let art = src.dir.map_or((0, 0, 0), |d| self.art_count.get(d));
        let any = art != (0, 0, 0);
        let sub = if any { format!("{sub} · {}", words::ui_art_sub(art)) } else { sub };
        clip.text(pos2(inner.left() + tw + 16.0, inner.top() + 14.0), Align2::LEFT_CENTER, sub, font("body", 14.0), rgb(t.dim));
        self.art_items(src.dir, any);

        // Three columns: the rows, the pictures, the element's fields.
        let body = Rect::from_min_max(pos2(inner.left(), inner.top() + 40.0), inner.max);
        let left_w = 250.0_f32.min(body.width() * 0.3);
        let right_w = 250.0_f32.min(body.width() * 0.3);
        let left = Rect::from_min_size(body.min, vec2(left_w, body.height()));
        let right = Rect::from_min_max(pos2(body.right() - right_w, body.top()), body.max);
        let mid = Rect::from_min_max(pos2(left.right() + 16.0, body.top()), pos2(right.left() - 16.0, body.bottom()));
        self.rows(ui, left, focused, &mut drawn, &mut act);
        self.fields(ui, right, focused, &mut drawn, &mut act);
        self.pictures(ui, mid, &mut drawn);
        self.last = drawn;
        act
    }

    fn row_bar(&self, p: &egui::Painter, r: Rect, on: bool, focused: bool) {
        let t = tokens();
        if on {
            p.rect_filled(r, 4.0, rgb(t.sel));
            if focused {
                p.rect_stroke(r.expand(1.0), 5.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
            }
        }
    }

    fn rows(&mut self, ui: &mut egui::Ui, area: Rect, focused: bool, drawn: &mut Drawn, act: &mut Option<Act>) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(area);
        let mut y = area.top();
        let head = [
            format!("{}: {}", words::t(words::RACE), words::t(words::RACE_MODES[self.mode])),
            format!("{}: {}", words::t(words::SCREEN), size_text(SIZES[self.size])),
            if self.layout.is_empty() {
                words::t(words::START_FROM_THE_NATIVE_LAYOUT).to_string()
            } else {
                words::t(words::THE_LAYOUT_HAS_ITS_OWN_FILE).to_string()
            },
        ];
        for (i, text) in head.iter().enumerate() {
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), ROW_H));
            let resp = draw::named(ui.interact(r, ui.id().with(("hud-row", i)), egui::Sense::click()), text.as_str());
            if resp.clicked() {
                self.focus = i;
                self.inside = false;
                *act = if i == 2 { Some(Act::Start) } else { self.change(1, false) };
            }
            self.row_bar(&clip, r, self.focus == i, focused && !self.inside);
            let c = if i == 2 && !self.layout.is_empty() { t.dim } else { t.ink };
            clip.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, text, font("body", 14.0), rgb(c));
            if i < 2 {
                clip.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, "← →", font("body", 12.0), rgb(t.dim));
            }
            drawn.rows.push(r);
            y += ROW_H;
        }
        y += 8.0;
        clip.text(pos2(area.left() + 4.0, y + 8.0), Align2::LEFT_CENTER, words::t(words::ELEMENTS), font(LABEL, 12.0), rgb(t.dim));
        y += 20.0;
        let list = Rect::from_min_max(pos2(area.left(), y), area.max);
        let mut list_clip = p.clone();
        list_clip.set_clip_rect(list);
        let visible = (list.height() / ROW_H).floor().max(1.0);
        let at = self.focus.saturating_sub(3) as f32;
        if self.focus >= 3 {
            if at * ROW_H < self.scroll {
                self.scroll = at * ROW_H;
            } else if (at + 1.0) * ROW_H > self.scroll + visible * ROW_H {
                self.scroll = (at + 1.0) * ROW_H - visible * ROW_H;
            }
        }
        if ui.rect_contains_pointer(list) {
            self.scroll -= ui.input(|i| i.smooth_scroll_delta.y);
        }
        self.scroll = self.scroll.clamp(0.0, (self.parts.len() as f32 * ROW_H - list.height()).max(0.0));
        if self.parts.is_empty() {
            list_clip.text(pos2(list.left() + 8.0, list.top() + 6.0), Align2::LEFT_TOP, words::t(words::NO_ELEMENTS_SHOWN), font("body", 14.0), rgb(t.dim));
        }
        for (i, part) in self.parts.clone().iter().enumerate() {
            let r = Rect::from_min_size(pos2(list.left(), list.top() + i as f32 * ROW_H - self.scroll), vec2(list.width(), ROW_H));
            if r.bottom() < list.top() || r.top() > list.bottom() {
                continue;
            }
            let on = self.focus == i + 3;
            let resp = draw::named(ui.interact(r.intersect(list), ui.id().with(("hud-part", part.guid)), egui::Sense::click()), part.label.as_str());
            if resp.clicked() {
                self.focus = i + 3;
                self.selected = Some(part.guid);
                self.inside = false;
            }
            self.row_bar(&list_clip, r, on, focused && !self.inside);
            let entry = self.layout.of(&part.package).and_then(|m| m.get(&part.guid));
            let c = if entry.is_some_and(|a| a.hidden) { t.dim } else { t.ink };
            list_clip.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &part.label, font("body", 13.0), rgb(c));
            if entry.is_some_and(|a| !a.is_identity()) {
                list_clip.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, "·", font("body", 18.0), rgb(t.lime));
            }
            if on {
                drawn.rows.push(r.intersect(list));
            }
        }
    }

    /// The mod's UI art with what the game does with each file, read again at most every two seconds.
    fn art_items(&mut self, dir: Option<&Path>, any: bool) {
        let (Some(dir), true, Load::Ready(a)) = (dir, any, &self.load) else {
            self.art_list = None;
            return;
        };
        let stale = self.art_list.as_ref().is_none_or(|(d, at, _)| d != dir || at.elapsed() > std::time::Duration::from_secs(2));
        if stale {
            let items = ob_assets::mod_packs::ui_art::scan(
                dir,
                a,
                ob_assets::game_assets::text_language(),
                &mut Default::default(),
                "this mod",
            );
            self.art_list = Some((dir.to_path_buf(), std::time::Instant::now(), items));
        }
    }

    fn fields(&mut self, ui: &mut egui::Ui, area: Rect, focused: bool, drawn: &mut Drawn, act: &mut Option<Act>) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut clip = p.clone();
        clip.set_clip_rect(area);
        let Some(part) = self.selected_part().cloned() else {
            clip.text(area.left_top() + vec2(0.0, 8.0), Align2::LEFT_TOP, words::t(words::PICK_AN_ELEMENT), font("body", 14.0), rgb(t.dim));
            return;
        };
        clip.text(area.left_top() + vec2(0.0, 2.0), Align2::LEFT_TOP, &part.label, font(LABEL, 15.0), rgb(t.lime));
        clip.text(
            area.left_top() + vec2(0.0, 22.0),
            Align2::LEFT_TOP,
            format!("{}/0x{:08X}", part.package, part.guid),
            font("body", 12.0),
            rgb(t.dim),
        );
        let a = self.layout.of(&part.package).and_then(|m| m.get(&part.guid)).copied().unwrap_or_default();
        let mut y = area.top() + 48.0;
        for (i, f) in FIELDS.iter().enumerate() {
            let r = Rect::from_min_size(pos2(area.left(), y), vec2(area.width(), ROW_H));
            let on = self.inside && self.field == i;
            self.row_bar(&clip, r, on, focused);
            let (name, value) = match f {
                Field::X => (words::t(words::MOVE_RIGHT), format!("{}", a.dx)),
                Field::Y => (words::t(words::MOVE_DOWN), format!("{}", a.dy)),
                Field::Size => (words::t(words::SIZE), format!("{}", a.scale)),
                Field::Shown => (words::t(words::SHOWN), words::t(if a.hidden { words::t(words::NO) } else { words::t(words::YES) }).to_string()),
                Field::Anchor => (
                    words::t(words::STICKS_TO),
                    a.anchor.map_or_else(|| words::t(words::THE_ORIGINAL_S_RULE).to_string(), |w| anchor_text(w)),
                ),
                Field::Reset => (words::t(words::RESET), String::new()),
            };
            clip.text(pos2(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, name, font("body", 14.0), rgb(t.ink));
            clip.text(pos2(r.right() - 8.0, r.center().y), Align2::RIGHT_CENTER, &value, font("body", 14.0), rgb(t.dim));
            let said = if value.is_empty() { name.to_string() } else { format!("{name}: {value}") };
            let resp = draw::named(ui.interact(r, ui.id().with(("hud-field", i)), egui::Sense::click()), said);
            if resp.clicked() {
                self.inside = true;
                self.field = i;
                *act = self.change(1, false);
            }
            drawn.rows.push(r);
            y += ROW_H;
        }
        let hint = clip.layout(words::t(words::HUD_FIELDS_HINT).into(), font("body", 12.0), rgb(t.dim), area.width());
        let mut below = y + 8.0 + hint.size().y;
        clip.galley(pos2(area.left(), y + 8.0), hint, rgb(t.dim));
        self.art_block(&clip, area, &mut below);
    }

    /// The UI art list under the fields: one line per file, with what the game does with it.
    fn art_block(&self, clip: &egui::Painter, area: Rect, y: &mut f32) {
        let t = tokens();
        let Some((_, _, items)) = &self.art_list else { return };
        *y += 10.0;
        clip.text(pos2(area.left(), *y), Align2::LEFT_TOP, words::t(words::UI_ART), font(LABEL, 13.0), rgb(t.lime));
        *y += 20.0;
        for i in items {
            if *y > area.bottom() - 12.0 {
                break;
            }
            let bad = matches!(i.state, ob_assets::mod_packs::ui_art::State::Broken(_) | ob_assets::mod_packs::ui_art::State::Unknown);
            clip.text(pos2(area.left(), *y), Align2::LEFT_TOP, i.line(), font("body", 11.0), rgb(if bad { t.dim } else { t.ink }));
            *y += 15.0;
        }
    }

    fn pictures(&mut self, ui: &mut egui::Ui, area: Rect, drawn: &mut Drawn) {
        let thumbs_h = 74.0_f32.min(area.height() * 0.3);
        let big = Rect::from_min_max(area.min, pos2(area.right(), area.bottom() - thumbs_h - 10.0));
        let (w, h) = SIZES[self.size];
        let r = fit(big, w as f32 / h as f32);
        drawn.preview = Some(r);
        let boxes = self.screen(&ui.painter().clone(), r, SIZES[self.size], true);
        drawn.boxes = boxes;
        // Click an element in the picture.
        let said = format!("{} {}", words::t(words::HUD), size_text(SIZES[self.size]));
        let resp = draw::named(ui.interact(r, ui.id().with("hud-picture"), egui::Sense::click()), said);
        if resp.clicked()
            && let Some(at) = resp.interact_pointer_pos()
        {
            let hit = drawn.boxes.iter().rev().find(|(_, b)| b.contains(at)).map(|(g, _)| *g);
            if let Some(g) = hit {
                self.selected = Some(g);
                if let Some(i) = self.parts.iter().position(|p| p.guid == g) {
                    self.focus = i + 3;
                    self.inside = false;
                }
            }
        }
        // The matrix: every size, small.
        let strip = Rect::from_min_max(pos2(area.left(), area.bottom() - thumbs_h), area.max);
        let cell_w = strip.width() / SIZES.len() as f32;
        for (i, s) in SIZES.iter().enumerate() {
            let cell = Rect::from_min_size(pos2(strip.left() + i as f32 * cell_w, strip.top()), vec2(cell_w - 6.0, thumbs_h));
            let tr = fit(cell, s.0 as f32 / s.1 as f32);
            self.screen(&ui.painter().clone(), tr, *s, false);
            let resp = draw::named(ui.interact(cell, ui.id().with(("hud-thumb", i)), egui::Sense::click()), size_text(*s));
            if resp.clicked() {
                self.size = i;
            }
            if i == self.size {
                let t = tokens();
                ui.painter().rect_stroke(tr.expand(2.0), 3.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Outside);
            }
            drawn.thumbs.push(tr);
        }
    }

    /// One screen of `size` in `r`: the canvas, the safe area, the elements and their anchors. Returns the boxes.
    fn screen(&self, painter: &egui::Painter, r: Rect, size: (u32, u32), detail: bool) -> Vec<(u32, Rect)> {
        let t = tokens();
        // Nothing of an element that lies off the screen is drawn.
        let p = &painter.with_clip_rect(r.expand(3.0).intersect(painter.clip_rect()));
        p.rect_filled(r, 2.0, draw::page_fill());
        p.rect_stroke(r, 2.0, Stroke::new(1.0, rgb(t.outline)), StrokeKind::Inside);
        let k = r.width() / size.0 as f32;
        let at = |v: Vec2| pos2(r.left() + v.x * k, r.top() + v.y * k);
        let frame = UiFrame::with_hud(size, false);
        let (cx, cy, cw, ch) = canvas_rect(size);
        let dim = Stroke::new(1.0, rgb(t.dim).gamma_multiply(0.6));
        let canvas = Rect::from_min_max(at(Vec2::new(cx, cy)), at(Vec2::new(cx + cw, cy + ch)));
        p.add(Shape::dashed_line(&[canvas.left_top(), canvas.right_top(), canvas.right_bottom(), canvas.left_bottom(), canvas.left_top()], dim, 4.0, 3.0));
        let mut out = Vec::new();
        for part in &self.parts {
            let place = Place { x: part.place.0, y: part.place.1, fill: false, stretch: false, hud: part.hud, bleed: false };
            let (lo, hi) = to_screen(&frame, part.rect[0], part.rect[1], place);
            let b = Rect::from_min_max(at(lo), at(hi));
            let entry = self.layout.of(&part.package).and_then(|m| m.get(&part.guid));
            let hidden = entry.is_some_and(|a| a.hidden);
            let on = self.selected == Some(part.guid);
            let anchored = entry.is_some_and(|a| a.anchor.is_some());
            let colour = if on { rgb(t.lime) } else if anchored { rgb(t.info) } else { rgb(t.ink).gamma_multiply(0.75) };
            if on {
                p.rect_filled(b, 1.0, rgb(t.lime).gamma_multiply(0.18));
                if detail {
                    p.text(b.left_top() + vec2(2.0, -2.0), Align2::LEFT_BOTTOM, &part.label, font("body", 11.0), rgb(t.lime));
                }
            }
            if hidden {
                p.add(Shape::dashed_line(&[b.left_top(), b.right_top(), b.right_bottom(), b.left_bottom(), b.left_top()], Stroke::new(1.0, colour), 3.0, 3.0));
            } else {
                p.rect_stroke(b, 0.0, Stroke::new(if on { 2.0 } else { 1.0 }, colour), StrokeKind::Inside);
            }
            if detail {
                // The edge each element sticks to: a tick on the screen's border, joined to the box when it is
                // anchored by the layout.
                let tick = pos2(
                    match place.x {
                        ..0 => r.left(),
                        0 => b.center().x,
                        _ => r.right(),
                    },
                    match place.y {
                        ..0 => r.top(),
                        0 => b.center().y,
                        _ => r.bottom(),
                    },
                );
                if place.x != 0 || place.y != 0 {
                    p.circle_filled(tick, if anchored { 3.5 } else { 2.0 }, colour);
                    if anchored || on {
                        p.line_segment([tick, b.center()], Stroke::new(1.0, colour.gamma_multiply(0.6)));
                    }
                }
            }
            out.push((part.guid, b));
        }
        if detail {
            let label = format!("{} · {}", size_text(size), aspect(size));
            p.text(r.left_bottom() + vec2(4.0, -3.0), Align2::LEFT_BOTTOM, label, font("body", 11.0), rgb(t.dim));
        }
        out
    }
}

/// The largest rectangle of `aspect` (w / h) centred in `r`.
fn fit(r: Rect, aspect: f32) -> Rect {
    let (mut w, mut h) = (r.width(), r.width() / aspect);
    if h > r.height() {
        h = r.height();
        w = h * aspect;
    }
    Rect::from_center_size(r.center(), vec2(w.max(1.0), h.max(1.0)))
}

pub fn size_text(s: (u32, u32)) -> String {
    format!("{} × {}", s.0, s.1)
}

fn aspect(s: (u32, u32)) -> String {
    let g = gcd(s.0, s.1);
    format!("{}:{}", s.0 / g, s.1 / g)
}

fn gcd(a: u32, b: u32) -> u32 {
    if b == 0 { a.max(1) } else { gcd(b, a % b) }
}

fn anchor_text(a: (i8, i8)) -> String {
    let w = hud_layout::anchor_word(a);
    let mut it = w.split('-');
    let parts: Vec<String> = it
        .by_ref()
        .map(|p| match p {
            "left" => words::t(words::LEFT).to_string(),
            "right" => words::t(words::RIGHT).to_string(),
            "top" => words::t(words::TOP).to_string(),
            "bottom" => words::t(words::BOTTOM).to_string(),
            _ => words::t(words::CENTRE).to_string(),
        })
        .collect();
    parts.join(" ")
}

#[allow(dead_code)]
fn unused(_: Pos2, _: Color32) {}
