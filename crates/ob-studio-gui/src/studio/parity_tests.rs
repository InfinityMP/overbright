//! The window and the command line do the same things (docs/modding/studio-cli.md, "Same as the window"): every
//! command the window has (its workspaces, its menu actions, its menu commands, its key table) either has a
//! counterpart on the command line, or is marked window-only with the reason. A new window command does not
//! build until it is placed here, and a counterpart named here has to be a command of the registry.

use ob_studio::registry;

use super::nav::{self, KEYS};
use super::workspace::Workspace;
use crate::editor::collision::Draw;
use ob_studio::collision_view::Show;
use crate::editor::menu::{Action, Command, Tool};
use crate::editor::state::SnapMode;

/// What the command line has for a window command.
#[derive(Clone, Copy, Debug)]
enum Cli {
    /// These commands (words as typed: `race point add`; every one is in the registry).
    Has(&'static [&'static str]),
    /// None, and why: what the window command is only for.
    WindowOnly(&'static str),
}

use Cli::{Has, WindowOnly};

const VIEWING: &str =
    "a way of looking at the window's view (camera, layout, what is drawn); a script reads and writes the data itself";
const WINDOW_STATE: &str =
    "state of the open window (focus, areas, dialogs, history of places); a command runs once and has none";

fn workspace(w: Workspace) -> Cli {
    match w {
        Workspace::Home => Has(&["pack create", "pack repair", "game find"]),
        Workspace::World => Has(&["places show", "places move", "places reset", "districts show", "districts name", "districts move", "districts insert", "districts delete", "districts reset", "props move", "props add", "props reset", "props stream", "props swap", "props tint", "props look reset", "collision show", "collision wall", "collision mesh", "checks run"]),
        Workspace::Races => Has(&["race create", "race set", "race point add", "race tracks", "checks run"]),
        Workspace::Browser => Has(&["browser search", "browser used", "browser export", "browser import", "browser sounds", "browser strings", "browser menus", "browser fonts", "browser animations", "browser magazines", "browser movies", "browser speech", "browser wav", "browser mesh", "browser area", "browser watch", "media list", "media check", "media add", "media remove", "media restore", "media export", "engine list", "engine sweep", "engine add", "engine assign", "props solids", "looks find"]),
        Workspace::Looks => Has(&["looks open", "looks watch", "looks import", "looks list", "looks find"]),
        Workspace::Bench => Has(&["bench launch", "bench compare", "bench runs", "bench find", "dyno show", "dyno set", "dyno beyond"]),
        Workspace::Cars => Has(&["cars show", "cars add", "cars unlock", "cars engine", "cars times", "cars remove", "cars part add", "cars part remove"]),
        Workspace::Career => Has(&["career show", "career check"]),
        Workspace::Hud => Has(&["hud show", "hud art", "hud fonts", "hud packages", "hud set", "hud start", "hud export"]),
        Workspace::Runs => Has(&["runs list", "runs show", "runs findings", "runs telemetry", "runs ai", "runs perf", "runs profile", "runs compare", "runs diff", "runs diffstates", "runs check", "runs replay", "runs note", "runs race", "runs rename", "runs delete"]),
        Workspace::Mod => Has(&["pack details", "pack repair", "pack export", "modpack export", "modpack convert", "modpack report", "hud export", "history show", "vcs init", "vcs status", "import check", "import run"]),
        Workspace::Automation => Has(&["tools list", "tools run", "templates list", "templates show", "templates apply", "forms list", "forms show", "forms check", "forms apply", "rules list", "checks run", "history show", "script run"]),
        Workspace::Agents => Has(&["agents show", "agents stop", "agents resume", "agents mode", "suggestions accept", "suggestions reject"]),
        Workspace::Conflicts => Has(&["vcs conflicts", "vcs resolve", "vcs merge"]),
        Workspace::Extensions => Has(&["ext show", "ext install", "ext list", "ext on", "ext off", "ext remove"]),
        Workspace::Saves => Has(&["saves list", "saves show", "saves parts", "saves cars", "saves copy", "saves set", "saves undo", "saves fields", "saves compare", "saves duplicate", "saves rename", "saves remove", "saves restore", "saves export", "saves sets"]),
        Workspace::Live => WindowOnly("watching and moderating a running server has one command line, `ob-server admin`; Studio's Live page is that over a window"),
        Workspace::Settings => WindowOnly("Studio's own settings: layout, units and the look of the window"),
        Workspace::Changes => Has(&["data show", "history show"]),
        Workspace::Data => Has(&["data kinds", "data show", "data set", "data export", "data import", "strings languages", "strings addlanguage", "strings export", "strings import", "dyno show", "dyno set", "dyno beyond"]),
    }
}

fn nav_command(c: nav::Command) -> Cli {
    use nav::Command as C;
    match c {
        C::Workspace(w) => workspace(w),
        C::Undo | C::Redo => WindowOnly(
            "walks the open window's history; each command is one step of the same history (`history show`), and an edit is taken back by the edit that reverses it",
        ),
        C::NewMod => Has(&["pack create"]),
        C::ImportFile => Has(&["import check", "import run"]),
        C::Test => WindowOnly("starts the game on the open mod and shows it; the command line has no game window"),
        C::Select
        | C::Back
        | C::Menu
        | C::Find
        | C::PrevWorkspace
        | C::NextWorkspace
        | C::NextArea
        | C::PrevArea
        | C::Move
        | C::Change
        | C::LastPlace
        | C::NextPlace
        | C::EditAddress
        | C::CopyAddress
        | C::Tutorial => WindowOnly(WINDOW_STATE),
        C::Shading => WindowOnly("how the window's 3D view is drawn (the game's look, textured, unlit, vertex light, wireframe); a script reads the data itself"),
        C::PopOut => WindowOnly("puts a dock into its own window on the desktop; a command has no window to move"),
    }
}

fn menu_command(c: Command) -> Cli {
    match c {
        Command::Duplicate => Has(&["props duplicate"]),
        Command::Delete => Has(&["props delete", "race point delete", "race delete"]),
        Command::DropToGround => Has(&["props drop"]),
        Command::RevertLook => Has(&["props look reset"]),
        Command::RemoveWall => Has(&["collision remove"]),
        Command::BuildCollision => Has(&["collision mesh"]),
        Command::NewRace => Has(&["race create"]),
        Command::SelectAllOfSolid => WindowOnly("a selection in the window; a script names the props it means (`props solids` lists where each is placed)"),
        Command::Rotate90 | Command::FaceCamera => Has(&["props move"]),
        Command::SelectStreet => WindowOnly("a selection in the window; a script names the props it means (`props solids` lists where each is placed)"),
        Command::ResetCamera | Command::FrameSelection => WindowOnly(VIEWING),
        Command::TestRace
        | Command::TestAgain
        | Command::DriveHere
        | Command::RestartTest
        | Command::RecordDrive
        | Command::TestWithout
        | Command::WhatLoaded => {
            WindowOnly("starts the game on the open mod and shows it; the command line has no game window")
        }
        Command::OpenGameLog | Command::SaveSupportFile => WindowOnly(
            "the notice of a stopped test game in the window; the command line starts no test game, and `game --support-file` is the support file's own command",
        ),
    }
}

fn action(a: &Action) -> Cli {
    match a {
        Action::NewMod => Has(&["pack create"]),
        Action::OpenMod | Action::OpenRecent(_) => {
            WindowOnly("picks which mod the window has open; a command names its mod with --mod")
        }
        Action::Save => WindowOnly("a command's step is written at once; there is nothing unsaved to save"),
        Action::Details => Has(&["pack details"]),
        Action::Import => Has(&["modpack convert", "pack put", "looks import"]),
        Action::Export => Has(&["pack export"]),
        Action::ExportPack => Has(&["modpack export"]),
        Action::Quit | Action::Controls | Action::HowToTest | Action::Hint(_) | Action::Tab(_) => {
            WindowOnly("closes or explains the window; `help` explains the command line")
        }
        Action::Undo | Action::Redo => WindowOnly("walks the open window's history (see Undo in the key table)"),
        Action::Tool(t) => match t {
            Tool::Select => WindowOnly("the pointer's job in the window; a command names what it acts on"),
            Tool::Move | Tool::Rotate => Has(&["props move", "race point move"]),
            Tool::Checkpoint | Tool::Start | Tool::Finish | Tool::Grid | Tool::AiLine => Has(&["race point add"]),
        },
        Action::Snap(_) => WindowOnly("how the window's drags and clicks snap; a command gives the exact position it means"),
        Action::Roads => WindowOnly("a drawing over the window's top view; `checks run` reports the roads' own findings"),
        Action::ShowNearestRoad => WindowOnly("a way of looking at the window's top view: it marks the road nearest the selection; `checks run` reports a point's distance from the roads"),
        // The collision layer's three modes: `collision show --mode` counts what each draws.
        Action::Collision(s) => match s {
            Show::Off | Show::Invisible | Show::All => Has(&["collision show"]),
        },
        // What colours the layer: a view setting, like the camera views.
        Action::CollisionColour(_) => WindowOnly(VIEWING),
        // Which kinds the layer draws, how strongly, as outlines or full height: view settings; the mod is never touched.
        Action::CollisionKind(_)
        | Action::CollisionEveryKind
        | Action::CollisionOpacity(_)
        | Action::CollisionWireframe
        | Action::CollisionFullHeight => WindowOnly(VIEWING),
        // Whether other races' barriers are drawn in World: a view setting, like the camera views.
        Action::RaceBarriers => WindowOnly(VIEWING),
        // The layer is a view; moving a place in it is `places.move`.
        Action::Places => WindowOnly(VIEWING),
        // The layer is a view; its edits are `districts.name|move|insert|delete|reset`.
        Action::Districts => WindowOnly(VIEWING),
        // What a click on the layer leads to: every edit of a road, and the roads as they are.
        Action::EditRoads => Has(&[
            "roads show", "roads lanes", "roads point add", "roads point move", "roads point delete", "roads split", "roads join",
            "roads separate", "roads delete", "roads reset",
        ]),
        Action::AddRoad => Has(&["roads put"]),
        Action::Goal(_) | Action::GoTo | Action::SaveView | Action::RecallView(_) | Action::DeleteView(_) => {
            WindowOnly(VIEWING)
        }
        Action::TestFocus => WindowOnly("picks the car and world clock the window's next test game starts with; a command has no game window"),
        Action::HideSelected | Action::IsolateSelected | Action::ShowAll | Action::ModOnly => WindowOnly(
            "hides or isolates props in the window's view only, never in the mod; a script reads and writes the data itself",
        ),
        Action::Draw(d) => match d {
            Draw::Wall { .. } => Has(&["collision wall"]),
            Draw::Ground { .. } => Has(&["collision ground"]),
        },
    }
}

/// Every claim of a counterpart is a command that exists; every window-only line says why.
fn check(what: &str, c: Cli) {
    match c {
        Has(words) => {
            assert!(!words.is_empty(), "{what}");
            for w in words {
                assert!(
                    registry::command(&w.replace(' ', ".")).is_some(),
                    "{what}: `{w}` is not a command of the registry"
                );
            }
        }
        WindowOnly(why) => assert!(why.len() >= 20, "{what}: a window-only command needs its reason"),
    }
}

#[test]
fn every_window_command_has_a_command_line_counterpart_or_a_reason() {
    for w in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
        check(&format!("workspace {}", w.name()), workspace(w));
    }
    for k in KEYS.iter() {
        check(&format!("key {}", k.word), nav_command(k.command));
    }
    for c in Command::ALL {
        check(&format!("menu command {c:?}"), menu_command(c));
    }
    let samples = [
        Action::NewMod,
        Action::OpenMod,
        Action::OpenRecent(String::new()),
        Action::Save,
        Action::Details,
        Action::Import,
        Action::Export,
        Action::ExportPack,
        Action::Quit,
        Action::Undo,
        Action::Redo,
        Action::Roads,
        Action::Snap(SnapMode::Surface),
        Action::ShowNearestRoad,
        Action::EditRoads,
        Action::AddRoad,
        Action::Tab(""),
        Action::Controls,
        Action::HowToTest,
        Action::Hint(true),
        Action::Draw(Draw::Wall { first: None }),
        Action::Draw(Draw::Ground { points: Vec::new() }),
    ]
    .into_iter()
    .chain(Tool::ALL.map(Action::Tool))
    .chain(Show::ALL.map(Action::Collision));
    for a in samples {
        check(&format!("menu action {a:?}"), action(&a));
    }
}

/// Commands of the registry that only a script or another program gives, with the reason: a player never needs them.
const CLI_ONLY: &[(&str, &str)] = &[
    ("schema.export", "writes the command line's own JSON schema for tools that call it"),
    ("edit.group", "several edits sent together as one undo step by a script; the window groups its own edits itself"),
    ("ops.apply", "applies an operations file of edits written by a script; the window edits one thing at a time"),
    ("pack.put", "replaces the whole map from a file for a script; the window opens and saves mods"),
    ("lamps.put", "places or changes a lamp from the command line; the window's lamp tool and sliders come with the preview panel (issue 250)"),
    ("lamps.remove", "takes a placed lamp away from the command line; the window's lamp tool comes with the preview panel (issue 250)"),
    ("world.files", "writes one fog source, emitter, effect or visible list as the text file a pack author edits by hand; a test run from the window takes the saved file"),
    ("race.put", "puts a whole race in place from JSON for a script; the window builds a race with its points"),
    ("strings.files", "writes the credits and save texts as files a mod is written from by hand; the window edits the strings table"),
    ("anim.list", "names what the game animates for a mod's animation files, which are written by hand or by a script"),
    ("anim.export", "writes one animation as the file a mod is written from by hand or by a script"),
    ("anim.check", "says what the game takes of animation files written by hand or by a script"),
];

/// Every command of the registry is reached from the window (it is in a workspace's list above) or is listed
/// as one only a script needs.
#[test]
fn every_registry_command_is_in_the_window_or_is_script_only() {
    let mut named: Vec<String> = vec![];
    for w in Workspace::ALL.into_iter().chain(Workspace::PAGES) {
        if let Has(words) = workspace(w) {
            named.extend(words.iter().map(|w| w.replace(' ', ".")));
        }
    }
    let mut more = vec![];
    for c in Command::ALL {
        more.push(menu_command(c));
    }
    for a in [Action::Draw(Draw::Wall { first: None }), Action::Draw(Draw::Ground { points: Vec::new() })]
        .into_iter()
        .chain([Action::EditRoads, Action::AddRoad])
        .chain(Tool::ALL.map(Action::Tool))
    {
        more.push(action(&a));
    }
    for c in more {
        if let Has(words) = c {
            named.extend(words.iter().map(|w| w.replace(' ', ".")));
        }
    }
    for (name, why) in CLI_ONLY {
        assert!(why.len() >= 20 && registry::command(name).is_some(), "{name}");
    }
    let missing: Vec<&str> = registry::COMMANDS
        .iter()
        .map(|c| c.name)
        .filter(|n| !named.iter().any(|x| x == n) && !CLI_ONLY.iter().any(|(c, _)| c == n))
        .collect();
    assert!(missing.is_empty(), "commands with no place in the window and no reason: {missing:?}");
}
