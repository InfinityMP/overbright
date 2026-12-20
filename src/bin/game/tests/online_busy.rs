//! #767: a player busy in a career race stays in it while the room races. Three players on loopback: the host (Ann, a
//! bot), a third player (Cid, a bot) and a real `Game` (Guest) driving a career sprint when the host picks a race. The
//! guest's career race is run twice with the same inputs, alone and with the room attached; per tick its state hashes
//! and at its end the save bytes must be the same, at 30, 60, 120 and 200 fps. The host and the third player race.
//! The guest's game tells the room it is in a career race (protocol version 4's `SetActivity`); the server leaves it
//! out of the load and tells the room (`SatOut`), so the host's note names it and the race does not wait for the
//! guest's load time-out.

use super::online_e2e::{Bot, SERIAL, car_at};
use crate::online_net::{Link, NetEvent, OnlineConfig, ResultLine, Role};
use crate::online_race::{Doing, Stage};
use crate::*;
use ob_net_proto::{Activity, FinishStatus, RaceMode, RaceSetup, RaceValue};
use ob_world::ai::autopilot::Autopilot;
use ob_world::race::EXPLORE_REGION;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// What one tick of the career race leaves: the root hash (`ob_world::state_hash`), the legacy columns (globals,
/// player, race, rivals, traffic) and the v2 `gsim` column.
type Tick = (u64, [u64; 5], u64);

struct CareerRun {
    ticks: Vec<Tick>,
    save: Vec<u8>,
    cash: u32,
    /// The notes the guest's game showed while its career race ran.
    notes: Vec<String>,
}

/// A city sprint of the first stage (its route in free roam's region).
fn career_sprint(g: &Game) -> usize {
    g.game_data
        .career
        .stage_events(&g.game_data.root, 1)
        .iter()
        .find(|e| {
            e.kind == career::EventKind::Sprint
                && g.game_data.career.tracks.get(&e.races[0].0).is_some_and(|t| t.region == EXPLORE_REGION)
        })
        .map(|e| e.index)
        .expect("a city sprint")
}

/// The room the guest is in while it races its career: the server, the host and the third player.
pub(super) struct Room {
    pub(super) server: ob_server::ServerHandle,
    pub(super) ann: Bot,
    pub(super) cid: Bot,
    setup: RaceSetup,
}

/// The host's race as the bots run it: each loads, waits for the go time and finishes a little after it.
#[derive(Default)]
struct BotRace {
    picked: bool,
    /// When the host picked, when the host saw the load and when it learned the go time (wall clock).
    picked_at: Option<Instant>,
    go_seen_at: Option<Instant>,
    /// The load's racers and the sit-out notes as the host's game got them.
    load: Option<Vec<u32>>,
    sat_out: Vec<(String, Activity)>,
    ready: [bool; 2],
    go: Option<u64>,
    finished: bool,
    results: Option<Vec<ResultLine>>,
}

impl Room {
    /// The bots have no world and run no traffic, so the room's traffic is each player's own (#864's Local mode):
    /// in the default Shared mode a guest near a bot would draw the traffic of a bot's game, which runs none.
    pub(super) fn open() -> Room {
        Room::open_with(ob_net_proto::TrafficMode::Local)
    }

    /// A room whose server runs free roam's traffic in `traffic` mode (#864).
    pub(super) fn open_with(traffic: ob_net_proto::TrafficMode) -> Room {
        let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
        s.discovery = Some(0);
        s.config.traffic = traffic;
        s.config.countdown_us = 600_000;
        s.config.load_timeout_us = 3_000_000;
        let server = s.start().expect("server starts");
        let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
        let mut ann = Bot::join("Ann", &code, 0);
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end && ann.net.link != Link::Online {
            ann.pump(Some(&car_at(5.0)));
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(ann.net.is_host(), "Ann hosts");
        let cid = Bot::join("Cid", &code, 1);
        Room { server, ann, cid, setup: RaceSetup { mode: RaceMode::Sprint, track: 0, laps: 1, options: 0 } }
    }

    pub(super) fn pump(&mut self) {
        self.ann.pump(Some(&car_at(5.0)));
        self.cid.pump(Some(&car_at(9.0)));
    }

    /// One step of the bots' race (from the host's pick on).
    fn step(&mut self, r: &mut BotRace) {
        self.pump();
        if !r.picked {
            return;
        }
        if r.load.is_none() {
            r.load = self.ann.events.iter().find_map(|e| if let NetEvent::Load { racers, .. } = e { Some(racers.clone()) } else { None });
        }
        for e in &self.ann.events {
            if let NetEvent::SatOut { name, activity, .. } = e
                && !r.sat_out.iter().any(|(n, _)| n == name)
            {
                r.sat_out.push((name.clone(), *activity));
            }
        }
        for (i, b) in [&mut self.ann, &mut self.cid].into_iter().enumerate() {
            if !r.ready[i] && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. })) {
                b.net.race_ready();
                r.ready[i] = true;
            }
        }
        if r.go.is_none() {
            r.go = self.ann.events.iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
            if r.go.is_some() {
                r.go_seen_at = Some(Instant::now());
            }
        }
        if let Some(go) = r.go
            && !r.finished
            && self.ann.net.server_time_us() >= go + 2_000_000
        {
            self.ann.net.finish_value(RaceValue::Time(1_900));
            self.cid.net.finish_value(RaceValue::Time(2_100));
            r.finished = true;
        }
        if r.results.is_none() {
            r.results = self.ann.events.iter().find_map(|e| if let NetEvent::Results { lines, .. } = e { Some(lines.clone()) } else { None });
        }
    }
}

/// The guest's career sprint at `hz` drawn frames a second, driven by the AI racer controller from the green to the
/// line, until its results screen; with `room` the guest is in that room and the host picks a race two seconds in.
fn career_race(hz: u32, mut room: Option<&mut Room>) -> CareerRun {
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.profile = Some(Profile::new("Guest"));
    game.explore(None).unwrap();
    if let Some(room) = room.as_deref_mut() {
        let code = room.server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
        game.online_net_begin(OnlineConfig {
            name: "Guest".into(),
            role: Role::Join(ob_net::JoinTarget::Direct(code)),
            rendezvous: None,
            relay: true,
            connection_file: None,
            pass: None,
        });
        // The guest's game is not stepped while it joins: the offline run has no ticks there either. Its connection
        // is polled on its own (what a tick's `online_net_tick` does first).
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end && !game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == 3) {
            let _ = game.online_play.net.as_mut().unwrap().poll();
            room.pump();
            std::thread::sleep(Duration::from_millis(8));
        }
        assert!(game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 3), "all three are in the room");
        let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
        room.setup = RaceSetup { mode: RaceMode::Sprint, track: u32::from(track), laps: 1, options: 0 };
    }
    let event = career_sprint(&game);
    let before = game.profile.as_ref().and_then(Profile::native_payload).expect("the save before the race");
    game.start_race(event, false, false).unwrap();
    assert_eq!(game.online_doing(), Doing::CareerRace);
    let mut ticks: Vec<Tick> = Vec::new();
    let mut notes: Vec<String> = Vec::new();
    let mut bots = BotRace::default();
    let mut stuck = 0.0f32;
    let frame = 1.0 / hz as f32;
    let end = Instant::now() + Duration::from_secs(600);
    loop {
        assert!(Instant::now() < end, "{hz} fps: the career race did not end in 10 minutes");
        game.step_for_each(frame, |game, dt| {
            if let (Mode::Race(r), Some(d)) = (&mut game.mode, game.sim.drive.as_ref())
                && r.timing.clock >= 0.0
                && r.autopilot.is_none()
                && let Some(routes) = r.racers.ai_routes.as_ref()
            {
                r.autopilot = Some(Autopilot::new(d, routes, d.car.car_type.handling.race.drift()));
            }
            // A car stuck against a wall for 8 s is put back on the road (the pause's Reset Car), so the race ends.
            if let (Mode::Race(r), Some(d)) = (&game.mode, game.sim.drive.as_mut())
                && r.timing.clock > 0.0
                && r.racers.me.finished.is_none()
            {
                stuck = if d.state.speed().abs() < 2.0 { stuck + dt } else { 0.0 };
                if stuck > 8.0 {
                    ob_world::race::frame::reset_to_road(d, r);
                    stuck = 0.0;
                }
            }
            ticks.push((game.root_hash(), crate::dev::state_hash::components(game), crate::dev::state_hash::components_v2(game)[0]));
            Ok(())
        })
        .unwrap();
        if let Some(n) = game.online_play.notice()
            && notes.last().map(String::as_str) != Some(n)
        {
            notes.push(n.to_string());
        }
        if let Some(room) = room.as_deref_mut() {
            assert_eq!(game.online_play.stage, Stage::None, "{hz} fps: the busy guest is not pulled into the room's race");
            if !bots.picked && matches!(&game.mode, Mode::Race(r) if r.timing.clock > 2.0) {
                let me = game.online_play.net.as_ref().and_then(|n| n.me).expect("the guest joined");
                assert_eq!(
                    game.online_play.net.as_ref().and_then(|n| n.activity_told()),
                    Some(Activity::CareerRace),
                    "{hz} fps: the guest's game told the room it is in a career race"
                );
                // The host's game sees it in the room state before it picks (the guest's message and the host's pick
                // travel on different connections; the guest's game is not stepped while this waits).
                let end = Instant::now() + Duration::from_secs(10);
                let shown = |room: &Room| {
                    room.ann.net.room.as_ref().is_some_and(|r| {
                        r.players.iter().any(|p| p.id == me && p.activity == Activity::CareerRace)
                    })
                };
                while Instant::now() < end && !shown(room) {
                    room.pump();
                    std::thread::sleep(Duration::from_millis(4));
                }
                assert!(shown(room), "{hz} fps: the host's room state shows the guest in a career race");
                room.ann.events.clear();
                room.cid.events.clear();
                room.ann.net.pick_race(room.setup);
                bots.picked = true;
                bots.picked_at = Some(Instant::now());
            }
            room.step(&mut bots);
            // Wall time for the room's race while the career race runs (the server's load time-out, the countdown,
            // the finishes); once it has its results the career race runs on at full speed.
            if bots.picked && bots.results.is_none() {
                std::thread::sleep(Duration::from_millis(4));
            }
        }
        if matches!(game.mode, Mode::Menu(Menu::Results(..))) {
            break;
        }
        assert!(
            matches!(game.online_doing(), Doing::CareerRace),
            "{hz} fps: the guest stays in its career race ({:?})",
            game.online_doing()
        );
    }
    if let Some(room) = room {
        assert!(bots.picked, "{hz} fps: the host picked while the guest raced its career");
        // The room's race may still be finishing: its results, with the guest counted out.
        let end = Instant::now() + Duration::from_secs(30);
        while Instant::now() < end && bots.results.is_none() {
            let _ = game.online_play.net.as_mut().unwrap().poll();
            room.step(&mut bots);
            std::thread::sleep(Duration::from_millis(8));
        }
        let lines = bots.results.clone().unwrap_or_else(|| panic!("{hz} fps: the host and the third player raced to the results"));
        // Only the two racers: the guest was never loaded, so it has no line (not "left", not "timed out").
        assert_eq!(lines.len(), 2, "{hz} fps: {lines:?}");
        for (name, place) in [("Ann", 1), ("Cid", 2)] {
            let l = lines.iter().find(|l| l.name == name).expect("listed");
            assert_eq!((l.status, l.place), (FinishStatus::Finished, place), "{hz} fps: {name} raced: {lines:?}");
        }
        assert!(!lines.iter().any(|l| l.name == "Guest"), "{hz} fps: the guest sat the race out: {lines:?}");
        // The load named the host and the third player only, and the host's game was told who sat out and why: its
        // note says "Guest is in a career race".
        let ids = [room.ann.net.me.expect("Ann"), room.cid.net.me.expect("Cid")];
        assert_eq!(bots.load.as_deref(), Some(&ids[..]), "{hz} fps: the load's racers");
        assert_eq!(bots.sat_out, [("Guest".to_string(), Activity::CareerRace)], "{hz} fps: the host's sit-out notes");
        let words = Doing::of_activity(bots.sat_out[0].1).words();
        assert_eq!(format!("{} is {words}", bots.sat_out[0].0), "Guest is in a career race");
        // Counted out at once: the countdown followed the two loads, long before the guest's 3 s load time-out.
        let waited = bots.go_seen_at.expect("go") - bots.picked_at.expect("picked");
        assert!(waited < Duration::from_millis(2_500), "{hz} fps: the race waited {waited:?} for the busy guest");
        assert!(
            notes.iter().any(|n| n == "A race was picked: you are in a career race, so you sit this one out"),
            "{hz} fps: the guest is told why it sits out: {notes:?}"
        );
    }
    let p = game.profile.as_ref().expect("the career");
    assert!(p.native_payload().is_some_and(|s| s != before), "{hz} fps: the race is in the career's save");
    CareerRun { ticks, save: p.native_payload().expect("the save"), cash: p.cash, notes }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_career_sprint_with_a_room_attached_ends_as_offline_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut room = Room::open();
    for hz in [30u32, 60, 120, 200] {
        let t = Instant::now();
        let offline = career_race(hz, None);
        assert!(offline.notes.is_empty(), "offline: no notes");
        let online = career_race(hz, Some(&mut room));
        eprintln!(
            "{hz} fps: {} ticks, cash {} -> save {} bytes, notes {:?} ({:.1} s)",
            offline.ticks.len(),
            offline.cash,
            offline.save.len(),
            online.notes,
            t.elapsed().as_secs_f32()
        );
        assert_eq!(online.ticks.len(), offline.ticks.len(), "{hz} fps: the same number of ticks to the results");
        if let Some(i) = (0..offline.ticks.len()).find(|&i| online.ticks[i] != offline.ticks[i]) {
            panic!("{hz} fps: the state differs at tick {i}: offline {:x?}, online {:x?}", offline.ticks[i], online.ticks[i]);
        }
        assert_eq!(online.cash, offline.cash);
        assert!(online.save == offline.save, "{hz} fps: the save bytes differ");
        // The guest leaves the room before the next rate's run joins it again.
        room.server_forget_guest();
    }
    let Room { server, ann, cid, .. } = room;
    drop((ann, cid));
    server.stop();
}

impl Room {
    /// Lets the guest's old connection go (its game was dropped) before the next run joins with the same name.
    pub(super) fn server_forget_guest(&mut self) {
        let end = Instant::now() + Duration::from_secs(20);
        while Instant::now() < end && self.ann.net.player_count() != 2 {
            self.pump();
            std::thread::sleep(Duration::from_millis(8));
        }
        assert_eq!(self.ann.net.player_count(), 2, "the guest's last game left the room");
        self.ann.events.clear();
        self.cid.events.clear();
    }
}

/// What each screen counts as, and the note a busy player gets for a load: free roam and its pause can be loaded,
/// a shop, the garage, a scene and a career race are busy and say so.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn each_activity_is_named_and_only_free_roam_and_its_pause_are_loaded() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.profile = Some(Profile::new("Guest"));
    game.explore(None).unwrap();
    // A new career's free roam may open with a scene: busy until it ends.
    for _ in 0..120 {
        if game.online_doing() != Doing::Scene {
            break;
        }
        game.step_for(0.5).unwrap();
    }
    let setup = RaceSetup { mode: RaceMode::Sprint, track: 0, laps: 1, options: 0 };
    let mut check = |game: &mut Game, doing: Doing| {
        assert_eq!(game.online_doing(), doing);
        assert_eq!(game.online_free_roam(), !doing.busy(), "{doing:?}");
        if doing.busy() {
            game.online_event(NetEvent::Load { setup, racers: vec![1, 2] });
            assert_eq!(game.online_play.stage, Stage::None, "{doing:?}: not loaded");
            let want = format!("A race was picked: you are {}, so you sit this one out", doing.words());
            assert_eq!(game.online_play.notice(), Some(want.as_str()));
        }
    };
    check(&mut game, Doing::FreeRoam);
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    check(&mut game, Doing::Paused);
    for kind in [MenuKind::Graphics, MenuKind::Crib, MenuKind::PerfCategory, MenuKind::CustomizeCategory] {
        game.mode = game.icon_menu(kind);
        check(&mut game, Doing::Shop);
    }
    game.mode = game.icon_menu(MenuKind::Main);
    check(&mut game, Doing::Menus);
    game.explore(None).unwrap();
    let n = game.game_data.career.shops.len();
    assert!((0..n).any(|i| game.start_shop_scene(ob_sim::shop_scene::SceneKind::Enter, i)), "a shop scene starts");
    check(&mut game, Doing::Scene);
    game.explore(None).unwrap();
    let event = career_sprint(&game);
    game.start_race(event, false, false).unwrap();
    check(&mut game, Doing::CareerRace);
    // What the room is told for each, and back.
    for d in [Doing::FreeRoam, Doing::Paused, Doing::OnlineRace, Doing::CareerRace, Doing::Shop, Doing::Scene, Doing::Menus] {
        assert_eq!(Doing::of_activity(d.activity()), d);
        // The server's rule is the game's, but for the room's own race: the game ignores a second load itself, the
        // server never loads a racer twice (a pick while its race runs is `RaceBusy`).
        if d != Doing::OnlineRace {
            assert_eq!(d.activity().loadable(), !d.busy(), "{d:?}: the server's rule is the game's");
        }
    }
    // The host's note when others sit out (#767): one line for all of the pick's busy players, a new pick starts over.
    let mut game = Game::new().unwrap();
    game.online_event(NetEvent::SatOut { name: "Mia".into(), car: None, activity: Activity::CareerRace });
    assert_eq!(game.online_play.notice(), Some("Mia is in a career race"));
    game.online_event(NetEvent::SatOut { name: "Bo".into(), car: None, activity: Activity::Shop });
    assert_eq!(game.online_play.notice(), Some("Mia is in a career race, Bo is in a shop"));
    game.online_event(NetEvent::Load { setup, racers: vec![1, 2] });
    game.online_event(NetEvent::SatOut { name: "Cy".into(), car: None, activity: Activity::Scene });
    assert_eq!(game.online_play.notice(), Some("Cy is in a scene"));
}
