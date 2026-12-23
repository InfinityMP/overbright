//! #771: entering the server's shared world from the Online Main Menu, leaving it, and losing its server, over real QUIC
//! on loopback (an in-process ob-server with its world on, and a second player entering it as a plain client).
//!
//! - Enter: the strip's Free Run (or Career) opens the entering dialog; free roam starts on the very tick the server's
//!   yes is taken, at 30, 60, 120 and 200 frames a second, and the other player is in the game's feed.
//! - Leave: the pause's Quit to Main Menu, its question answered, ends on the Online Main Menu of the same server; the
//!   server drops the player from its world.
//! - Server loss: the player keeps driving from where it was (no jump at the loss tick), offline, with a note; no
//!   connection, no other player, no shared traffic remains. A career profile's save is not touched.
//! - A refusal (a server with no world) stops at the server's words over the Online Main Menu with nothing loaded.

use super::Wait;
use super::online_e2e::SERIAL;
use crate::menus::online_main::{OnlineMainState, ServerLink};
use ob_online::net::Link;
use crate::online_world::WorldKind;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_net::{Client, ClientEvent, ClientOptions, WorldJoin};
use ob_net_proto::{Pose, Profile as NetProfile, ServerMsg};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn server(world: bool) -> (ob_server::ServerHandle, ServerLink) {
    server_with(world, ob_net_proto::TrafficMode::Shared)
}

pub(super) fn server_with(world: bool, traffic: ob_net_proto::TrafficMode) -> (ob_server::ServerHandle, ServerLink) {
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.world = world;
    s.config.hub = true;
    s.config.traffic = traffic;
    s.max_per_ip = 32;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().expect("server starts");
    let addr = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)).addr;
    // The key check keeps the certificate's whole SHA-256; its first bytes are the pin (the rest is not checked here).
    let mut cert = [0u8; 32];
    cert[..ob_net::FINGERPRINT_LEN].copy_from_slice(&h.fingerprint());
    let link = ServerLink { addr, cert, key: None };
    (h, link)
}

fn game_on_server(tag: &str, link: &ServerLink) -> Game {
    game_named(tag, link, "Ann")
}

/// A game on the server under `name` (a world takes no two players of one name into one instance).
pub(super) fn game_named(tag: &str, link: &ServerLink, name: &str) -> Game {
    let d = std::env::temp_dir().join(format!("ob-online-world-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(&d)));
    game.quick.car = Some("350Z".into());
    let state = OnlineMainState {
        server: link.addr.to_string(),
        players: None,
        profile: name.to_uppercase(),
        connected: true,
        link: Some(link.clone()),
    };
    game.mode = game.online_main_enter(state);
    game
}

/// A second player in the world, driving in circles far off (a plain client).
struct Other {
    c: Client,
    me: Option<u32>,
    /// The names of the world's players the server told this client of.
    names: Vec<String>,
    /// The same players by number (#779's challenges name a player by it).
    ids: Vec<(u32, String)>,
    /// Challenge events this client was sent.
    challenges: Vec<ob_net_proto::ChallengeEvent>,
    /// Each world player's last activity the server told this client of, by name.
    acts: Vec<(String, ob_net_proto::Activity)>,
}

impl Other {
    fn enter(link: &ServerLink) -> Other {
        let code = ob_net::JoinCode { addr: link.addr, auth: ob_net::Auth::Fingerprint(link.pin()) };
        let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
        let join =
            WorldJoin { profile: NetProfile { name: "Bo".into(), car: 0, color: 1 }, resume: None, instance: None };
        Other {
            c: Client::connect_world(&code, join, opts).expect("client starts"),
            me: None,
            names: Vec::new(),
            ids: Vec::new(),
            challenges: Vec::new(),
            acts: Vec::new(),
        }
    }
    /// The same player, taking player challenges.
    fn enter_challenging(link: &ServerLink) -> Other {
        let code = ob_net::JoinCode { addr: link.addr, auth: ob_net::Auth::Fingerprint(link.pin()) };
        let opts = ClientOptions { build: "test".into(), challenges: true, ..ClientOptions::default() };
        let join =
            WorldJoin { profile: NetProfile { name: "Bo".into(), car: 0, color: 1 }, resume: None, instance: None };
        Other {
            c: Client::connect_world(&code, join, opts).expect("client starts"),
            me: None,
            names: Vec::new(),
            ids: Vec::new(),
            challenges: Vec::new(),
            acts: Vec::new(),
        }
    }
    fn pump(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.me = Some(player),
                ClientEvent::Msg(ServerMsg::World(u)) => {
                    for p in u.players {
                        self.acts.retain(|(n, _)| *n != p.profile.name);
                        self.acts.push((p.profile.name.clone(), p.activity));
                        self.ids.push((p.id, p.profile.name.clone()));
                        self.names.push(p.profile.name);
                    }
                }
                ClientEvent::Msg(ServerMsg::Challenge(ev)) => self.challenges.push(ev),
                _ => {}
            }
        }
        if self.me.is_some() {
            let _ = self.c.send_pose(Pose {
                orientation: [0.0, 0.0, 0.0, 1.0],
                position: [3000.0, 3000.0, 0.0],
                ..Pose::default()
            });
        }
    }
}

fn on_online_main(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain)))
}

/// One frame of `1/hz` s and a little wall time for the network.
fn frame(g: &mut Game, hz: u32, each: &mut impl FnMut(&mut Game)) {
    g.step_for_each(1.0 / hz as f32, |g, _| {
        each(g);
        Ok(())
    })
    .unwrap();
    std::thread::sleep(Duration::from_millis(2));
}

fn car_at(g: &Game) -> Option<(glam::Vec3, f32)> {
    g.sim.drive.as_ref().map(|d| (d.state.position, d.state.velocity.length()))
}

/// Enter at `hz`: the tick free roam started on and the tick the connection was first seen online.
fn enter(g: &mut Game, hz: u32, other: &mut Other) -> (u64, u64) {
    let free_run = screens::shared_world_options(false)[0];
    assert_eq!(free_run.action, Action::EnterWorld(false));
    g.act(free_run.action, MenuKind::OnlineMain).unwrap();
    assert!(matches!(g.mode, Mode::Menu(Menu::Dialog(..))), "{hz} fps: the entering dialog");
    assert!(g.online_play.world.as_ref().is_some_and(|v| !v.entered && v.kind == WorldKind::FreeRun));
    let mut online_tick = None;
    let mut end = Wait::secs(20);
    while !end.out() && !matches!(g.mode, Mode::Explore) {
        other.pump();
        frame(g, hz, &mut |g| {
            let up = g
                .online_play
                .net
                .as_ref()
                .is_some_and(|n| n.link == Link::Online && n.me.is_some() && n.world.is_some_and(|w| w.settled));
            if up && online_tick.is_none() {
                // The tick just run took the server's yes and its answer after the key proof (`next_tick` is the next one's index).
                online_tick = Some(g.next_tick() - 1);
            }
        });
    }
    assert!(matches!(g.mode, Mode::Explore), "{hz} fps: in free roam ({:?})", g.online_play.notice_text());
    let v = g.online_play.world.as_ref().expect("the visit");
    assert!(v.entered && g.fe.online_main.is_none(), "{hz} fps: the Online Main Menu is left");
    assert!(g.race_flow.quick_free_run, "{hz} fps: Free Run, no career");
    (v.entered_tick.expect("entered"), online_tick.expect("seen online"))
}

/// Drives with the throttle held until the other player is known (or a second has passed).
fn drive_with(g: &mut Game, hz: u32, other: &mut Other) {
    g.hold_next(KeyCode::ArrowUp, true);
    let mut end = Wait::secs(10);
    let mut frames = 0;
    while !end.out() && (frames < hz || !g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)) {
        other.pump();
        frame(g, hz, &mut |_| {});
        frames += 1;
    }
    let net = g.online_play.net.as_ref().expect("connected");
    assert_eq!(net.player_count(), 2, "{hz} fps: both players in the instance");
    assert!(net.world.is_some_and(|w| w.instance >= 1), "{hz} fps: in a world instance");
    assert!(g.online.active(), "{hz} fps: the other player is in the feed");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn enter_and_leave_the_shared_world_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(true);
    let mut other = Other::enter(&link);
    for hz in [30u32, 60, 120, 200] {
        let mut g = game_on_server(&format!("leave-{hz}"), &link);
        let (entered, online) = enter(&mut g, hz, &mut other);
        assert_eq!(entered, online, "{hz} fps: free roam starts on the tick the server's yes is taken");
        // One traffic for the world whichever way it was entered: the career free roam's level, not the player's Quick
        // Race setting (1 on a new save), so the group's density does not depend on whose game runs it.
        let level = g.sim.traffic.as_ref().map(|t| t.level);
        assert_eq!(level, Some(ob_sim::ai::traffic::FREE_ROAM_LEVEL), "{hz} fps: the world's traffic level");
        drive_with(&mut g, hz, &mut other);
        // Quit to Main Menu, OK on its question (Cancel is focused).
        g.mode = g.icon_menu(MenuKind::ExplorePause);
        g.act(Action::QuitToMainMenu, MenuKind::ExplorePause).unwrap();
        g.menu_key(Key::Left).unwrap();
        g.menu_key(Key::Accept).unwrap();
        for _ in 0..4 {
            frame(&mut g, hz, &mut |_| {});
        }
        assert!(on_online_main(&g), "{hz} fps: back on the Online Main Menu");
        assert_eq!(g.fe.online_main.as_ref().map(|s| s.server.clone()), Some(link.addr.to_string()));
        assert!(g.online_play.net.is_none() && g.online_play.world.is_none(), "{hz} fps: the session ended");
        assert!(!g.online.active(), "{hz} fps: no other player kept");
        // The server let the player go: only the other player is left in its world.
        let mut end = Wait::secs(10);
        while !end.out() && h.players() != 1 {
            other.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(h.players(), 1, "{hz} fps: the server let Ann go");
    }
    h.stop();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lost_server_leaves_the_player_driving_offline_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for hz in [30u32, 60, 120, 200] {
        let (h, link) = server(true);
        let mut other = Other::enter(&link);
        let mut g = game_on_server(&format!("lost-{hz}"), &link);
        let (entered, online) = enter(&mut g, hz, &mut other);
        assert_eq!(entered, online, "{hz} fps: free roam starts on the tick the server's yes is taken");
        drive_with(&mut g, hz, &mut other);
        h.stop();
        // Each tick until the loss and after it: the car moves no farther than its speed carries it (no jump).
        let mut last = car_at(&g).expect("a car");
        let mut worst = 0.0f32;
        let mut lost_tick = None;
        let mut end = Wait::secs(30);
        let mut after = 0;
        while !end.out() && after < hz {
            frame(&mut g, hz, &mut |g| {
                let now = car_at(g).expect("the car stays");
                let step = now.0.distance(last.0) - now.1.max(last.1) / 60.0 * 1.5;
                worst = worst.max(step);
                last = now;
                if lost_tick.is_none() && g.online_play.net.is_none() {
                    lost_tick = Some(g.next_tick());
                }
            });
            if lost_tick.is_some() {
                after += 1;
            }
        }
        assert!(lost_tick.is_some(), "{hz} fps: the loss was seen");
        assert!(worst < 0.05, "{hz} fps: the car jumped {worst} m past its speed");
        assert!(matches!(g.mode, Mode::Explore), "{hz} fps: still driving free roam");
        assert!(g.online_play.world.is_none() && g.online_play.net.is_none(), "{hz} fps: offline");
        assert!(!g.online.active(), "{hz} fps: no other player kept");
        assert!(
            g.sim.traffic.as_ref().is_none_or(|t| t.shared.is_none() && t.cars.iter().all(|c| !c.remote)),
            "{hz} fps: no shared traffic"
        );
        let note = g.online_play.notice_text().unwrap_or_default();
        assert!(note.contains("was lost") && note.contains("offline"), "{hz} fps: the note: {note}");
        // Quit to Main Menu now goes to the main menu: the server is gone.
        g.mode = g.icon_menu(MenuKind::ExplorePause);
        g.act(Action::QuitToMainMenu, MenuKind::ExplorePause).unwrap();
        g.menu_key(Key::Left).unwrap();
        g.menu_key(Key::Accept).unwrap();
        frame(&mut g, hz, &mut |_| {});
        assert!(matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))), "{hz} fps: the main menu");
    }
}

fn career_profile() -> Profile {
    let mut p = Profile::new("Guest");
    p.car = "350Z".into();
    p.milestones.insert(career::DDAY_EVENT_B);
    p
}

/// The career's free roam driven for `ticks` ticks from its start (the throttle held from the first), and the save
/// and the car's place then. `link`: entered from the Online Main Menu, the server stopped `lose_after` ticks in;
/// `None`: the same free roam offline (Resume Career's set-up, then the city).
fn career_drive(
    link: Option<(&ServerLink, &mut Option<ob_server::ServerHandle>, &mut Other)>,
    ticks: u64,
    lose_after: u64,
    start: u64,
) -> (Option<Vec<u8>>, [u32; 3], bool, String, u64) {
    let mut g = match &link {
        Some((l, ..)) => game_on_server("career", l),
        None => Game::new().unwrap(),
    };
    g.quick.car = None;
    g.profile = Some(career_profile());
    let mut lost = false;
    let mut start_seen = start;
    match link {
        Some((_, server, other)) => {
            assert!(g.shared_world_career());
            assert_eq!(g.shared_world_default(), WorldKind::Career);
            g.act(Action::EnterWorld(true), MenuKind::OnlineMain).unwrap();
            let mut end = Wait::secs(20);
            while !end.out() && !matches!(g.mode, Mode::Explore) {
                other.pump();
                frame(&mut g, 60, &mut |_| {});
            }
            assert!(matches!(g.mode, Mode::Explore), "in free roam");
            assert!(!g.race_flow.quick_free_run && g.race_flow.game_mode == 1, "the career's free roam");
            let from = g.online_play.world.as_ref().and_then(|v| v.entered_tick).expect("entered") + 1;
            start_seen = from;
            g.hold_next(KeyCode::ArrowUp, true);
            let mut wall = Wait::secs(60);
            while g.next_tick() < from + ticks && !wall.out() {
                other.pump();
                if g.next_tick() >= from + lose_after
                    && let Some(h) = server.take()
                {
                    h.stop();
                }
                g.step_for_each(1.0 / 60.0, |_, _| Ok(())).unwrap();
                lost |= g.online_play.net.is_none();
                if g.online_play.net.is_some() {
                    std::thread::sleep(Duration::from_millis(2));
                }
            }
            assert_eq!(g.next_tick(), from + ticks, "the same ticks");
        }
        None => {
            // As many front-end ticks before the city as the online run spent on the Online Main Menu and its entering
            // dialog (the world's clock and the front end's run on in them).
            g.mode = g.icon_menu(MenuKind::Main);
            while g.next_tick() < start {
                g.step_for_each(1.0 / 60.0, |_, _| Ok(())).unwrap();
            }
            assert_eq!(g.next_tick(), start, "the same front-end ticks");
            g.race_flow.game_mode = 1;
            if let Some(p) = g.profile.as_mut() {
                p.start_career(&g.game_data.career);
            }
            g.explore(None).unwrap();
            let from = g.next_tick();
            g.hold_next(KeyCode::ArrowUp, true);
            while g.next_tick() < from + ticks {
                g.step_for_each(1.0 / 60.0, |_, _| Ok(())).unwrap();
            }
            assert_eq!(g.next_tick(), from + ticks, "the same ticks");
        }
    }
    let at = g.sim.drive.as_ref().expect("a car").state.position;
    // The front end's real-time clock of Rachel's hints counts the menu time the online run spent on the Online Main
    // Menu and its entering dialog (the offline run starts in the city at once): the one field that may differ, and
    // not one the server sends. Everything else must be the offline drive's.
    if let Some(p) = g.profile.as_mut() {
        p.hints.fe_clock = 0;
    }
    let shown = format!("{:#?}", g.profile);
    (g.profile.as_ref().and_then(|p| p.native_payload()), [at.x, at.y, at.z].map(f32::to_bits), lost, shown, start_seen)
}

/// A career profile in the shared world: the career's free roam, and after driving and losing the server the save and
/// the car are bit for bit those of the same drive offline (nothing the server sent is in the career's state).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_career_profile_enters_its_career_free_roam_and_keeps_its_save() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let strip = screens::shared_world_options(true);
    assert_eq!(
        strip.iter().map(|o| o.action).collect::<Vec<_>>(),
        [Action::EnterWorld(true), Action::EnterWorld(false)]
    );
    // Each game runs its own traffic (the operator's Local mode): with shared traffic the group's owner counts the other
    // players as racers for its traffic (#864), so the drive would not be the offline one by design. The save is what
    // this test holds to the offline run.
    let (h, link) = server_with(true, ob_net_proto::TrafficMode::Local);
    let mut other = Other::enter(&link);
    let mut h = Some(h);
    let online = career_drive(Some((&link, &mut h, &mut other)), 600, 240, 0);
    assert!(online.2, "the server was lost during the drive");
    let offline = career_drive(None, 600, 0, online.4);
    assert_eq!(online.1, offline.1, "the car is where the offline drive left it");
    for (x, y) in online.3.lines().zip(offline.3.lines()).filter(|(x, y)| x != y).take(10) {
        eprintln!("profile differs: online {x} / offline {y}");
    }
    let (a, b) = (online.0.unwrap_or_default(), offline.0.unwrap_or_default());
    let first = (0..a.len().min(b.len())).find(|&i| a[i] != b[i]);
    let diffs: Vec<usize> = (0..a.len().min(b.len())).filter(|&i| a[i] != b[i]).take(40).collect();
    assert!(
        a == b,
        "the career's save is the offline drive's: {} vs {} bytes, first at {first:?}: {diffs:?}",
        a.len(),
        b.len()
    );
}

/// A fresh profile (D-Day not won) has no career to bring: Career falls back to Free Run, and the strip offers the Server Lobby, Free Run, the server's Challenges and Rankings (#780) and Options.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_a_career_under_way_only_free_run_is_offered() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let link = ServerLink { addr: "203.0.113.5:27040".parse().unwrap(), cert: [0; 32], key: None };
    let mut g = game_on_server("fresh", &link);
    g.profile = Some(Profile::new("Guest"));
    assert!(!g.shared_world_career());
    assert_eq!(g.shared_world_default(), WorldKind::FreeRun);
    let Mode::Menu(Menu::Icons(m, MenuKind::OnlineMain)) = g.icon_menu(MenuKind::OnlineMain) else { unreachable!() };
    let actions: Vec<_> = m.options.iter().map(|o| o.action).collect();
    assert_eq!(
        actions,
        [Action::ServerLobby, Action::EnterWorld(false), Action::OnlineChallenges, Action::OnlineRankings, Action::Options]
    );
}

/// A server that runs no world refuses the entry: its words over the Online Main Menu, nothing loaded, offline.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_server_with_no_world_refuses_with_its_words() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(false);
    let mut g = game_on_server("noworld", &link);
    g.act(Action::EnterWorld(false), MenuKind::OnlineMain).unwrap();
    let mut end = Wait::secs(20);
    while !end.out() && g.online_play.world.is_some() {
        frame(&mut g, 60, &mut |_| {});
    }
    let Mode::Menu(Menu::Dialog(d, then)) = &g.mode else { panic!("a dialog: {:?}", std::mem::discriminant(&g.mode)) };
    assert!(d.text.contains("no shared world"), "the server's words: {}", d.text);
    assert!(matches!(then.first(), Some(Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain)))), "OK: the Online Main Menu");
    assert!(g.sim.drive.is_none() && g.online_play.net.is_none(), "nothing loaded, offline");
    h.stop();
}

/// Cancel on the entering dialog: back on the Online Main Menu, the session ended.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn cancel_while_entering_goes_back() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // A server address nobody answers on: the entry waits.
    let link = ServerLink { addr: "127.0.0.1:9".parse().unwrap(), cert: [1; 32], key: None };
    let mut g = game_on_server("cancel", &link);
    g.act(Action::EnterWorld(false), MenuKind::OnlineMain).unwrap();
    assert!(g.online_play.net.is_some());
    g.menu_key(Key::Accept).unwrap();
    frame(&mut g, 60, &mut |_| {});
    assert!(on_online_main(&g), "the Online Main Menu");
    assert!(g.online_play.world.is_none() && g.online_play.net.is_none(), "the session ended");
}

/// Online off: no way into a world is on any strip and an entry asked anyway opens no socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_opens_nothing() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let before = ob_net::network_attempts_here();
    let mut g = Game::new().unwrap();
    let Mode::Menu(Menu::Icons(m, _)) = g.icon_menu(MenuKind::Main) else { unreachable!() };
    assert!(!m.options.iter().any(|o| matches!(o.action, Action::EnterWorld(_))));
    g.mode = g.enter_shared_world(WorldKind::FreeRun);
    assert!(g.online_play.net.is_none() && g.online_play.world.is_none());
    g.step_for(0.2).unwrap();
    assert_eq!(ob_net::network_attempts_here(), before, "no socket");
}

/// #760's checks on the way into the world: a name the operator's filter refuses, a car its car table does not have
/// and a banned player key each stop the entry with their own words over the Online Main Menu; nothing is loaded and
/// the game stays offline.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_servers_trust_checks_refuse_the_entry_with_their_words() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let key = std::sync::Arc::new(ob_net::player_key::PlayerKey::generate().unwrap());
    let fp = key.fingerprint();
    let cases: [(&str, Box<dyn Fn(&mut ob_server::ServerConfig)>, &str); 3] = [
        ("name", Box::new(|c| c.name_filter = ob_server::parse_name_filter("ann")), "that name is not allowed"),
        (
            "car",
            Box::new(|c| {
                let only = ob_server::CarRules { max_speed_mps: 90.0 };
                c.cars = Some(ob_server::CarTable([(u16::MAX, only)].into_iter().collect()));
            }),
            "does not let players drive this car",
        ),
        ("ban", Box::new(move |c| c.bans = vec![fp.clone()]), "banned your key"),
    ];
    for (tag, setup, words) in cases {
        let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        s.config.world = true;
        setup(&mut s.config);
        s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
        let h = s.start().expect("server starts");
        let mut cert = [0u8; 32];
        cert[..ob_net::FINGERPRINT_LEN].copy_from_slice(&h.fingerprint());
        let link = ServerLink { addr: h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)).addr, cert, key: Some(key.clone()) };
        let mut g = game_on_server(&format!("trust-{tag}"), &link);
        g.act(Action::EnterWorld(false), MenuKind::OnlineMain).unwrap();
        let mut end = Wait::secs(20);
        while !end.out() && g.online_play.world.is_some() {
            frame(&mut g, 60, &mut |_| {});
        }
        let Mode::Menu(Menu::Dialog(d, then)) = &g.mode else { panic!("{tag}: a dialog") };
        assert!(d.text.contains(words), "{tag}: the server's words: {}", d.text);
        assert!(matches!(then.first(), Some(Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain)))), "{tag}: OK goes back");
        assert!(g.sim.drive.is_none() && g.online_play.net.is_none(), "{tag}: nothing loaded, offline");
        h.stop();
    }
}

/// One name on one server: the player's profile brought to the server (Choose profile) differs from the online name in
/// the settings. The Server Lobby's presence list and the shared world's player list both show the profile name, and
/// the online name is seen nowhere on that server.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_hub_and_the_shared_world_show_the_same_profile_name() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(true);
    let mut other = Other::enter(&link);
    let mut g = game_on_server("one-name", &link);
    assert_eq!(g.online_play.settings.as_ref().unwrap().name, "Ann");
    g.fe.online_main.as_mut().unwrap().profile = "ROADRUNNER".into();
    // The Server Lobby: its presence list holds the profile name.
    g.act(Action::ServerLobby, MenuKind::OnlineMain).unwrap();
    let mut end = Wait::secs(20);
    let hub_names = |g: &Game| match &g.mode {
        Mode::Menu(Menu::ServerLobby(l)) => l.players.iter().map(|p| p.name.clone()).collect::<Vec<_>>(),
        _ => Vec::new(),
    };
    while !end.out() && !hub_names(&g).iter().any(|n| n == "ROADRUNNER") {
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    let hub = hub_names(&g);
    assert!(hub.iter().any(|n| n == "ROADRUNNER") && !hub.iter().any(|n| n == "Ann"), "hub presence: {hub:?}");
    // The shared world, entered from there: the other player's list of the world has the same name.
    enter(&mut g, 60, &mut other);
    let mut end = Wait::secs(10);
    while !end.out() && !other.names.iter().any(|n| n == "ROADRUNNER") {
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    assert!(other.names.iter().any(|n| n == "ROADRUNNER"), "world players: {:?}", other.names);
    assert!(!other.names.iter().any(|n| n == "Ann"), "the online name must not show: {:?}", other.names);
    h.stop();
}

/// The Online tab's key question (#775) is answered by a lobby and world server (its own protocol, not the verified-play
/// one): the certificate it shows is the one its join code pins; another pin is a changed key, never a refusal.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_key_question_is_answered_by_a_world_server() {
    use ob_net::verified::{Probe, probe_game};
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(true);
    let wait = Duration::from_secs(10);
    let Probe::Reached { cert } = probe_game(link.addr, None, wait).expect("the server answers") else { panic!("reached") };
    assert_eq!(cert[..ob_net::FINGERPRINT_LEN], h.fingerprint()[..], "the certificate the join code pins");
    assert!(matches!(probe_game(link.addr, Some(cert), wait), Ok(Probe::Reached { cert: c }) if c == cert));
    let other = [0x5A; 32];
    assert!(matches!(probe_game(link.addr, Some(other), wait), Ok(Probe::CertChanged { seen }) if seen == cert));
    h.stop();
}

/// #779, #761 in the shared world (found by the server-challenge case, #781): the pause menu's Challenge and Report Player
/// list the other players of the world instance. A world session has no room, so the lists came from the room's players
/// only and were empty in the world.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_pause_menu_offers_challenge_and_report_in_the_shared_world() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(true);
    let mut other = Other::enter(&link);
    let mut g = game_on_server("challenge-list", &link);
    enter(&mut g, 60, &mut other);
    drive_with(&mut g, 60, &mut other);
    let n = g.online_play.net.as_ref().expect("connected");
    assert!(n.challenges_on(), "the world server takes challenges");
    assert!(g.challenge_offered(), "Challenge is offered with another player in the world");
    let ids = g.challenge_candidates();
    assert_eq!(ids.len(), 1);
    assert_eq!(g.online_play.net.as_ref().unwrap().name_of(ids[0]), "Bo");
    g.mode = g.icon_menu(MenuKind::ExplorePause);
    let Mode::Menu(Menu::Icons(m, _)) = &g.mode else { panic!("the pause menu") };
    assert!(m.options.iter().any(|o| o.action == Action::Challenge), "the pause menu lists Challenge");
    h.stop();
}

/// #779 in the shared world (found by the server-challenge case, #781): a challenge from another player of the instance
/// reaches the game as the original's popup over free roam (the game knows the sender from the world's player list, not
/// a room's), and the Back key declines it: the challenger is told.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_challenge_in_the_shared_world_opens_the_popup_and_a_decline_goes_back() {
    use ob_net_proto::{ChallengeEnd, ChallengeEvent, ChallengeRace, ClientMsg, Direction, RaceMode};
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (h, link) = server(true);
    let mut other = Other::enter_challenging(&link);
    let mut g = game_on_server("challenge-popup", &link);
    enter(&mut g, 60, &mut other);
    drive_with(&mut g, 60, &mut other);
    // The challenger says it is in free roam (a game does each tick) and challenges the game's player.
    other.c.send(ClientMsg::SetActivity(ob_net_proto::Activity::FreeRoam));
    let mut end = Wait::secs(10);
    while !end.out() && !other.ids.iter().any(|(_, n)| n.eq_ignore_ascii_case("ann")) {
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    let ann = other.ids.iter().find(|(_, n)| n.eq_ignore_ascii_case("ann")).expect("the game's player is in the world's list").0;
    let track = g.quick_track_select(screens::QrMode::Sprint, 0.0).expect("a Sprint track").tracks[0].number;
    let race = ChallengeRace { mode: RaceMode::Sprint, track: track as u32, laps: 1, direction: Direction::Forward };
    g.mode = Mode::Explore;
    // Busy while the game's activity is still on its way to the server: asked again every two seconds, as a player would.
    let mut end = Wait::secs(20);
    let mut asked = Instant::now() - Duration::from_secs(5);
    while !end.out() && !matches!(g.mode, Mode::Menu(Menu::PlayerChallenge(..))) {
        if asked.elapsed() > Duration::from_secs(2) {
            asked = Instant::now();
            other.c.send(ClientMsg::Challenge { to: ann, race });
        }
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    let Mode::Menu(Menu::PlayerChallenge(p, under)) = &g.mode else {
        panic!("no popup: {:?} / {:?}", g.online_play.notice_text(), other.challenges)
    };
    assert_eq!(p.name, "Bo");
    assert!(matches!(**under, Mode::Explore));
    g.menu_key(Key::Back).unwrap();
    assert!(matches!(g.mode, Mode::Explore), "the popup closed");
    let mut end = Wait::secs(10);
    while !end.out() && !other.challenges.iter().any(|e| matches!(e, ChallengeEvent::Ended { why: ChallengeEnd::Declined, .. })) {
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    assert!(
        other.challenges.iter().any(|e| matches!(e, ChallengeEvent::Ended { why: ChallengeEnd::Declined, .. })),
        "the challenger is told: {:?}",
        other.challenges
    );
    h.stop();
}

/// A career right after the opening movie (the D-Day prologue: Rachel's car, no car of its own, DDAY_EVENT_A
/// current), as Resume Career finds it.
fn prologue_profile(g: &Game) -> Profile {
    let mut p = Profile::new("Guest");
    p.start_career(&g.game_data.career);
    p.intro_played = true;
    assert!(p.car.is_empty() && p.intro == Some(career::DDAY_EVENT_A));
    p
}

/// What the player can do in the career's free roam just started: whether the World Map opens, and whether the car
/// lot CC_CAR_LOT_1, driven into, can be engaged and entered (its drive-in scene played, the lot's screen open).
fn car_lot_and_map(g: &mut Game, hz: u32, other: &mut Option<&mut Other>) -> (bool, bool, bool) {
    let tick = |g: &mut Game, other: &mut Option<&mut Other>| {
        if let Some(o) = other.as_deref_mut() {
            o.pump();
        }
        frame(g, hz, &mut |_| {});
    };
    for _ in 0..hz {
        tick(g, other);
    }
    assert!(matches!(g.mode, Mode::Explore), "{hz} fps: in free roam");
    let map = match g.in_game_map() {
        Some(m) => {
            assert!(matches!(m, Mode::Menu(Menu::InGameMap(..))));
            true
        }
        None => false,
    };
    let lot = g.game_data.career.shops.iter().position(|s| s.name == "CC_CAR_LOT_1").expect("the car lot");
    let t = g.sim.route_triggers.find(g.game_data.career.shops[lot].trigger).expect("the lot's trigger");
    let at = ((t.min + t.max) * 0.5).extend(t.position.z);
    if let Some(d) = g.sim.drive.as_mut() {
        d.state.position = at;
        d.state.velocity = glam::Vec3::ZERO;
    }
    g.career_world.marker_trigger = None;
    // A tenth of a second: a few simulation ticks at any frame rate (the trigger is found on a tick).
    for _ in 0..(hz / 10).max(2) {
        tick(g, other);
    }
    if !g.engage() {
        return (map, false, false);
    }
    assert!(matches!(g.mode, Mode::Menu(Menu::ShopEngage(ref e)) if e.shop == lot), "{hz} fps: the car lot's dialog");
    // Enter (Cancel is focused), the drive-in scene, the lot's first-visit movie skipped (scene05), the lot.
    g.menu_key(Key::Left).unwrap();
    g.menu_key(Key::Accept).unwrap();
    let mut end = Wait::secs(60);
    let mut in_movie = 0;
    while !end.out() && !matches!(g.mode, Mode::Menu(Menu::CarLot(_))) {
        if matches!(g.mode, Mode::Menu(Menu::Movie(_))) {
            in_movie += 1;
            if in_movie % hz == hz / 2 {
                g.menu_key(Key::Accept).unwrap();
            }
        }
        tick(g, other);
    }
    (map, true, matches!(g.mode, Mode::Menu(Menu::CarLot(_))))
}

/// The shared world's Career from the career's first free roam on: a career at the D-Day prologue (right after the
/// opening movie) is offered Career, enters its own free roam (not Free Run), opens the World Map and enters the car
/// lot exactly as the same career offline (Resume Career), at 30, 60, 120 and 200 frames a second; the lot runs on the
/// player's own game while the other player sees it "In a shop". A career past D-Day does the same.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_prologue_career_enters_the_car_lot_and_the_world_map_in_shared_career_as_offline() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Offline, as Resume Career: the prologue's free roam goes on in the city (`career_intro`).
    let offline = |past: bool| {
        let mut g = Game::new().unwrap();
        g.quick.car = None;
        g.race_flow.game_mode = 1;
        let mut p = if past { career_profile() } else { prologue_profile(&g) };
        p.start_career(&g.game_data.career);
        let intro = p.intro.is_some();
        g.profile = Some(p);
        if intro { g.career_intro().unwrap() } else { g.explore(None).unwrap() }
        car_lot_and_map(&mut g, 60, &mut None)
    };
    let off_prologue = offline(false);
    assert_eq!(off_prologue, (true, true, true), "offline at the prologue: World Map, the lot's dialog, the lot");
    let off_past = offline(true);

    let (h, link) = server(true);
    let mut other = Other::enter(&link);
    for (hz, past) in [(30u32, false), (60, false), (120, false), (200, false), (60, true)] {
        let mut g = game_on_server(&format!("lot-{hz}-{past}"), &link);
        g.quick.car = None;
        g.profile = Some(if past { career_profile() } else { prologue_profile(&g) });
        assert!(g.shared_world_career(), "{hz} fps: Career is offered");
        assert_eq!(g.shared_world_default(), WorldKind::Career);
        let Mode::Menu(Menu::Icons(m, MenuKind::OnlineMain)) = g.icon_menu(MenuKind::OnlineMain) else { unreachable!() };
        assert!(m.options.iter().any(|o| o.action == Action::EnterWorld(true)), "{hz} fps: the strip's Career");
        g.act(Action::EnterWorld(true), MenuKind::OnlineMain).unwrap();
        let mut end = Wait::secs(20);
        while !end.out() && !matches!(g.mode, Mode::Explore) {
            other.pump();
            frame(&mut g, hz, &mut |_| {});
        }
        assert!(matches!(g.mode, Mode::Explore), "{hz} fps: in free roam");
        assert!(g.online_play.world.as_ref().is_some_and(|v| v.kind == WorldKind::Career), "{hz} fps: the visit is Career");
        assert!(!g.race_flow.quick_free_run && g.race_flow.game_mode == 1, "{hz} fps: the career's free roam");
        let online = car_lot_and_map(&mut g, hz, &mut Some(&mut other));
        assert_eq!(online, if past { off_past } else { off_prologue }, "{hz} fps (past D-Day {past}): as offline");
        assert!(g.online_play.net.is_some(), "{hz} fps: still connected in the lot");
        // The others see the player in a shop.
        let mut end = Wait::secs(10);
        let shop = |o: &Other| o.acts.iter().any(|(n, a)| n.eq_ignore_ascii_case("ann") && *a == ob_net_proto::Activity::Shop);
        while !end.out() && !shop(&other) {
            other.pump();
            frame(&mut g, hz, &mut |_| {});
        }
        assert!(shop(&other), "{hz} fps: the other player sees \"In a shop\": {:?}", other.acts);
        drop(g);
        let mut end = Wait::secs(10);
        while !end.out() && h.players() != 1 {
            other.pump();
            std::thread::sleep(Duration::from_millis(5));
        }
    }
    // The same career in the shared world's Free Run (no career, game mode 8): no marker icon on the minimap (the
    // original's marker walk 0x500EE0 yields none outside game mode 1), no World Map, no car lot.
    let mut g = game_on_server("lot-free-run", &link);
    g.profile = Some(prologue_profile(&g));
    g.act(Action::EnterWorld(false), MenuKind::OnlineMain).unwrap();
    let mut end = Wait::secs(20);
    while !end.out() && !matches!(g.mode, Mode::Explore) {
        other.pump();
        frame(&mut g, 60, &mut |_| {});
    }
    assert!(g.race_flow.quick_free_run, "Free Run");
    let markers: Vec<_> = g.world_entries().into_iter().filter(|e| e.3.is_some()).map(|e| e.0).collect();
    assert!(markers.is_empty(), "Free Run shows no marker icon: {markers:?}");
    assert_eq!(car_lot_and_map(&mut g, 60, &mut Some(&mut other)), (false, false, false), "Free Run: no map, no lot");
    drop(g);
    h.stop();
}
