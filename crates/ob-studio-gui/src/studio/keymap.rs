//! The keys a Studio page takes for itself (not the shell's table in [`super::nav::KEYS`], not the arrows, Enter,
//! Tab, Esc, Home and End that every page shares for moving): one table, so a test can check that no two meet.
//! `keys_tests` reads this table, the shell's key table, and the map editor's table (`editor::menu::KEYS`, its tools'
//! keys). A page-local key added in `shell.rs` needs a row here; a scan of the shell's key handler fails when it has none.

use egui::Key as K;

use super::nav::{Command, Key, Pad};
use super::words;
use super::workspace::Workspace as W;

/// One page-local key.
#[derive(Clone, Copy, Debug)]
pub struct Local {
    /// The command's id: what the settings file and the Settings page name it by.
    pub id: &'static str,
    /// The workspaces where it is read.
    pub on: &'static [W],
    pub key: Key,
    pub what: &'static str,
    /// The key is also one of the map editor's (a tool workspace hosts it): it is taken only while the page's own rows
    /// have the focus, and the editor then never sees it.
    pub over_editor: bool,
}

const fn ctrl(key: K) -> Key {
    Key { key, ctrl: true, shift: false, alt: false }
}
const fn shift(key: K) -> Key {
    Key { key, ctrl: false, shift: true, alt: false }
}
const fn alt(key: K) -> Key {
    Key { key, ctrl: false, shift: false, alt: true }
}
const fn ctrl_shift(key: K) -> Key {
    Key { key, ctrl: true, shift: true, alt: false }
}
const fn plain(key: K) -> Key {
    Key { key, ctrl: false, shift: false, alt: false }
}

/// One shell command the player can give another key or pad button.
#[derive(Clone, Copy, Debug)]
pub struct ShellCmd {
    pub id: &'static str,
    /// What it does, as the table words it (shown through `words::t`).
    pub word: &'static str,
    pub command: Command,
    pub key: Key,
    /// The pad button (None: the pad has no button for it; a button the pad keeps for a role is not here).
    pub pad: Option<Pad>,
}

const fn sc(id: &'static str, word: &'static str, command: Command, key: Key, pad: Option<Pad>) -> ShellCmd {
    ShellCmd { id, word, command, key, pad }
}

/// The shell's commands that can be given another key (and pad button). The workspaces' Ctrl+number keys are made
/// from [`super::workspace::Workspace::ctrl_key`] in [`super::bindings`]; Enter, Esc, Tab, the arrows and the pad's
/// A, B, X and D-pad keep their roles and are not here.
pub const SHELL: &[ShellCmd] = &[
    sc("menu", words::MENU, Command::Menu, Key { key: K::F10, ctrl: false, shift: true, alt: false }, None),
    sc("find", words::FIND, Command::Find, ctrl(K::K), Some(Pad::Y)),
    sc("prev_workspace", words::PREVIOUS_WORKSPACE, Command::PrevWorkspace, ctrl(K::PageUp), Some(Pad::LB)),
    sc("next_workspace", words::NEXT_WORKSPACE, Command::NextWorkspace, ctrl(K::PageDown), Some(Pad::RB)),
    sc("prev_area", words::PREVIOUS_AREA, Command::PrevArea, shift(K::F6), Some(Pad::LT)),
    sc("next_area", words::NEXT_AREA, Command::NextArea, plain(K::F6), Some(Pad::RT)),
    sc("test", words::TEST, Command::Test, plain(K::F5), Some(Pad::Start)),
    sc("last_place", words::LAST_PLACE, Command::LastPlace, alt(K::ArrowLeft), Some(Pad::View)),
    sc("next_place", words::NEXT_PLACE, Command::NextPlace, alt(K::ArrowRight), None),
    sc("edit_address", words::ADDRESS, Command::EditAddress, ctrl(K::L), None),
    sc("copy_address", words::COPY_ADDRESS, Command::CopyAddress, ctrl_shift(K::C), None),
    sc("undo", words::UNDO, Command::Undo, ctrl(K::Z), Some(Pad::L4)),
    sc("redo", words::REDO, Command::Redo, ctrl(K::Y), Some(Pad::R4)),
    sc("new_mod", words::NEW_MOD_TITLE, Command::NewMod, ctrl(K::N), None),
    sc("import_file", words::IMPORT_TITLE, Command::ImportFile, ctrl_shift(K::I), None),
    sc("tutorial", words::TUTORIAL, Command::Tutorial, plain(K::F1), None),
    sc("shading", words::SHADING, Command::Shading, plain(K::F8), None),
    sc("pop_out", words::POP_OUT, Command::PopOut, ctrl_shift(K::P), None),
];

/// The Browser's keys: in its workspace, and in the Browser tab of a tool workspace's dock while that has the focus.
const BROWSER: &[W] = &[W::Browser, W::World, W::Races, W::Runs];

pub const LOCAL: &[Local] = &[
    Local { id: "data.select_all", on: &[W::Data], key: ctrl(K::A), what: "Select every cell", over_editor: false },
    Local { id: "data.export", on: &[W::Data], key: ctrl(K::E), what: "Export the records", over_editor: false },
    Local { id: "data.import", on: &[W::Data], key: ctrl(K::I), what: "Import records", over_editor: false },
    Local {
        id: "data.add_language",
        on: &[W::Data],
        key: Key { key: K::L, ctrl: true, shift: true, alt: false },
        what: "Strings: add a language",
        over_editor: false,
    },
    Local {
        id: "data.add_string",
        on: &[W::Data],
        key: Key { key: K::N, ctrl: true, shift: true, alt: false },
        what: "Strings: add a string",
        over_editor: false,
    },
    Local { id: "data.dyno_prev", on: &[W::Data], key: plain(K::PageUp), what: "Dyno: the previous car", over_editor: false },
    Local { id: "data.dyno_next", on: &[W::Data], key: plain(K::PageDown), what: "Dyno: the next car", over_editor: false },
    Local { id: "bench.run", on: &[W::Bench], key: plain(K::R), what: "Run the launch test again", over_editor: false },
    Local { id: "bench.prove", on: &[W::Bench], key: plain(K::P), what: "Check two runs at every frame rate", over_editor: false },
    Local { id: "bench.find", on: &[W::Bench], key: plain(K::F), what: "Find the broken mod", over_editor: false },
    Local { id: "bench.spin", on: &[W::Bench], key: plain(K::Space), what: "Turn the car or hold it still", over_editor: false },
    Local { id: "stream.open", on: &[W::World], key: ctrl_shift(K::J), what: "Streaming: what loads and draws from the camera", over_editor: false },
    Local { id: "browser.export", on: BROWSER, key: ctrl(K::E), what: "Export the shown item", over_editor: false },
    Local { id: "browser.export_area", on: BROWSER, key: Key { key: K::E, ctrl: true, shift: true, alt: false }, what: "Export the area", over_editor: false },
    Local { id: "browser.import", on: BROWSER, key: ctrl(K::I), what: "Import", over_editor: false },
    Local { id: "browser.watch", on: BROWSER, key: Key { key: K::W, ctrl: true, shift: true, alt: false }, what: "Watch the exported model while you edit it", over_editor: false },
    Local { id: "browser.engine_use", on: BROWSER, key: ctrl_shift(K::U), what: "Engine sounds: use the recording for a car", over_editor: false },
    Local { id: "browser.engine_add", on: BROWSER, key: ctrl_shift(K::A), what: "Engine sounds: add a recording", over_editor: false },
    Local { id: "browser.media_add", on: BROWSER, key: ctrl_shift(K::M), what: "Mod media: add a sound or a movie", over_editor: false },
    Local { id: "browser.media_remove", on: BROWSER, key: ctrl_shift(K::T), what: "Mod media: take the file out", over_editor: false },
    Local { id: "browser.media_undo", on: BROWSER, key: ctrl_shift(K::R), what: "Mod media: put the last file back", over_editor: false },
    Local { id: "looks.blank", on: &[W::Looks], key: ctrl(K::B), what: "Show a blank picture", over_editor: false },
    Local { id: "looks.pick", on: &[W::Looks], key: ctrl(K::P), what: "Pick a surface in the world", over_editor: false },
    Local { id: "looks.swap", on: &[W::Looks], key: ctrl(K::R), what: "Swap the sides of the before / after", over_editor: false },
    Local { id: "looks.layout", on: &[W::Looks], key: ctrl(K::T), what: "Slider or side by side", over_editor: false },
    Local { id: "runs.compare", on: &[W::Runs], key: plain(K::C), what: "Compare with the run shown", over_editor: true },
    Local { id: "runs.replay", on: &[W::Runs], key: plain(K::R), what: "Replay check", over_editor: false },
    Local { id: "runs.take_over", on: &[W::Runs], key: plain(K::T), what: "Take over here", over_editor: true },
    Local { id: "runs.race_against", on: &[W::Runs], key: plain(K::G), what: "Race against it", over_editor: true },
    Local { id: "runs.make_race", on: &[W::Runs], key: plain(K::M), what: "Make a race", over_editor: false },
    Local { id: "runs.rename", on: &[W::Runs], key: plain(K::F2), what: "Rename", over_editor: false },
    Local { id: "runs.delete", on: &[W::Runs], key: plain(K::Delete), what: "Delete", over_editor: true },
];

/// One command of the map editor that can be given another key (the tools' keys are made from
/// `editor::menu::Tool` in [`super::bindings`]).
#[derive(Clone, Copy, Debug)]
pub struct EditorCmd {
    pub id: &'static str,
    pub what: &'static str,
    pub key: Key,
}

/// The map editor's commands that can be given another key. They are read in the tool workspaces (World and Races)
/// when no text field has the keyboard, and the keys that hold the mouse (flying, dragging, the prop menu), Esc,
/// Enter, Backspace, the arrows, the file keys, undo / redo, the test keys and Ctrl+D stay as they are
/// (`editor::menu::KEYS` lists them all, with these).
pub const EDITOR: &[EditorCmd] = &[
    EditorCmd { id: "editor.frame", what: "Frame the selection", key: plain(K::F) },
    EditorCmd { id: "editor.top", what: "Top-down overview on / off", key: plain(K::T) },
    EditorCmd { id: "editor.fit", what: "Fit the overview to the region", key: plain(K::Home) },
    EditorCmd { id: "editor.hide", what: "Hide the selected props (this view only)", key: plain(K::H) },
    EditorCmd { id: "editor.isolate", what: "Show only the selected props", key: shift(K::H) },
    EditorCmd { id: "editor.show_all", what: "Show every prop again", key: alt(K::H) },
    EditorCmd { id: "editor.collision", what: "Collision layer: off / invisible barriers / all collision", key: plain(K::L) },
    EditorCmd { id: "editor.places", what: "Places layer: shops, garage, car lots, event starts, cash pickups, tips", key: plain(K::P) },
    EditorCmd { id: "editor.snap", what: "Snap mode: To surface / Keep height / Free", key: plain(K::K) },
    EditorCmd { id: "editor.prev_checkpoint", what: "Previous checkpoint", key: plain(K::OpenBracket) },
    EditorCmd { id: "editor.next_checkpoint", what: "Next checkpoint", key: plain(K::CloseBracket) },
    EditorCmd { id: "editor.delete", what: "Delete", key: plain(K::Delete) },
    EditorCmd { id: "editor.wall", what: "Draw wall", key: plain(K::B) },
    EditorCmd { id: "editor.ground", what: "Draw ground", key: shift(K::B) },
    EditorCmd { id: "editor.drop", what: "Drop to the ground", key: plain(K::End) },
    EditorCmd { id: "editor.play", what: "Play / pause the simulation", key: plain(K::Space) },
];

/// The keys every page shares for moving about (not page-local).
pub const SHARED: [K; 8] = [K::ArrowUp, K::ArrowDown, K::ArrowLeft, K::ArrowRight, K::Enter, K::Tab, K::Escape, K::Home];

/// Where the shell and the map editor both read a chord and the shell's wins (or both do the same thing): the chord, and why.
pub const SHELL_OVER_EDITOR: &[(Key, &str)] = &[
    (ctrl(K::D), "Studio's Changes page; the editor's Duplicate stays in its Edit menu and the prop menu"),
    (ctrl(K::N), "Studio's New mod dialog"),
    (ctrl(K::Z), "undo: the shell hands it to the editor"),
    (ctrl(K::Y), "redo: the shell hands it to the editor"),
    (plain(K::F5), "Test: the shell starts the test game"),
    (plain(K::Escape), "back one level: the editor takes it when its own state is what is open"),
    (plain(K::Enter), "select / confirm: the focused control's"),
    (plain(K::ArrowUp), "moves the focus; the editor's own Up / Down step the simulation's lines when its timeline has the focus"),
    (plain(K::ArrowDown), "moves the focus; the editor's own Up / Down step the simulation's lines when its timeline has the focus"),
    (plain(K::ArrowLeft), "changes the focused choice; the editor's own Left / Right step the simulation when its timeline has the focus"),
    (plain(K::ArrowRight), "changes the focused choice; the editor's own Left / Right step the simulation when its timeline has the focus"),
    (shift(K::ArrowLeft), "changes the focused choice; the editor's own steps a second on its timeline"),
];
