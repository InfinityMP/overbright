//! What the Live page says and allows while its link is not up, and the words around its actions: nothing is claimed
//! before the first answer, old data is known as old, and nothing can be sent then.

use std::time::{Duration, Instant};

use ob_admin::live::{Heard, Link, SILENT};
use ob_look::lamp::Mark;

use super::lists::Item;
use super::live::{Act, Id, State, Tab};
use super::live_tests::fixture_path;
use super::words;

fn fixture() -> State {
    let mut s = State::new();
    s.set_file(std::env::temp_dir().join(format!("ob-live-link-{}.toml", std::process::id())));
    s.load_fixture(&fixture_path()).unwrap();
    s
}

fn text(s: &State) -> String {
    s.items()
        .iter()
        .filter_map(|i| match i {
            Item::Text { text, .. } | Item::Head(text) => Some(text.clone() + "\n"),
            _ => None,
        })
        .collect()
}

fn players(s: &mut State) {
    s.tab = Tab::ALL.iter().position(|t| *t == Tab::Players).unwrap();
}

/// Heard `ago` back, at a known time of day.
fn heard(ago: Duration) -> Option<Heard> {
    Some(Heard { at: Instant::now().checked_sub(ago).unwrap(), unix_ms: 1_766_239_391_000 })
}

#[test]
fn before_the_first_answer_the_page_claims_nothing_about_the_server() {
    let mut s = fixture();
    let snap = s.snap.as_mut().unwrap();
    (snap.health, snap.heard) = (None, None);
    snap.players.clear();
    snap.sessions.clear();
    snap.link = Link::Reconnecting { why: "there is none at /run/x.".into(), attempt: 2 };
    for tab in 0..Tab::ALL.len() {
        s.tab = tab;
        let t = text(&s);
        assert!(t.contains("The server was not reached: there is none at /run/x. Trying again (attempt 2)."), "{t}");
        for claim in ["Nobody", "link is down", "What you see"] {
            assert!(!t.contains(claim), "{claim}: {t}");
        }
        assert_eq!(s.lines(), vec![Id::Header, Id::Tab]);
    }
    s.snap.as_mut().unwrap().link = Link::Connecting;
    assert!(text(&s).contains(words::LIVE_WAITING));
}

#[test]
fn with_the_link_down_the_data_is_old_and_nothing_can_be_sent() {
    let mut s = fixture();
    players(&mut s);
    let row = s.nth_player(0).unwrap();
    assert!(!s.chip_off(row, 0));
    let _ = s.activate(row, 0);
    let _ = s.activate(Id::PanelWhy, 0);
    assert!(!s.chip_off(Id::PanelGo, 0));
    assert_eq!(s.old_from(), None);
    let snap = s.snap.as_mut().unwrap();
    snap.link = Link::Reconnecting { why: "The server closed the session.".into(), attempt: 1 };
    snap.heard = heard(Duration::from_secs(3));
    let t = text(&s);
    assert!(t.contains("The link is down:") && t.contains("What you see is from 14:03:11 UTC."), "{t}");
    assert!(t.contains(words::LIVE_OLD_NO_ACTIONS), "the open panel says it too: {t}");
    assert!(s.old_from().is_some());
    assert!(s.chip_off(Id::PanelGo, 0) && s.chip_off(row, 0) && s.chip_off(row, 1) && s.chip_off(row, 2));
    assert!(!s.chip_off(row, 3), "Case only looks");
    assert!(!s.chip_off(Id::PanelGo, 1), "Cancel stays");
    assert_eq!(s.undo_status(), None);
    let Act::Note(Some((mark, why))) = s.activate(Id::PanelGo, 0) else { panic!("Apply said nothing") };
    assert_eq!((mark, why.as_str()), (Mark::Warn, words::LIVE_OLD_NO_ACTIONS));
    let _ = s.activate(Id::PanelGo, 1);
    let _ = s.activate(row, 2);
    assert!(s.panel.is_none(), "no new panel either");
    s.open_panel_on(row, 2);
    assert!(s.panel.is_none());
}

#[test]
fn a_silent_server_is_not_shown_as_live() {
    let mut s = fixture();
    let snap = s.snap.as_mut().unwrap();
    (snap.link, snap.heard) = (Link::Connected, heard(Duration::from_secs(1)));
    assert_eq!(s.old_from(), None);
    assert!(!text(&s).contains("not answered"));
    s.snap.as_mut().unwrap().heard = heard(SILENT + Duration::from_secs(2));
    let t = text(&s);
    assert!(t.contains("The server has not answered for 8 s. What you see is from 14:03:11 UTC."), "{t}");
    assert!(matches!(&s.items()[0], Item::Bar { mark: Mark::Warn, .. }), "the lamp is not lime");
    players(&mut s);
    assert!(s.chip_off(s.nth_player(0).unwrap(), 0));
}

#[test]
fn a_lockout_counts_down_and_a_stop_says_what_to_do() {
    let mut s = fixture();
    let until_ms = s.now_ms() + 598_000;
    let snap = s.snap.as_mut().unwrap();
    snap.link = Link::Waiting { why: "Locked out.".into(), until_ms };
    let t = text(&s);
    assert!(t.contains("in 9:58."), "{t}");
    s.snap.as_mut().unwrap().link = Link::Stopped { why: "The key was refused.".into() };
    assert!(text(&s).contains("Stopped: The key was refused. Connect in Servers tries again."));
}

#[test]
fn a_kick_says_whom_it_keeps_out() {
    let mut s = fixture();
    players(&mut s);
    let by_name = |s: &State, name: &str| {
        let at = s.snapshot().unwrap().players.iter().position(|p| p.name == name).unwrap();
        s.nth_player(at).unwrap()
    };
    for (name, want) in [("Moth", "keeps their key out for 10 minutes"), ("Racer2000", "they can join again at once")] {
        let _ = s.activate(by_name(&s, name), 0);
        let _ = s.activate(Id::PanelWhy, 0);
        assert!(text(&s).contains(want), "{name}: {}", text(&s));
        let _ = s.activate(Id::PanelGo, 1);
    }
    let _ = s.activate(by_name(&s, "Moth"), 1);
    let _ = s.activate(Id::PanelWhy, 0);
    assert!(!text(&s).contains("10 minutes. Takes"), "a mute says nothing of a kick");
}

#[test]
fn the_key_note_gives_the_line_a_line_of_its_own() {
    let dir = std::env::temp_dir().join(format!("ob-live-key-{}", std::process::id()));
    let mut s = State::new();
    let Act::Copy(line) = s.make_key_in(Some(&dir)) else { panic!("no line") };
    let note = s.said.take().unwrap().1;
    let lines: Vec<&str> = note.lines().collect();
    assert_eq!(lines.len(), 4, "{note}");
    assert!(lines[0].contains(".key") && lines[1].contains("clipboard") && lines[3].contains("pin"), "{note}");
    assert_eq!(lines[2], line);
    let _ = std::fs::remove_dir_all(&dir);
}

/// A busy disk on the server: the answer to an action takes long, and the page says what it waits for.
#[test]
fn a_slow_answer_says_what_the_page_waits_for() {
    let mut s = fixture();
    let (tx, rx) = std::sync::mpsc::channel();
    let since = Instant::now().checked_sub(Duration::from_secs(12)).unwrap();
    let (result, who) = ("Banned".to_string(), "Racer".to_string());
    s.pending.push(super::live::Pending::Act { rx, result, who, case: None, undoable: true, since });
    s.poll();
    let (mark, said) = s.said.take().expect("a note");
    assert_eq!(mark, Mark::Busy);
    assert!(said.contains("audit log on disk (12 s)"), "{said}");
    s.poll();
    assert!(s.said.is_none(), "said once a second");
    // No answer at all: the action may have been done.
    tx.send(Err(ob_admin::Error::Timeout)).unwrap();
    s.poll();
    let (mark, said) = s.said.take().expect("a note");
    assert_eq!(mark, Mark::Error);
    assert!(said.contains("may still take effect") && said.contains("audit log"), "{said}");
}
