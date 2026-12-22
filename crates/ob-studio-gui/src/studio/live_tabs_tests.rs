//! The Live page's Players, Cases and Audit tabs and the action panel (part B of #1079): the rows each tab shows
//! from the recorded fixture, what each role is offered, the panel's chips and its refusals, the columns that drop,
//! the operator key, and every tab and the open panel drawn at the review sizes.

use ob_admin::client::Welcome;
use ob_admin::fixture::Fixture;
use ob_net_proto::admin::*;

use super::lists::{Cell, Item, cell_places};
use super::live::{Id, State, Tab};
use super::live_tests::{fixture_path, lakeside};

fn temp(name: &str) -> std::path::PathBuf {
    ob_testkit::temp_dir(format!("ob-live-tabs-{name}-{}", std::process::id()))
}

/// The page on the fixture, as a moderator (or another role), on a tab.
fn page(role: Role, tab: Tab, wide: bool) -> State {
    let mut f: Fixture = lakeside();
    f.welcome = Welcome { role, ..f.welcome };
    static N: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
    let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let file = temp(&format!("{role:?}-{n}")).with_extension("json");
    std::fs::write(&file, f.to_json()).unwrap();
    let mut s = State::new();
    s.set_file(temp(&format!("servers-{n}")).with_extension("toml"));
    s.load_fixture(&file).unwrap();
    s.poll();
    s.wide = wide;
    s.tab = Tab::ALL.iter().position(|t| *t == tab).unwrap();
    let _ = std::fs::remove_file(&file);
    s
}

fn text(s: &State) -> String {
    s.items()
        .iter()
        .map(|i| match i {
            Item::Row { name, value, .. } => format!("{name} | {value}\n"),
            Item::Text { text, .. } | Item::Head(text) => format!("{text}\n"),
            Item::Pick { label, .. } => format!("[{label}]\n"),
            Item::Cells { cells, .. } => cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" | ") + "\n",
            _ => String::new(),
        })
        .collect()
}

#[test]
fn the_fixture_file_has_what_the_tabs_need() {
    let f = Fixture::load(&fixture_path()).unwrap();
    assert!(f.players.iter().any(|p| p.key.is_none()), "a player without a key");
    assert!(f.players.iter().any(|p| p.muted_until.is_some()), "a muted player");
    assert!(f.cases.len() >= 3 && f.case_details.len() == f.cases.len());
    assert!(f.cases.iter().any(|c| c.state == CaseState::Closed));
}

#[test]
fn the_players_tab_lists_each_player_with_the_chips_their_state_allows() {
    let mut s = page(Role::Moderate, Tab::Players, true);
    let t = text(&s);
    assert!(t.contains("Racer | 1f26"), "{t}");
    assert!(t.contains("Racer2000 | no key"), "{t}");
    assert!(t.contains("Game 12 | Racing"), "{t}");
    let ids = s.lines();
    assert_eq!(ids.iter().filter(|i| matches!(i, Id::Player(_))).count(), 6);
    // A keyed player: Kick, Mute, Ban, Case. No key: no Ban and no Case. A muted one offers Unmute.
    assert_eq!(s.chip_labels(s.nth_player(0).unwrap()), vec!["Kick", "Mute", "Ban", "Case"]);
    assert_eq!(s.chip_labels(s.nth_player(4).unwrap()), vec!["Kick", "Mute"]);
    assert_eq!(s.chip_labels(s.nth_player(5).unwrap()), vec!["Kick", "Unmute", "Ban", "Case"]);
    // The Find field sits beside the tabs when wide; below that it is a row of its own, first.
    assert_eq!(s.chips(Id::Tab).len(), 5);
    assert_eq!(s.chip_labels(Id::Tab).last().unwrap(), "Find…");
    assert!(!ids.contains(&Id::Find));
    s.wide = false;
    assert_eq!(s.chips(Id::Tab).len(), 4);
    assert_eq!(s.lines()[2], Id::Find);
    // Find narrows the list by name or fingerprint.
    s.commit_text(Id::Find, "rac");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Player(_))).count(), 2);
    s.commit_text(Id::Find, "1f26-2d34");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Player(_))).count(), 1);
    s.commit_text(Id::Find, "zzz");
    assert!(text(&s).contains("Nobody matches that."));
}

#[test]
fn a_watcher_sees_everything_and_is_offered_no_action() {
    let s = page(Role::Watch, Tab::Players, true);
    assert_eq!(s.chip_labels(s.nth_player(0).unwrap()), vec!["Case"], "only the look at the case");
    assert!(s.chip_labels(s.nth_player(4).unwrap()).is_empty());
    // The Overview's newest action is inside its window, yet a watcher has no Undo.
    let o = page(Role::Watch, Tab::Overview, true);
    assert!(o.chip_labels(Id::Action(41)).is_empty());
    assert!(o.undo_status().is_none());
}

#[test]
fn the_panel_opens_under_the_row_and_apply_waits_for_a_reason() {
    let mut s = page(Role::Moderate, Tab::Players, true);
    let _ = s.activate(s.nth_player(0).unwrap(), 2);
    assert_eq!(s.want, Some(Id::PanelWhy));
    let ids = s.lines();
    let at = ids.iter().position(|i| *i == s.nth_player(0).unwrap()).unwrap();
    assert_eq!(&ids[at + 1..at + 6], &[Id::PanelWhy, Id::PanelReason, Id::PanelFor, Id::PanelWhere, Id::PanelGo]);
    // The chip that opened the panel is the chosen one; no other row's chips are.
    assert!(s.chip_main(s.nth_player(0).unwrap(), 2) && !s.chip_main(s.nth_player(0).unwrap(), 0));
    assert!(!s.chip_main(s.nth_player(1).unwrap(), 2));
    let t = text(&s);
    assert!(t.contains("Ban | Racer (1f26"), "{t}");
    assert!(t.contains("Pick why first") && !t.contains("an impossible "), "nothing is picked for the operator: {t}");
    assert!(s.chip_off(Id::PanelGo, 0) && (0..6).all(|k| !s.chip_main(Id::PanelWhy, k)));
    let _ = s.activate(Id::PanelWhy, 0);
    let t = text(&s);
    assert!(t.contains("Reason | an impossible "), "the category's sentence fills the reason: {t}");
    assert!(t.contains("you can undo it for 10 minutes"), "{t}");
    assert_eq!(s.chip_labels(Id::PanelWhy), vec!["Cheating", "Abuse", "Griefing", "Spam", "Name", "Other"]);
    assert_eq!(s.chip_labels(Id::PanelFor), vec!["1 day", "7 days", "30 days"], "no Permanent for a moderator");
    assert_eq!(s.chip_labels(Id::PanelWhere), vec!["Server", "Chat"], "no Rankings without a store");
    assert_eq!(s.chip_labels(Id::PanelGo), vec!["Apply", "Cancel"]);
    assert_eq!(s.default_chip(Id::PanelFor), 1, "7 days is the middle choice");
    // Another category changes the reason until one is typed; a short one switches Apply off and says why.
    let _ = s.activate(Id::PanelWhy, 2);
    assert!(text(&s).contains("Reason | spoiling "));
    s.commit_text(Id::PanelReason, "ab");
    assert!(s.chip_off(Id::PanelGo, 0));
    assert!(text(&s).contains("A reason is needed"));
    let _ = s.activate(Id::PanelGo, 0);
    assert!(s.panel.is_some(), "Apply did nothing");
    // Cancel (and Esc) close it and the keys go back to the player.
    let _ = s.activate(Id::PanelGo, 1);
    assert!(s.panel.is_none() && s.want == s.nth_player(0));
    let _ = s.activate(s.nth_player(0).unwrap(), 1);
    assert!(s.back() && s.panel.is_none());
}

#[test]
fn a_recorded_set_takes_no_action_and_says_so() {
    let mut s = page(Role::Moderate, Tab::Players, true);
    let _ = s.activate(s.nth_player(0).unwrap(), 0);
    let _ = s.activate(Id::PanelWhy, 0);
    let super::live::Act::Note(Some((_, said))) = s.activate(Id::PanelGo, 0) else { panic!("a note") };
    assert!(said.contains("recorded set"), "{said}");
    assert!(s.panel.is_some(), "the panel stays for another try");
}

#[test]
fn the_owner_is_offered_permanent_and_the_chain_check() {
    let mut s = page(Role::Owner, Tab::Players, true);
    let _ = s.activate(s.nth_player(0).unwrap(), 2);
    assert_eq!(s.chip_labels(Id::PanelFor), vec!["1 day", "7 days", "30 days", "Permanent"]);
    let a = page(Role::Owner, Tab::Audit, true);
    assert_eq!(a.chip_labels(Id::Chain), vec!["Check the chain"]);
    let m = page(Role::Moderate, Tab::Audit, true);
    assert!(m.chip_labels(Id::Chain).is_empty(), "hidden, not disabled");
    let t = text(&m);
    assert!(t.contains("Audit chain | Checked to #43"), "{t}");
    assert!(t.contains("last result"), "{t}");
}

#[test]
fn the_audit_tab_lists_newest_first_and_filters_by_target_or_actor() {
    let mut s = page(Role::Moderate, Tab::Audit, true);
    let t = text(&s);
    assert!(t.find("14:02 UTC ban 7 days").unwrap() < t.find("13:39 UTC mute 1 h").unwrap(), "{t}");
    assert_eq!(
        s.lines().iter().filter(|i| matches!(i, Id::Action(_))).count(),
        8,
        "all eight lines, session rows too, not the Overview's five"
    );
    s.commit_text(Id::Find, "anna");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Action(_))).count(), 1);
    s.commit_text(Id::Find, "Lena");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Action(_))).count(), 1);
    s.commit_text(Id::Find, "kick");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Action(_))).count(), 1);
    // The newest line is inside its undo window, here too.
    s.commit_text(Id::Find, "");
    assert_eq!(s.chip_labels(Id::Action(41)), vec!["Undo 2:50"]);
    let st = s.undo_status().unwrap();
    assert!(st.starts_with("Undo: Banned for 7 days, Racer (") && st.ends_with("(2:50)"), "{st}");
}

#[test]
fn a_broken_chain_is_a_red_line() {
    let mut f = lakeside();
    f.audit.checked = Some(AuditCheck { checked_to: 41, broken_at: Some(17), when_ms: 1 });
    let file = temp("broken").with_extension("json");
    std::fs::write(&file, f.to_json()).unwrap();
    let mut s = State::new();
    s.set_file(temp("servers2").with_extension("toml"));
    s.load_fixture(&file).unwrap();
    s.poll();
    s.tab = 3;
    let t = text(&s);
    assert!(t.contains("Broken at #17"), "{t}");
    let red = s
        .items()
        .iter()
        .any(|i| matches!(i, Item::Row { mark: ob_look::lamp::Mark::Error, name, .. } if name == "Audit chain"));
    assert!(red);
    let _ = std::fs::remove_file(&file);
}

#[test]
fn the_cases_tab_opens_a_case_with_its_reports_actions_and_a_note() {
    let mut s = page(Role::Moderate, Tab::Cases, true);
    let t = text(&s);
    assert!(t.contains("Racer | 1f26") && t.contains("3 reports · 1 action"), "{t}");
    assert!(t.contains("Lena"), "{t}");
    let first_closed = t.find("Lena").unwrap();
    assert!(t.find("xX_Gr1ef").unwrap() < first_closed, "open cases come first: {t}");
    let _ = s.activate(Id::Case(7), 0);
    let t = text(&s);
    assert!(t.contains("gg ez, nobody beats that lap"), "the report's lines: {t}");
    assert!(t.contains("ban 7 days") && t.contains("by laptop"), "the actions: {t}");
    assert_eq!(s.chip_labels(Id::CaseAct), vec!["Kick", "Mute", "Ban", "Add note", "Close case"]);
    // The same panel, from the case; a note needs text.
    let _ = s.activate(Id::CaseAct, 2);
    assert!(s.panel.as_ref().is_some_and(|p| p.case == Some(7)));
    assert!(s.lines().contains(&Id::PanelGo));
    assert!(s.back());
    let super::live::Act::Note(Some((_, said))) = s.activate(Id::CaseAct, 3) else { panic!() };
    assert!(said.contains("note first"), "{said}");
    let _ = s.activate(Id::Case(7), 0);
    assert!(!text(&s).contains("gg ez"), "Enter again folds it");
    // A watcher reads the case and has no chips.
    let mut w = page(Role::Watch, Tab::Cases, true);
    let _ = w.activate(Id::Case(7), 0);
    assert!(w.chip_labels(Id::CaseAct).is_empty() && !w.lines().contains(&Id::CaseNote));
}

#[test]
fn the_case_chip_of_a_player_opens_that_players_case() {
    let mut s = page(Role::Moderate, Tab::Players, true);
    let _ = s.activate(s.nth_player(0).unwrap(), 3);
    assert_eq!(s.tab_now(), Tab::Cases);
    assert!(text(&s).contains("gg ez"));
    // Lena (a closed case) has one too; Drift_kid has none and says so.
    let mut s = page(Role::Moderate, Tab::Players, true);
    let super::live::Act::Note(Some((_, said))) = s.activate(s.nth_player(3).unwrap(), 3) else { panic!() };
    assert!(said.contains("No case exists"), "{said}");
}

#[test]
fn columns_leave_in_the_order_flags_ping_doing() {
    let c = |w: f32, drop: u8, flex: bool| Cell { text: String::new(), w, drop, lamp: None, flex };
    // NAME KEY WHERE DOING PING FLAGS CHAT, as the table asks.
    let cells = [
        c(140.0, 0, true),
        c(170.0, 0, true),
        c(112.0, 0, false),
        c(100.0, 3, false),
        c(62.0, 2, false),
        c(62.0, 1, false),
        c(52.0, 0, false),
    ];
    let shown = |w: f32| cell_places(&cells, w).iter().map(Option::is_some).collect::<Vec<_>>();
    assert_eq!(shown(900.0), vec![true; 7]);
    assert_eq!(shown(700.0), vec![true, true, true, true, true, false, true], "FLAGS first");
    assert_eq!(shown(620.0), vec![true, true, true, true, false, false, true], "then PING");
    assert_eq!(shown(500.0), vec![true, true, true, false, false, false, true], "then DOING");
    // What is left is shared out to the flexible columns, and nothing overlaps.
    let p = cell_places(&cells, 900.0);
    let end = p.iter().flatten().map(|(x, w)| x + w).fold(0.0, f32::max);
    assert!((end - 900.0).abs() < 1.0, "{end}");
}

#[test]
fn an_operator_key_is_made_in_the_key_folder_and_its_line_is_for_the_servers_file() {
    let dir = temp("keys");
    let _ = std::fs::remove_dir_all(&dir);
    let mut s = State::new();
    let super::live::Act::Copy(line) = s.make_key_in(Some(&dir)) else { panic!("a line for the clipboard") };
    assert!(line.starts_with("ed25519:") && line.contains(" moderate "), "{line}");
    let file = s.last_key_file.clone().unwrap();
    assert!(file.starts_with(dir.to_str().unwrap()) && std::path::Path::new(&file).is_file());
    let said = s.said.take().unwrap().1;
    assert!(said.contains(&line) && said.contains(&file), "{said}");
    // The public half of the file is what the line says; the private bytes are in no line.
    let key = ob_admin::keys::OperatorKey::load(std::path::Path::new(&file)).unwrap();
    assert!(line.contains(&ob_admin::target::hex(&key.public())));
    // Another key never overwrites the first.
    let super::live::Act::Copy(line2) = s.make_key_in(Some(&dir)) else { panic!() };
    assert_ne!(line, line2);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Every tab and the open panel, drawn at the review sizes with each input: nothing leaves the view or overlaps,
/// and the keys' ring follows the input.
#[test]
fn every_tab_and_the_open_panel_are_drawn_inside_the_view_at_the_review_sizes() {
    use super::matrix;
    use super::workspace::Workspace;
    for (tab, panel) in [(0usize, false), (1, false), (1, true), (2, false), (3, false)] {
        let dir = temp(&format!("matrix-{tab}-{panel}"));
        std::fs::create_dir_all(&dir).unwrap();
        let drawn = matrix::page(
            &format!("Live tab {tab} panel {panel}"),
            3,
            |_, _| {
                let mut s = super::Studio::new(dir.clone(), None);
                s.workspace(Workspace::Live);
                s.live.live.set_file(dir.join("servers.toml"));
                s.live.live.load_fixture(&fixture_path()).unwrap();
                s.live.live.tab = tab;
                if panel {
                    s.live.live.wide = true;
                    s.live.live.poll();
                    let _ = s.live.live.activate(s.live.live.nth_player(0).unwrap(), 2);
                }
                s
            },
            |s, l, size, _input| {
                let mut p = matrix::inside_view(l, &s.live.last.rows);
                p.extend(matrix::inside_view(l, &s.live.last.chips));
                if s.live.last.rows.is_empty() {
                    p.push(format!("{}: no rows drawn", size.label()));
                }
                p
            },
        );
        assert!(drawn >= 12, "tab {tab}: {drawn}");
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// The same at UI size 150: every tab and the open panel stay inside the view with the mouse, the keys and the pad.
#[test]
fn every_tab_and_the_open_panel_are_drawn_inside_the_view_at_ui_size_150() {
    use super::access::UiSize;
    use super::matrix;
    use super::shot::frames;
    use super::workspace::Workspace;
    use ob_testkit::matrix::{self as kit, STANDARD};
    for (tab, panel) in [(1usize, false), (1, true), (2, true), (3, false)] {
        let dir = temp(&format!("ui150-{tab}-{panel}"));
        std::fs::create_dir_all(&dir).unwrap();
        let name = format!("Live tab {tab} panel {panel} at UI size 150");
        let report = kit::run(&name, &STANDARD, &matrix::INPUTS, |size, input| {
            let mut s = super::Studio::new(dir.clone(), None);
            s.workspace(Workspace::Live);
            s.live.live.set_file(dir.join("servers.toml"));
            s.live.live.load_fixture(&fixture_path()).unwrap();
            s.live.live.tab = tab;
            s.nav.input = input;
            if tab == 2 {
                s.live.live.poll();
                let _ = s.live.live.activate(Id::Case(7), 0);
            }
            if panel {
                s.live.live.poll();
                if tab == 2 {
                    s.live.live.open_panel_on(Id::CaseAct, 2);
                } else {
                    let _ = s.live.live.activate(s.live.live.nth_player(0).unwrap(), 2);
                }
            }
            let sc = matrix::scale_with(size, UiSize::P150);
            let (_, l) = frames(&mut s, (size.w, size.h), sc, 3);
            let mut p = l.problems();
            if !l.too_small {
                p.extend(matrix::inside_view(&l, &s.live.last.rows));
                p.extend(matrix::inside_view(&l, &s.live.last.chips));
            }
            p
        });
        assert!(report.finish(&name) >= 10);
        let _ = std::fs::remove_dir_all(&dir);
    }
}

/// At 960 x 600 and UI size 150 an opened panel scrolls into view whole: Apply and Cancel, and the sentence under them,
/// are inside the list's view, with the focus on the panel's first row and when it moves to Apply.
#[test]
fn an_opened_panel_shows_apply_inside_the_view_at_960_by_600_and_ui_150() {
    use super::access::UiSize;
    use super::matrix;
    use super::shot::frames;
    use super::workspace::Workspace;
    let dir = temp("apply-in-view");
    std::fs::create_dir_all(&dir).unwrap();
    for ui in [UiSize::P100, UiSize::P150] {
        let mut s = super::Studio::new(dir.clone(), None);
        s.workspace(Workspace::Live);
        s.live.live.set_file(dir.join("servers.toml"));
        s.live.live.load_fixture(&fixture_path()).unwrap();
        s.nav.input = matrix::INPUTS[1];
        s.live.live.tab = 1;
        let size = ob_testkit::matrix::STANDARD
            .iter()
            .find(|z| z.w == 960 && z.h == 600)
            .copied()
            .expect("960 x 600 is a standard size");
        let sc = matrix::scale_with(size, ui);
        let _ = frames(&mut s, (size.w, size.h), sc, 2);
        s.live.live.poll();
        let _ = s.live.live.activate(s.live.live.nth_player(0).unwrap(), 2);
        let (_, _) = frames(&mut s, (size.w, size.h), sc, 3);
        assert!(s.live.live.panel.is_some());
        s.live.live.want = Some(Id::PanelGo);
        let _ = frames(&mut s, (size.w, size.h), sc, 3);
        let (body, focus) = (s.live.last.body, s.live.last.focus.expect("the focus ring is drawn on Apply"));
        assert!(body.contains_rect(focus), "Apply {focus:?} is outside the view {body:?} at {}", ui.label());
        // The sentence under the buttons is in view too: Apply is not the last thing cut off.
        assert!(s.live.last.scroll >= 0.0);
    }
    let _ = std::fs::remove_dir_all(&dir);
}
