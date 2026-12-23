//! The Live page's focus while the server's lists change under it: a row and an open panel are a player's, not a
//! place's. Players join and leave above and below the focused one, with the keys and with the mouse.

use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use ob_net_proto::admin::PlayerRow;

use super::Studio;
use super::lists::{Item, Line};
use super::live::{Id, PlayerId, State, Tab};
use super::live_panel::Kind;
use super::live_tests::fixture_path;
use super::shot::raw_input;
use super::workspace::Workspace;

const SIZE: (u32, u32) = (1280, 800);

/// The window on the recorded lobby's Players tab, with a clock of its own.
struct Page {
    s: Studio,
    now: f64,
    dir: std::path::PathBuf,
}

impl Page {
    fn new(name: &str) -> Page {
        let dir = std::env::temp_dir().join(format!("ob-live-focus-{name}-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let mut s = Studio::new(dir.clone(), None);
        s.workspace(Workspace::Live);
        s.live.live.set_file(dir.join("servers.toml"));
        s.live.live.load_fixture(&fixture_path()).unwrap();
        s.live.live.tab = Tab::ALL.iter().position(|t| *t == Tab::Players).unwrap();
        s.nav.area = super::nav::Area::View;
        let mut p = Page { s, now: 1.0, dir };
        p.frame(vec![]);
        p.wait(1.0);
        p
    }

    fn frame(&mut self, events: Vec<Event>) {
        let mut raw = raw_input(SIZE, 1.0, 0, events);
        self.now += 1.0 / 60.0;
        raw.time = Some(self.now);
        self.s.frame(raw);
    }

    fn wait(&mut self, secs: f64) {
        self.now += secs;
        self.frame(vec![]);
        self.frame(vec![]);
    }

    fn key(&mut self, key: Key) {
        let modifiers = Modifiers::default();
        self.frame(vec![Event::Key { key, physical_key: None, pressed: true, repeat: false, modifiers }]);
        self.frame(vec![]);
    }

    fn point(&mut self, at: Pos2) {
        self.frame(vec![Event::PointerMoved(at)]);
        self.frame(vec![]);
    }

    /// Press and release where the pointer is.
    fn click(&mut self, pos: Pos2) {
        for pressed in [true, false] {
            let (button, modifiers) = (PointerButton::Primary, Modifiers::default());
            self.frame(vec![Event::PointerButton { pos, button, pressed, modifiers }]);
        }
        self.frame(vec![]);
    }

    fn live(&mut self) -> &mut State {
        &mut self.s.live.live
    }

    fn row(&self, name: &str) -> PlayerRow {
        let s = self.s.live.live.snapshot().unwrap();
        s.players.iter().find(|p| p.name == name).expect(name).clone()
    }

    fn id(&self, name: &str) -> Id {
        Id::Player(PlayerId::of(&self.row(name)))
    }

    fn focus_on(&mut self, name: &str) {
        let id = self.id(name);
        self.live().want = Some(id);
        self.frame(vec![]);
        self.frame(vec![]);
        assert_eq!(self.at(), Some(id));
    }

    fn at(&self) -> Option<Id> {
        match self.s.live.line() {
            Some(Line::Live(id)) => Some(id),
            _ => None,
        }
    }

    /// The server's next list: `f` changes the players.
    fn server(&mut self, f: impl FnOnce(&mut Vec<PlayerRow>)) {
        let live = self.live();
        f(&mut live.snap.as_mut().unwrap().players);
        live.place_panel();
        self.frame(vec![]);
    }

    fn leave(&mut self, name: &str) {
        self.server(|p| p.retain(|r| r.name != name));
    }

    fn join(&mut self, at: usize, name: &str, conn: u64) {
        let mut r = self.row("Lena");
        (r.name, r.conn, r.key, r.fp) = (name.into(), conn, Some([conn as u8; 32]), Some("aaaa-bbbb-cccc-dddd".into()));
        self.server(|p| p.insert(at, r));
    }

    /// `n` more players at the end of the list.
    fn crowd(&mut self, n: u64) {
        self.server(|v| {
            for n in 0..n {
                let mut r = v[1].clone();
                (r.name, r.conn, r.key) = (format!("Extra{n:02}"), 200 + n, Some([n as u8 + 100; 32]));
                v.push(r);
            }
        });
    }

    /// The mouse wheel over the list, and the time it takes to run out.
    fn wheel(&mut self, y: f32) {
        self.point(self.s.live.last.body.center());
        let (unit, modifiers) = (egui::MouseWheelUnit::Point, Modifiers::default());
        self.frame(vec![Event::MouseWheel {
            unit,
            delta: egui::vec2(0.0, y),
            modifiers,
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
        }]);
        for _ in 0..60 {
            self.frame(vec![]);
        }
    }

    fn hit(&self, line: Id, chip: Option<usize>) -> Option<Pos2> {
        let hits = &self.s.live.last.hits;
        hits.iter().find(|(_, l, k)| *l == Line::Live(line) && *k == chip).map(|(r, _, _)| r.center())
    }

    fn text(&self) -> String {
        let items = self.s.live.live.items();
        items
            .iter()
            .filter_map(|i| match i {
                Item::Text { text, .. } => Some(text.clone() + "\n"),
                _ => None,
            })
            .collect()
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

#[test]
fn the_keys_stay_on_their_player_while_others_come_and_go() {
    let mut p = Page::new("keys");
    p.focus_on("Moth");
    p.key(Key::ArrowRight);
    p.key(Key::ArrowRight);
    let moth = p.id("Moth");
    for step in 0..4 {
        match step {
            0 => p.leave("Racer"),
            1 => p.leave("xX_Gr1ef"),
            2 => p.join(0, "Above", 101),
            _ => p.join(5, "Below", 102),
        }
        assert_eq!((p.at(), p.s.live.choice), (Some(moth), 2), "step {step}");
    }
    p.key(Key::Enter);
    let panel = p.live().panel.clone().expect("Enter opens the panel");
    assert_eq!((panel.kind, panel.who.name.as_str()), (Kind::Ban, "Moth"));
}

#[test]
fn when_the_focused_player_leaves_enter_reaches_nobody() {
    for name in ["Racer", "Moth", "Racer2000", "xX_Gr1ef"] {
        let mut p = Page::new("gone");
        p.focus_on(name);
        p.leave(name);
        assert_eq!(p.at(), Some(Id::Tab), "{name}: the focus is on the tabs, not on a neighbour");
        assert_eq!(p.s.live.note.as_ref().unwrap().1, format!("{name} has left the server."));
        for _ in 0..3 {
            p.key(Key::Enter);
        }
        assert!(p.live().panel.is_none(), "{name}: nobody took the player's place");
    }
}

#[test]
fn a_restarted_server_gives_a_players_number_to_somebody_else() {
    let mut p = Page::new("number");
    p.focus_on("Lena");
    p.server(|v| {
        let r = v.iter_mut().find(|r| r.name == "Lena").unwrap();
        (r.name, r.since_ms, r.key) = ("Stranger".into(), r.since_ms + 5_000, Some([99; 32]));
    });
    assert_eq!(p.at(), Some(Id::Tab));
}

#[test]
fn an_open_panel_stays_with_its_player_and_says_when_they_leave() {
    // A ban counts for the key: it says the player left and may still be applied. A kick has nobody left to reach, and
    // so has a mute of a player without a key.
    for (name, chip, still) in [("Moth", 2, true), ("Moth", 0, false), ("Racer2000", 1, false)] {
        let mut p = Page::new("panel");
        p.focus_on(name);
        let id = p.id(name);
        let _ = p.live().activate(id, chip);
        p.frame(vec![]);
        p.frame(vec![]);
        p.key(Key::ArrowDown);
        assert_eq!(p.at(), Some(Id::PanelReason));
        p.leave("Racer");
        p.join(0, "Above", 101);
        p.leave("Lena");
        p.leave("xX_Gr1ef");
        assert_eq!(p.at(), Some(Id::PanelReason), "{name}: the focus stays inside the panel");
        assert_eq!(p.live().panel.as_ref().unwrap().who.name, name);
        assert!(!p.text().contains("has left"));
        let place = p.live().lines().iter().position(|l| *l == Id::PanelWhy);
        p.leave(name);
        assert_eq!(p.at(), Some(Id::PanelReason));
        assert!(p.text().contains(&format!("{name} has left the server.")), "{}", p.text());
        assert_eq!(p.live().lines().iter().position(|l| *l == Id::PanelWhy), place.map(|i| i - 1), "in its place");
        let _ = p.live().activate(Id::PanelWhy, 0);
        assert_eq!(p.live().chip_off(Id::PanelGo, 0), !still, "{name}");
        // Cancel leaves the focus on no other player.
        p.live().want = Some(Id::PanelGo);
        p.frame(vec![]);
        p.key(Key::ArrowRight);
        p.key(Key::Enter);
        assert!(p.live().panel.is_none());
        assert_eq!(p.at(), Some(Id::Tab), "{name}");
    }
}

#[test]
fn the_mouse_reaches_the_player_it_aims_at() {
    let mut p = Page::new("mouse");
    p.focus_on("Moth");
    let moth = p.id("Moth");
    let ban = p.hit(moth, Some(2)).expect("the Ban chip is drawn");
    p.point(ban);
    p.wait(1.0);
    // Everybody above leaves with the pointer at rest: the click that was on its way reaches nobody.
    p.server(|v| v.retain(|r| r.name != "Racer" && r.name != "Lena"));
    p.click(ban);
    assert!(p.live().panel.is_none(), "{:?}", p.live().panel);
    assert_eq!(p.at(), Some(moth), "and moves no focus");
    // Aimed again, it is Moth's own.
    p.wait(0.5);
    let ban = p.hit(moth, Some(2)).unwrap();
    p.point(ban);
    p.click(ban);
    let panel = p.live().panel.clone().expect("the panel opens");
    assert_eq!((panel.kind, panel.who.name.as_str()), (Kind::Ban, "Moth"));
}

#[test]
fn a_scrolled_list_keeps_the_focused_player_in_place() {
    let mut p = Page::new("scrolled");
    p.crowd(40);
    p.focus_on("Extra25");
    let id = p.id("Extra25");
    let at = p.hit(id, None).unwrap();
    for (name, conn) in [("Racer", 0), ("Extra03", 0), ("New", 300)] {
        if conn == 0 {
            p.leave(name)
        } else {
            p.join(0, name, conn)
        }
        let now = p.hit(id, None).unwrap();
        assert!((now - at).length() < 1.0, "{name}: {at:?} became {now:?}");
    }
    p.point(pos2(1.0, 1.0));
    p.leave("Extra39");
    assert!((p.hit(id, None).unwrap() - at).length() < 1.0);
}

#[test]
fn the_page_answers_where_it_is_seen() {
    let mut p = Page::new("strip");
    // The list fits: the note is its last line, as ever.
    p.s.live.note = Some((ob_look::lamp::Mark::Ok, "Banned".into()));
    p.server(|v| v.truncate(2));
    assert!(p.s.live.last.note.is_none());
    p.crowd(40);
    let (body, note) = (p.s.live.last.body, p.s.live.last.note.expect("a strip of its own"));
    assert!(note.top() >= body.bottom() && note.height() >= 20.0, "{note:?} {body:?}");
    p.focus_on("Extra39");
    assert_eq!(p.s.live.last.note, Some(note), "wherever the page is");
    // Rows end above it.
    assert!(p.s.live.last.rows.iter().all(|r| r.bottom() <= note.top()));
    p.s.live.note = None;
    p.frame(vec![]);
    assert!(p.s.live.last.body.height() > body.height());
}

#[test]
fn the_wheel_looks_past_the_focused_row_and_a_key_comes_back() {
    let mut p = Page::new("wheel");
    p.crowd(40);
    p.focus_on("Moth");
    let moth = p.id("Moth");
    let at = p.hit(moth, None).unwrap();
    p.wheel(-900.0);
    assert!(p.hit(moth, None).is_none(), "Moth is above the view");
    p.server(|_| ());
    p.wait(3.0);
    assert!(p.hit(moth, None).is_none(), "and stays there");
    p.key(Key::ArrowRight);
    assert_eq!(p.at(), Some(moth));
    assert!(p.hit(moth, None).is_some(), "a key on the row shows it again: {at:?}");
    // The same with an open panel.
    p.key(Key::Enter);
    assert!(p.live().panel.is_some());
    p.wheel(-900.0);
    assert!(p.hit(Id::PanelGo, Some(0)).is_none());
}
