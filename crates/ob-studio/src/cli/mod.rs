//! Studio's command-line tool (`overbright-studio-cli`, docs/modding/studio-cli.md): every command of the
//! registry ([`crate::registry::COMMANDS`]) is a verb (`props move` runs `props.move`), each of its arguments a
//! flag, and the help, the flags and their checks come from the registry, so a new command is on the command line
//! without code here beyond the edit it makes ([`ops::request`]).
//!
//! - **Output**: plain text, or with `--json` one JSON document on stdout (`"format": 1`, its `exit` code
//!   included); messages for people go to stderr.
//! - **Exit codes** are fixed ([`EXIT_CODES`]): unknown words and flags are usage errors, never ignored, and a
//!   failure is never 0.
//! - **Edits** are the map edits the editor makes, as the same JSON ([`ops`]): the tool builds the edit's JSON
//!   from its flags (or reads an operations file, one edit per line), prints it as `request`, runs it on the mod
//!   and writes the result as one step of the mod's history ([`crate::history`]), named after the tool. With
//!   `--dry-run` it shows what would change (items and lines) and writes nothing. When another program (Studio)
//!   has the mod open, the edit goes to that program's inbox and the tool waits for its answer (`--wait`), or
//!   fails at once with `--no-inbox`.
//! - **Checks**: `checks run` runs the map checks ([`crate::validate`]) and exits 3 when one finds an error.

pub mod agents;
mod anim;
pub mod automation;
pub mod args;
pub mod browser;
pub mod collision;
pub mod data;
pub mod diff;
pub mod bench;
pub mod dyno;
pub mod saves;
pub mod engine;
pub mod media;
pub mod find;
pub mod cars;
pub mod career;
pub mod hud;
pub mod looks;
pub mod ops;
pub mod roads;
pub mod runs;
pub mod strings;
mod vcs;
pub mod world;

use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Value, json};

use crate::automation::script;
use crate::history::{self, History, Outcome, disk, inbox};
use crate::placement_checks;
use crate::registry::{self, Command, CommandKind};
use crate::session::{Level, MapSession};
use crate::validate;
use ob_assets::world::World;
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::ops::{Op, RacePart};
use ob_map::tools::map::store;
use ob_menus::tools::map::assets::{GameAssets, MapAssets};

/// The program's name.
pub const PROGRAM: &str = "overbright-studio-cli";
/// The author of the steps the tool makes, in the mod's history.
pub const AUTHOR: &str = "overbright-studio (command line)";
/// The output's format version (`"format"`).
pub const FORMAT: u32 = 1;
/// The region a mod is edited on unless `--region` says another.
pub const REGION: &str = "L4RA";
/// How long the tool waits for Studio's answer unless `--wait` says otherwise.
pub const WAIT: Duration = Duration::from_secs(10);

pub const OK: i32 = 0;
pub const FAILED: i32 = 1;
pub const USAGE: i32 = 2;
pub const CHECKS: i32 = 3;
pub const NO_GAME: i32 = 4;
pub const CRASHED: i32 = 5;
pub const TIMED_OUT: i32 = 6;
pub const BUSY: i32 = 7;
pub const CANCELLED: i32 = 130;

/// Every exit code: (code, its word in the JSON's `error.kind`, what it means).
pub const EXIT_CODES: &[(i32, &str, &str)] = &[
    (OK, "ok", "done"),
    (FAILED, "failed", "the command failed: an edit refused, a conflict, a file that does not read"),
    (USAGE, "usage", "the command line is wrong: an unknown command or flag, a missing or bad value"),
    (CHECKS, "checks", "the checks found an error"),
    (NO_GAME, "no_game", "the game's data is missing or unsupported (give --game)"),
    (CRASHED, "crashed", "the game, run as a child, crashed"),
    (TIMED_OUT, "timed_out", "the program that has the mod open did not answer in time"),
    (BUSY, "busy", "another program has the mod open and --no-inbox was given"),
    (CANCELLED, "cancelled", "cancelled (Ctrl+C)"),
];

fn kind_of(code: i32) -> &'static str {
    EXIT_CODES.iter().find(|c| c.0 == code).map_or("failed", |c| c.1)
}

/// What the tool reads of the game: the region's world (for prop edits) and the road networks (for the checks).
pub struct Env {
    /// The game folder unless `--game` gives one: `NFSU2_ROOT`, else the one the launcher set (as the editor and
    /// the game find it).
    pub game: Option<PathBuf>,
    /// Where [`Env::game`] came from, for `game find`: `NFSU2_ROOT` or `launcher`.
    pub game_source: &'static str,
    /// The region `.1` of the game folder `.0` as loaded without map mods.
    pub world: Box<dyn Fn(&Path, &str) -> Result<World, String>>,
    /// The game's sound banks and language files the Browser's viewers read, from the game folder.
    pub media: Box<dyn Fn(&Path) -> Box<dyn crate::browser::media::Media>>,
    /// The game's records of a kind (`car`, `part`, `preset`) as its files store them (no mod's overlay), from the
    /// game folder.
    pub records: Box<dyn Fn(&Path, &str) -> Result<Vec<Vec<u8>>, String>>,
    /// The game's strings of a language (no mod's text), from the game folder.
    pub texts: Box<dyn Fn(&Path, &str) -> Result<Vec<crate::strings::Original>, String>>,
    /// The game data the checks read, from the game folder.
    pub assets: Box<dyn Fn(&Path) -> Box<dyn MapAssets>>,
    /// How often an answer from the inbox is looked for.
    pub poll: Duration,
    /// The author the steps this run makes carry in the mod's history ([`AUTHOR`] for the command line; the MCP
    /// adapter names the agent's program).
    pub author: std::cell::RefCell<String>,
    /// Studio's own folder: the tools, forms, templates and rules every mod may use ([`crate::automation`]).
    pub studio: PathBuf,
}

impl Env {
    /// The game as the player set it up.
    pub fn system() -> Env {
        Env {
            game: ob_assets::qol::setup::game_root(),
            game_source: if std::env::var_os("NFSU2_ROOT").is_some_and(|v| !v.is_empty()) {
                "NFSU2_ROOT"
            } else {
                "launcher"
            },
            world: Box::new(|root, region| World::load(root, region).map_err(|e| format!("{e:#}"))),
            media: Box::new(|root| Box::new(crate::browser::media::GameMedia::new(root))),
            records: Box::new(|root, kind| crate::records::originals(root, kind)),
            texts: Box::new(|root, language| crate::strings::originals(root, language)),
            assets: Box::new(|root| Box::new(GameAssets::new(root.to_path_buf()))),
            poll: Duration::from_millis(50),
            author: std::cell::RefCell::new(AUTHOR.to_string()),
            studio: crate::automation::Roots::own_folder(),
        }
    }
}

/// A command's end: its exit code, its JSON document and the lines for people.
struct Done {
    code: i32,
    doc: Value,
    text: Vec<String>,
}

fn fail(code: i32, message: impl Into<String>) -> Done {
    let message = message.into();
    Done {
        code,
        text: vec![format!("error: {message}")],
        doc: json!({ "error": { "kind": kind_of(code), "message": message } }),
    }
}

/// Run the tool on `argv` (without the program's name): the exit code. The JSON goes to `out`, the text to `out`
/// (results) and `err` (errors).
pub fn run(argv: &[String], env: &Env, out: &mut dyn Write, err: &mut dyn Write) -> i32 {
    let as_json = argv.iter().any(|a| a == "--json");
    let (name, d) = match args::parse(argv) {
        Err(e) => (None, fail(USAGE, format!("{e} (see `{PROGRAM} help`)"))),
        Ok(line) => (line.command.map(|c| c.name), dispatch(&line, env)),
    };
    if as_json {
        let mut doc = serde_json::Map::new();
        doc.insert("format".into(), json!(FORMAT));
        if let Some(n) = name {
            doc.insert("command".into(), json!(n));
        }
        doc.insert("ok".into(), json!(d.code == OK));
        doc.insert("exit".into(), json!(d.code));
        if let Value::Object(m) = d.doc {
            doc.extend(m);
        }
        let _ = writeln!(out, "{}", serde_json::to_string_pretty(&Value::Object(doc)).unwrap_or_default());
    } else {
        let to: &mut dyn Write = if d.code == OK || d.code == CHECKS { out } else { err };
        for l in &d.text {
            let _ = writeln!(to, "{l}");
        }
    }
    d.code
}

/// What `modpack convert` adds when textures come from the original game's pixels (the window says its own yes).
pub const CONVERT_DERIVED_HINT: &str = " Give --derived-ok to convert them.";

/// Run one command line for the window's buttons (Repair, Convert, Edit report): the window calls the same code the
/// command line does and shows its words. The exit code and the lines a person reads (results, then errors).
pub fn run_for_window(argv: &[&str]) -> (i32, Vec<String>) {
    let argv: Vec<String> = argv.iter().map(|a| a.to_string()).collect();
    let (mut out, mut err) = (Vec::new(), Vec::new());
    let code = run(&argv, &Env::system(), &mut out, &mut err);
    let lines = String::from_utf8_lossy(&out)
        .lines()
        .chain(String::from_utf8_lossy(&err).lines())
        .map(str::to_string)
        .collect();
    (code, lines)
}

fn dispatch(line: &args::Line, env: &Env) -> Done {
    if let Some(words) = &line.help_for {
        return help(args::command_of_words(words), words);
    }
    let Some(cmd) = line.command else {
        return if line.switch("help") {
            help(None, &[])
        } else {
            fail(USAGE, format!("no command given (see `{PROGRAM} help`)"))
        };
    };
    if line.switch("help") {
        return help(Some(cmd), &[]);
    }
    if line.switch("dry-run") && cmd.kind != CommandKind::Edit {
        return fail(USAGE, format!("--dry-run is for edits; `{}` changes nothing", words(cmd)));
    }
    match cmd.name {
        "schema.export" => {
            let doc: Value = serde_json::from_str(&registry::export().pretty()).unwrap_or_default();
            Done { code: OK, text: vec![registry::export().pretty()], doc: json!({ "schema": doc }) }
        }
        "pack.create" => create(line),
        "import.check" | "import.run" => with_mod(line, |m| import_cmd(cmd.name, line, m)),
        "vcs.init" => with_mod(line, vcs_init),
        "vcs.status" => with_mod(line, vcs_status),
        "vcs.merge" => vcs::merge_driver(line),
        "vcs.conflicts" => with_mod(line, vcs::conflicts),
        "vcs.resolve" => with_mod(line, |m| vcs::resolve(line, env, m)),
        "ext.show" | "ext.install" | "ext.list" | "ext.on" | "ext.off" | "ext.remove" => vcs::ext(cmd.name, line),
        "saves.list" | "saves.show" | "saves.copy" | "saves.set" | "saves.undo" | "saves.fields" | "saves.compare" | "saves.duplicate" | "saves.rename" | "saves.remove" | "saves.restore" | "saves.export" | "saves.sets" | "saves.parts" | "saves.cars" => saves::run(cmd.name, line),
        "agents.show" | "agents.stop" | "agents.resume" | "agents.mode" | "suggestions.accept"
        | "suggestions.reject" => with_mod(line, |m| agents::run(cmd.name, line, env, &m.dir)),
        "tools.list" | "tools.run" | "forms.list" | "forms.show" | "forms.check" | "templates.list" | "templates.show"
        | "rules.list" => with_mod(line, |m| automation::run(cmd.name, line, env, m)),
        "script.run" => with_mod(line, |m| automation::script_run(line, env, m)),
        "checks.run" => with_mod(line, |m| checks(line, env, m)),
        "history.show" => with_mod(line, |m| history_show(line, m)),
        "pack.export" => with_mod(line, |m| export(line, m)),
        "modpack.export" => with_mod(line, |m| export_pack(line, m)),
        "modpack.convert" => convert_pack(line, env),
        "modpack.report" => report_pack(line),
        "cars.show" | "cars.add" | "cars.unlock" | "cars.engine" | "cars.times" | "cars.remove" | "cars.part.add" | "cars.part.remove" => with_mod(line, |m| crate::cli::cars::run(cmd.name, line, env, m)),
        "career.show" => career::show(line, env),
        "career.check" => career::check(line, env),
        "hud.export" => hud_export(line, env),
        "hud.fonts" => hud_fonts(line, env),
        "hud.packages" => hud::packages(line, env),
        "anim.list" => anim::list(line, env),
        "anim.export" => anim::export(line, env),
        "anim.check" => with_mod(line, |m| anim::check(line, env, m)),
        "strings.files" => anim::texts(line, env),
        "world.files" => world::files(line, env).unwrap_or_else(|d| d),
        "hud.show" | "hud.art" | "hud.start" | "hud.set" => with_mod(line, |m| crate::cli::hud::run(cmd.name, line, env, m)),
        "places.show" | "places.move" | "places.reset" | "districts.show" | "districts.name" | "districts.move"
        | "districts.insert" | "districts.delete" | "districts.reset" => {
            with_mod(line, |m| world::run(cmd.name, line, env, m))
        }
        "props.solids" | "race.tracks" | "looks.find" | "game.find" => find::run(cmd.name, line, env),
        "runs.list" | "runs.show" | "runs.findings" | "runs.telemetry" | "runs.ai" | "runs.perf" | "runs.profile" | "runs.compare" | "runs.diff" | "runs.check" | "runs.rename" | "runs.delete"
        | "runs.note" => with_mod(line, |m| runs::run(cmd.name, line, m)),
        "runs.diffstates" => runs::diff_states(line),
        "runs.replay" => with_mod(line, |m| runs::replay_check(line, env, m)),
        "data.kinds" | "data.show" => with_mod(line, |m| data::run(cmd.name, line, env, m)),
        "data.set" if strings::is_strings(line) => with_mod(line, |m| strings::set(line, env, m)),
        "data.import" | "data.export" if strings::is_strings(line) => fail(
            USAGE,
            "the strings have their own tables for translators: use `strings export` and `strings import` (CSV or PO)",
        ),
        "strings.languages" => with_mod(line, |m| strings::languages(line, env, m)),
        "strings.addlanguage" => with_mod(line, |m| strings::add_language(line, env, m)),
        "strings.export" => with_mod(line, |m| strings::export(line, env, m)),
        "strings.import" => with_mod(line, |m| strings::import(line, env, m)),
        "data.set" | "data.import" if data::is_record_edit(line) => with_mod(line, |m| data::edit_records(line, env, m)),
        "bench.launch" => with_mod(line, |m| bench::launch(line, env, m)),
        "bench.compare" => with_mod(line, |m| bench::compare(line, env, m)),
        "bench.runs" => with_mod(line, |m| bench::runs(line, env, m)),
        "bench.find" => with_mod(line, |m| bench::find_mod(line, env, m)),
        "dyno.show" => with_mod(line, |m| dyno::show(line, env, m)),
        "dyno.set" | "dyno.beyond" => with_mod(line, |m| data::edit_records(line, env, m)),
        "data.export" => with_mod(line, |m| data::export(line, env, m)),
        "collision.show" => collision::show(line, env),
        "roads.show" => with_mod(line, |m| roads::show(line, env, m)),
        "browser.search" | "browser.used" | "browser.export" | "browser.sounds" | "browser.strings" | "browser.wav"
        | "browser.mesh" | "browser.area" | "browser.menus" | "browser.fonts" | "browser.animations"
        | "browser.magazines" | "browser.movies" | "browser.speech" => browser::run(cmd.name, line, env),
        "browser.watch" => with_mod(line, |m| browser::watch(line, env, m)),
        "browser.import" => with_mod(line, |m| browser::import(line, env, &m.dir)),
        "engine.list" | "engine.sweep" => engine::run(cmd.name, line, env, line.flag("mod").filter(|d| !d.is_empty()).map(PathBuf::from)),
        "engine.add" | "engine.assign" => with_mod(line, |m| engine::run(cmd.name, line, env, Some(m.dir.clone()))),
        "media.list" | "media.check" | "media.add" | "media.remove" | "media.restore" | "media.export" => with_mod(line, |m| media::run(cmd.name, line, env, &m.dir)),
        "looks.open" | "looks.import" | "looks.watch" | "looks.list" => {
            with_mod(line, |m| crate::cli::looks::run(cmd.name, line, env, m))
        }
        _ if cmd.kind == CommandKind::Edit => with_mod(line, |m| edit(line, cmd, env, m)),
        other => fail(USAGE, format!("`{other}` is not on the command line yet")),
    }
}

/// `import check` and `import run`: a file from another tool, read and brought into the mod ([`crate::import`]).
fn import_cmd(name: &str, line: &args::Line, m: &Mod) -> Done {
    let file = PathBuf::from(line.args.get("file").and_then(Value::as_str).unwrap_or_default());
    let (reader, verdicts) = crate::import::inspect(&file, &m.dir);
    let level = |l: &crate::session::Level| format!("{l:?}").to_lowercase();
    let list: Vec<Value> = verdicts.iter().map(|v| json!({ "level": level(&v.level), "text": v.text })).collect();
    let mut text: Vec<String> = verdicts.iter().map(|v| format!("{}: {}", level(&v.level), v.text)).collect();
    let ok = reader.is_some() && crate::import::importable(&verdicts);
    let doc = json!({ "reader": reader, "verdicts": list, "importable": ok });
    if name == "import.check" {
        return Done { code: if ok { OK } else { FAILED }, doc, text };
    }
    if !ok {
        return Done { code: FAILED, doc, text };
    }
    match crate::import::import(&file, &m.dir) {
        Ok(written) => {
            let files: Vec<String> = written.iter().map(|p| p.display().to_string()).collect();
            text.extend(files.iter().map(|f| format!("wrote {f}")));
            Done { code: OK, doc: json!({ "reader": reader, "verdicts": list, "written": files }), text }
        }
        Err(e) => fail(FAILED, e.to_string()),
    }
}

/// `vcs init`: the mod's folder made ready for git ([`crate::vcs`]).
fn vcs_init(m: &Mod) -> Done {
    match crate::vcs::init(&m.dir) {
        Ok(files) => {
            let text = files.iter().map(|(f, o)| format!("{f}: {}", o.word())).collect();
            let list: Vec<Value> = files.iter().map(|(f, o)| json!({ "file": f, "outcome": o.word() })).collect();
            Done { code: OK, doc: json!({ "files": list }), text }
        }
        Err(e) => fail(FAILED, e),
    }
}

/// `vcs status`: where the mod's folder stands for git.
fn vcs_status(m: &Mod) -> Done {
    let st = crate::vcs::status(&m.dir);
    let files: Vec<Value> = st.files.iter().map(|(f, s)| json!({ "file": f, "state": s.word() })).collect();
    let mut text: Vec<String> = st.files.iter().map(|(f, s)| format!("{f}: {}", s.word())).collect();
    text.push(format!("merge driver: {}", st.driver.word()));
    text.push(match &st.repo {
        Some(r) => format!("git repository: {}", r.display()),
        None => "not in a git repository (run `git init` in the folder)".into(),
    });
    let doc = json!({ "ready": st.ready(), "files": files, "repo": st.repo.as_ref().map(|r| r.display().to_string()), "driver": st.driver.word() });
    Done { code: OK, doc, text }
}

fn words(cmd: &Command) -> String {
    cmd.name.replace('.', " ")
}

/// The mod a command works on.
struct Mod {
    dir: PathBuf,
    edir: PathBuf,
    folder: String,
}

fn with_mod(line: &args::Line, f: impl FnOnce(&Mod) -> Done) -> Done {
    let Some(dir) = line.flag("mod").filter(|d| !d.is_empty()) else {
        return fail(USAGE, "--mod is needed: the mod's folder (the one holding map.obmap)");
    };
    let dir = PathBuf::from(dir);
    if !dir.join(store::FILE).is_file() {
        return fail(FAILED, format!("no {} in {}", store::FILE, dir.display()));
    }
    let folder = store::folder_of_file(&dir.join(store::FILE));
    f(&Mod { edir: dir.join(store::EDITOR_DIR), dir, folder })
}

fn open_read(m: &Mod) -> Result<(History, MapMod), Done> {
    let h = History::open_read(&m.dir, &m.edir, &crate::mod_docs(&m.dir), Arc::new(disk::Real))
        .map_err(|e| fail(FAILED, format!("{}: {e}", m.dir.display())))?;
    let map = read_map(&h)?;
    Ok((h, map))
}

fn read_map(h: &History) -> Result<MapMod, Done> {
    let text = h.doc(store::FILE).unwrap_or_default();
    MapMod::parse(text).map_err(|e| {
        let mut message = format!("{} does not read: {e}", store::FILE);
        let fixes = repairs(text);
        let found = crate::writer_bugs::check(text, h.saved_by().as_ref());
        if !fixes.is_empty() {
            for f in &found {
                message.push_str(&format!(". {}", f.sentence()));
            }
            message.push_str(&format!(". {}", repair_hint(h.dir())));
        }
        let mut d = fail(FAILED, message);
        if !fixes.is_empty() {
            let bugs: Vec<Value> =
                found.iter().map(|f| json!({ "id": f.id, "what": f.what, "written_by": f.written_by })).collect();
            d.doc["error"]["repair"] = json!({ "command": "pack repair", "fixes": fixes, "writer_bugs": bugs });
            d.text.extend(fixes.iter().map(|f| format!("  repair: {f}")));
        }
        d
    })
}

/// The safe repairs a map file that does not read has ([`MapMod::parse_repairing`]); empty when it reads as it
/// is or has none (then it is refused as it is).
pub fn repairs(text: &str) -> Vec<String> {
    match (MapMod::parse(text), MapMod::parse_repairing(text)) {
        (Err(_), Ok((_, fixes))) => fixes,
        _ => Vec::new(),
    }
}

/// What to run to repair the mod in `dir`.
pub fn repair_hint(dir: &Path) -> String {
    format!("It can be repaired safely: {PROGRAM} pack repair --mod {}", dir.display())
}

fn game_root(line: &args::Line, env: &Env) -> Result<PathBuf, Done> {
    match line.flag("game").filter(|g| !g.is_empty()).map(PathBuf::from).or_else(|| env.game.clone()) {
        Some(p) => Ok(p),
        None => Err(fail(
            NO_GAME,
            "the game folder is not known: give --game <folder>, set NFSU2_ROOT, or choose it once in the launcher",
        )),
    }
}

// ---- edits --------------------------------------------------------------------------------------------------------

/// Whether running `op` reads the region's world (a prop edit does).
fn needs_world(op: &Op) -> bool {
    match op {
        Op::Place { .. }
        | Op::Delete { .. }
        | Op::Reset { .. }
        | Op::Add { .. }
        | Op::Duplicate { .. }
        | Op::DropToGround { .. }
        | Op::StreamWith { .. }
        | Op::SwapTexture { .. }
        | Op::TintProp { .. }
        | Op::RevertLook { .. }
        | Op::BuildMeshCollision { .. } => true,
        // Taking out a face of the original's collision is checked against the region's collision.
        Op::RemoveCollision { target: ob_map::tools::map::ops::CollisionKey::Original(_) } => true,
        Op::Group { ops, .. } => ops.iter().any(needs_world),
        _ => false,
    }
}

/// Whether `op` writes a start or finish line or a grid slot, whose height comes from the road under it when the
/// game's world is at hand (it is read when the game is known; without it the height stays as given).
fn wants_floor(op: &Op) -> bool {
    match op {
        Op::AddPoint { part, .. } => *part != RacePart::Checkpoint,
        Op::MovePoint { point, .. } => point.part != RacePart::Checkpoint,
        Op::PutRace { .. } => true,
        Op::Group { ops, .. } => ops.iter().any(wants_floor),
        _ => false,
    }
}

/// Whether `op` edits a road, which needs the region's roads from the game.
fn wants_roads(op: &Op) -> bool {
    match op {
        Op::Group { ops, .. } => ops.iter().any(wants_roads),
        _ => crate::registry::command_of(op).starts_with("roads."),
    }
}

/// `NoPlacement` → `no_placement`.
fn snake(debug: &str) -> String {
    let mut s = String::new();
    for (i, c) in debug.chars().enumerate() {
        if c.is_ascii_uppercase() {
            if i > 0 {
                s.push('_');
            }
            s.push(c.to_ascii_lowercase());
        } else {
            s.push(c);
        }
    }
    s
}

fn edit(line: &args::Line, cmd: &Command, env: &Env, m: &Mod) -> Done {
    match try_edit(line, cmd, env, m) {
        Ok(d) | Err(d) => d,
    }
}

fn try_edit(line: &args::Line, cmd: &Command, env: &Env, m: &Mod) -> Result<Done, Done> {
    let dry = line.switch("dry-run");
    wait_of(line)?;
    let region = line.flag("region").unwrap_or(REGION).to_string();
    // A dry run only reads; an edit takes the mod for writing, unless another program has it.
    let mut h = if dry {
        History::open_read(&m.dir, &m.edir, &crate::mod_docs(&m.dir), Arc::new(disk::Real))
    } else {
        History::open(&m.dir, &m.edir, &crate::mod_docs(&m.dir), &env.author.borrow(), Arc::new(disk::Real))
    }
    .map_err(|e| fail(FAILED, format!("{}: {e}", m.dir.display())))?;
    let before = h.doc(store::FILE).unwrap_or_default().to_string();
    let repair = cmd.name == "pack.repair";
    let (map, request) = if repair {
        // The mod as it reads with its safe repairs, put in place as one step from an empty session (the file
        // as it is does not read, so nothing starts from it).
        let (fixed, fixes) = MapMod::parse_repairing(&before)
            .map_err(|e| fail(FAILED, format!("{} does not read and has no safe repair: {e}", store::FILE)))?;
        if fixes.is_empty() {
            let doc = json!({ "outcome": "unchanged", "fixes": [] });
            return Ok(Done {
                code: OK,
                doc,
                text: vec![format!("Nothing to repair: {} reads as it is", store::FILE)],
            });
        }
        let request =
            json!({ "op": "put_mod", "map": serde_json::to_value(&fixed).map_err(|e| fail(FAILED, e.to_string()))? });
        (MapMod::default(), request)
    } else {
        let map = read_map(&h)?;
        let request = if cmd.name == "runs.race" {
            runs::race_request(line, env, m, &map)?
        } else if cmd.name == "data.set" || cmd.name == "data.import" {
            data::request(line, &map, &m.folder)?
        } else if cmd.name == "templates.apply" {
            automation::template_request(line, env, m)?
        } else if cmd.name == "forms.apply" {
            automation::form_request(line, env, m, &map)?
        } else {
            ops::request(cmd.name, &line.args, &map, Path::new("")).map_err(|e| fail(USAGE, e))?
        };
        (map, request)
    };
    let op = ops::read(&request).map_err(|e| fail(USAGE, e))?;
    let world = if needs_world(&op) {
        let root = game_root(line, env)?;
        (env.world)(&root, &region).map_err(|e| fail(NO_GAME, format!("the game's world does not load: {e}")))?
    } else if wants_floor(&op) {
        game_root(line, env).ok().and_then(|root| (env.world)(&root, &region).ok()).unwrap_or_default()
    } else {
        World::default()
    };
    let roads = if wants_roads(&op) { (env.assets)(&game_root(line, env)?).roads_file(&region) } else { Vec::new() };
    let mut session = MapSession::new(&region, &m.folder, map, world);
    session.set_roads(roads);
    // `props move --heading`: the prop's own rotation turned to the heading, its tilt kept (the Properties panel's
    // Heading); an upright one when the world does not have the prop (the session then refuses the move).
    let op = match (op, line.args.get("heading").and_then(Value::as_f64)) {
        (Op::Place { key, position, rotation }, Some(h)) if cmd.name == "props.move" => {
            let rotation = session
                .placement_of(&key)
                .and_then(|i| ob_assets::tools::map::edit::placement_parts(&session.world, i))
                .map_or(rotation, |(_, r)| ob_assets::tools::map::edit::with_heading(r, h as f32));
            Op::Place { key, position, rotation }
        }
        (op, _) => op,
    };
    let mut change = match session.run(op) {
        Ok(c) => c,
        Err(r) => {
            let why = session.refused_why.clone();
            let mut d =
                fail(FAILED, format!("refused: {r}{}", why.as_ref().map(|w| format!(": {w}")).unwrap_or_default()));
            d.doc["error"]["reason"] = json!(snake(&format!("{r:?}")));
            if let Some(w) = why {
                d.doc["error"]["detail"] = json!(w);
            }
            d.doc["request"] = request;
            return Err(d);
        }
    };
    if repair {
        change.label = "Repair mod".into();
    }
    let after = session.map.write();
    // The writer never leaves a file its reader refuses (the session checks every edit; this is the last word).
    if let Err(e) = MapMod::parse(&after) {
        let mut d = fail(FAILED, format!("refused: the edit would leave {} unreadable: {e}", store::FILE));
        d.doc["error"]["reason"] = json!("bad_value");
        d.doc["request"] = request;
        return Err(d);
    }
    let mut doc = json!({
        "request": request,
        "label": change.label,
        "change": serde_json::to_value(&change).unwrap_or_default(),
    });
    if !change.changed || after == before {
        doc["outcome"] = json!("unchanged");
        return Ok(Done { code: OK, doc, text: vec![format!("Nothing to change: {}", change.label)] });
    }
    let items = diff::items(store::FILE, &before, &after);
    let lines = diff::lines(&before, &after, 2);
    doc["diff"] = json!({ "items": items, "lines": lines });
    let mut text = Vec::new();
    let summary: Vec<String> = items
        .iter()
        .map(|i| format!("  {} {}", i["change"].as_str().unwrap_or(""), i["item"].as_str().unwrap_or("")))
        .collect();
    if dry {
        doc["outcome"] = json!("dry_run");
        text.push(format!("Dry run, nothing written. {} would change {} item(s):", change.label, items.len()));
        text.extend(summary);
        text.extend(lines.iter().map(|l| format!("    {l}")));
        return Ok(Done { code: OK, doc, text });
    }
    let docs = BTreeMap::from([(store::FILE.to_string(), Some(after))]);
    let words = script::words_of(cmd, &line.args);
    make_step(line, env, m, &mut h, &change.label, docs, doc, summary, &words)
}

/// How long to wait for the program that has the mod open (`--wait`).
fn wait_of(line: &args::Line) -> Result<Duration, Done> {
    match line.flag("wait") {
        None => Ok(WAIT),
        Some(t) => Ok(Duration::from_secs_f64(
            t.parse::<f64>()
                .ok()
                .filter(|s| s.is_finite() && *s >= 0.0)
                .ok_or_else(|| fail(USAGE, format!("--wait: expected seconds, got `{t}`")))?,
        )),
    }
}

/// Make `docs` as one step of the mod's history named `label`: written by this program when it holds the mod, else
/// asked of the program that has it open (Studio's inbox). `doc` and `summary` are what the command says of the
/// edit; the step is recorded with `words`, the command that makes the same edit ([`script`]).
#[allow(clippy::too_many_arguments)]
fn make_step(
    line: &args::Line,
    env: &Env,
    m: &Mod,
    h: &mut History,
    label: &str,
    docs: BTreeMap<String, Option<String>>,
    mut doc: Value,
    summary: Vec<String>,
    words: &[String],
) -> Result<Done, Done> {
    let wait = wait_of(line)?;
    let mut text = Vec::new();
    let keep = |seq: u64| {
        let _ = script::record(&m.edir, seq, words);
    };
    if h.writable() {
        let seq = match h.transact(&env.author.borrow(), label, None, &docs, None) {
            Ok(Outcome::Made(seq)) => seq,
            Ok(Outcome::Unchanged) => h.seq(),
            Ok(Outcome::Refused(why)) => return Err(fail(FAILED, format!("refused: {why}"))),
            Ok(o) => return Err(fail(FAILED, format!("not made: {o:?}"))),
            Err(e) => return Err(fail(FAILED, e.to_string())),
        };
        h.save().map_err(|e| fail(FAILED, format!("not saved: {e}")))?;
        doc["outcome"] = json!("made");
        doc["via"] = json!("file");
        doc["step"] = json!(seq);
        keep(seq);
        text.push(format!("Made step {seq}: {label}"));
        text.extend(summary);
        return Ok(Done { code: OK, doc, text });
    }
    // Another program has the mod open: ask it.
    let owner = match h.read_only_by() {
        Some(Some(o)) => format!("{} (process {})", o.program, o.pid),
        _ => "another program".to_string(),
    };
    if line.switch("no-inbox") {
        let mut d = fail(BUSY, format!("{owner} has the mod open; nothing was changed"));
        d.doc["held_by"] = json!(owner);
        return Err(d);
    }
    let req = inbox::Request {
        id: inbox::new_id(),
        author: env.author.borrow().clone(),
        label: label.to_string(),
        base: Some(h.seq()),
        docs,
    };
    inbox::submit(&m.edir, &req).map_err(|e| fail(FAILED, format!("the request was not sent: {e}")))?;
    let start = Instant::now();
    let reply = loop {
        if let Some(r) = inbox::reply(&m.edir, &req.id) {
            inbox::forget(&m.edir, &req.id);
            break r;
        }
        if start.elapsed() >= wait {
            let mut d = fail(
                TIMED_OUT,
                format!(
                    "{owner} has the mod open and did not answer within {:.1} s; the request stays in its inbox and is \
                     made when it next looks",
                    wait.as_secs_f64()
                ),
            );
            d.doc["held_by"] = json!(owner);
            return Err(d);
        }
        std::thread::sleep(env.poll);
    };
    doc["via"] = json!("inbox");
    doc["held_by"] = json!(owner);
    match reply {
        inbox::Reply::Ok { seq } => {
            doc["outcome"] = json!("made");
            doc["step"] = json!(seq);
            keep(seq);
            text.push(format!("Made step {seq} through {owner}: {label}"));
            text.extend(summary);
            Ok(Done { code: OK, doc, text })
        }
        inbox::Reply::Conflict { items } => {
            let mut d = fail(FAILED, format!("conflict: changed meanwhile in another way: {}", items.join(", ")));
            d.doc["error"]["reason"] = json!("conflict");
            d.doc["error"]["items"] = json!(items);
            Err(d)
        }
        inbox::Reply::Refused { reason } => Err(fail(FAILED, format!("refused by {owner}: {reason}"))),
    }
}

// ---- a new mod ----------------------------------------------------------------------------------------------------

fn create(line: &args::Line) -> Done {
    let text = |k: &str| line.args.get(k).and_then(Value::as_str).map(str::to_string);
    let name = text("name").unwrap_or_default();
    let maps = text("maps").filter(|m| !m.is_empty()).map(PathBuf::from).unwrap_or_else(store::maps_dir);
    let region = line.flag("region").unwrap_or(crate::create::REGION).to_string();
    let word = text("template").unwrap_or_else(|| "empty".into());
    let Some(template) = crate::create::Template::from_word(&word) else {
        let words: Vec<&str> = crate::create::Template::ALL.iter().map(|t| t.word()).collect();
        let mut message = format!("no template {word}: use {}", words.join(", "));
        if let Some(n) = crate::browse::did_you_mean(&word, words.iter().copied()) {
            message.push_str(&format!(". Did you mean `{n}`?"));
        }
        let mut d = fail(USAGE, message);
        d.doc["error"]["reason"] = json!("bad_template");
        return d;
    };
    let made = crate::create::plan(&maps, &name, text("folder").as_deref()).and_then(|folder| {
        crate::create::create_from(&maps, &folder, &name, &region, template).map(|dir| (folder, dir))
    });
    match made {
        Ok((folder, dir)) => Done {
            code: OK,
            text: vec![
                format!("Made {} in {}", name.trim(), dir.display()),
                format!("Edit it with --mod {}", dir.display()),
            ],
            doc: json!({
                "name": name.trim(),
                "folder": folder,
                "dir": dir.to_string_lossy(),
                "region": region.trim().to_ascii_uppercase(),
                "template": template.word(),
            }),
        },
        Err(r) => {
            let mut d = fail(if r.is_input() { USAGE } else { FAILED }, r.to_string());
            d.doc["error"]["reason"] = json!(r.reason());
            d
        }
    }
}

// ---- sharing ------------------------------------------------------------------------------------------------------

fn export(line: &args::Line, m: &Mod) -> Done {
    let to = PathBuf::from(line.args.get("to").and_then(Value::as_str).unwrap_or_default());
    let ok = line.args.get("derived-ok").and_then(Value::as_bool).unwrap_or(false);
    match crate::share::export_dir(&m.dir, &m.folder, &to, ok) {
        Ok(e) => Done {
            code: OK,
            text: vec![format!("Exported {} to {} ({} files)", m.folder, e.to.display(), e.files)],
            doc: json!({
                "to": e.to.to_string_lossy(),
                "files": e.files,
                "bytes": e.bytes,
                "derived": e.derived,
                "build": crate::share::build(),
            }),
        },
        Err(ob_map::tools::map::share::Refused::Derived(d)) => {
            let message = format!("{} Give --derived-ok to export them.", ob_map::tools::map::share::derived_warning(d.len()));
            let list: Vec<Value> = d.iter().map(|d| json!({ "texture": d.id.to_string(), "name": d.name })).collect();
            let mut done = fail(FAILED, message);
            done.doc["error"]["reason"] = json!("derived");
            done.doc["derived"] = json!(list);
            done
        }
        Err(e) => fail(FAILED, e.to_string()),
    }
}

/// The author's choices for a pack file from the flags.
fn pack_opts(line: &args::Line) -> Result<crate::share::PackOpts, Done> {
    let version = match line.args.get("version").and_then(Value::as_str) {
        None => semver::Version::new(1, 0, 0),
        Some(v) => v.parse().map_err(|_| fail(USAGE, format!("--version: `{v}` is not a version like 1.0.0")))?,
    };
    Ok(crate::share::PackOpts {
        version,
        licence: line.args.get("licence").and_then(Value::as_str).map(str::to_string),
        derived_ok: line.args.get("derived-ok").and_then(Value::as_bool).unwrap_or(false),
    })
}

fn pack_done(verb: &str, id: &str, e: &ob_assets::mod_packs::Exported, extra: Value, notes: Vec<String>) -> Done {
    let mut text = vec![format!("{verb} {id} to {} ({} files)", e.to.display(), e.files)];
    text.extend(notes);
    let mut doc = json!({ "to": e.to.to_string_lossy(), "id": e.id, "files": e.files, "bytes": e.bytes, "build": crate::share::build() });
    if let (Value::Object(d), Value::Object(x)) = (&mut doc, extra) {
        d.extend(x);
    }
    Done { code: OK, text, doc }
}

fn export_pack(line: &args::Line, m: &Mod) -> Done {
    let to = PathBuf::from(line.args.get("to").and_then(Value::as_str).unwrap_or_default());
    let o = match pack_opts(line) {
        Ok(o) => o,
        Err(d) => return d,
    };
    match crate::share::export_pack(&m.dir, &m.folder, &to, &o) {
        Ok(e) => pack_done("Exported", &m.folder, &e, json!({}), Vec::new()),
        Err(ob_map::tools::map::share::Refused::Derived(d)) => {
            let message = format!("{} Give --derived-ok to export them.", ob_map::tools::map::share::derived_warning(d.len()));
            let list: Vec<Value> = d.iter().map(|d| json!({ "texture": d.id.to_string(), "name": d.name })).collect();
            let mut done = fail(FAILED, message);
            done.doc["error"]["reason"] = json!("derived");
            done.doc["derived"] = json!(list);
            done
        }
        Err(e) => fail(FAILED, e.to_string()),
    }
}

fn convert_pack(line: &args::Line, env: &Env) -> Done {
    let text = |k: &str| line.args.get(k).and_then(Value::as_str).unwrap_or_default();
    // Never into the game's own folder, and never the game folder itself as the old mod.
    let game = line.flag("game").filter(|g| !g.is_empty()).map(PathBuf::from).or_else(|| env.game.clone());
    if let Some(root) = game.as_deref() {
        if let Err(e) = crate::browser::gltf::check_target(Path::new(text("to")), Some(root)) {
            return fail(FAILED, e.to_string());
        }
        let same = |a: &Path, b: &Path| matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b);
        if same(Path::new(text("from")), root) {
            return fail(FAILED, "that is the game's own folder: choose an old map mod or texture pack");
        }
    }
    let o = match pack_opts(line) {
        Ok(o) => o,
        Err(d) => return d,
    };
    let id = Some(text("id")).filter(|i| !i.is_empty());
    match crate::share::convert_pack(Path::new(text("from")), Path::new(text("to")), id, &o) {
        Ok(c) => {
            let notes: Vec<String> = c.skipped.iter().map(|s| format!("left out: {s}")).collect();
            pack_done(
                "Converted",
                &c.exported.id.clone(),
                &c.exported,
                json!({ "kind": c.kind, "skipped": c.skipped }),
                notes,
            )
        }
        Err(e) if e.contains("original game's pixels") => {
            fail(FAILED, format!("{e}{CONVERT_DERIVED_HINT}"))
        }
        Err(e) => fail(FAILED, e),
    }
}

/// `modpack report`: the edit report of a pack (a file, a folder, or an installed id), as text.
fn report_pack(line: &args::Line) -> Done {
    use ob_assets::mod_packs as mp;
    let which = line.args.get("pack").and_then(Value::as_str).unwrap_or_default();
    let base = mp::base_in_use();
    let path = Path::new(which);
    let report = if path.exists() {
        mp::report_of_path(path, base.as_ref())
    } else {
        mp::report_of_id(which, base.as_ref())
            .ok_or_else(|| format!("{which} is neither a pack file or folder nor an installed pack"))
    };
    let text = match report {
        Ok(t) => t,
        Err(e) => return fail(FAILED, e),
    };
    if let Some(to) = line.args.get("to").and_then(Value::as_str).filter(|t| !t.is_empty())
        && let Err(e) = std::fs::write(to, &text)
    {
        return fail(FAILED, format!("{to}: {e}"));
    }
    Done { code: OK, doc: json!({ "pack": which, "report": text }), text: text.lines().map(str::to_string).collect() }
}

/// `hud export`: the native HUD as a starting `frontend/ui/hud-layout.toml` (docs/modding/hud-layout.md).
fn hud_export(line: &args::Line, env: &Env) -> Done {
    use ob_assets::hud_layout;
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let assets = match ob_assets::frontend::assets::Assets::load(&root) {
        Ok(a) => a,
        Err(e) => return fail(NO_GAME, format!("the game's HUD does not load: {e}")),
    };
    let packages: Vec<_> = hud_layout::HUD_PACKAGES.iter().filter_map(|n| assets.package(n)).collect();
    if packages.is_empty() {
        return fail(NO_GAME, "the game has no HUD packages".to_string());
    }
    let text = hud_layout::native_template(packages.iter().copied());
    if let Some(to) = line.args.get("to").and_then(Value::as_str).filter(|t| !t.is_empty()) {
        let path = Path::new(to);
        if path.exists() {
            return fail(FAILED, format!("{to} exists already; the export never writes over a file"));
        }
        if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty())
            && let Err(e) = std::fs::create_dir_all(dir)
        {
            return fail(FAILED, format!("{to}: {e}"));
        }
        if let Err(e) = std::fs::write(path, &text) {
            return fail(FAILED, format!("{to}: {e}"));
        }
        let n = text.matches("\n[object.").count();
        return Done {
            code: OK,
            doc: json!({ "to": to, "objects": n, "layout": text }),
            text: vec![format!("{to}: {n} HUD objects in {} packages", packages.len())],
        };
    }
    let n = text.matches("\n[object.").count();
    Done { code: OK, doc: json!({ "objects": n, "layout": text }), text: text.lines().map(str::to_string).collect() }
}

/// Writes `text` to the new file `to` (its folders made); never over an existing one.
fn write_new(to: &str, text: &str) -> Result<(), Done> {
    let path = Path::new(to);
    if path.exists() {
        return Err(fail(FAILED, format!("{to} exists already; the export never writes over a file")));
    }
    if let Some(d) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(d).map_err(|e| fail(FAILED, format!("{}: {e}", d.display())))?;
    }
    std::fs::write(path, text).map_err(|e| fail(FAILED, format!("{to}: {e}")))
}

fn hud_fonts(line: &args::Line, env: &Env) -> Done {
    let root = match game_root(line, env) {
        Ok(r) => r,
        Err(d) => return d,
    };
    let fonts = match ob_assets::mod_packs::ui_art::original_fonts(&root, ob_assets::game_assets::text_language()) {
        Ok(f) => f,
        Err(e) => return fail(NO_GAME, format!("the game's fonts do not load: {e:#}")),
    };
    let names: Vec<&str> = fonts.iter().map(|f| f.0.as_str()).collect();
    let open = match line.args.get("format").and_then(Value::as_str).unwrap_or("bin") {
        "toml" => true,
        "bin" | "" => false,
        o => return fail(USAGE, format!("--format: {o:?} is not bin or toml")),
    };
    let Some(to) = line.args.get("to").and_then(Value::as_str).filter(|t| !t.is_empty()) else {
        return Done { code: OK, doc: json!({ "fonts": names }), text: names.iter().map(|s| s.to_string()).collect() };
    };
    if let Err(e) = std::fs::create_dir_all(to) {
        return fail(FAILED, format!("{to}: {e}"));
    }
    let mut written = 0;
    for (name, text) in &fonts {
        let path = Path::new(to).join(format!("{name}.{}", if open { "toml" } else { "bin" }));
        let bytes = if open { Ok(text.clone().into_bytes()) } else { ob_asset_format::ui::font_chunk(text) };
        let bytes = match bytes {
            Ok(b) => b,
            Err(e) => return fail(FAILED, format!("{name}: {e}")),
        };
        if path.exists() {
            return fail(FAILED, format!("{} exists already; the export never writes over a file", path.display()));
        }
        if let Err(e) = std::fs::write(&path, &bytes) {
            return fail(FAILED, format!("{}: {e}", path.display()));
        }
        written += 1;
    }
    Done { code: OK, doc: json!({ "to": to, "fonts": names }), text: vec![format!("{to}: {written} font files")] }
}

// ---- reads --------------------------------------------------------------------------------------------------------

fn level_word(l: Level) -> &'static str {
    match l {
        Level::Error => "error",
        Level::Warning => "warning",
        Level::Info => "info",
    }
}

fn checks(line: &args::Line, env: &Env, m: &Mod) -> Done {
    let (history, map) = match open_read(m) {
        Ok(x) => x,
        Err(d) => return d,
    };
    let region = line.flag("region").unwrap_or(REGION);
    let mut nets = std::collections::HashMap::new();
    let mut tracks = Vec::new();
    if !map.races.is_empty() {
        let root = match game_root(line, env) {
            Ok(r) => r,
            Err(d) => return d,
        };
        let assets = (env.assets)(&root);
        assets.set_roads(crate::roads::network(&map));
        tracks = assets.tracks(region).iter().map(|t| t.number).collect();
        for t in tracks.iter().copied().chain(map.races.iter().map(|r| r.track)) {
            nets.entry(t).or_insert_with(|| assets.road_net(t));
        }
        if tracks.is_empty() && nets.values().all(Option::is_none) {
            return fail(NO_GAME, format!("the game's race tracks do not read from {}", root.display()));
        }
    }
    let tested = validate::Tested::load(&m.edir);
    let mut found = validate::checks(&map, &nets, &tracks, &tested);
    // The mod's roads, against the region's network and the world's ground.
    let mut roads_view = None;
    if !map.roads.is_empty() {
        let root = match game_root(line, env) {
            Ok(r) => r,
            Err(d) => return d,
        };
        let roads = crate::roads::Roads::new((env.assets)(&root).roads_file(region));
        if !roads.known() {
            return fail(NO_GAME, format!("the roads of {region} do not read from {}", root.display()));
        }
        roads_view = Some(roads.view(&map, region));
    }
    let ground = |w: &World, p| w.grid_ground(p);
    // The floor under the start, finish and grid and the mod's drawn and removed collision, from the region's
    // world with the mod on it (its drawn ground is a floor), read when the game is at hand.
    let spots = map.races.iter().any(|r| r.start.is_some() || r.finish.is_some() || !r.grid.is_empty());
    // The placement and collision checks (props against the ground, drawn walls against roads and each other):
    // run to the end here (a window runs them a few objects a frame and can cancel).
    let mut placement = json!({ "ran": false });
    let mut status: Option<String> = None;
    if (spots || !map.collision.is_empty() || !map.props.is_empty() || roads_view.is_some())
        && let Ok(root) = game_root(line, env)
        && let Ok(mut world) = (env.world)(&root, region)
        && world.has_floors()
    {
        if !map.collision.is_empty() || !map.props.is_empty() {
            world.apply_map_mods(region, &[(m.folder.clone(), map.clone())]);
        }
        if let Some(v) = roads_view.take() {
            found.extend(crate::roads::checks(&v, Some(&|p| ground(&world, p))));
        }
        let under = |p| world.road_height_below(p);
        found.extend(validate::floor_checks(&map, &under));
        let c = &world.map_overlay.collision;
        found.extend(validate::collision_checks(&map, &under, &c.unmatched_at, &c.outside_at));
        // Roads for the drawn walls: every base track of the region, unless the races' own were read above.
        let mut road_nets = nets.clone();
        if !placement_checks::walls_of(&map, region).is_empty() {
            let assets = (env.assets)(&root);
            assets.set_roads(crate::roads::network(&map));
            for t in assets.tracks(region).iter().map(|t| t.number) {
                road_nets.entry(t).or_insert_with(|| assets.road_net(t));
            }
        }
        let scene = placement_checks::scene_of(&world, &map, region, &road_nets);
        let report = placement_checks::run_all(scene, &under);
        placement = json!({
            "ran": true,
            "complete": report.complete,
            "checked": report.done,
            "total": report.total,
            "more": report.more,
            "status": report.status(),
        });
        status = Some(report.status());
        found.extend(report.findings);
        found.sort_by_key(|c| (std::cmp::Reverse(c.level), c.ok));
    }
    if let Some(v) = roads_view {
        found.extend(crate::roads::checks(&v, None));
    }
    // The districts the mod edits, next to the game's own.
    let edited = history.doc(crate::districts::FILE).filter(|t| !t.trim().is_empty());
    if let Some(Ok(file)) = edited.map(crate::districts::read_overlay)
        && let Ok(root) = game_root(line, env)
        && let Ok(records) = (env.records)(&root, crate::records::DISTRICT)
    {
        let own: Vec<_> = records.iter().map(|r| crate::districts::District::of_record(r)).collect();
        found.extend(crate::districts::checks(&own, &file));
    }
    // The mod's check rules ([`crate::automation::rules`]), beside the built-in ones.
    let docs = |name: &str| history.doc(name).map(str::to_string);
    let roots = crate::automation::Roots { mod_dir: Some(m.dir.clone()), studio: Some(env.studio.clone()) };
    found.extend(crate::automation::rules::checks_of(&roots, &crate::automation::rules::Inputs { map: &map, doc: &docs }));
    found.sort_by_key(|c| (std::cmp::Reverse(c.level), c.ok));
    let count = |l: Level| found.iter().filter(|c| c.level == l && !c.ok).count();
    let (errors, warnings) = (count(Level::Error), count(Level::Warning));
    let list: Vec<Value> = found
        .iter()
        .map(|c| {
            let mut o = json!({ "level": level_word(c.level), "passed": c.ok, "text": c.text });
            if let Some(k) = c.race {
                o["race"] = json!(map.races.get(k).map(|r| r.id.clone()));
            }
            if let Some(p) = c.point {
                o["point"] = serde_json::to_value(p).unwrap_or_default();
            }
            if let Some(at) = c.at {
                o["at"] = json!([at.x, at.y]);
            }
            if let Some(f) = &c.fix {
                o["fix"] = json!(f.label());
            }
            if let Some(w) = &c.wall {
                o["wall"] = json!(w);
            }
            if let Some(p) = c.prop {
                o["prop"] = json!(p);
            }
            if let Some(code) = c.code {
                o["code"] = json!(code);
            }
            o
        })
        .collect();
    let mut text: Vec<String> = found
        .iter()
        .map(|c| {
            let race = c.race.and_then(|k| map.races.get(k)).map(|r| format!("[{}] ", r.id)).unwrap_or_default();
            let fix = c.fix.as_ref().map(|f| format!(" (fix: {})", f.label())).unwrap_or_default();
            format!("{:<7} {race}{}{fix}", if c.ok { "ok" } else { level_word(c.level) }, c.text)
        })
        .collect();
    text.extend(status);
    text.push(format!("{errors} error(s), {warnings} warning(s)"));
    Done {
        code: if errors > 0 { CHECKS } else { OK },
        doc: json!({ "errors": errors, "warnings": warnings, "checks": list, "placement": placement }),
        text,
    }
}

fn history_show(line: &args::Line, m: &Mod) -> Done {
    let (h, _) = match open_read(m) {
        Ok(x) => x,
        Err(d) => return d,
    };
    let scripts = if line.args.get("script").and_then(Value::as_bool).unwrap_or(false) {
        Some(script::read(&m.edir))
    } else {
        None
    };
    let step = |s: &history::Step| {
        let mut o = json!({ "step": s.seq, "time_ms": s.at, "author": s.author, "label": s.label });
        if let Some(r) = &s.request {
            o["request"] = json!(r);
        }
        if let Some(all) = &scripts {
            o["script"] = all.get(&s.seq).map_or(Value::Null, |w| json!(script::display(w, &m.dir)));
        }
        o
    };
    let mut text: Vec<String> = Vec::new();
    for s in h.steps() {
        text.push(format!("{:>4}  {}  ({})", s.seq, s.label, s.author));
        if let Some(all) = &scripts {
            match all.get(&s.seq) {
                Some(w) => text.push(format!("        {}", script::display(w, &m.dir))),
                None => text.push("        (no command line: the edit was made in a panel of the window)".into()),
            }
        }
    }
    if text.is_empty() {
        text.push("No steps kept yet.".into());
    }
    Done {
        code: OK,
        doc: json!({
            "step": h.seq(),
            "steps": h.steps().iter().map(step).collect::<Vec<_>>(),
            "undone": h.undone().iter().map(step).collect::<Vec<_>>(),
            "versions": h.versions().iter().map(|v| json!({ "name": v.name, "time_ms": v.at })).collect::<Vec<_>>(),
            "unsaved": h.unsaved(),
        }),
        text,
    }
}

// ---- help ---------------------------------------------------------------------------------------------------------

fn help(cmd: Option<&'static Command>, words: &[String]) -> Done {
    if !words.is_empty() && cmd.is_none() {
        return fail(USAGE, args::unknown_command(words));
    }
    let mut text = Vec::new();
    match cmd {
        None => {
            text.push(format!("{PROGRAM} <command> [flags]: Overbright Studio from the command line."));
            text.push(String::new());
            text.push("Commands:".into());
            for c in registry::COMMANDS {
                text.push(format!("  {:<20} {:<12} {}", words_of(c), c.kind.word(), c.summary));
            }
            text.push(String::new());
            text.push("Flags of every command:".into());
            for (f, what) in args::COMMON {
                text.push(format!("  --{f:<12} {what}"));
            }
            text.push(String::new());
            text.push("Exit codes:".into());
            for (code, _, what) in EXIT_CODES {
                text.push(format!("  {code:>3}  {what}"));
            }
            text.push(String::new());
            text.push(format!("`{PROGRAM} help <command>` lists a command's flags."));
        }
        Some(c) => {
            text.push(format!("{PROGRAM} {} [flags]: {} ({}).", words_of(c), c.summary, c.kind.word()));
            for f in c.args {
                let req =
                    if matches!(f.req, registry::Req::Yes | registry::Req::YesAs(_)) { "needed" } else { "optional" };
                let words = registry::enum_words(&f.ty).map(|w| format!(": {}", w.join(" | "))).unwrap_or_default();
                text.push(format!("  --{:<12} {:<6} {req:<8} {}{words}", f.key, registry::type_name(&f.ty), f.label));
            }
        }
    }
    let commands: Vec<Value> = match cmd {
        Some(c) => vec![command_json(c)],
        None => registry::COMMANDS.iter().map(command_json).collect(),
    };
    let codes: Vec<Value> = EXIT_CODES.iter().map(|(c, k, w)| json!({ "code": c, "kind": k, "meaning": w })).collect();
    let common: Vec<Value> = args::COMMON.iter().map(|(f, w)| json!({ "flag": f, "meaning": w })).collect();
    Done { code: OK, text, doc: json!({ "commands": commands, "flags": common, "exit_codes": codes }) }
}

fn words_of(c: &Command) -> String {
    words(c)
}

fn command_json(c: &Command) -> Value {
    let args: Vec<Value> = c
        .args
        .iter()
        .map(|f| {
            let mut o = json!({
                "flag": format!("--{}", f.key),
                "type": registry::type_name(&f.ty),
                "needed": matches!(f.req, registry::Req::Yes | registry::Req::YesAs(_)),
                "label": f.label,
            });
            if let Some(w) = registry::enum_words(&f.ty) {
                o["enum"] = json!(w);
            }
            o
        })
        .collect();
    json!({ "command": c.name, "words": words(c), "kind": c.kind.word(), "summary": c.summary, "flags": args })
}
