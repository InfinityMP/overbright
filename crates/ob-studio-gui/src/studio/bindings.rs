//! The keys and pad buttons as the player set them. One list of every command ([`entries`]) is made from the three
//! tables that hold them: the shell's ([`super::keymap::SHELL`] and the workspaces' Ctrl keys), the pages' own
//! ([`super::keymap::LOCAL`]) and the map editor's ([`super::keymap::EDITOR`], its tools, and `editor::menu::KEYS` for
//! the keys that stay fixed). Every command of the three can be given another key; the shell's and the pages' another
//! pad button too (a page's button works while that page's rows have the focus). The roles the keys and the pad keep
//! (Enter, Esc, Tab, the arrows, A, B, X, the D-pad) and the map editor's keys that hold the mouse or belong to the
//! shell are fixed and only count when two meet.
//!
//! What the player changed is kept in `studio-settings.toml`, Studio's own settings file (`[keys]` and `[pads]`:
//! the command's id and the key or button, empty for "none"), never in a mod. The handlers read the keys through
//! [`shell_command`], [`pad_command`] and [`hit`], so a change is in force at once.

use std::collections::BTreeMap;
use std::sync::{Mutex, OnceLock};

use egui::Key as K;
use ob_look::legends::{Dir, Glyph, GlyphSet};

use super::keymap::{EDITOR, LOCAL, SHELL};
use super::nav::{Command, Key, Pad};
use super::words;
use super::workspace::{Kind, Workspace as W};

/// Where a command is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scope {
    /// Everywhere in the window (the shell reads it first).
    Shell,
    /// While one of these workspaces is shown.
    Pages(&'static [W]),
    /// The map editor's, inside the tool workspaces.
    Editor,
}

fn overlap(a: Scope, b: Scope) -> bool {
    match (a, b) {
        (Scope::Shell, _) | (_, Scope::Shell) | (Scope::Editor, Scope::Editor) => true,
        (Scope::Pages(x), Scope::Pages(y)) => x.iter().any(|w| y.contains(w)),
        (Scope::Pages(x), Scope::Editor) | (Scope::Editor, Scope::Pages(x)) => x.iter().any(|w| w.kind() == Kind::Tool),
    }
}

/// One command, with what it has by default.
#[derive(Clone, Debug)]
pub struct Entry {
    pub id: String,
    pub what: &'static str,
    pub scope: Scope,
    /// The shell command it runs (the pages' commands are read by their page).
    pub command: Option<Command>,
    pub key: Option<Key>,
    pub pad: Option<Pad>,
    /// Whether the key can be changed, and whether the pad button can.
    pub key_free: bool,
    pub pad_free: bool,
    /// A fixed row: the chords and buttons it keeps.
    pub chords: Vec<Key>,
    pub pads: Vec<Pad>,
}

impl Entry {
    /// Whether the player can change anything of it.
    pub fn free(&self) -> bool {
        self.key_free || self.pad_free
    }
}

const fn k(key: K, ctrl: bool, shift: bool, alt: bool) -> Key {
    Key { key, ctrl, shift, alt }
}

fn fixed(id: &str, what: &'static str, scope: Scope, chords: Vec<Key>, pads: Vec<Pad>) -> Entry {
    Entry {
        id: id.into(),
        what,
        scope,
        command: None,
        key: None,
        pad: None,
        key_free: false,
        pad_free: false,
        chords,
        pads,
    }
}

fn editor_entry(id: &str, what: &'static str, key: Key) -> Entry {
    Entry {
        id: id.into(),
        what,
        scope: Scope::Editor,
        command: None,
        key: Some(key),
        pad: None,
        key_free: true,
        pad_free: false,
        chords: vec![],
        pads: vec![],
    }
}

/// The chords of one editor key cell ("Ctrl+Z, Ctrl+Y (Ctrl+Shift+Z)", "[ / ]", "Esc, Backspace"). A binding that
/// needs the mouse held or the wheel gives none (its letters are not free-standing keys).
pub fn editor_chords(cell: &str) -> Vec<Key> {
    let low = cell.to_ascii_lowercase();
    if ["rmb", "lmb", "wheel", "drag", "while flying", "click"].iter().any(|w| low.contains(w)) {
        return vec![];
    }
    let mut out = vec![];
    for part in cell.replace(['(', ')'], ",").split([',', '/']) {
        let (mut ctrl, mut shift, mut alt) = (false, false, false);
        let mut rest = part.trim();
        loop {
            if let Some(r) = rest.strip_prefix("Ctrl+") {
                (ctrl, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("Shift+") {
                (shift, rest) = (true, r);
            } else if let Some(r) = rest.strip_prefix("Alt+") {
                (alt, rest) = (true, r);
            } else {
                break;
            }
        }
        let rest = if rest.trim() == "Del" { "Delete" } else { rest.trim() };
        if let Some(key) = K::from_name(rest) {
            out.push(Key { key, ctrl, shift, alt });
        }
    }
    out
}

/// Every command, once.
pub fn entries() -> &'static [Entry] {
    static ALL: OnceLock<Vec<Entry>> = OnceLock::new();
    ALL.get_or_init(|| {
        let mut v = vec![];
        for s in SHELL {
            v.push(Entry {
                id: s.id.into(),
                what: s.word,
                scope: Scope::Shell,
                command: Some(s.command),
                key: Some(s.key),
                pad: s.pad,
                key_free: true,
                pad_free: s.pad.is_some(),
                chords: vec![],
                pads: vec![],
            });
        }
        for w in W::ALL.into_iter().chain(W::PAGES) {
            v.push(Entry {
                id: format!("go.{}", &w.view()[1..]),
                what: w.name(),
                scope: Scope::Shell,
                command: Some(Command::Workspace(w)),
                key: Some(workspace_default(w)),
                pad: None,
                key_free: true,
                pad_free: false,
                chords: vec![],
                pads: vec![],
            });
        }
        for l in LOCAL {
            v.push(Entry {
                id: l.id.into(),
                what: l.what,
                scope: Scope::Pages(l.on),
                command: None,
                key: Some(l.key),
                pad: None,
                key_free: true,
                pad_free: true,
                chords: vec![],
                pads: vec![],
            });
        }
        // What stays as it is: moving, selecting, leaving, the pad's X, the text editing keys.
        let mut moving = vec![k(K::Tab, false, false, false), k(K::Tab, false, true, false)];
        for key in [K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight] {
            moving.push(k(key, false, false, false));
            moving.push(k(key, false, true, false));
        }
        v.push(fixed(
            "fixed.move",
            words::t(words::MOVE),
            Scope::Shell,
            moving,
            vec![Pad::Up, Pad::Down, Pad::Left, Pad::Right],
        ));
        v.push(fixed(
            "fixed.select",
            words::t(words::SELECT),
            Scope::Shell,
            vec![k(K::Enter, false, false, false)],
            vec![Pad::A],
        ));
        v.push(fixed(
            "fixed.back",
            words::t(words::BACK),
            Scope::Shell,
            vec![k(K::Escape, false, false, false)],
            vec![Pad::B],
        ));
        v.push(fixed(
            "fixed.menu",
            words::t(words::MENU),
            Scope::Shell,
            vec![k(K::Menu, false, false, false)],
            vec![Pad::X],
        ));
        v.push(fixed(
            "fixed.text",
            words::t(words::TEXT_EDITING),
            Scope::Shell,
            vec![k(K::C, true, false, false), k(K::V, true, false, false), k(K::X, true, false, false)],
            vec![],
        ));
        // The map editor: the commands that can be given another key, then the keys that stay as they are.
        for c in EDITOR {
            v.push(editor_entry(c.id, c.what, c.key));
        }
        for t in crate::editor::menu::Tool::ALL {
            v.push(editor_entry(t.id(), t.short(), k(t.key(), false, false, false)));
        }
        for (i, b) in crate::editor::menu::KEYS.iter().enumerate() {
            let chords = editor_chords(b.keys);
            if !chords.is_empty() && b.ids.is_empty() {
                v.push(fixed(&format!("editor.{i}"), b.what, Scope::Editor, chords, vec![]));
            }
        }
        v
    })
}

/// The entry of an id.
pub fn entry(id: &str) -> Option<&'static Entry> {
    entries().iter().find(|e| e.id == id)
}

/// The commands the Settings page lists (the ones with something to change), in the table's order.
pub fn listed() -> Vec<&'static Entry> {
    entries().iter().filter(|e| e.free()).collect()
}

/// A workspace's Ctrl+key by default.
pub fn workspace_default(w: W) -> Key {
    let name = w.ctrl_key();
    let key = K::from_name(name).unwrap_or(K::Comma);
    Key { key, ctrl: true, shift: false, alt: false }
}

// --- the key and the pad buttons as text ------------------------------------------------------------------

/// A chord as it is written on key caps and in the settings file ("Ctrl+Shift+P", "Alt+←", "Ctrl+PgUp").
pub fn chord_text(c: Key) -> String {
    let name = match c.key {
        K::PageUp => "PgUp",
        K::PageDown => "PgDn",
        K::ArrowLeft => "←",
        K::ArrowRight => "→",
        K::ArrowUp => "↑",
        K::ArrowDown => "↓",
        K::Escape => "Esc",
        other => other.symbol_or_name(),
    };
    format!(
        "{}{}{}{}",
        if c.ctrl { "Ctrl+" } else { "" },
        if c.shift { "Shift+" } else { "" },
        if c.alt { "Alt+" } else { "" },
        name
    )
}

/// The chord a text names (what [`chord_text`] wrote).
pub fn parse_chord(text: &str) -> Option<Key> {
    let (mut ctrl, mut shift, mut alt) = (false, false, false);
    let mut rest = text.trim();
    loop {
        if let Some(r) = rest.strip_prefix("Ctrl+") {
            (ctrl, rest) = (true, r);
        } else if let Some(r) = rest.strip_prefix("Shift+") {
            (shift, rest) = (true, r);
        } else if let Some(r) = rest.strip_prefix("Alt+") {
            (alt, rest) = (true, r);
        } else {
            break;
        }
    }
    let key = match rest {
        "PgUp" => K::PageUp,
        "PgDn" => K::PageDown,
        "←" => K::ArrowLeft,
        "→" => K::ArrowRight,
        "↑" => K::ArrowUp,
        "↓" => K::ArrowDown,
        other => K::from_name(other).or_else(|| K::ALL.iter().copied().find(|k| k.symbol_or_name() == other))?,
    };
    Some(Key { key, ctrl, shift, alt })
}

const PADS: [(&str, Pad); 16] = [
    ("A", Pad::A),
    ("B", Pad::B),
    ("X", Pad::X),
    ("Y", Pad::Y),
    ("LB", Pad::LB),
    ("RB", Pad::RB),
    ("LT", Pad::LT),
    ("RT", Pad::RT),
    ("Up", Pad::Up),
    ("Down", Pad::Down),
    ("Left", Pad::Left),
    ("Right", Pad::Right),
    ("Start", Pad::Start),
    ("View", Pad::View),
    ("L4", Pad::L4),
    ("R4", Pad::R4),
];

/// A pad button's name (an Xbox-style pad's; the other pads have the same places).
pub fn pad_text(p: Pad) -> &'static str {
    PADS.iter().find(|(_, q)| *q == p).map_or("", |(n, _)| n)
}

pub fn parse_pad(text: &str) -> Option<Pad> {
    PADS.iter().find(|(n, _)| *n == text.trim()).map(|(_, p)| *p)
}

/// The buttons that can be given to a command (the rest keep their roles).
pub const FREE_PADS: [Pad; 9] = [Pad::Y, Pad::LB, Pad::RB, Pad::LT, Pad::RT, Pad::Start, Pad::View, Pad::L4, Pad::R4];

// --- what the player changed ------------------------------------------------------------------------------

/// What differs from the defaults: a command's key (None: no key) and its pad button.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Overrides {
    pub keys: BTreeMap<String, Option<Key>>,
    pub pads: BTreeMap<String, Option<Pad>>,
}

impl Overrides {
    pub fn key(&self, e: &Entry) -> Option<Key> {
        if !e.key_free {
            return e.key;
        }
        self.keys.get(&e.id).copied().unwrap_or(e.key)
    }

    pub fn pad(&self, e: &Entry) -> Option<Pad> {
        if !e.pad_free {
            return e.pad;
        }
        self.pads.get(&e.id).copied().unwrap_or(e.pad)
    }

    /// Give `id` this key (or none); what equals the default is not kept as a change.
    pub fn set_key(&mut self, id: &str, key: Option<Key>) {
        let Some(e) = entry(id).filter(|e| e.key_free) else { return };
        if key == e.key {
            self.keys.remove(id);
        } else {
            self.keys.insert(id.to_string(), key);
        }
    }

    pub fn set_pad(&mut self, id: &str, pad: Option<Pad>) {
        let Some(e) = entry(id).filter(|e| e.pad_free) else { return };
        if pad == e.pad {
            self.pads.remove(id);
        } else {
            self.pads.insert(id.to_string(), pad);
        }
    }

    pub fn reset(&mut self, id: &str) {
        self.keys.remove(id);
        self.pads.remove(id);
    }

    pub fn is_default(&self) -> bool {
        self.keys.is_empty() && self.pads.is_empty()
    }

    pub fn changed(&self, id: &str) -> bool {
        self.keys.contains_key(id) || self.pads.contains_key(id)
    }

    /// The settings file's lines (`[keys]`, `[pads]`; nothing when nothing changed).
    pub fn to_text(&self) -> String {
        let mut s = String::new();
        if !self.keys.is_empty() {
            s.push_str("[keys]\n");
            for (id, key) in &self.keys {
                s.push_str(&format!("\"{id}\" = \"{}\"\n", key.map(chord_text).unwrap_or_default()));
            }
        }
        if !self.pads.is_empty() {
            s.push_str("[pads]\n");
            for (id, pad) in &self.pads {
                s.push_str(&format!("\"{id}\" = \"{}\"\n", pad.map(pad_text).unwrap_or_default()));
            }
        }
        s
    }

    /// The changes in a settings file's text. A line that names no command, or a key or button that does not exist,
    /// is left out; so is one that would meet another (the file was edited by hand): the first of the pair stays.
    pub fn from_text(text: &str) -> Overrides {
        let mut o = Overrides::default();
        let Ok(t) = text.parse::<toml::Table>() else { return o };
        if let Some(keys) = t.get("keys").and_then(toml::Value::as_table) {
            for (id, v) in keys {
                let Some(text) = v.as_str() else { continue };
                if text.is_empty() {
                    o.set_key(id, None);
                } else if let Some(c) = parse_chord(text) {
                    o.set_key(id, Some(c));
                }
            }
        }
        if let Some(pads) = t.get("pads").and_then(toml::Value::as_table) {
            for (id, v) in pads {
                let Some(text) = v.as_str() else { continue };
                if text.is_empty() {
                    o.set_pad(id, None);
                } else if let Some(p) = parse_pad(text).filter(|p| FREE_PADS.contains(p)) {
                    o.set_pad(id, Some(p));
                }
            }
        }
        // A hand-edited file may make two commands meet: the later one goes back to its default.
        let ids: Vec<String> = o.keys.keys().cloned().chain(o.pads.keys().cloned()).collect();
        for id in ids {
            if let Some(Some(c)) = o.keys.get(&id).copied()
                && !o.key_clashes(&id, c).is_empty()
            {
                o.keys.remove(&id);
            }
            if let Some(Some(p)) = o.pads.get(&id).copied()
                && !o.pad_clashes(&id, p).is_empty()
            {
                o.pads.remove(&id);
            }
        }
        o
    }

    /// What `chord` would meet if `id` took it: other commands that read it where `id` is read, and the keys that
    /// stay fixed. A page's own default key that is also an editor key is by design (the page takes it while its own
    /// rows have the focus, `Local::over_editor`, checked by `keys_tests`) and the shell's documented chords the
    /// editor shares (`keymap::SHELL_OVER_EDITOR`) are too: neither is a clash.
    pub fn key_clashes(&self, id: &str, chord: Key) -> Vec<Clash> {
        let Some(me) = entry(id) else { return vec![] };
        let mut v = vec![];
        for e in entries() {
            if e.id == id || !overlap(me.scope, e.scope) {
                continue;
            }
            let page_and_editor = matches!((me.scope, e.scope), (Scope::Pages(_), Scope::Editor) | (Scope::Editor, Scope::Pages(_)));
            let by_design = if e.key_free {
                // Both have it by default (a page's key the page takes over the editor's while its rows have the focus).
                page_and_editor && me.key == Some(chord) && e.key == Some(chord)
            } else {
                e.scope == Scope::Editor && me.scope != Scope::Editor && me.key == Some(chord)
            };
            if e.key_free {
                if self.key(e) == Some(chord) && !by_design {
                    v.push(Clash { id: e.id.clone(), what: e.what, fixed: false });
                }
            } else if e.chords.contains(&chord) && !by_design {
                v.push(Clash { id: e.id.clone(), what: e.what, fixed: true });
            }
        }
        v
    }

    /// What `pad` would meet if `id` took it: the commands that have it where `id` is read (a page's button is read
    /// while that page's rows have the focus, so two pages never meet) and the roles the pad keeps.
    pub fn pad_clashes(&self, id: &str, pad: Pad) -> Vec<Clash> {
        let me = entry(id).map(|e| e.scope);
        let mut v = vec![];
        for e in entries() {
            if e.id == id {
                continue;
            }
            if e.pad_free {
                if self.pad(e) == Some(pad) && me.is_none_or(|m| overlap(m, e.scope)) {
                    v.push(Clash { id: e.id.clone(), what: e.what, fixed: false });
                }
            } else if e.pads.contains(&pad) {
                v.push(Clash { id: e.id.clone(), what: e.what, fixed: true });
            }
        }
        v
    }
}

/// A command that already has the key or button.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Clash {
    pub id: String,
    pub what: &'static str,
    /// A fixed role: it cannot be taken over.
    pub fixed: bool,
}

/// Whether `key` can be the key of `id` at all: the shell's keys need Ctrl or Alt (or a function key) so that typing
/// is never taken; a page's or the map editor's key too, unless its own default is a plain key.
pub fn key_allowed(id: &str, c: Key) -> bool {
    let Some(e) = entry(id) else { return false };
    if c.ctrl
        || c.alt
        || c.key.name().len() >= 2
            && c.key.name().starts_with('F')
            && c.key.name()[1..].chars().all(|d| d.is_ascii_digit())
    {
        return true;
    }
    matches!(e.scope, Scope::Pages(_) | Scope::Editor) && e.key.is_some_and(|d| !d.ctrl && !d.alt)
        || matches!(c.key, K::PageUp | K::PageDown | K::Menu | K::Insert) && e.scope == Scope::Shell
}

// --- the settings in force ----------------------------------------------------------------------------------

#[cfg(not(test))]
static STORE: Mutex<Option<Overrides>> = Mutex::new(None);

// Tests run on one thread each and some of them rebind keys: under test every thread has its own store, so a test
// that rebinds a key can never be seen by another.
#[cfg(test)]
thread_local! {
    static TEST_STORE: std::cell::RefCell<Option<Overrides>> = const { std::cell::RefCell::new(None) };
}

#[cfg(not(test))]
fn with<R>(f: impl FnOnce(&mut Overrides) -> R) -> R {
    let mut g = STORE.lock().unwrap_or_else(|e| e.into_inner());
    f(g.get_or_insert_with(Overrides::default))
}

#[cfg(test)]
fn with<R>(f: impl FnOnce(&mut Overrides) -> R) -> R {
    TEST_STORE.with(|s| f(s.borrow_mut().get_or_insert_with(Overrides::default)))
}

/// What the player changed, as in force now.
pub fn current() -> Overrides {
    with(|o| o.clone())
}

pub fn set(o: Overrides) {
    with(|c| *c = o);
}

pub fn key_of(id: &str) -> Option<Key> {
    let e = entry(id)?;
    with(|o| o.key(e))
}

pub fn pad_of(id: &str) -> Option<Pad> {
    let e = entry(id)?;
    with(|o| o.pad(e))
}

/// The shell command a key press is (the keys the roles keep come first, in `nav::key_command`).
pub fn shell_command(c: Key) -> Option<Command> {
    with(|o| {
        entries()
            .iter()
            .filter(|e| e.command.is_some() && e.key_free)
            .find(|e| o.key(e) == Some(c))
            .and_then(|e| e.command)
    })
}

/// The shell command a pad button is (None: it has none).
pub fn pad_command(b: Pad) -> Option<Command> {
    with(|o| {
        entries()
            .iter()
            .filter(|e| e.command.is_some() && e.pad_free)
            .find(|e| o.pad(e) == Some(b))
            .and_then(|e| e.command)
    })
}

/// Whether this key event is page command `id` (Ctrl is `modifiers.command`).
pub fn hit(id: &str, key: egui::Key, m: &egui::Modifiers) -> bool {
    key_of(id) == Some(Key { key, ctrl: m.command, shift: m.shift, alt: m.alt })
}

/// Whether the input has the key of command `id` pressed this frame, with exactly its modifiers.
pub fn pressed(i: &egui::InputState, id: &str) -> bool {
    let Some(c) = key_of(id) else { return false };
    i.events.iter().any(|e| matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if chord_of_event(*key, modifiers) == c))
}

/// [`pressed`], and the press is taken: nothing that reads the input later sees it.
pub fn consume(i: &mut egui::InputState, id: &str) -> bool {
    let Some(c) = key_of(id) else { return false };
    let before = i.events.len();
    i.events.retain(|e| !matches!(e, egui::Event::Key { key, pressed: true, modifiers, .. } if chord_of_event(*key, modifiers) == c));
    i.events.len() != before
}

fn chord_of_event(key: egui::Key, m: &egui::Modifiers) -> Key {
    Key { key, ctrl: m.command, shift: m.shift, alt: m.alt }
}

/// The page command (by id) a pad button is while `w` is shown (None: it has none there).
pub fn pad_local(b: Pad, w: W) -> Option<&'static str> {
    with(|o| {
        entries()
            .iter()
            .filter(|e| e.pad_free && e.command.is_none() && matches!(e.scope, Scope::Pages(ws) if ws.contains(&w)))
            .find(|e| o.pad(e) == Some(b))
            .map(|e| e.id.as_str())
    })
}

/// The Runs list's command a key event is, as the key that command has by default (the list reads those).
pub fn runs_action(key: egui::Key, m: &egui::Modifiers) -> Option<egui::Key> {
    LOCAL.iter().filter(|l| l.on == [W::Runs]).find(|l| hit(l.id, key, m)).map(|l| l.key.key)
}

/// A shell command's key as written now ("" when it has none).
pub fn label(id: &str) -> String {
    key_of(id).map(chord_text).unwrap_or_default()
}

/// The key text of a map editor row: the table's own words while none of its commands was changed, else the keys as
/// set (two joined with " / ").
pub fn editor_keys_now(ids: &[&str], written: &str) -> String {
    if ids.iter().any(|i| with(|o| o.keys.contains_key(*i))) {
        let parts: Vec<String> = ids.iter().map(|i| label(i)).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() { words::t(words::NO_KEY).to_string() } else { parts.join(" / ") }
    } else {
        written.to_string()
    }
}

/// A workspace's key as written now.
pub fn workspace_label(w: W) -> String {
    label(&format!("go.{}", &w.view()[1..]))
}

/// The key text of a shell command's row in the key table: the table's own words while nothing of it changed, else the
/// keys as set (two joined with " / ").
pub fn keys_now(command: Command, written: &'static str) -> String {
    let ids: Vec<&str> = match command {
        Command::Menu => vec!["menu"],
        Command::Find => vec!["find"],
        Command::NextWorkspace | Command::PrevWorkspace => vec!["prev_workspace", "next_workspace"],
        Command::NextArea | Command::PrevArea => vec!["next_area", "prev_area"],
        Command::Test => vec!["test"],
        Command::LastPlace => vec!["last_place"],
        Command::NextPlace => vec!["next_place"],
        Command::EditAddress => vec!["edit_address"],
        Command::CopyAddress => vec!["copy_address"],
        Command::Undo => vec!["undo"],
        Command::Redo => vec!["redo"],
        Command::NewMod => vec!["new_mod"],
        Command::ImportFile => vec!["import_file"],
        Command::Tutorial => vec!["tutorial"],
        Command::Shading => vec!["shading"],
        Command::PopOut => vec!["pop_out"],
        Command::Workspace(w) if !matches!(w, W::Home | W::Settings) => {
            return {
                let id = format!("go.{}", &w.view()[1..]);
                if with(|o| o.keys.contains_key(&id)) { label(&id) } else { words::t(written).to_string() }
            };
        }
        Command::Workspace(_) => {
            // Home's row stands for the numbered places: the table's words, or the numbers as set.
            let ids: Vec<String> =
                [W::Home, W::World, W::Races, W::Browser, W::Runs, W::Looks, W::Hud, W::Bench, W::Cars, W::Career, W::Mod, W::Settings]
                    .iter()
                    .map(|w| format!("go.{}", &w.view()[1..]))
                    .collect();
            if with(|o| ids.iter().any(|i| o.keys.contains_key(i))) {
                let parts: Vec<String> = ids.iter().map(|i| label(i)).filter(|s| !s.is_empty()).collect();
                return parts.join(", ");
            }
            return words::t(written).to_string();
        }
        _ => return words::t(written).to_string(),
    };
    if with(|o| ids.iter().any(|i| o.keys.contains_key(*i))) {
        let parts: Vec<String> = ids.iter().map(|i| label(i)).filter(|s| !s.is_empty()).collect();
        if parts.is_empty() { words::t(words::NO_KEY).to_string() } else { parts.join(" / ") }
    } else {
        words::t(written).to_string()
    }
}

/// The glyphs the legend row draws for a role: the ones set when the role's command was changed, else the table's.
pub fn legend_glyphs(set: GlyphSet, btn: ob_look::legends::Btn, default: &'static [Glyph]) -> Vec<Glyph> {
    use ob_look::legends::Btn as B;
    let ids: &[&str] = match btn {
        B::X => &["menu"],
        B::Y => &["find"],
        B::Pages => &["prev_workspace", "next_workspace"],
        B::Area if set == GlyphSet::Keys => &["next_area"],
        B::Area => &["prev_area", "next_area"],
        B::Start => &["test"],
        B::LastPlace => &["last_place"],
        B::DeckGrips => &["undo", "redo"],
        _ => return default.to_vec(),
    };
    let changed =
        with(|o| ids.iter().any(|i| o.keys.contains_key(*i) || (set != GlyphSet::Keys && o.pads.contains_key(*i))));
    if !changed {
        return default.to_vec();
    }
    let mut out = vec![];
    for id in ids {
        if set == GlyphSet::Keys {
            if let Some(c) = key_of(id) {
                out.push(Glyph::Key(intern(chord_text(c))));
            }
        } else if btn != B::X
            && let Some(p) = pad_of(id)
        {
            out.push(pad_glyph(set, p));
        } else if btn == B::X {
            return default.to_vec();
        }
    }
    if out.is_empty() && set == GlyphSet::Keys {
        return default.to_vec();
    }
    out
}

/// The glyph of a pad button in a set.
pub fn pad_glyph(set: GlyphSet, p: Pad) -> Glyph {
    let ps = set == GlyphSet::PlayStation;
    let deck = set == GlyphSet::Deck;
    match p {
        Pad::A => Glyph::Face("A"),
        Pad::B => Glyph::Face("B"),
        Pad::X => Glyph::Face("X"),
        Pad::Y => Glyph::Face("Y"),
        Pad::LB => Glyph::Bumper(if ps || deck { "L1" } else { "LB" }),
        Pad::RB => Glyph::Bumper(if ps || deck { "R1" } else { "RB" }),
        Pad::LT => Glyph::Trigger(if ps || deck { "L2" } else { "LT" }),
        Pad::RT => Glyph::Trigger(if ps || deck { "R2" } else { "RT" }),
        Pad::Up => Glyph::KeyArrow(Dir::Up),
        Pad::Down => Glyph::KeyArrow(Dir::Down),
        Pad::Left => Glyph::PadArrow(Dir::Left),
        Pad::Right => Glyph::PadArrow(Dir::Right),
        Pad::Start => Glyph::Start,
        Pad::View if ps => Glyph::Create,
        Pad::View => Glyph::View,
        Pad::L4 => Glyph::Bumper("L4"),
        Pad::R4 => Glyph::Bumper("R4"),
    }
}

/// A text that lives as long as the program (a glyph holds a `&'static str`); the same text is stored once.
fn intern(s: String) -> &'static str {
    static SEEN: Mutex<Vec<&'static str>> = Mutex::new(Vec::new());
    let mut g = SEEN.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(x) = g.iter().find(|x| **x == s) {
        return x;
    }
    let leaked: &'static str = Box::leak(s.into_boxed_str());
    g.push(leaked);
    leaked
}

/// The saved changes, read from the settings file's text (Studio's start).
pub fn load_text(text: &str) {
    set(Overrides::from_text(text));
}

/// The lines the settings file keeps for the keys and pads.
pub fn save_text() -> String {
    current().to_text()
}

/// A shell command's key as a text that lives as long as the program (for a key cap).
pub fn intern_label(id: &str) -> &'static str {
    intern(label(id))
}

/// The main Test button's words: "Test  F5" with the key as set.
pub fn test_label() -> String {
    match label("test") {
        k if k.is_empty() => words::t(words::TEST).to_string(),
        k => format!("{}  {k}", words::t(words::TEST)),
    }
}
