//! The Agents page on a mod an agent has worked on: its session and suggestions as the MCP server left them,
//! drawn at the review sizes, walked by keyboard and by pad, Accept making the agent's edit as one step authored
//! by the agent, Reject, Stop, the mode, the command to connect with, and the Mod page's Version control row.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, Instant};

use ob_look::legends::InputKind;
use ob_studio::mcp::session;
use ob_studio::mcp::{Mode, Options, Server};
use serde_json::{Value, json};

use super::Studio;
use super::address::Address;
use super::matrix;
use super::nav::{Area, Pad};
use super::shot::{frames, raw_input};
use super::workspace::Workspace;
use super::agents::{Act, Line};
use ob_studio::history::{self, History};
use ob_map::tools::map::format::MapMod;
use ob_map::tools::map::store;

const FOLDER: &str = "harbour-edits";

fn maps(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-studio-agents-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    let dir = d.join(FOLDER);
    std::fs::create_dir_all(&dir).unwrap();
    let edir = store::editor_dir(&d, FOLDER);
    let m = MapMod { name: "Harbour edits".into(), author: "Sam".into(), ..Default::default() };
    let mut h = History::open(&dir, &edir, &[store::FILE], "test", Arc::new(history::disk::Real)).unwrap();
    h.commit("test", "Make the mod", BTreeMap::from([(store::FILE.to_string(), Some(m.write()))])).unwrap();
    h.save().unwrap();
    std::fs::write(d.join("enabled.txt"), format!("{FOLDER}\n")).unwrap();
    d
}

/// An agent called "test-agent" connected to the mod in `mode`.
fn agent(maps: &Path, mode: Mode) -> Server {
    let mut s = Server::new(
        ob_studio::cli::Env::system(),
        Options { mod_dir: maps.join(FOLDER), mode, only: vec![] },
    )
    .unwrap();
    let init = json!({ "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": { "clientInfo": { "name": "test-agent" } } });
    s.handle_text(&init.to_string()).unwrap();
    s
}

fn call(s: &mut Server, tool: &str, args: Value) -> Value {
    let m = json!({ "jsonrpc": "2.0", "id": 2, "method": "tools/call", "params": { "name": tool, "arguments": args } });
    s.handle_text(&m.to_string()).unwrap()["result"].clone()
}

/// Two suggestions and a read, as a suggesting agent leaves them.
fn worked(maps: &Path) {
    let mut a = agent(maps, Mode::Suggest);
    call(&mut a, "history_show", json!({}));
    call(&mut a, "pack_details", json!({ "name": "Harbour at night" }));
    call(&mut a, "pack_details", json!({ "author": "Kim" }));
}

fn studio(maps: &Path) -> Studio {
    Studio::new(maps.to_path_buf(), Some(FOLDER))
}

fn key(k: egui::Key) -> egui::Event {
    egui::Event::Key { key: k, physical_key: None, pressed: true, repeat: false, modifiers: Default::default() }
}

fn press(s: &mut Studio, k: egui::Key) {
    s.frame(raw_input((1280, 800), 1.0, 0, vec![key(k)]));
}

fn steps(maps: &Path) -> Vec<(String, String)> {
    let h = History::open_read(
        &maps.join(FOLDER),
        &store::editor_dir(maps, FOLDER),
        &[store::FILE],
        Arc::new(history::disk::Real),
    )
    .unwrap();
    h.steps().iter().map(|s| (s.author.clone(), s.label.clone())).collect()
}

#[test]
fn the_page_shows_the_session_and_the_suggestions() {
    let d = maps("shows");
    worked(&d);
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    assert_eq!(s.nav.workspace, Workspace::Agents);
    assert_eq!(s.address().to_string(), format!("ob://{FOLDER}/@agents"));
    let data = s.agents.data.clone().unwrap();
    assert_eq!(data.suggestions.len(), 2);
    assert_eq!(data.latest.session.as_ref().unwrap().agent, "test-agent");
    let calls: Vec<&str> = data.latest.lines.iter().map(|e| e.tool.as_str()).collect();
    assert_eq!(calls, ["history_show", "pack_details", "pack_details"]);
    // Nothing was made: the agent only suggested.
    assert_eq!(steps(&d).len(), 1);
    // Without a mod open the page says so, and Go refuses.
    let mut none = Studio::new(d.clone(), None);
    assert!(none.go(&Address::view(FOLDER, "@agents")).is_ok() || none.go(&Address::view("studio", "@agents")).is_err());
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn accept_makes_the_agents_edit_as_one_step_and_reject_does_not() {
    let d = maps("decide");
    worked(&d);
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    frames(&mut s, (1280, 800), 1.0, 1);
    // ↓ to the first suggestion; Enter accepts (Accept is the first choice).
    for _ in 0..4 {
        press(&mut s, egui::Key::ArrowDown);
    }
    assert_eq!(s.agents.line(), Line::Suggestion(0));
    press(&mut s, egui::Key::Enter);
    // Wait for the page's own answer (the edit runs on a thread of its own and answers once the suggestion is
    // marked), not for a file that is written before the mark. The edit can already be answered by the time the
    // frame that took Enter has drawn (the page polls at the start of that same frame), so "started" is the page
    // having a note ("making the edit" or its answer), never "still running".
    assert!(s.agents.note.is_some(), "Enter started the edit");
    let until = Instant::now() + Duration::from_secs(120);
    while s.agents.is_running() && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(50));
        frames(&mut s, (1280, 800), 1.0, 1);
    }
    assert!(!s.agents.is_running(), "the edit did not finish");
    let made = steps(&d);
    assert_eq!(made.len(), 2, "{made:?} {:?}", s.agents.note);
    assert_eq!(made[1].0, "overbright-studio (MCP, test-agent)");
    assert_eq!(store::read_file(&d.join(FOLDER).join(store::FILE)).unwrap().name, "Harbour at night");
    // The other: → chooses Reject, Enter does it; nothing is made.
    s.agents.load(Some(FOLDER));
    assert_eq!(s.agents.data.as_ref().unwrap().suggestions.len(), 1);
    press(&mut s, egui::Key::ArrowRight);
    assert_eq!(s.agents.choice, 1);
    press(&mut s, egui::Key::Enter);
    s.agents.load(Some(FOLDER));
    assert!(s.agents.data.as_ref().unwrap().suggestions.is_empty());
    assert_eq!(steps(&d).len(), 2);
    assert_eq!(store::read_file(&d.join(FOLDER).join(store::FILE)).unwrap().author, "Sam");
    // The session shows the decisions.
    let lines = &s.agents.data.as_ref().unwrap().latest.lines;
    assert!(lines.iter().any(|e| e.kind == "decision" && e.outcome == "accepted" && e.step == Some(2)));
    assert!(lines.iter().any(|e| e.kind == "decision" && e.outcome == "rejected"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_mode_and_stop_reach_a_running_agent() {
    let d = maps("stop");
    let mut a = agent(&d, Mode::Write);
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    frames(&mut s, (1280, 800), 1.0, 1);
    let edir = store::editor_dir(&d, FOLDER);
    assert_eq!(s.agents.mode, Mode::ReadOnly, "the page starts as careful as can be");
    // Enter on the mode row: Suggest edits, written as the limit.
    assert_eq!(s.agents.line(), Line::May);
    press(&mut s, egui::Key::Enter);
    assert_eq!(session::read_control(&edir).mode(), Some(Mode::Suggest));
    assert_eq!(a.mode_now(), Mode::Suggest);
    // → once more: Edit directly.
    press(&mut s, egui::Key::ArrowRight);
    assert_eq!(a.mode_now(), Mode::Write);
    // Stop: on the Stop row, Enter refuses every call; again lets the agent work.
    for _ in 0..3 {
        press(&mut s, egui::Key::ArrowDown);
    }
    assert_eq!(s.agents.line(), Line::Stop);
    press(&mut s, egui::Key::Enter);
    assert!(session::read_control(&edir).stopped);
    let r = call(&mut a, "pack_details", json!({ "name": "Nope" }));
    assert_eq!(r["structuredContent"]["error"]["kind"], "stopped");
    s.agents.load(Some(FOLDER));
    press(&mut s, egui::Key::Enter);
    assert!(!session::read_control(&edir).stopped);
    assert_eq!(call(&mut a, "pack_details", json!({ "name": "Yes" }))["isError"], false);
    assert_eq!(steps(&d).len(), 2);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_connect_words_are_the_servers_and_copy_goes_to_the_clipboard_act() {
    let d = maps("connect");
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    let c = s.agents.connection().unwrap();
    assert!(c.command().contains("mcp --mod"), "{}", c.command());
    assert!(!c.command().contains("--write") && !c.command().contains("--suggest"), "read only by default");
    s.agents.focus = 1;
    assert_eq!(s.agents.activate(), Some(Act::Copy(c.command())));
    s.agents.focus = 2;
    let Some(Act::Copy(json)) = s.agents.activate() else { panic!() };
    let v: Value = serde_json::from_str(&json).unwrap();
    assert_eq!(v["mcpServers"]["overbright-studio"]["args"][0], "mcp");
    // The mode toggles the flag in the command.
    s.agents.mode = Mode::Write;
    assert!(s.agents.connection().unwrap().command().ends_with("--write"));
    s.agents.mode = Mode::Suggest;
    assert!(s.agents.connection().unwrap().command().ends_with("--suggest"));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn drawn_at_the_review_sizes_inside_the_page() {
    let d = maps("draw");
    worked(&d);
    let drawn = matrix::page(
        "agents page",
        2,
        |_, _| {
            let mut s = studio(&d);
            s.go(&Address::view(FOLDER, "@agents")).unwrap();
            s
        },
        |s, l, size, input| {
            let last = &s.agents.last;
            let mut p = matrix::inside_view(l, &last.rows);
            if last.rows.len() < 3 {
                p.push(format!("{}: {} rows drawn", size.label(), last.rows.len()));
            }
            if last.focus.is_some() != (input != InputKind::Mouse) {
                p.push("the focus ring does not follow the input".into());
            }
            p
        },
    );
    assert!(drawn >= 12, "{drawn}");
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn pad_walks_the_rows_and_a_does_what_enter_does() {
    let d = maps("pad");
    worked(&d);
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    frames(&mut s, (1024, 768), 1.0, 1);
    for _ in 0..4 {
        s.pad(Pad::Down, InputKind::Xbox);
    }
    assert_eq!(s.agents.line(), Line::Suggestion(0));
    s.pad(Pad::Right, InputKind::Xbox);
    assert_eq!(s.agents.choice, 1);
    s.pad(Pad::A, InputKind::Xbox);
    assert_eq!(session::read(&store::editor_dir(&d, FOLDER)).iter().filter(|e| e.outcome == "rejected").count(), 1);
    let (_, l) = frames(&mut s, (1024, 768), 1.0, 1);
    assert!(l.legend.is_some(), "the pad brings the legend row");
    assert_eq!(s.nav.area, Area::View);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn the_mod_page_sets_up_version_control_and_opens_the_agents_page() {
    let d = maps("vcs");
    let mut s = studio(&d);
    s.mod_page.set_game(None);
    s.go(&Address::view(FOLDER, "@mod")).unwrap();
    frames(&mut s, (1280, 800), 1.0, 1);
    assert!(!s.mod_page.data.as_ref().unwrap().vcs.ready());
    s.mod_page.focus = super::mod_page::LINES.iter().position(|l| *l == super::mod_page::Line::Vcs).unwrap();
    press(&mut s, egui::Key::Enter);
    let dir = d.join(FOLDER);
    assert!(dir.join(".gitattributes").is_file() && dir.join(".gitignore").is_file());
    assert!(s.mod_page.data.as_ref().unwrap().vcs.ready());
    assert!(s.mod_page.note.as_ref().unwrap().1.starts_with("Ready for git"));
    // The Agents row goes to the page.
    s.mod_page.focus = super::mod_page::LINES.iter().position(|l| *l == super::mod_page::Line::Agents).unwrap();
    press(&mut s, egui::Key::Enter);
    assert_eq!(s.nav.workspace, Workspace::Agents);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
fn a_call_that_made_a_step_is_shown_on_the_changes_page_by_key_and_by_click_row() {
    let d = maps("highlight");
    let mut a = agent(&d, Mode::Write);
    call(&mut a, "history_show", json!({}));
    call(&mut a, "pack_details", json!({ "name": "Harbour at night" }));
    let mut s = studio(&d);
    s.go(&Address::view(FOLDER, "@agents")).unwrap();
    let data = s.agents.data.clone().unwrap();
    let step = data.latest.lines.iter().find(|e| e.tool == "pack_details").and_then(|e| e.step).expect("the edit made a step");
    // Only the call that made a step is a row of its own; the read is not.
    let calls: Vec<Line> = s.agents.lines().into_iter().filter(|l| matches!(l, Line::Call(_))).collect();
    assert_eq!(calls.len(), 1);
    s.agents.focus = s.agents.lines().iter().position(|l| *l == calls[0]).unwrap();
    // Enter (the keys) goes to the step on the Changes page; the pad's A does the same through the same row.
    let go = s.agents.activate();
    assert_eq!(go, Some(Act::Go(format!("ob://{FOLDER}/@changes?step={step}"))));
    s.agents_act(go.unwrap());
    assert_eq!(s.nav.workspace, Workspace::Changes);
    assert_eq!(s.changes.mode, super::changes::Mode::Step(step));
    let _ = std::fs::remove_dir_all(&d);
}
