//! The Data page (docs/modding/studio.md, "Data"; `ob://<mod>/@data`, Ctrl+G): one kind of record at a time as a
//! table, its columns the kind's schema ([`ob_studio::data`]), its rows the Changes view's rows, so every cell says
//! whether it is yours (the dot), the original's (the ring) or another mod's (the diamond) and shows the original
//! beside a value of yours. Click a header or Enter on it to sort; type in the search box to narrow the rows; Enter
//! on a cell edits it, Enter keeps it as one undo step (Ctrl+Z takes it back), Esc leaves it. A column the format
//! cannot write yet is read-only.

use egui::{Align2, Rect, Stroke, StrokeKind, pos2, vec2};
use ob_studio::changes::map::PLACEMENT;
use ob_studio::changes::{From, Row};
use ob_studio::data::{CellEdit, Grid, KINDS, Span, all_kinds, refusals_sentence};

use crate::editor::theme::{self, LABEL, SEMI, TITLE, font, rgb, tokens};

use super::draw::{self, Source};
use super::words;

const ROW_H: f32 = 28.0;
const HEAD_H: f32 = 30.0;
/// The room at the right of a row for its "In Changes" button.
const SHOW_W: f32 = 112.0;
/// The least width of a column: a table with many columns (the Cars table has dozens) scrolls sideways instead of
/// squeezing every label to nothing.
const MIN_COL: f32 = 120.0;
/// The least width of the name column.
const MIN_NAME: f32 = 170.0;
/// The pinned name column of the game's own records (a row header, not a data column).
const NAME_W: f32 = 150.0;

/// The kind's name on its tab.
pub fn kind_name(kind: &str) -> &'static str {
    if kind == PLACEMENT {
        words::t(words::PROPS)
    } else if kind == ob_studio::records::CAR {
        words::t(words::CARS)
    } else if kind == ob_studio::records::PART {
        words::t(words::LABEL_PARTS)
    } else if kind == ob_studio::records::PRESET {
        words::t(words::PRESET_CARS)
    } else if kind == ob_studio::strings::KIND {
        words::t(words::LABEL_STRINGS)
    } else if ob_studio::records::is_career(kind) {
        career_name(kind)
    } else if ob_studio::records::is_magazine(kind) {
        magazine_name(kind)
    } else if kind == ob_studio::records::PLACE {
        words::t(words::WORLD_PLACES)
    } else if kind == ob_studio::records::DISTRICT {
        words::t(words::WORLD_DISTRICTS)
    } else {
        words::t(words::RACES)
    }
}

/// A magazine kind's name on its tab.
fn magazine_name(kind: &str) -> &'static str {
    use ob_studio::records as r;
    words::t(match kind {
        r::MAGAZINE_CAMERA => words::MAG_CAMERAS,
        r::MAGAZINE_SETUP => words::MAG_SETUPS,
        r::MAGAZINE_ENVMAP => words::LABEL_ENVIRONMENT_MAPS,
        r::SHOWCASE_CAMERA => words::SHOW_CAMERAS,
        r::SHOWCASE_LIGHT => words::SHOW_LIGHTS,
        _ => words::SHOW_SETUPS,
    })
}

/// A career kind's name on its tab.
fn career_name(kind: &str) -> &'static str {
    use ob_studio::records as r;
    words::t(match kind {
        r::EVENT => words::CAREER_EVENTS,
        r::STAGE => words::CAREER_STAGES,
        r::SPONSOR => words::CAREER_SPONSORS,
        r::MILESTONE => words::CAREER_MILESTONES,
        r::PICKUP => words::CAREER_PICKUPS,
        r::CHALLENGE => words::CAREER_CHALLENGES,
        r::TRICK => words::CAREER_TRICKS,
        _ => words::CAREER_TRACKS,
    })
}

/// What the page asks the shell to do.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Ask {
    /// Write `text` in a cell, as one undo step.
    Edit { kind: &'static str, key: String, field: &'static str, text: String },
    /// Write several cells (a fill, a paste, an import) as one undo step named `label`.
    Cells { kind: &'static str, edits: Vec<CellEdit>, label: String, refused: String },
    /// Put this text on the clipboard.
    Copy(String),
    /// Write the table to its file.
    Export,
    /// Bring the table's file back as edits.
    Import,
    /// The Strings tab's Add language dialog.
    AddLanguage,
    /// The Strings tab's Add string dialog.
    AddString,
    /// Show the row's entry on the Changes page.
    Changes { kind: &'static str, key: String },
    /// The page's own state moved (nothing for the shell to do).
    Moved,
    /// The Dyno view's edits of one car, as one undo step named `label` (held to the game's own range unless the mod
    /// opted in).
    Dyno { edits: Vec<CellEdit>, label: String },
    /// Turn the mod's "Beyond the original's limits" on or off.
    Beyond(bool),
    /// Start the game on this mod (the F5 target).
    TestDrive,
}

/// What the page drew where (the tests' clip check).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Drawn {
    pub rows: Vec<Rect>,
    pub header: Option<Rect>,
    pub focus: Option<Rect>,
}

/// A click in the table: a cell's (`col`) or a row's name (`named`: the name is a cell of its own, the Dyno's).
#[derive(Clone, Copy, Debug)]
struct Click {
    row: usize,
    col: Option<usize>,
    named: bool,
    shift: bool,
    twice: bool,
}

/// A cell's text on its way to the mod.
#[derive(Clone, Debug)]
struct Typed {
    kind: &'static str,
    key: String,
    col: usize,
    anchor: Option<(usize, usize)>,
    text: String,
}

/// The page's state in one window.
#[derive(Debug)]
pub struct Page {
    pub kind: &'static str,
    pub grid: Option<Grid>,
    /// The focused row of what is shown; None: the header (Enter sorts the focused column).
    pub row: Option<usize>,
    pub col: usize,
    /// The other corner of a selection of several cells (the focus is the first).
    pub anchor: Option<(usize, usize)>,
    /// Pad: the directions extend the selection (the pad has no Shift).
    pub extend: bool,
    /// The text of the cell being edited.
    pub editing: Option<String>,
    /// The search box has the keys.
    pub searching: bool,
    release: bool,
    pub note: Option<String>,
    /// The note that says why something was refused, while it is the one shown (drawn as an error).
    bad: Option<String>,
    /// The cell whose typed text was handed on and what it said, until the shell says whether it was written
    /// ([`Page::wrote`]): a refused one is open again with its text.
    typed: Option<Typed>,
    /// The car's name is the focused cell (← from the first value, or a click on it): Enter opens the Dyno.
    pub on_name: bool,
    /// The last input was a pad (the Dyno's hint names its buttons).
    pub pad_hint: bool,
    /// Open the Dyno on this car when the Cars table is next shown (`--dyno`).
    pub dyno_open: Option<String>,
    /// Asks the page made outside a draw (a key step in the Dyno); the shell takes them each frame.
    pub queued: Vec<Ask>,
    /// A kind tab was clicked (the shell loads it: the rows are the Changes page's).
    pub kind_pick: Option<&'static str>,
    scroll: f32,
    /// How far the columns are scrolled sideways.
    hscroll: f32,
    /// The rows the last frame had room for.
    pub shown: usize,
    pub last: Drawn,
    /// Which values more than one mod changes (the Stack chip), from the Changes page's data.
    pub index: super::stack::Index,
    /// The Dyno view of the Cars table.
    pub dyno: super::dyno::State,
}

impl Default for Page {
    fn default() -> Page {
        Page {
            kind: KINDS[0],
            grid: None,
            row: Some(0),
            col: 0,
            anchor: None,
            extend: false,
            editing: None,
            searching: false,
            release: false,
            note: None,
            bad: None,
            typed: None,
            on_name: false,
            pad_hint: false,
            dyno_open: None,
            queued: Vec::new(),
            kind_pick: None,
            scroll: 0.0,
            hscroll: 0.0,
            shown: 10,
            last: Drawn::default(),
            index: Default::default(),
            dyno: Default::default(),
        }
    }
}

impl Page {
    /// Say why something was refused.
    pub fn refuse(&mut self, why: String) {
        self.bad = Some(why.clone());
        self.note = Some(why);
    }

    /// The note says a refusal.
    pub fn refused(&self) -> bool {
        self.note.is_some() && self.note == self.bad
    }

    /// What came of an edit handed to the shell, once the page's rows are read again. A refused cell is open again
    /// with the text typed into it.
    pub fn wrote(&mut self, done: Result<String, String>) {
        let typed = self.typed.take();
        match done {
            Ok(l) => {
                (self.note, self.bad) = (Some(l), None);
            }
            Err(e) => {
                self.refuse(e);
                if let Some(t) = typed.filter(|t| t.kind == self.kind) {
                    self.reopen(t);
                }
            }
        }
    }

    fn reopen(&mut self, t: Typed) {
        let Some(g) = &self.grid else { return };
        // The search may hide the row now: then the text only stays in the note.
        let Some(r) = (0..g.counts().1).find(|i| g.key(*i) == Some(t.key.as_str())) else { return };
        (self.row, self.col, self.anchor, self.on_name) = (Some(r), t.col, t.anchor, false);
        self.editing = Some(t.text);
    }

    /// Before the focus goes elsewhere: what is typed is taken as Enter takes it.
    pub fn leave_cell(&mut self) -> Option<Ask> {
        if self.editing.is_some() && !self.on_dyno() { self.activate() } else { None }
    }

    /// Take the Changes view's rows (again), keeping the kind, the sort, the search and the focus.
    pub fn load(&mut self, rows: &[Row]) {
        match &mut self.grid {
            Some(g) if g.kind == self.kind => g.reload(rows),
            _ => self.grid = Grid::from_rows(self.kind, rows),
        }
        self.clamp();
    }

    fn clamp(&mut self) {
        let (cols, rows) = self.grid.as_ref().map_or((0, 0), |g| (g.columns.len(), g.counts().1));
        self.col = self.col.min(cols.saturating_sub(1));
        self.row = self.row.map(|r| r.min(rows.saturating_sub(1)));
        if rows == 0 {
            self.row = None;
        }
    }

    /// The Dyno view has the page (the Cars table's other view).
    pub fn on_dyno(&self) -> bool {
        self.dyno.on && self.kind == ob_studio::records::CAR
    }

    /// Opens the Dyno on the focused car (the Cars table only).
    pub fn open_dyno(&mut self) -> bool {
        if self.kind != ob_studio::records::CAR {
            return false;
        }
        let Some(key) = self.row.and_then(|r| self.grid.as_ref()?.key(r).map(str::to_string)) else { return false };
        let name = key.strip_prefix("car:").unwrap_or(&key).to_string();
        self.dyno.open(&name);
        self.editing = None;
        self.note = Some(words::t(if self.pad_hint { words::DYNO_PAD } else { words::DYNO_KEYS }).into());
        true
    }

    /// Dyno: up and down change the focused value one step (up: more).
    fn dyno_step(&mut self, d: i32) {
        match self.dyno.nudge(-d) {
            Ok(a) => self.queued.push(a),
            Err(e) => self.refuse(e),
        }
    }

    /// Dyno: Enter keeps the typed value, or starts typing over the focused one.
    fn dyno_activate(&mut self) -> Option<Ask> {
        if let Some(text) = self.editing.take() {
            return match self.dyno.typed(&text) {
                Ok(a) => Some(a),
                Err(e) => {
                    self.refuse(e);
                    self.editing = Some(text);
                    None
                }
            };
        }
        self.editing = self.dyno.text_of_focused();
        None
    }

    pub fn typing(&self) -> bool {
        self.editing.is_some() || self.searching
    }

    /// Focus the row whose key is `key` (or ends with `:key`) among the rows shown.
    pub fn focus_key(&mut self, key: &str) -> bool {
        let Some(g) = &self.grid else { return false };
        let at = (0..g.counts().1).find(|i| g.key(*i).is_some_and(|k| k == key || k.ends_with(&format!(":{key}"))));
        if let Some(i) = at {
            self.row = Some(i);
            self.anchor = None;
        }
        at.is_some()
    }

    pub fn set_kind(&mut self, kind: &'static str, rows: &[Row]) {
        // The Career tab's own name opens its first kind.
        let kind = ob_studio::records::kind(kind).unwrap_or(kind);
        if self.kind != kind {
            self.kind = kind;
            self.on_name = false;
            self.grid = None;
            self.col = 0;
            self.row = Some(0);
            self.editing = None;
            self.load(rows);
        }
    }

    /// Coming to the page: when the shown kind has no values in this mod, open the first kind that has some.
    pub fn open_on_values(&mut self, rows: &[Row]) {
        if rows.iter().any(|r| r.kind == self.kind) {
            return;
        }
        if let Some(k) = KINDS.into_iter().find(|k| rows.iter().any(|r| r.kind == *k)) {
            self.set_kind(k, rows);
        }
    }

    /// The other kind's tab.
    pub fn other_kind(&self) -> &'static str {
        KINDS.into_iter().find(|k| *k != self.kind).unwrap_or(self.kind)
    }

    /// The selected cells (the focus alone when no more are selected).
    pub fn span(&self) -> Option<Span> {
        let r = self.row?;
        Some(Span::between(self.anchor.unwrap_or((r, self.col)), (r, self.col)))
    }

    /// Several cells are selected.
    pub fn multi(&self) -> bool {
        self.span().is_some_and(|s| s.cells() > 1)
    }

    fn start_extending(&mut self, extend: bool) -> bool {
        let on = (extend || self.extend) && self.row.is_some();
        if on {
            self.anchor = self.anchor.or(self.row.map(|r| (r, self.col)));
        } else {
            self.anchor = None;
        }
        on
    }

    /// ↑ ↓: a row on (the header above the first); false past the ends. With `extend` (Shift) the selection grows.
    pub fn step_row(&mut self, d: i32, extend: bool) -> bool {
        if self.on_dyno() {
            self.dyno.coarse = extend || self.extend;
            self.dyno_step(d);
            return true;
        }
        let n = self.grid.as_ref().map_or(0, |g| g.counts().1) as i32;
        let cur = self.row.map_or(-1, |r| r as i32);
        let on = self.start_extending(extend);
        let to = (cur + d).clamp(if on { 0 } else { -1 }, n - 1);
        self.row = (to >= 0).then_some(to as usize);
        to != cur
    }

    /// ← →: a column on (with `extend`, the selection grows).
    pub fn step_col(&mut self, d: i32, extend: bool) -> bool {
        if self.on_dyno() {
            let _ = extend;
            self.dyno.move_focus(d);
            return true;
        }
        let n = self.grid.as_ref().map_or(0, |g| g.columns.len()) as i32;
        // The car's name is the cell before the first value.
        if self.kind == ob_studio::records::CAR && self.row.is_some() && !extend && !self.extend {
            if d > 0 && self.on_name {
                self.on_name = false;
                return true;
            }
            if d < 0 && self.col == 0 && !self.on_name {
                self.on_name = true;
                self.anchor = None;
                return true;
            }
        }
        self.start_extending(extend);
        let to = (self.col as i32 + d).clamp(0, (n - 1).max(0)) as usize;
        let moved = to != self.col;
        self.col = to;
        moved
    }

    /// Ctrl+A: every shown cell.
    pub fn select_all(&mut self) {
        let Some(g) = &self.grid else { return };
        let (rows, cols) = (g.counts().1, g.columns.len());
        if rows == 0 || cols == 0 {
            return;
        }
        self.anchor = Some((0, 0));
        self.row = Some(rows - 1);
        self.col = cols - 1;
    }

    /// Pad View: the directions extend the selection, or stop doing so.
    pub fn toggle_extend(&mut self) {
        self.extend = !self.extend;
        if self.on_dyno() {
            self.note = Some((if self.extend { words::t(words::DYNO_COARSE_ON) } else { words::t(words::DYNO_COARSE_OFF) }).into());
            return;
        }
        self.note = Some((if self.extend { words::t(words::SELECT_MODE_ON) } else { words::t(words::SELECT_MODE_OFF) }).into());
        if !self.extend {
            self.anchor = None;
        }
    }

    fn cells_word(n: usize) -> String {
        format!("{n} {}", words::t(words::CELLS).to_lowercase())
    }

    /// Ctrl+C: the selection as text for the clipboard.
    pub fn copy(&mut self) -> Option<Ask> {
        let (g, s) = (self.grid.as_ref()?, self.span()?);
        self.note = Some(format!("{} {}", words::t(words::COPIED), Self::cells_word(s.cells())));
        Some(Ask::Copy(g.copy_text(s)))
    }

    /// Ctrl+V: `text` into the selection (one value into every selected cell, a block from its first cell).
    pub fn paste(&mut self, text: &str) -> Option<Ask> {
        let (g, s) = (self.grid.as_ref()?, self.span()?);
        let done = g.paste(s, text);
        self.cells(done, words::t(words::PASTE), words::t(words::NOT_PASTED))
    }

    /// Edits as an ask, or the refusal's words as the note.
    fn cells(
        &mut self,
        done: Result<Vec<CellEdit>, Vec<ob_studio::data::Refusal>>,
        what: &str,
        refused: &str,
    ) -> Option<Ask> {
        let kind = self.grid.as_ref()?.kind;
        match done {
            Ok(edits) if edits.is_empty() => {
                self.note = Some(words::t(words::NOTHING_TO_CHANGE).into());
                None
            }
            Ok(edits) => {
                let label = format!("{what} {}", Self::cells_word(edits.len()));
                Some(Ask::Cells { kind, edits, label, refused: refused.to_string() })
            }
            Err(r) => {
                self.wrote(Err(format!("{refused}: {}", refusals_sentence(&r))));
                None
            }
        }
    }

    /// The table's file, read, as edits (every cell that differs).
    pub fn import(&mut self, text: &str) -> Option<Ask> {
        let done = self.grid.as_ref()?.import(text);
        self.cells(done, words::t(words::IMPORT_TABLE), words::t(words::NOT_IMPORTED))
    }

    /// Enter / pad A: sort on the header, start editing a cell, keep what is typed.
    pub fn activate(&mut self) -> Option<Ask> {
        if self.on_dyno() {
            return self.dyno_activate();
        }
        if self.kind == ob_studio::records::CAR && self.editing.is_none() && self.on_name && self.row.is_some() {
            return self.open_dyno().then_some(Ask::Moved);
        }
        let g = self.grid.as_ref()?;
        if let Some(text) = self.editing.take() {
            let r = self.row?;
            let col = self.col.min(g.columns.len().saturating_sub(1));
            let c = g.columns[col];
            let several = self.span().filter(|s| s.cells() > 1);
            // Shown with six digits and not touched: the value stays as it is, to the last digit.
            if several.is_none() && g.cell(r, col).is_some_and(|x| ob_studio::data::shown(c.ty, &x.text) == text) {
                return None;
            }
            self.typed = Some(Typed { kind: self.kind, key: g.key(r)?.to_string(), col, anchor: self.anchor, text: text.clone() });
            if let Some(span) = several {
                let done = g.fill(span, &text);
                return self.cells(done, words::t(words::FILL), words::t(words::NOT_CHANGED));
            }
            let key = g.key(r)?.to_string();
            return Some(Ask::Edit { kind: g.kind, key, field: c.field, text });
        }
        let Some(r) = self.row else {
            self.grid.as_mut()?.sort_by(self.col);
            return Some(Ask::Moved);
        };
        let c = g.columns[self.col];
        if !c.editable && !self.multi() {
            self.refuse(format!("{} cannot be changed here yet", c.label));
            return None;
        }
        // A switch flips; the rest is typed.
        if c.ty == ob_studio::data::Ty::Bool && !self.multi() {
            let key = g.key(r)?.to_string();
            let text = if g.cell(r, self.col)?.text == "yes" { "no" } else { "yes" };
            return Some(Ask::Edit { kind: g.kind, key, field: c.field, text: text.into() });
        }
        self.editing = Some(ob_studio::data::shown(c.ty, &g.cell(r, self.col)?.text));
        None
    }

    /// A click on a cell or a row's name: what was typed elsewhere is kept first, then the focus goes there; the
    /// second click of a double click starts the cell's edit (as Enter does).
    fn click(&mut self, c: Click) -> Option<Ask> {
        let kept = self.leave_cell();
        if self.editing.is_some() {
            // Refused: the cell is open again with its text.
            return kept;
        }
        if c.shift && self.row.is_some() {
            self.anchor = self.anchor.or(self.row.map(|r| (r, self.col)));
        } else {
            self.anchor = None;
        }
        self.row = Some(c.row);
        self.on_name = c.named;
        if let Some(col) = c.col {
            self.col = col;
        }
        if c.twice && kept.is_none() {
            return self.activate();
        }
        kept
    }

    /// Esc / pad B: leave an edit or the search; false when there was none.
    pub fn back(&mut self) -> bool {
        if self.on_dyno() {
            if self.editing.take().is_none() {
                self.dyno.on = false;
                self.note = None;
            }
            return true;
        }
        let was = self.editing.take().is_some() || self.searching || self.anchor.take().is_some();
        self.extend = false;
        if self.searching {
            self.searching = false;
            self.release = true;
        }
        was
    }

    /// The focused cell's stack: (kind, key, field, mods), when several mods change that value.
    pub fn focused_stack(&self) -> Option<(String, String, String, usize)> {
        let g = self.grid.as_ref()?;
        let (key, field) = (g.key(self.row?)?, g.columns.get(self.col)?.field);
        let n = self.index.count(g.kind, key, field)?;
        Some((g.kind.to_string(), key.to_string(), field.to_string(), n))
    }

    /// The focused row's Changes entry.
    pub fn focused_changes(&self) -> Option<Ask> {
        let g = self.grid.as_ref().filter(|g| g.kind != ob_studio::strings::KIND)?;
        Some(Ask::Changes { kind: g.kind, key: g.key(self.row?)?.to_string() })
    }

    /// Draw the page into the slab's `inner` rect; what it asks and what was drawn where.
    pub fn draw(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool) -> (Option<Ask>, Drawn) {
        let (ask, drawn) = self.draw_page(ui, inner, focused);
        self.last = drawn.clone();
        (ask, drawn)
    }

    fn draw_page(&mut self, ui: &mut egui::Ui, inner: Rect, focused: bool) -> (Option<Ask>, Drawn) {
        let t = tokens();
        let p = ui.painter().clone();
        let mut ask = None;
        let mut drawn = Drawn::default();
        let y0 = inner.top();
        let tg = p.layout_no_wrap(words::t(words::DATA).into(), font(TITLE, 24.0), rgb(t.lime));
        let tw = tg.size().x;
        p.galley(pos2(inner.left(), y0 + 14.0 - tg.size().y / 2.0), tg, rgb(t.lime));
        let mut x = inner.left() + tw + 18.0;
        // The eight career kinds share one tab, "Career"; a second row names them while it is the current one. The
        // magazines' kinds and free roam's (places, districts) do the same.
        let in_career = ob_studio::records::is_career(self.kind);
        let in_magazines = ob_studio::records::is_magazine(self.kind);
        let in_world = ob_studio::records::is_world(self.kind);
        let tabs: Vec<&'static str> = all_kinds()
            .into_iter()
            .filter(|k| {
                use ob_studio::records as r;
                !r::is_career(k) && !r::is_magazine(k) && !r::is_world(k)
            })
            .collect();
        let mut tab_list: Vec<(&'static str, &'static str, bool)> = Vec::new();
        for k in tabs {
            tab_list.push((k, kind_name(k), k == self.kind));
            if k == ob_studio::records::PRESET {
                tab_list.push((ob_studio::records::CAREER_KINDS[0], words::t(words::SAVES_CAREER), in_career));
                tab_list.push((ob_studio::records::MAGAZINE_KINDS[0], words::t(words::MAGAZINES_TAB), in_magazines));
                tab_list.push((ob_studio::records::WORLD_KINDS[0], words::t(words::WORLD_2), in_world));
            }
        }
        for (k, label, cur) in tab_list {
            let g = p.layout_no_wrap(label.into(), draw::label_font(16.0), rgb(t.ink));
            let r = Rect::from_min_size(pos2(x, y0), vec2(g.size().x + 20.0, 28.0));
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
            if super::draw::named(ui.interact(r, egui::Id::new(("data-kind", k)), egui::Sense::click()), label).clicked() {
                self.kind_pick = Some(k);
            }
            x = r.right() + 6.0;
        }
        // The career's own tabs.
        let mut sub_h = 0.0;
        if in_career || in_magazines || in_world {
            sub_h = 34.0;
            let mut sx = inner.left();
            let group: &[&'static str] = if in_career {
                &ob_studio::records::CAREER_KINDS
            } else if in_magazines {
                &ob_studio::records::MAGAZINE_KINDS
            } else {
                &ob_studio::records::WORLD_KINDS
            };
            for &k in group {
                let label = kind_name(k);
                let g = p.layout_no_wrap(label.into(), draw::label_font(15.0), rgb(t.ink));
                let r = Rect::from_min_size(pos2(sx, y0 + 34.0), vec2(g.size().x + 18.0, 26.0));
                let cur = k == self.kind;
                if cur {
                    p.rect_filled(r, 4.0, if focused { rgb(t.lime) } else { theme::over(t.pressed, t.slab.over(t.page)) });
                }
                let col = if cur && focused { rgb(t.on_play) } else if cur { rgb(t.lime) } else { rgb(t.ink) };
                p.text(r.center(), Align2::CENTER_CENTER, label, draw::label_font(15.0), col);
                if super::draw::named(ui.interact(r, egui::Id::new(("data-sub-kind", k)), egui::Sense::click()), label).clicked() {
                    self.kind_pick = Some(k);
                }
                sx = r.right() + 6.0;
            }
        }
        // Search.
        let search = Rect::from_min_size(pos2(inner.right() - 220.0, y0), vec2(220.0, 28.0));
        if search.left() > x + 8.0 {
            let (rows_n, shown_n) = self.grid.as_ref().map_or((0, 0), |g| g.counts());
            let mut text = self.grid.as_ref().map_or(String::new(), |g| g.search.clone());
            let before = text.clone();
            let resp =
                ui.put(search, egui::TextEdit::singleline(&mut text).hint_text(words::t(words::SEARCH)).font(font("body", 15.0)));
            if std::mem::take(&mut self.release) {
                resp.surrender_focus();
            }
            self.searching = resp.has_focus() && !self.release;
            if text != before
                && let Some(g) = self.grid.as_mut()
            {
                g.set_search(&text);
                self.clamp();
            }
            let count = format!("{shown_n} of {rows_n}");
            let g = p.layout_no_wrap(count, font("body", 13.0), rgb(t.dim));
            if search.left() - g.size().x - 12.0 > x {
                p.galley(pos2(search.left() - g.size().x - 10.0, y0 + 14.0 - g.size().y / 2.0), g, rgb(t.dim));
            }
        }
        // The grid is taken out for the frame (a copy of tens of thousands of rows per frame would not be smooth).
        let Some(grid) = self.grid.take() else {
            p.text(
                pos2(inner.left(), y0 + 60.0),
                Align2::LEFT_TOP,
                words::t(words::NO_MOD_OPEN_OPEN_ONE_ON_3),
                font("body", 15.0),
                rgb(t.dim),
            );
            return (ask, drawn);
        };
        let mut top = y0 + 40.0 + sub_h;
        // The line under the title: the note, and the table's file buttons.
        let mut bx = inner.right();
        let table_buttons: Vec<(&str, Ask)> = if self.on_dyno() {
            vec![(words::t(words::TABLE_VIEW), Ask::Moved)]
        } else {
            let mut v =
                vec![(words::t(words::IMPORT_TABLE), Ask::Import), (words::t(words::EXPORT_TABLE), Ask::Export)];
            if grid.kind == ob_studio::strings::KIND {
                v.extend([
                    (words::t(words::ADD_STRING), Ask::AddString),
                    (words::t(words::ADD_LANGUAGE), Ask::AddLanguage),
                ]);
            }
            v
        };
        for (label, what) in table_buttons {
            let w = p.layout_no_wrap(label.into(), font(LABEL, 14.0), rgb(t.ink)).size().x + 20.0;
            let br = Rect::from_min_size(pos2(bx - w, top), vec2(w, 22.0));
            if ui.put(br, super::changes::small_button(label, false)).clicked() {
                ask = Some(what);
                if matches!(ask, Some(Ask::Moved)) {
                    if self.editing.is_some() {
                        // The value typed in the Dyno is kept as Enter keeps it; a refused one stays open.
                        ask = self.dyno_activate();
                    }
                    self.dyno.on = self.editing.is_some();
                }
            }
            bx = br.left() - 6.0;
        }
        if grid.kind == ob_studio::records::CAR && !self.on_dyno() {
            let label = words::t(words::DYNO);
            let w = p.layout_no_wrap(label.into(), font(LABEL, 14.0), rgb(t.ink)).size().x + 20.0;
            let br = Rect::from_min_size(pos2(bx - w, top), vec2(w, 22.0));
            if ui.put(br, super::changes::small_button(label, false)).on_hover_text(words::t(words::DYNO_OPEN_HELP)).clicked() && self.row.is_some() {
                let name = self.row.and_then(|r| grid.key(r)).map(|k| k.strip_prefix("car:").unwrap_or(k).to_string());
                // `leave_cell` reads the grid, which this draw holds.
                self.grid = Some(grid.clone());
                ask = self.leave_cell().or(Some(Ask::Moved));
                if let Some(name) = name.filter(|_| self.editing.is_none()) {
                    self.dyno.open(&name);
                }
            }
            bx = br.left() - 6.0;
        }
        if let Some(n) = &self.note {
            let col = if self.refused() { rgb(t.err) } else { rgb(t.lime) };
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(pos2(inner.left(), top), pos2(bx, top + 22.0)));
            clip.text(pos2(inner.left(), top + 11.0), Align2::LEFT_CENTER, n, font("body", 13.0), col);
        }
        top += 26.0;
        // A table with experimental columns says what that means, in the save editor's words, until a note of the
        // page's own replaces it.
        if self.note.is_none() && !self.on_dyno() && grid.columns.iter().any(|c| c.experimental) {
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_max(pos2(inner.left(), top - 26.0), pos2(bx, top - 4.0)));
            clip.text(
                pos2(inner.left(), top - 15.0),
                Align2::LEFT_CENTER,
                format!("{}: {}", words::t(words::SAVES_EXPERIMENTAL), words::t(words::DATA_EXPERIMENTAL_NOTE)),
                font("body", 13.0),
                crate::editor::overlay::colour::WARN,
            );
        }
        if self.on_dyno() {
            let body = Rect::from_min_max(pos2(inner.left(), top), inner.max);
            self.grid = Some(grid);
            let mut editing = self.editing.take();
            let a = self.dyno.draw(ui, body, focused, &mut editing);
            self.editing = editing;
            if let Some(e) = self.dyno.refused.take() {
                self.refuse(e);
            }
            return (a.or(ask), drawn);
        }
        let mut sort_to = None;
        let mut clicked: Option<Click> = None;
        let name_w = if ob_studio::records::kind(grid.kind).is_some() { NAME_W } else { 0.0 };
        let x0 = inner.left() + name_w;
        let width = (inner.width() - SHOW_W - 8.0 - name_w).max(200.0);
        let n = grid.columns.len().max(1) as f32;
        let widths: Vec<f32> = grid
            .columns
            .iter()
            .map(|c| match c.field {
                "name" | "position" => width / n * 1.4,
                "backward" | "disabled" | "laps" | "track" => width / n * 0.7,
                _ => width / n,
            })
            .collect();
        let sum: f32 = widths.iter().sum();
        let widths: Vec<f32> = grid
            .columns
            .iter()
            .zip(&widths)
            .map(|(c, w)| (w * width / sum).max(if matches!(c.field, "name" | "position") { MIN_NAME } else { MIN_COL }.min(width)))
            .collect();
        // The columns sit in a view `width` wide (the In Changes button stays beside it) and scroll sideways when
        // they are wider.
        let content_w: f32 = widths.iter().sum();
        self.hscroll = self.hscroll.clamp(0.0, (content_w - width).max(0.0));
        if let Some(c) = (self.col < widths.len()).then_some(self.col)
            && content_w > width
        {
            let (a, b) = (widths[..c].iter().sum::<f32>(), widths[..=c].iter().sum::<f32>());
            if b - self.hscroll > width {
                self.hscroll = b - width;
            }
            if a < self.hscroll {
                self.hscroll = a;
            }
        }
        let cols_x = |top: f32, h: f32| Rect::from_min_size(pos2(x0, top), vec2(width, h));
        // The header: a second line under the label of an experimental column says so (the save editor's word and
        // colour), so a table that has one is a little taller.
        let any_experimental = grid.columns.iter().any(|c| c.experimental);
        let head_h = if any_experimental { HEAD_H + 12.0 } else { HEAD_H };
        let head = Rect::from_min_size(pos2(inner.left(), top), vec2(inner.width(), head_h));
        p.rect_filled(head, 6.0, theme::over(t.panel, t.slab.over(t.page)));
        drawn.header = Some(head);
        let head_view = cols_x(top, head_h);
        if name_w > 0.0 {
            let mut clip = p.clone();
            clip.set_clip_rect(Rect::from_min_size(pos2(inner.left(), top), vec2(name_w - 6.0, head_h)));
            clip.text(pos2(inner.left() + 10.0, top + head_h / 2.0), Align2::LEFT_CENTER, words::t(words::NAME), font(LABEL, 14.0), rgb(t.dim));
        }
        let mut cx = x0 - self.hscroll;
        for (i, c) in grid.columns.iter().enumerate() {
            let r = Rect::from_min_size(pos2(cx, top), vec2(widths[i], head_h));
            if r.right() < head_view.left() || r.left() > head_view.right() {
                cx += widths[i];
                continue;
            }
            let arrow = match grid.sort {
                Some((s, up)) if s == i => {
                    if up {
                        " ▲"
                    } else {
                        " ▼"
                    }
                }
                _ => "",
            };
            let on = self.row.is_none() && self.col == i;
            if on && focused {
                p.rect_stroke(r, 6.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                drawn.focus = Some(r);
            }
            let mut clip = p.clone();
            clip.set_clip_rect(r.shrink2(vec2(4.0, 0.0)).intersect(head_view));
            let tagged = c.experimental;
            clip.text(
                pos2(r.left() + 10.0, if tagged { r.center().y - 7.0 } else { r.center().y }),
                Align2::LEFT_CENTER,
                format!("{}{arrow}", c.label),
                font(LABEL, 14.0),
                rgb(if c.editable { t.ink } else { t.dim }),
            );
            if tagged {
                clip.text(
                    pos2(r.left() + 10.0, r.center().y + 10.0),
                    Align2::LEFT_CENTER,
                    words::t(words::SAVES_EXPERIMENTAL),
                    font(LABEL, 11.0),
                    crate::editor::overlay::colour::WARN,
                );
            }
            let head_resp = super::draw::named(ui.interact(r.intersect(head_view), egui::Id::new(("data-head", i)), egui::Sense::click()), c.label.clone());
            if let Some(why) = ob_studio::data::untraced(grid.kind, c.field) {
                head_resp.clone().on_hover_text(format!("{}: {why}", words::t(words::SAVES_EXPERIMENTAL)));
            }
            if head_resp.clicked() {
                sort_to = Some(i);
            }
            cx += widths[i];
        }
        // The rows: only the ones in view are drawn (a mod's tables may be long), scrolled to keep the focus in.
        let body = Rect::from_min_max(pos2(inner.left(), head.bottom() + 4.0), inner.max);
        let total = grid.counts().1;
        self.shown = ((body.height() / ROW_H).floor() as usize).max(1);
        if ui.rect_contains_pointer(body) {
            let (dx, dy, shift) = ui.input(|i| (i.smooth_scroll_delta.x, i.smooth_scroll_delta.y, i.modifiers.shift));
            if shift {
                self.hscroll -= dy + dx;
            } else {
                self.scroll -= dy;
                self.hscroll -= dx;
            }
            self.hscroll = self.hscroll.clamp(0.0, (content_w - width).max(0.0));
        }
        if let Some(r) = self.row {
            let (a, b) = (r as f32 * ROW_H, (r + 1) as f32 * ROW_H);
            if b - self.scroll > body.height() {
                self.scroll = b - body.height();
            }
            if a < self.scroll {
                self.scroll = a;
            }
        }
        self.scroll = self.scroll.clamp(0.0, (total as f32 * ROW_H - body.height()).max(0.0));
        let first = (self.scroll / ROW_H).floor() as usize;
        let span = self.span();
        // The scroll bar: a thumb the size of what is in view, dragged to scroll.
        let content = total as f32 * ROW_H;
        super::draw::v_scrollbar(ui, body, egui::Id::new("data-scroll"), &mut self.scroll, content);
        // The sideways scroll bar along the foot of the rows.
        if content_w > width {
            let track = Rect::from_min_size(pos2(x0, body.bottom() - 8.0), vec2(width, 8.0));
            let thumb_w = (width * width / content_w).max(24.0);
            let room = (track.width() - thumb_w).max(1.0);
            let at = track.left() + self.hscroll / (content_w - width) * room;
            let thumb = Rect::from_min_size(pos2(at, track.top() + 2.0), vec2(thumb_w, 4.0));
            let grab = ui.interact(track, egui::Id::new("data-hscroll"), egui::Sense::drag());
            if grab.dragged() {
                self.hscroll += grab.drag_delta().x / room * (content_w - width);
                self.hscroll = self.hscroll.clamp(0.0, content_w - width);
            }
            p.rect_filled(thumb, 2.0, rgb(t.dim).gamma_multiply(if grab.hovered() || grab.dragged() { 0.9 } else { 0.5 }));
        }
        let mut clip = p.clone();
        clip.set_clip_rect(body);
        let mut cells = p.clone();
        cells.set_clip_rect(body.intersect(cols_x(body.top(), body.height())));
        if total == 0 {
            p.text(
                pos2(body.left() + 6.0, body.top() + 10.0),
                Align2::LEFT_TOP,
                if grid.counts().0 == 0 {
                    words::t(words::THIS_MOD_GIVES_NO_VALUES_OF)
                } else {
                    words::t(words::NO_ROW_MATCHES_THE_SEARCH)
                },
                font("body", 15.0),
                rgb(t.dim),
            );
        }
        for i in first..total.min(first + self.shown + 2) {
            let y = body.top() + i as f32 * ROW_H - self.scroll;
            let line = Rect::from_min_size(pos2(inner.left(), y), vec2(inner.width(), ROW_H));
            if line.bottom() > body.bottom() + 0.5 {
                break;
            }
            let on_row = self.row == Some(i);
            if i % 2 == 1 {
                clip.rect_filled(line, 0.0, theme::over(t.panel, t.slab.over(t.page)).gamma_multiply(0.5));
            }
            if name_w > 0.0 {
                let nr = Rect::from_min_size(pos2(inner.left(), y), vec2(name_w - 6.0, ROW_H));
                let key = grid.key(i).unwrap_or_default();
                let name = key.split_once(':').map_or(key, |(_, n)| n);
                let mut nc = clip.clone();
                nc.set_clip_rect(clip.clip_rect().intersect(nr));
                nc.text(pos2(nr.left() + 10.0, nr.center().y), Align2::LEFT_CENTER, name, font(SEMI, 15.0), rgb(t.ink));
                let named = grid.kind == ob_studio::records::CAR;
                if on_row && self.on_name && focused {
                    clip.rect_stroke(nr.shrink(1.0), 4.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                    drawn.focus = Some(nr);
                }
                if super::draw::named(ui.interact(nr.intersect(body), egui::Id::new(("data-name", i)), egui::Sense::click()), name.to_string()).clicked() {
                    clicked = Some(Click { row: i, col: None, named, shift: false, twice: false });
                }
            }
            let mut cx = x0 - self.hscroll;
            for (ci, c) in grid.columns.iter().enumerate() {
                let r = Rect::from_min_size(pos2(cx, y), vec2(widths[ci], ROW_H));
                cx += widths[ci];
                if r.right() < x0 || r.left() > x0 + width {
                    continue;
                }
                let cell = grid.cell(i, ci).unwrap_or_else(|| ob_studio::data::Cell {
                    text: String::new(),
                    from: From::Original,
                    yours: false,
                    original: None,
                });
                let here = on_row && self.col == ci && !self.on_name;
                if span.is_some_and(|sp| sp.contains(i, ci)) {
                    cells.rect_filled(r.shrink(1.0), 4.0, rgb(t.lime).gamma_multiply(0.16));
                }
                if here && focused {
                    cells.rect_stroke(r.shrink(1.0), 4.0, Stroke::new(2.0, rgb(t.lime)), StrokeKind::Inside);
                    drawn.focus = Some(r);
                }
                let mut cc = cells.clone();
                // The Stack chip at the cell's right edge (when the cell has room beside its value): the text stops
                // before it.
                let chip = grid
                    .key(i)
                    .and_then(|k| self.index.count(grid.kind, k, c.field).map(|n| (k, n)))
                    .filter(|(_, n)| r.width() > super::stack::chip_width(ui, *n) + 70.0);
                let text_r = match chip {
                    Some((_, n)) => r.shrink2(vec2(2.0, 0.0)).with_max_x(r.right() - super::stack::chip_width(ui, n) - 8.0),
                    None => r.shrink2(vec2(2.0, 0.0)),
                };
                cc.set_clip_rect(cells.clip_rect().intersect(text_r));
                if here && self.editing.is_some() {
                    let mut text = self.editing.clone().unwrap_or_default();
                    let resp = ui
                        .put(r.shrink2(vec2(3.0, 2.0)), egui::TextEdit::singleline(&mut text).font(font("body", 15.0)));
                    resp.request_focus();
                    self.editing = Some(text);
                } else {
                    let src = match &cell.from {
                        From::Original => Source::Original,
                        From::Yours => Source::Yours,
                        From::Other(_) => Source::AnotherMod,
                    };
                    let mut tx = r.left() + 8.0;
                    if cell.yours || !matches!(cell.from, From::Original) {
                        draw::source_mark(&cc, pos2(r.left() + 10.0, r.center().y), 6.0, src);
                        tx += 14.0;
                    }
                    let main = if cell.text.is_empty() { "-".to_string() } else { ob_studio::data::shown(c.ty, &cell.text) };
                    let g = cc.layout_no_wrap(main, font(SEMI, 15.0), rgb(if c.editable { t.ink } else { t.dim }));
                    let w = g.size().x;
                    cc.galley(pos2(tx, r.center().y - g.size().y / 2.0), g, rgb(t.ink));
                    if let Some(o) = &cell.original {
                        cc.text(
                            pos2(tx + w + 6.0, r.center().y),
                            Align2::LEFT_CENTER,
                            format!("was {}", ob_studio::data::shown(c.ty, o)),
                            font("body", 13.0),
                            rgb(t.dim),
                        );
                    }
                    let resp = super::draw::named(ui
                        .interact(r.intersect(body).intersect(cols_x(body.top(), body.height())), egui::Id::new(("data-cell", i, ci)), egui::Sense::click()), words::t(words::CELL));
                    if resp.clicked() {
                        let shift = ui.input(|i| i.modifiers.shift);
                        clicked = Some(Click { row: i, col: Some(ci), named: false, shift, twice: resp.double_clicked() });
                    }
                    if let Some((k, n)) = chip {
                        let w = super::stack::chip_width(ui, n);
                        let cr = Rect::from_min_size(pos2(r.right() - w - 4.0, y + 2.0), vec2(w, ROW_H - 4.0));
                        if cr.bottom() <= body.bottom() && super::stack::chip_in(ui, cr, n).clicked() {
                            self.row = Some(i);
                            self.col = ci;
                            super::stack::open(ui.ctx(), grid.kind, k, c.field);
                        }
                    }
                }
            }
            // A string has no entry on the Changes page (its rows are the Data page's own).
            if on_row && grid.kind != ob_studio::strings::KIND {
                let br = Rect::from_min_size(pos2(line.right() - SHOW_W, y + 2.0), vec2(SHOW_W, ROW_H - 4.0));
                if br.bottom() <= body.bottom()
                    && ui.put(br, super::changes::small_button(words::t(words::IN_CHANGES), false)).clicked()
                {
                    ask = grid.key(i).map(|k| Ask::Changes { kind: grid.kind, key: k.to_string() });
                }
            }
            drawn.rows.push(line);
        }
        self.grid = Some(grid);
        if let Some(c) = clicked {
            ask = self.click(c).or(ask);
        }
        if let Some(c) = sort_to {
            let kept = self.leave_cell();
            if self.editing.is_none() {
                (self.col, self.row, self.anchor, self.on_name) = (c, None, None, false);
                if let Some(g) = self.grid.as_mut() {
                    g.sort_by(c);
                }
                ask = kept.or(Some(Ask::Moved));
            }
        }
        (ask, drawn)
    }
}

#[cfg(test)]
#[path = "data_tests.rs"]
mod tests;
