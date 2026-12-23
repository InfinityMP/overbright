//! Undo and redo on every page (docs/modding/studio.md, "Undo"). A mod has one history; Ctrl+Z and Ctrl+Y act on it
//! wherever the window is, and the status bar, the menus, Home and the History tab name the same step. In World and
//! Races the map editor takes the step (its selection follows); on every other page it is taken here, in the
//! editor's session when that one writes the mod. Two pages act on something that belongs to no mod (a save, an
//! online server): there the keys say what takes a change back.
//!
//! What a page read from the mod is read again when the history on the disk moves (a step of any page, of the
//! command line, of an agent), so no page keeps old counts.

use std::time::SystemTime;

use ob_look::lamp::Mark;
use ob_map::tools::map::store;

use super::Studio;
use super::changes::Ends;
use super::words;
use super::workspace::Workspace;

/// The open mod's files as they were when the window last read them: its folder, and the history's length and time.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Seen {
    folder: String,
    journal: Option<(u64, SystemTime)>,
    map: Option<(u64, SystemTime)>,
}

impl Studio {
    /// The map editor's state, when it has the open mod open (whatever page shows).
    pub(super) fn hosted(&self) -> Option<&crate::editor::state::EditorState> {
        let folder = &self.open_mod()?.folder;
        self.editor.as_ref().and_then(|h| h.app.state.as_ref()).filter(|s| s.session.folder == *folder)
    }

    /// The ends of the open mod's history: the editor's when it has the mod open, else as last read.
    fn ends(&self) -> Option<Ends> {
        match self.hosted().and_then(|s| s.session.history.as_ref()) {
            Some(h) => Some(Ends::of(h)),
            None => self.open_mod().map(|m| m.ends.clone()),
        }
    }

    /// Why Ctrl+Z does nothing on the page that shows (None: it works).
    pub fn undo_refused(&self) -> Option<&'static str> {
        match self.nav.workspace {
            Workspace::Saves => Some(words::t(words::UNDO_NOT_SAVES)),
            Workspace::Live => Some(words::t(words::UNDO_NOT_LIVE)),
            _ if self.open_mod().is_none() => Some(words::t(words::UNDO_NO_MOD)),
            _ => None,
        }
    }

    /// The name of the step Ctrl+Z (`redo`: Ctrl+Y) takes on the page that shows.
    pub fn next_step(&self, redo: bool) -> Option<String> {
        if self.undo_refused().is_some() {
            return None;
        }
        // In World and Races the editor takes steps of the history only.
        let ends = self.ends()?;
        if self.editing() {
            return if redo { ends.next } else { ends.last }.map(|(_, l)| l);
        }
        self.changes.next_words(&self.open_mod()?.folder, redo, &ends)
    }

    /// Ctrl+Z / Ctrl+Y off the map editor's pages.
    pub(super) fn history_step(&mut self, redo: bool) {
        if let Some(why) = self.undo_refused() {
            self.say(Mark::Info, why.to_string());
            return;
        }
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let session = self.editor.as_mut().and_then(|h| h.app.state.as_mut()).map(|s| &mut s.session);
        let done = self.changes.step_back(&folder, redo, session);
        self.read_again(&folder);
        match done {
            Ok(l) => self.say(Mark::Ok, l),
            Err(l) => self.say(Mark::Info, l),
        }
    }

    /// Say `line` where the page that shows says what happened: in the page's own line where that is always in view, else
    /// under the address bar.
    pub(super) fn say(&mut self, mark: Mark, line: String) {
        match self.nav.workspace {
            Workspace::Changes if self.changes.data().is_some() => self.changes.note = Some(line),
            Workspace::Data if self.changes.data().is_some() => self.data.note = Some(line),
            Workspace::Mod => self.mod_page.note = Some((mark, line)),
            _ => {
                self.verdict_ok = (mark == Mark::Ok).then(|| line.clone());
                self.verdict = Some(line);
            }
        }
    }

    /// Read what the window shows of the open mod again: its summary, its checks and the page that shows.
    pub(super) fn read_again(&mut self, folder: &str) {
        self.refresh_mod(folder);
        self.mod_page.load(Some(folder));
        match self.nav.workspace {
            Workspace::Changes => self.changes.load(folder),
            Workspace::Data => {
                self.changes.load(folder);
                self.data_reload();
            }
            Workspace::Cars => self.cars_feed(),
            // Its Dyno is the Data page's.
            Workspace::Bench => {
                self.changes.load(folder);
                self.data_reload();
                self.builds_feed();
            }
            Workspace::Career => self.career_feed(),
            Workspace::Agents => self.agents.load(Some(folder)),
            Workspace::Conflicts | Workspace::Extensions => self.load_lists(Some(folder)),
            _ => {}
        }
        self.seen = self.stamp();
    }

    fn stamp(&self) -> Option<Seen> {
        let folder = self.open_mod()?.folder.clone();
        let of = |p: std::path::PathBuf| {
            std::fs::metadata(p).ok().map(|m| (m.len(), m.modified().unwrap_or(SystemTime::UNIX_EPOCH)))
        };
        Some(Seen {
            journal: of(store::editor_dir(&self.maps, &folder).join(ob_studio::history::JOURNAL)),
            map: of(self.maps.join(&folder).join(store::FILE)),
            folder,
        })
    }

    /// Before a frame, off the map editor's pages (which show the editor's own state): the summary and the checks
    /// read again when the mod's history moved since, and the checks the editor made taken over.
    pub(super) fn follow_history(&mut self) {
        if self.editing() {
            return;
        }
        let now = self.stamp();
        if now != self.seen {
            let known = self.seen.is_some();
            self.seen = now;
            if known && let Some(folder) = self.open_mod().map(|m| m.folder.clone()) {
                self.refresh_mod(&folder);
                self.mod_page.load(Some(&folder));
            }
        }
    }

    /// Before a frame: the map editor's checks (it has the city, so it finds more than the files alone show) are the
    /// ones every page counts while it has the mod open.
    pub(super) fn follow_checks(&mut self) {
        let Some(folder) = self.open_mod().map(|m| m.folder.clone()) else { return };
        let editing = self.editing();
        let Some(app) = self.editor.as_mut().map(|h| &mut h.app) else { return };
        let Some(s) = app.state.as_mut().filter(|s| s.session.folder == folder) else { return };
        if !editing {
            // A step made on another page: checked as World would (nothing to do when the mod did not change).
            app.panels.races.borrow_mut().update(s);
        }
        self.mod_page.take_checks(&s.session.issues);
    }
}

impl Studio {
    /// The menus' Undo and Redo off the map editor's pages, each with its step's name (greyed: why). The one taken.
    pub(super) fn undo_items(&self, ui: &mut egui::Ui) -> Option<super::nav::Command> {
        use super::nav::Command;
        let mut pick = None;
        for (redo, word, id, c) in
            [(false, ob_look::words::UNDO, "undo", Command::Undo), (true, ob_look::words::REDO, "redo", Command::Redo)]
        {
            let word = ob_look::words::t(word);
            let step = self.next_step(redo);
            let label = step.as_ref().map_or(word.to_string(), |l| format!("{word}: {l}"));
            let b = egui::Button::new(label).shortcut_text(super::bindings::label(id));
            let r = ui.add_enabled(step.is_some(), b);
            let why = self.undo_refused().unwrap_or(words::t(words::NOTHING_TO_TAKE_BACK));
            if r.on_disabled_hover_text(why).clicked() {
                pick = Some(c);
            }
        }
        pick
    }
}
