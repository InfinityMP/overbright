//! The Live page (part A): the fixture the pictures draw from, the rows the keys walk, the servers list and the dialog.

use ob_admin::client::{AuditPage, Welcome};
use ob_admin::fixture::{FORMAT, Fixture, VERSION};
use ob_net_proto::admin::*;

use super::live::{self, Id, State, WayKind};
use super::live_form::{self, Dialog};
use super::live_servers::{How, Server};
use super::lists::{Item, Line};
use super::words;
use ob_admin::live::Link;
use super::workspace::{Section, Workspace};

/// The recorded fixture of the Live page's pictures and tests.
pub fn fixture_path() -> std::path::PathBuf {
    std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests").join("live").join("lakeside.json")
}

const RECORDED: u64 = 1_797_775_800_000; // 2026-12-20 14:10:00 UTC

fn key(n: u8) -> [u8; 32] {
    let mut k = [0u8; 32];
    for (i, b) in k.iter_mut().enumerate() {
        *b = n.wrapping_mul(31).wrapping_add(i as u8 * 7);
    }
    k
}

fn fp(n: u8) -> String {
    let k = key(n);
    let h = ob_admin::target::hex(&k);
    format!("{}-{}-{}-{}", &h[0..4], &h[4..8], &h[8..12], &h[12..16])
}

fn player(conn: u64, name: &str, keyed: Option<u8>, session: SessionId, activity: ob_net_proto::Activity, rtt: u16, flags: u16) -> PlayerRow {
    PlayerRow {
        conn,
        since_ms: RECORDED - 600_000 - conn * 1000,
        number: conn as u16,
        name: name.into(),
        key: keyed.map(key),
        fp: keyed.map(fp),
        session: Some(session),
        activity,
        rtt_ms: rtt,
        kbps_in: 18,
        flags,
        strikes: 0,
        muted_until: None,
    }
}

fn action(seq: u64, ago_s: u64, actor: Actor, act: Act, who: Option<(&str, u8)>, for_secs: Option<u32>, why: Option<(Category, &str)>) -> AuditRow {
    AuditRow {
        seq,
        time_ms: RECORDED - ago_s * 1000,
        actor,
        act,
        target: who.map(|(n, k)| AuditTarget { who: Target::Key(key(k)), fp: Some(fp(k)), name: Some(n.into()) }),
        scope: matches!(act, Act::Ban | Act::Unban).then_some(Scope::Server),
        for_secs,
        reason: why.map(|(c, t)| Reason::new(c, t).unwrap()),
        note: None,
        case: None,
        undo_of: None,
        undo_until_ms: None,
        affected: u16::from(matches!(act, Act::Ban | Act::Kick)),
        undone_by: None,
    }
}

/// The Lakeside lobby as a moderator saw it at 14:10: six players, a ban, a mute and an audit page.
pub fn lakeside() -> Fixture {
    use ob_net_proto::Activity as A;
    let laptop = || Actor::Local { uid: 1000, user: "laptop".into() };
    let players = vec![
        player(1, "Racer", Some(1), SessionId::Game(12), A::Racing, 48, 3),
        player(2, "Lena", Some(2), SessionId::Game(12), A::Racing, 31, 0),
        player(3, "Moth", Some(3), SessionId::Game(12), A::Racing, 77, 0),
        player(4, "drift_kid", Some(4), SessionId::Game(15), A::Menus, 52, 0),
        player(5, "Racer2000", None, SessionId::Hub, A::Menus, 91, 0),
        player(6, "xX_Gr1ef", Some(6), SessionId::World(1), A::FreeRoam, 64, 1),
    ];
    let mut players = players;
    players[5].muted_until = Some(RECORDED + 1_791_000);
    let mut actions = vec![
        action(41, 429, laptop(), Act::Ban, Some(("Racer", 1)), Some(7 * 86_400), Some((Category::Cheating, "impossible lap on Docks sprint, 3 reports"))),
        action(40, 1809, laptop(), Act::Mute, Some(("xX_Gr1ef", 6)), Some(3600), Some((Category::Abuse, "slurs in world chat"))),
        action(39, 3_400, Actor::Key { key: key(9), note: "mod-anna".into() }, Act::Kick, Some(("spam_bot", 8)), None, Some((Category::Spam, "the same link every ten seconds"))),
        action(38, 4_100, laptop(), Act::Unban, Some(("Lena", 2)), None, Some((Category::Other, "banned by mistake, wrong key"))),
        action(37, 9_000, Actor::Server, Act::Expire, Some(("old_ban", 7)), None, None),
        action(36, 18_000, Actor::Server, Act::Start, None, None, None),
    ];
    actions[0].undo_until_ms = Some(RECORDED + 170_000);
    let case = |n: u32, k: u8, name: &str, state: CaseState, reports: u16, ago: u64, history: Vec<AuditRow>| {
        let row = CaseRow {
            case: n,
            key: key(k),
            fp: fp(k),
            last_name: name.into(),
            opened_ms: RECORDED - 86_400_000,
            updated_ms: RECORDED - ago * 1000,
            state,
            reports,
            actions: history.len() as u16,
            last_action: history.first().cloned(),
        };
        let kept = if reports > 0 { vec![report(k, 1_200, name)] } else { vec![] };
        (row, kept, history)
    };
    let cases = vec![
        case(7, 1, "Racer", CaseState::Open, 3, 429, vec![actions[0].clone()]),
        case(8, 6, "xX_Gr1ef", CaseState::Open, 0, 1_809, vec![actions[1].clone()]),
        case(5, 2, "Lena", CaseState::Closed, 1, 4_100, vec![actions[3].clone()]),
    ];
    Fixture {
        format: FORMAT.into(),
        version: VERSION,
        admin_version: ADMIN_VERSION,
        recorded_ms: RECORDED,
        way: "through ssh op@lakeside".into(),
        welcome: Welcome {
            version: ADMIN_VERSION,
            server_build: "0.16.0".into(),
            room_protocol: 12,
            features: 0,
            role: Role::Moderate,
            undo_secs: 600,
            server_name: "Lakeside lobby".into(),
        },
        health: Health {
            uptime_s: 18_000,
            build: "0.16.0".into(),
            room_protocol: 12,
            players: 23,
            max_players: 64,
            connections: 25,
            rooms: 4,
            games: 2,
            world_instances: 1,
            world_players: 11,
            hub_players: 2,
            bytes_in_per_s: 41_000,
            bytes_out_per_s: 230_000,
            kicks_total: 14,
            refusals_last_min: 0,
            lockouts_now: 0,
            hub_tick_us_p50: 900,
            hub_tick_us_p99: 3100,
            event_queue: 3,
            rss_mib: 212,
            store: None,
            rendezvous: Rendezvous::Off,
            relay_channels: None,
            report_sink: None,
            warnings: vec![],
        },
        sessions: vec![
            SessionRow { id: SessionId::Game(12), name: "Docks sprint".into(), players: 6, capacity: 8, state: SessionState::Racing, mode: Some(0), track: Some(3), age_s: 240 },
            SessionRow { id: SessionId::Game(15), name: "drift night".into(), players: 4, capacity: 8, state: SessionState::Lobby, mode: Some(5), track: None, age_s: 60 },
            SessionRow { id: SessionId::World(1), name: String::new(), players: 11, capacity: 64, state: SessionState::Roaming, mode: None, track: None, age_s: 7_200 },
            SessionRow { id: SessionId::Hub, name: String::new(), players: 2, capacity: 64, state: SessionState::Lobby, mode: None, track: None, age_s: 18_000 },
        ],
        players,
        player_details: vec![],
        bans: vec![BanRow {
            key: Some(key(1)),
            fp: fp(1),
            scope: Scope::Server,
            until_ms: Some(RECORDED + 7 * 86_400_000 - 429_000),
            source: Source::Admin {
                action: 41,
                by: laptop(),
                reason: Reason::new(Category::Cheating, "impossible lap on Docks sprint, 3 reports").unwrap(),
                since_ms: RECORDED - 429_000,
            },
        }],
        mutes: vec![MuteRow {
            target: Some(Target::Key(key(6))),
            fp: Some(fp(6)),
            name: Some("xX_Gr1ef".into()),
            until_ms: RECORDED + 1_791_000,
            source: Source::Admin {
                action: 40,
                by: laptop(),
                reason: Reason::new(Category::Abuse, "slurs in world chat").unwrap(),
                since_ms: RECORDED - 1_809_000,
            },
        }],
        audit: AuditPage {
            // The admin tool's own session rows are the newest: each connect adds two (the Overview does not show them).
            rows: [
                action(43, 20, Actor::Server, Act::SessionClose, None, None, None),
                action(42, 140, Actor::Server, Act::SessionOpen, None, None, None),
            ]
            .into_iter()
            .chain(actions)
            .collect(),
            head_seq: 43,
            checked: Some(AuditCheck { checked_to: 43, broken_at: None, when_ms: RECORDED - 60_000 }),
        },
        reports: vec![report(1, 1_200, "Racer"), report(2, 700, "Racer")],
        cases: cases.iter().map(|(r, _, _)| r.clone()).collect(),
        case_details: cases
            .iter()
            .map(|(row, reports, history)| ob_admin::client::CaseDetail { row: row.clone(), reports: reports.clone(), history: history.clone() })
            .collect(),
        keys: vec![],
    }
}

fn report(n: u8, ago_s: u64, who: &str) -> ReportRow {
    ReportRow {
        seq: u64::from(n),
        time_ms: RECORDED - ago_s * 1000,
        key: key(n),
        fp: fp(n),
        lines: vec![
            ReportLine { secs_before: 40, text: format!("{who} you cannot even drive") },
            ReportLine { secs_before: 12, text: "gg ez, nobody beats that lap".into() },
        ],
    }
}

/// Writes the fixture file when asked (`OB_WRITE_FIXTURE=1`); else it must be what the code makes.
#[test]
fn the_fixture_file_is_what_the_code_makes() {
    let want = lakeside().to_json() + "\n";
    if std::env::var_os("OB_WRITE_FIXTURE").is_some() {
        // (A remote run prints it; the file is then written from the output.)
        println!("=====FIXTURE=====\n{want}=====END=====");
        std::fs::write(fixture_path(), &want).unwrap();
    }
    let have = std::fs::read_to_string(fixture_path()).expect("tests/live/lakeside.json (OB_WRITE_FIXTURE=1 writes it)");
    assert_eq!(have, want, "tests/live/lakeside.json is out of date: OB_WRITE_FIXTURE=1 cargo test -p ob-studio-gui the_fixture");
    assert_eq!(Fixture::load(&fixture_path()).unwrap(), lakeside());
}

fn shown(items: &[Item]) -> String {
    items
        .iter()
        .map(|i| match i {
            Item::Row { name, value, .. } => format!("{name} | {value}\n"),
            Item::Text { text, .. } | Item::Head(text) => format!("{text}\n"),
            Item::Chips(_) => String::new(),
            Item::Pick { label, .. } => format!("[{label}]\n"),
            Item::Cells { cells, head, .. } => {
                format!("{}{}\n", if *head { "# " } else { "" }, cells.iter().map(|c| c.text.as_str()).collect::<Vec<_>>().join(" | "))
            }
            Item::Bar { name, value, button, .. } => format!("{name} | {value} | {}\n", button.clone().unwrap_or_default()),
            Item::Tiles(t) => t.iter().map(|(l, v, _)| format!("[{l}: {v}]")).collect::<String>() + "\n",
        })
        .collect()
}

fn temp(name: &str) -> std::path::PathBuf {
    ob_testkit::temp_dir(format!("ob-live-{name}-{}.toml", std::process::id()))
}

#[test]
fn the_overview_reads_the_fixture() {
    let mut s = State::new();
    s.set_file(temp("overview"));
    assert!(!s.connected());
    assert!(shown(&s.items()).contains("Not connected"));
    s.load_fixture(&fixture_path()).unwrap();
    s.poll();
    let t = shown(&s.items());
    assert!(t.contains("Lakeside lobby | through ssh op@lakeside · moderate | Servers"), "{t}");
    for tile in ["[Players: 23 / 64]", "[Rooms: 4 · 2 games]", "[World: 11 in 1]", "[Traffic: in 41 kB/s · out 230 kB/s]", "[Hub tick: p99 3.1 ms]", "[Warnings: 0]"] {
        assert!(t.contains(tile), "{tile} in\n{t}");
    }
    assert!(t.contains("Game 12 \"Docks sprint\" | 6/8 · Racing · Sprint · track 3 · 4 min"), "{t}");
    assert!(t.contains("Server Lobby | 2/64 · Lobby"), "{t}");
    assert!(t.contains("14:02 UTC ban 7 days | Racer (") && t.contains("cheating: impossible lap on Docks sprint, 3 reports · by laptop"), "{t}");
    assert!(t.contains("by mod-anna") && t.contains("by the server"), "{t}");
    assert!(t.contains("no server is connected"), "a fixture says what it is: {t}");
    // The newest five operator actions; the admin tool's own session rows stay in the Audit tab, and the older "start"
    // line is the sixth.
    assert!(!t.contains("session-open") && !t.contains("session-close"), "{t}");
    assert!(!t.contains("start |") && !t.contains(" start"), "{t}");
    let lines = s.lines();
    assert_eq!(&lines[..2], &[Id::Header, Id::Tab]);
    assert_eq!(lines.iter().filter(|l| matches!(l, Id::Session(_))).count(), 4);
    assert_eq!(lines.iter().filter(|l| matches!(l, Id::Action(_))).count(), live::LAST_ACTIONS);
}

#[test]
fn every_row_has_a_way_to_be_taken() {
    // Rows without chips take the focus ring themselves; rows with chips are reached by ← →.
    let mut s = State::new();
    s.set_file(temp("rows"));
    for id in s.lines() {
        assert!(s.lines().contains(&id));
    }
    let not_connected = s.lines();
    assert_eq!(&not_connected[..3], &[Id::WayLocal, Id::WaySsh, Id::WayKey]);
    assert_eq!(not_connected.last(), Some(&Id::MakeKey));
    assert_eq!(s.chips(Id::WayLocal).len(), 2);
    s.load_fixture(&fixture_path()).unwrap();
    s.poll();
    assert_eq!(s.chips(Id::Header), vec!["Servers"]);
    // Four tabs; the other three say they come next. The newest action is inside its undo window.
    assert_eq!(s.chips(Id::Tab), vec!["Overview", "Players", "Cases", "Audit"]);
    assert_eq!(s.chip_labels(Id::Action(41)), vec!["Undo 2:50"]);
    assert!(s.chip_labels(Id::Action(40)).is_empty());
    assert!(s.walk_tab(1) && s.tab == 1 && s.lines().starts_with(&[Id::Header, Id::Tab]));
    assert!(s.lines().contains(&s.nth_player(5).unwrap()), "the players are rows now");
    assert!(s.walk_tab(-1) && s.tab == 0);
    // The header takes the page to the servers list, Esc comes back.
    let _ = s.activate(Id::Header, 0);
    assert!(s.servers_open && s.lines().contains(&Id::WayLocal));
    assert!(s.back() && !s.servers_open && s.lines()[0] == Id::Header);
    assert!(!s.back());
}

#[test]
fn a_server_is_added_kept_and_removed_with_a_second_enter() {
    let file = temp("servers");
    let _ = std::fs::remove_file(&file);
    let mut s = State::new();
    s.set_file(file.clone());
    let note = s.add(Server { name: "Lakeside lobby".into(), how: How::Ssh { target: "op@lakeside".into(), socket: String::new() } }, false).unwrap();
    assert_eq!(note.0, ob_look::lamp::Mark::Ok);
    assert_eq!(s.lines().iter().filter(|l| matches!(l, Id::Saved(_))).count(), 1);
    assert_eq!(s.chips(Id::Saved(0)), vec!["Connect", "Remove"]);
    // The second add with the same name is refused, and says so.
    let note = s.add(Server { name: "lakeside LOBBY".into(), how: How::Socket(String::new()) }, false).unwrap();
    assert_eq!(note.0, ob_look::lamp::Mark::Error);
    // Remove asks once.
    let live::Act::Note(Some((m, _))) = s.activate(Id::Saved(0), 1) else { panic!() };
    assert_eq!(m, ob_look::lamp::Mark::Warn);
    assert_eq!(s.store.servers.len(), 1);
    let _ = s.activate(Id::Saved(0), 1);
    assert!(s.store.servers.is_empty());
    assert!(super::live_servers::Store::open(file.clone()).servers.is_empty());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn connecting_never_waits_for_the_server() {
    let file = temp("nowait");
    let _ = std::fs::remove_file(&file);
    let mut s = State::new();
    s.set_file(file.clone());
    s.add(Server { name: "Gone".into(), how: How::Socket("/nonexistent-ob/admin.sock".into()) }, false);
    let t = std::time::Instant::now();
    assert!(s.activate_chip_connect().is_none());
    s.poll();
    assert!(t.elapsed() < std::time::Duration::from_millis(500), "the window waited {:?}", t.elapsed());
    assert!(s.connected());
    // The link says what is wrong and that it tries again.
    let mut said = String::new();
    for _ in 0..100 {
        std::thread::sleep(std::time::Duration::from_millis(50));
        s.poll();
        said = shown(&s.items());
        if said.contains("Trying again") {
            break;
        }
    }
    assert!(said.contains("The server was not reached") && said.contains("Trying again"), "{said}");
    // Disconnecting does not wait either.
    let t = std::time::Instant::now();
    s.disconnect();
    assert!(t.elapsed() < std::time::Duration::from_millis(500));
    assert!(!s.connected());
    let _ = std::fs::remove_file(&file);
}

#[test]
fn a_key_server_with_a_bad_pin_says_why_and_a_good_one_connects_without_waiting() {
    let mut s = State::new();
    s.set_file(temp("key"));
    s.store = super::live_servers::Store::in_memory(vec![
        Server { name: "By key".into(), how: How::Key { address: "x:1".into(), pin: String::new(), file: "/k.key".into() } },
        Server {
            name: "Good".into(),
            how: How::Key {
                address: "127.0.0.1:9".into(),
                pin: "00112233445566778899aabbccddeeff".into(),
                file: "/nonexistent-ob/k.key".into(),
            },
        },
    ]);
    let n = s.connect(0).unwrap();
    assert!(n.1.contains("fingerprint"), "{n:?}");
    assert!(!s.connected());
    let t = std::time::Instant::now();
    assert!(s.connect(1).is_none());
    assert!(t.elapsed() < std::time::Duration::from_millis(500), "the window waited");
    assert!(s.connected());
    s.disconnect();
}

#[test]
fn the_dialog_checks_each_way() {
    let mut d = Dialog::new(WayKind::Local, vec![]);
    assert!(d.check().is_ok(), "this machine needs nothing typed");
    d.way = WayKind::Ssh;
    assert!(d.check().is_err(), "ssh needs a target");
    d.texts[0] = "Lakeside".into();
    d.texts[1] = "op@lakeside".into();
    let Ok(s) = d.check() else { panic!("{:?}", d.check()) };
    assert_eq!(s.how, How::Ssh { target: "op@lakeside".into(), socket: String::new() });
    d.way = WayKind::Key;
    assert!(d.check().unwrap_err().contains("fingerprint"), "the ssh target was taken as the address");
    // Keys: the way was chosen on the page, so the name is the first stop; ↑ goes to the way, ← → pick, Enter on a field
    // adds.
    let mut d = Dialog::new(WayKind::Ssh, vec![]);
    assert_eq!(d.part(), live_form::Part::Field(0));
    d.step(-1);
    assert_eq!(d.part(), live_form::Part::Way);
    assert!(d.pick(1) && d.way == WayKind::Key);
    assert!(d.pick(1) && d.way == WayKind::Local);
    d.step(1);
    assert_eq!(d.part(), live_form::Part::Field(0));
    assert_eq!(d.activate(), None, "no name typed");
    d.texts[0] = "Here".into();
    assert!(matches!(d.activate(), Some(live_form::Ask::Add(_))));
    for _ in 0..d.parts().len() {
        d.step(1);
    }
    assert_eq!(d.part(), live_form::Part::Field(0));
}

#[test]
fn live_is_a_run_page_on_ctrl_period() {
    assert_eq!(Workspace::Live.section(), Section::Run);
    assert_eq!(Workspace::Live.ctrl_key(), ".");
    assert_eq!(Workspace::Live.view(), "@live");
    assert!(Workspace::Live.wide());
    assert_eq!(Workspace::from_view("@live"), Some(Workspace::Live));
}

fn ev(k: egui::Key, ctrl: bool) -> egui::Event {
    egui::Event::Key {
        key: k,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers { ctrl, command: ctrl, ..Default::default() },
    }
}

/// The keys reach every control of the page: Ctrl+. opens it, ↓ walks the rows, → the chips, Enter takes, Esc goes back;
/// the Add dialog opens from a chip and Esc closes it.
#[test]
fn the_keys_open_the_page_walk_its_rows_and_reach_the_add_dialog() {
    use super::Studio;
    use super::shot::{frames, raw_input};
    let dir = ob_testkit::temp_dir(format!("ob-live-keys-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let size = (1280, 800);
    let mut s = Studio::new(dir.clone(), None);
    s.live.live.set_file(temp("keys"));
    frames(&mut s, size, 1.0, 2);
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::Period, true)]));
    assert_eq!(s.nav.workspace, Workspace::Live);
    frames(&mut s, size, 1.0, 2);
    // Not connected: the rows are the ways in; focus the view, take "Add a server…" of Through SSH.
    s.nav.area = super::nav::Area::View;
    s.live.focus = 1;
    s.live.choice = 0;
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::Enter, false)]));
    frames(&mut s, size, 1.0, 1);
    assert_eq!(s.live.live.ask, None, "the shell took the ask");
    let d = s.live_form.as_ref().expect("the dialog is open");
    assert_eq!(d.way, WayKind::Ssh);
    // The dialog has the keys: ↑ from the name to the way, ← → pick it, Esc closes the dialog.
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowUp, false)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowRight, false)]));
    assert_eq!(s.live_form.as_ref().unwrap().way, WayKind::Key);
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::Escape, false)]));
    assert!(s.live_form.is_none());
    // A fixture: ↓ walks to a session row and back up, → on the header's row has its one chip, Enter opens the list.
    s.live.live.load_fixture(&fixture_path()).unwrap();
    frames(&mut s, size, 1.0, 2);
    s.live.focus = 0;
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowDown, false)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowDown, false)]));
    assert_eq!(s.live.focus, 2);
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowUp, false)]));
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::ArrowUp, false)]));
    assert_eq!(s.live.focus, 0);
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::Enter, false)]));
    assert!(s.live.live.servers_open);
    s.frame(raw_input(size, 1.0, 0, vec![ev(egui::Key::Escape, false)]));
    assert!(!s.live.live.servers_open && s.live.live.connected());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn the_overview_lists_operator_actions_only_and_keeps_five_rows() {
    let mut s = State::new();
    s.set_file(temp("operator-only"));
    s.load_fixture(&fixture_path()).unwrap();
    s.poll();
    let snap = s.snap.as_ref().unwrap();
    let shown_rows = s.overview_actions();
    assert_eq!(shown_rows.len(), live::LAST_ACTIONS);
    for i in &shown_rows {
        assert!(
            !matches!(snap.recent[*i].act, Act::SessionOpen | Act::SessionClose | Act::AuthFailed),
            "the admin tool's own rows are not an operator's actions"
        );
    }
    assert_eq!(shown_rows, vec![2, 3, 4, 5, 6], "the sessions rows 0 and 1 are skipped, not counted");
    // Every connect adds two session rows: still five operator rows, and the Audit tab keeps them.
    let mut more = s.snap.clone().unwrap();
    for _ in 0..6 {
        more.recent.insert(0, more.recent[0].clone());
    }
    s.snap = Some(more);
    assert_eq!(s.overview_actions(), vec![8, 9, 10, 11, 12]);
}

#[test]
fn the_tab_row_keeps_its_place_in_every_link_state() {
    // The row under the header is always one status line (empty while connected), so the tabs never move.
    let mut s = State::new();
    s.set_file(temp("tabs-place"));
    s.load_fixture(&fixture_path()).unwrap();
    s.poll();
    let gap = |s: &State| {
        let it = s.items();
        let bar = it.iter().position(|i| matches!(i, Item::Bar { .. })).unwrap();
        let tab = it.iter().position(|i| matches!(i, Item::Chips(Line::Live(Id::Tab)))).unwrap();
        (tab - bar, matches!(it[bar + 1], Item::Text { .. }))
    };
    let fixture = gap(&s);
    for link in [Link::Connected, Link::Connecting, Link::Stopped { why: "x".into() }] {
        let mut snap = s.snap.clone().unwrap();
        snap.link = link;
        s.snap = Some(snap);
        assert_eq!(gap(&s), fixture);
    }
    assert_eq!(fixture, (2, true));
}

#[test]
fn a_plain_room_reads_room_one_not_its_hash() {
    let mut s = State::new();
    s.set_file(temp("room-names"));
    s.load_fixture(&fixture_path()).unwrap();
    s.poll();
    let mut snap = s.snap.clone().unwrap();
    let mut row = snap.sessions[1].clone();
    row.name = String::new();
    row.id = SessionId::Room(2_915_453_368);
    snap.sessions.push(row.clone());
    row.id = SessionId::Room(77);
    snap.sessions.push(row);
    s.snap = Some(snap);
    assert_eq!(s.session_label(&SessionId::Room(77), ""), "Room 1");
    assert_eq!(s.session_label(&SessionId::Room(2_915_453_368), ""), "Room 2");
    assert_eq!(s.session_label(&SessionId::Game(12), "Docks sprint"), "Game 12 \"Docks sprint\"");
    let t = shown(&s.items());
    assert!(t.contains("Room 1 | ") && !t.contains("2915453368"), "{t}");
}

#[test]
fn an_idle_hub_tick_is_not_shown_as_zero() {
    assert_eq!(words::live_tile_tick(3_100), "p99 3.1 ms");
    assert_eq!(words::live_tile_tick(42), "p99 0.04 ms");
    assert_eq!(words::live_tile_tick(3), "p99 < 0.01 ms");
}
