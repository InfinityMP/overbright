//! Online play end to end on loopback (experimental): a server, game clients (the transport adapter, and a real
//! `Game` where the player's files are there), poses through ob-presence, and a sprint from the pick to the results.

use super::Wait;
use ob_online::net::{Link, LocalCar, Net, NetEvent, OnlineConfig, ResultLine, Role};
use crate::online_race::Stage;
use crate::*;
use ob_world::race::EXPLORE_REGION;
use ob_net::JoinCode;
use ob_net_proto::{Activity, FinishStatus, RaceMode, RacePhase, RaceSetup, RaceValue};
use ob_presence::RemotePlayers;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// The loopback tests' slots: at most [`ONLINE_SLOTS`] of them at once (each holds a `Game` and paces it on the wall
/// clock). They need no more apart than that: every server binds port 0 and every client and game has its own folder;
/// the fixed LAN-discovery port is answered by the first server that gets it and no test joins through it. (They used
/// to run one at a time, which left the other test threads waiting on this lock for most of the online tests' 800 s.)
/// The Online-off tests do not need a slot: they read the per-thread counters, which only their own game bumps.
pub(super) static SERIAL: Slots = Slots::new(ONLINE_SLOTS);

/// How many loopback runs go at once: the gate's test threads (`RUST_TEST_THREADS=6`), so a run with more threads
/// does not hold more games (and their memory) than the gate does.
const ONLINE_SLOTS: usize = 6;

/// A counting lock: `lock` waits for one of `max` slots; the guard gives it back. Called like a `Mutex<()>`'s `lock`.
pub(super) struct Slots {
    used: std::sync::Mutex<usize>,
    freed: std::sync::Condvar,
    max: usize,
}

pub(super) struct Slot<'a>(&'a Slots);

impl Slots {
    const fn new(max: usize) -> Slots {
        Slots { used: std::sync::Mutex::new(0), freed: std::sync::Condvar::new(), max }
    }
    pub(super) fn lock(&self) -> Result<Slot<'_>, std::sync::PoisonError<Slot<'_>>> {
        // A test that holds the settings alone runs with no other game test beside it, so it needs no slot; and a
        // slot's other holders may be waiting for a shared hold it excludes (the 2026-12-18 hang).
        assert!(
            !ob_game::test_isolation::is_exclusive(),
            "a test holding test_isolation::exclusive() must not take an online slot (it deadlocks with the slots' holders)"
        );
        ob_game::test_isolation::ONLINE_SLOTS_HERE.with(|h| h.set(h.get() + 1));
        let mut used = self.used.lock().unwrap_or_else(|e| e.into_inner());
        while *used >= self.max {
            used = self.freed.wait(used).unwrap_or_else(|e| e.into_inner());
        }
        *used += 1;
        Ok(Slot(self))
    }
}

impl Drop for Slot<'_> {
    fn drop(&mut self) {
        ob_game::test_isolation::ONLINE_SLOTS_HERE.with(|h| h.set(h.get().saturating_sub(1)));
        *self.0.used.lock().unwrap_or_else(|e| e.into_inner()) -= 1;
        self.0.freed.notify_one();
    }
}

fn names() -> Vec<String> {
    vec!["350Z".into(), "COROLLA".into(), "240SX".into()]
}

pub(super) fn start_server() -> (ob_server::ServerHandle, JoinCode) {
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.countdown_us = 600_000;
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

pub(super) fn car_at(x: f32) -> LocalCar {
    LocalCar {
        position: [x, 0.0, 0.0],
        orientation: [0.0, 0.0, 0.0, 1.0],
        velocity: [20.0, 0.0, 0.0],
        rpm: 4000.0,
        speed: 20.0,
        gear: 2,
        throttle: 0.5,
        lights: 1,
        activity: Activity::FreeRoam,
        ..Default::default()
    }
}

pub(super) struct Bot {
    pub(super) net: Net,
    pub(super) players: RemotePlayers,
    pub(super) events: Vec<NetEvent>,
    t0: Instant,
}

impl Bot {
    /// A bot around a `Net` the caller made (a host with a server of its own configuration, #754).
    pub(super) fn from_net(net: Net, players: RemotePlayers) -> Bot {
        Bot { net, players, events: Vec::new(), t0: Instant::now() }
    }
    pub(super) fn join(name: &str, code: &JoinCode, car: u16) -> Bot {
        let (net, rx) = Net::connect_bot(name, *code, car, 0x112233, names(), None, None).unwrap();
        let mut players = RemotePlayers::default();
        players.attach(rx);
        Bot { net, players, events: Vec::new(), t0: Instant::now() }
    }
    pub(super) fn pump(&mut self, car: Option<&LocalCar>) {
        let ev = self.net.poll();
        self.events.extend(ev);
        self.net.tick(car);
        self.players.step(self.t0.elapsed().as_secs_f64());
    }
}

/// A game hosting a room with its server inside (a host bot: its server's death is the host game dying), the server
/// ready to hand the room over (#719).
pub(super) fn hosting(name: &str) -> (Bot, JoinCode) {
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut s = ob_server::Server::new(SocketAddr::new(lo, 0));
    s.discovery = None;
    s.max_per_ip = 16;
    s.config.prepare_handover = true;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().unwrap();
    let code = h.join_code(lo);
    let text = code.to_text();
    let (net, rx) = Net::connect_bot(name, code, 0, 0, names(), Some((h, lo)), Some(text)).unwrap();
    let mut players = RemotePlayers::default();
    players.attach(rx);
    let mut host = Bot { net, players, events: Vec::new(), t0: Instant::now() };
    assert!(run(&mut [&mut host], 10, |b| b[0].net.link == Link::Online), "{name} hosts");
    (host, code)
}

/// Ticks every bot at 60 Hz until `done` or `secs` pass.
pub(super) fn run(bots: &mut [&mut Bot], secs: u64, mut done: impl FnMut(&mut [&mut Bot]) -> bool) -> bool {
    let mut end = Wait::secs(secs);
    let mut x = 0.0f32;
    while !end.out() {
        x += 0.33;
        for b in bots.iter_mut() {
            b.pump(Some(&car_at(x)));
        }
        if done(bots) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(16));
    }
    false
}

/// #785 end to end: what the other player sees of a jump. Ann drives, jumps 12 m sideways (a restart on the grid
/// beside it: too short for the receiver's own teleport guess, only Ann's epoch says it), pauses, then jumps 800 m
/// (a World Map jump). Every pose Bob draws is on the old road or at the new place, never in between; the pause
/// reaches Bob with the pose.
#[test]
fn a_jump_reaches_the_other_player_as_a_snap_never_a_glide() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    let mut a = Bot::join("Ann", &code, 0);
    assert!(run(&mut [&mut a], 10, |b| b[0].net.link == Link::Online), "ann joined");
    let mut b = Bot::join("Bob", &code, 1);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].net.link == Link::Online && x[0].net.player_count() == 2));
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].players.drawn().count() == 1), "bob sees ann");
    // Ann's drive, by phase: (seconds, lane y, x offset, activity). 20 m/s along x throughout but the pause.
    let phases = [(1.5, 0.0, 0.0, Activity::FreeRoam), (1.5, 12.0, 0.0, Activity::FreeRoam), (0.6, 12.0, 0.0, Activity::Paused), (1.5, 12.0, 800.0, Activity::FreeRoam)];
    let mut x = 0.0f32;
    let (mut drawn, mut paused_seen, mut far_seen) = (0, false, false);
    for (secs, y, dx, activity) in phases {
        let mut end = Wait::secs_f(f64::from(secs));
        while !end.out() {
            let moving = activity != Activity::Paused;
            if moving {
                x += 0.33;
            }
            let car = LocalCar {
                position: [x + dx, y, 0.0],
                velocity: [if moving { 20.0 } else { 0.0 }, 0.0, 0.0],
                activity,
                ..car_at(0.0)
            };
            a.pump(Some(&car));
            b.pump(Some(&car_at(-50.0)));
            if let Some(d) = b.players.drawn().next() {
                let [px, py, _] = d.pose.position;
                drawn += 1;
                // Sideways: the old lane (y 0) or the new one (y 12), nothing between.
                assert!(py.abs() < 0.5 || (py - 12.0).abs() < 0.5, "drawn between the lanes at y = {py} (x {px})");
                // Along: behind Ann's newest place on the old road, or at least 800 m on.
                let far = px > 400.0;
                assert!(!far || px >= 800.0 - 0.5, "drawn between the places at x = {px}");
                far_seen |= far;
                paused_seen |= d.pose.activity == Activity::Paused as u8;
            }
            std::thread::sleep(Duration::from_millis(16));
        }
    }
    assert!(drawn > 100 && paused_seen && far_seen, "drawn {drawn}, the pause seen {paused_seen}, the new place seen {far_seen}");
    drop((a, b));
    server.stop();
}

#[test]
fn two_clients_see_each_other_and_run_a_sprint_to_the_results() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    let mut a = Bot::join("Ann", &code, 0);
    assert!(run(&mut [&mut a], 10, |b| b[0].net.link == Link::Online), "ann joined");
    let mut b = Bot::join("Bob", &code, 1);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].net.link == Link::Online && x[0].net.player_count() == 2));
    assert!(a.net.is_host() && !b.net.is_host(), "the first one in hosts");

    // Poses arrive through ob-presence, with the name and car.
    assert!(
        run(&mut [&mut a, &mut b], 10, |x| x[0].players.drawn().count() == 1 && x[1].players.drawn().count() == 1),
        "both see the other"
    );
    let seen: Vec<_> = b.players.drawn().collect();
    assert_eq!((seen[0].name.as_str(), seen[0].car.as_deref()), ("Ann", Some("350Z")));
    assert!(seen[0].pose.lights.head() && seen[0].pose.position[0] > 0.0);

    // The sprint: only the host picks.
    b.net.pick_sprint(4021);
    assert!(
        run(&mut [&mut a, &mut b], 5, |x| x[1].events.iter().any(|e| matches!(e, NetEvent::Notice(_)))),
        "bob is not the host"
    );
    a.net.pick_sprint(4021);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Load { setup, .. } if *setup == RaceSetup::sprint(4021))))));
    a.net.race_ready();
    b.net.race_ready();
    let mut go = None;
    assert!(run(&mut [&mut a, &mut b], 10, |x| {
        go = x[0].events.iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
        go.is_some() && x[1].events.iter().any(|e| matches!(e, NetEvent::Go { .. }))
    }));
    // Wait for the go time on the server clock, then finish: Ann 70 s, Bob 65 s are not believable in a test
    // (the server checks a finish is not from the future), so both finish a little after the green.
    let go = go.unwrap();
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[0].net.server_time_us() >= go + 1_500_000));
    a.net.finish(1_400);
    b.net.finish(1_200);
    let mut res: Vec<ResultLine> = Vec::new();
    assert!(run(&mut [&mut a, &mut b], 10, |x| {
        for k in x.iter() {
            if !k.events.iter().any(|e| matches!(e, NetEvent::Results { .. })) {
                return false;
            }
        }
        if let Some(NetEvent::Results { lines, .. }) =
            x[0].events.iter().find(|e| matches!(e, NetEvent::Results { .. }))
        {
            res = lines.clone();
        }
        true
    }));
    assert_eq!(res.len(), 2);
    assert_eq!(
        (res[0].name.as_str(), res[0].place, res[0].status, res[0].time_ms),
        ("Bob", 1, FinishStatus::Finished, Some(1200))
    );
    assert_eq!((res[1].name.as_str(), res[1].place, res[1].time_ms), ("Ann", 2, Some(1400)));

    // The same two hosts, the next races on the generic protocol: a lapped circuit ranked by time, then a drift ranked
    // by score (highest first), then a report of the wrong kind that the server refuses.
    let circuit = RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 };
    let r = race_two(&mut a, &mut b, circuit, RaceValue::Time(1_900), RaceValue::Time(1_700));
    assert_eq!(
        r.iter().map(|l| (l.name.as_str(), l.place, l.value)).collect::<Vec<_>>(),
        vec![("Bob", 1, Some(RaceValue::Time(1_700))), ("Ann", 2, Some(RaceValue::Time(1_900)))]
    );
    let drift = RaceSetup { mode: RaceMode::Drift, track: 4300, laps: 1, options: 0 };
    let r = race_two(&mut a, &mut b, drift, RaceValue::Score(8_000), RaceValue::Score(2_500));
    assert_eq!(
        r.iter().map(|l| (l.name.as_str(), l.place, l.value)).collect::<Vec<_>>(),
        vec![("Ann", 1, Some(RaceValue::Score(8_000))), ("Bob", 2, Some(RaceValue::Score(2_500)))]
    );
    let (na, nb) = (a.events.len(), b.events.len());
    a.net.pick_race(drift);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[0].events[na..].iter().any(|e| matches!(e, NetEvent::Load { .. }))
        && x[1].events[nb..].iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    a.net.race_ready();
    b.net.race_ready();
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[1].events[nb..].iter().any(|e| matches!(e, NetEvent::Go { .. }))));
    // (The server checks the kind first, so the report is refused at once, even before the green.)
    let nb = b.events.len();
    b.net.finish_value(RaceValue::Time(5_000));
    assert!(
        run(&mut [&mut a, &mut b], 10, |x| x[1].events[nb..].iter().any(|e| matches!(e, NetEvent::Notice(_)))),
        "a time in a score race is refused"
    );
    drop((a, b));
    server.stop();
}

/// Both bots race `setup` on a server that has no track data: the host picks, both load and go, Ann reports `ann` and
/// Bob `bob` a little after the green, and the results lines come back.
fn race_two(a: &mut Bot, b: &mut Bot, setup: RaceSetup, ann: RaceValue, bob: RaceValue) -> Vec<ResultLine> {
    let (na, nb) = (a.events.len(), b.events.len());
    a.net.pick_race(setup);
    assert!(run(&mut [a, b], 10, |x| x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Load { setup: s, .. } if *s == setup)))), "{setup:?} loads");
    a.net.race_ready();
    b.net.race_ready();
    let mut go = None;
    assert!(run(&mut [a, b], 10, |x| {
        go = x[0].events[na..].iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
        go.is_some() && x[1].events[nb..].iter().any(|e| matches!(e, NetEvent::Go { .. }))
    }));
    let go = go.unwrap();
    assert!(run(&mut [a, b], 10, |x| x[0].net.server_time_us() >= go + 2_000_000));
    a.net.finish_value(ann);
    b.net.finish_value(bob);
    let mut res = Vec::new();
    let find = |k: &Bot, from: usize| {
        k.events[from..].iter().find_map(|e| match e {
            NetEvent::Results { lines, setup: s } if *s == setup => Some(lines.clone()),
            _ => None,
        })
    };
    assert!(run(&mut [a, b], 10, |x| {
        let (ra, rb) = (find(x[0], na), find(x[1], nb));
        if let (Some(l), Some(_)) = (ra, rb) {
            res = l;
            true
        } else {
            false
        }
    }));
    res
}

/// A room takes eight players (the race grid's eight slots) and no more: eight bots join, see each other, run a
/// sprint to the results, and a ninth is refused with a message that names the room and the number.
#[test]
fn a_room_holds_eight_players_and_refuses_the_ninth() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // Nine bots share the loopback address: the server's per-address limits (8 connections, a burst of 8 handshakes)
    // are lifted so the room's limit is the one tested.
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.countdown_us = 600_000;
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.max_per_ip = 32;
    s.limits.handshake_burst = 32;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let server = s.start().expect("server starts");
    let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut bots: Vec<Bot> = Vec::new();
    for i in 0..8 {
        bots.push(Bot::join(&format!("P{i}"), &code, (i % 3) as u16));
        let mut all: Vec<&mut Bot> = bots.iter_mut().collect();
        assert!(run(&mut all, 10, |x| x.last().unwrap().net.link == Link::Online), "player {i} joined");
    }
    let mut all: Vec<&mut Bot> = bots.iter_mut().collect();
    assert!(run(&mut all, 10, |x| x.iter().all(|b| b.net.player_count() == 8 && b.players.drawn().count() == 7)), "all eight see seven others");
    let mut ninth = Bot::join("P8", &code, 0);
    let mut all: Vec<&mut Bot> = bots.iter_mut().collect();
    all.push(&mut ninth);
    assert!(run(&mut all, 10, |x| matches!(x.last().unwrap().net.link, Link::Closed(_))), "the ninth is refused");
    drop(all);
    assert!(matches!(&ninth.net.link, Link::Closed(m) if m == "the room is full (8 players at most)"), "{:?}", ninth.net.link);
    // The eight race: everyone loads, the green comes, all finish, eight lines in the results, eight distinct places.
    bots[0].net.pick_sprint(4021);
    let mut all: Vec<&mut Bot> = bots.iter_mut().collect();
    assert!(run(&mut all, 10, |x| x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Load { .. })))));
    for b in all.iter_mut() {
        b.net.race_ready();
    }
    let mut go = None;
    assert!(run(&mut all, 10, |x| {
        go = x[0].events.iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
        go.is_some() && x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Go { .. })))
    }));
    let go = go.unwrap();
    assert!(run(&mut all, 10, |x| x[0].net.server_time_us() >= go + 1_500_000));
    for (i, b) in all.iter_mut().enumerate() {
        b.net.finish(1_000 + 100 * i as u32);
    }
    let mut lines = 0;
    assert!(run(&mut all, 10, |x| {
        if x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Results { .. }))) {
            if let Some(NetEvent::Results { lines: l, .. }) = x[0].events.iter().find(|e| matches!(e, NetEvent::Results { .. })) {
                lines = l.len();
            }
            return true;
        }
        false
    }));
    assert_eq!(lines, 8);
    drop(all);
    drop(ninth);
    drop(bots);
    server.stop();
}

#[test]
fn a_leaver_disappears_for_the_others() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    let mut a = Bot::join("Ann", &code, 0);
    let mut b = Bot::join("Bob", &code, 1);
    assert!(
        run(&mut [&mut a, &mut b], 10, |x| x[0].players.drawn().count() == 1),
        "Bob drawn for Ann: {} players known, link {:?}/{:?}, ann {:?}, bob {:?}",
        a.players.len(),
        a.net.link,
        b.net.link,
        a.events,
        b.events
    );
    b.net.client().close();
    assert!(
        run(&mut [&mut a], 10, |x| x[0].players.drawn().count() == 0 && x[0].net.player_count() == 1),
        "Bob gone for Ann: {} drawn, {} players, link {:?}, ann {:?}",
        a.players.drawn().count(),
        a.net.player_count(),
        a.net.link,
        a.events
    );
    drop((a, b));
    server.stop();
}

/// The real game as host, a bot joining it: free roam together, the pick, the load, the held race, the finish and
/// the results, then back in free roam.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_game_hosts_a_sprint_with_a_bot() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ob-online-e2e-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    };
    game.online_net_begin(cfg);
    let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
    // The host is in its own room first, so the bot is the guest.
    for _ in 0..1000 {
        game.step_for(1.0 / 60.0).unwrap();
        if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online), "the host is online");
    let mut bot = Bot::join("Guest", &code, 2);
    let mut pump = |game: &mut Game, bot: &mut Bot, secs: f32, mut done: &mut dyn FnMut(&Game, &Bot) -> bool| -> bool {
        let mut end = Wait::secs_f(f64::from(secs));
        while !end.out() {
            game.step_for(1.0 / 60.0).unwrap();
            bot.pump(Some(&car_at(5.0)));
            if done(game, bot) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        false
    };
    assert!(pump(&mut game, &mut bot, 20.0, &mut |g, b| g.online.active()
        && g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)
        && b.players.drawn().count() == 1));
    assert!(game.online_play.net.as_ref().unwrap().is_host());
    // The pause menu offers Online Race to the host.
    let menu = game.icon_menu(MenuKind::ExplorePause);
    assert!(
        matches!(&menu, Mode::Menu(Menu::Icons(m, _)) if m.options.iter().any(|o| o.action == Action::OnlineRace))
    );
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    game.online_play.net.as_ref().unwrap().pick_sprint(u32::from(track));
    assert!(pump(&mut game, &mut bot, 30.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    bot.net.race_ready();
    assert!(pump(&mut game, &mut bot, 20.0, &mut |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    let Stage::Armed { go_at_us, .. } = game.online_play.stage else { unreachable!() };
    // Held on the grid until the go time is near: the race clock does not run.
    let clock = |g: &Game| if let Mode::Race(r) = &g.mode { r.timing.clock } else { f32::NAN };
    let c0 = clock(&game);
    assert!(pump(&mut game, &mut bot, 3.0, &mut |_, _| false) || true);
    let held = matches!(game.online_play.stage, Stage::Armed { .. });
    if held {
        assert_eq!(clock(&game), c0, "the race waits for the go time");
    }
    assert!(pump(&mut game, &mut bot, 30.0, &mut |g, _| g.online_play.stage == Stage::Running));
    // Finish (the server believes no time from the future): wait for the go time and a little more.
    // This game hosts with its own track data, so its server also refuses a time under the track's minimum lap time:
    // an implausible 2 s is turned down for the bot; the real finish waits for that minimum.
    let min_ms = game.online_track_table().min_race_ms(&RaceSetup::sprint(u32::from(track))).expect("the track is known");
    let host_ms = min_ms.max(2_000) + 500;
    assert!(pump(&mut game, &mut bot, 60.0, &mut |g, _| g.online_play.net.as_ref().unwrap().server_time_us()
        >= go_at_us + u64::from(host_ms) * 1000 + 1_500_000));
    if min_ms > 2_500 {
        let nb = bot.events.len();
        bot.net.finish(2_000);
        assert!(pump(&mut game, &mut bot, 10.0, &mut |_, b| b.events[nb..].iter().any(|e| matches!(e, NetEvent::Notice(_)))));
    }
    assert!(game.online_race_finished(host_ms as f32 / 1000.0).is_some());
    assert!(matches!(game.mode, Mode::Explore), "back in free roam");
    bot.net.finish(host_ms + 1_000);
    assert!(pump(&mut game, &mut bot, 20.0, &mut |g, b| g.online_play.results.is_some()
        && b.events.iter().any(|e| matches!(e, NetEvent::Results { .. }))));
    let (lines, _) = game.online_play.results.clone().unwrap();
    assert_eq!(lines.len(), 2);
    assert_eq!((lines[0].name.as_str(), lines[0].time_ms), ("Host", Some(host_ms)));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// What one online sprint start looked like at one display rate.
#[derive(Debug)]
pub(super) struct StartAt {
    pub(super) fps: u32,
    /// A lobby race (#751): the tick the game released the Start's countdown on, as the server time that tick stands
    /// for less the countdown's end, in microseconds (0 to a tick: released on the first tick at or after its end).
    pub(super) countdown_late_us: Option<i64>,
    /// Ticks from the tick the game learned the go time to the tick the race was released on.
    pub(super) held_ticks: u64,
    /// The seconds the race had to wait from learning the go time (as the game worked it out).
    pub(super) need_s: f64,
    /// The server clock at the first tick the race clock read 0 (green), minus the go time, in milliseconds.
    pub(super) green_err_ms: f64,
    /// The race clock at that tick.
    pub(super) clock_at_green: f32,
    /// The race clock `1 s` of ticks after the green.
    pub(super) clock_after: f32,
    /// The longest frame between learning the go time and the green, in milliseconds (the ticks of a frame are seen
    /// when it is drawn, so the green is seen up to a frame late).
    pub(super) longest_frame_ms: f64,
    /// A restarted lobby countdown (#750): the numbers of the countdowns the game followed, in order, and the one it
    /// released (only the last may be).
    pub(super) countdowns: Vec<u32>,
    pub(super) released: Option<u32>,
    /// The race's results were taken on a simulation tick (the tick's number).
    pub(super) results_tick: Option<u64>,
}

/// Hosts a race of `mode` (laps for the lapped modes) in the real game with a bot, drawing at `fps` (the world ticks on its own fixed cadence, so a
/// frame holds 0, 1 or more ticks), and records when the held race is released against the server's go time.
/// `stall_ms`: the game stops for that long right after the guest says it is ready, so the go time arrives while
/// the game is away and the frame after holds many ticks at once (as after a slow frame).
///
/// `lobby` (#751): the game hosts from the lobby's screen in the front end (no world loaded) instead of free roam,
/// stages the race, the guest marks itself ready and the host presses Start; the server's countdown then loads it.
pub(super) fn race_start_at(mode: screens::QrMode, fps: u32, stall_ms: u64, lobby: bool) -> StartAt {
    race_start_with(mode, fps, stall_ms, lobby, false)
}

/// [`race_start_at`]; with `restart` (#750, a lobby race only) the host is in the Game Room: its Start Race starts the
/// countdown, the guest takes its ready mark back (the countdown stops), marks itself ready again and the host's
/// Start Race starts a new countdown, which loads the race; after the start both end the race and the results come.
pub(super) fn race_start_with(mode: screens::QrMode, fps: u32, stall_ms: u64, lobby: bool, restart: bool) -> StartAt {
    race_start_impl(mode, fps, stall_ms, lobby, restart, Hub::No, false)
}

/// [`race_start_at`] from the Server Lobby (#773): the host enters the lobby of a real `ob-server`, makes a lobby with
/// Create lobby, a guest bot joins it on the server, marks itself ready and the host's Start Race counts down and loads
/// the race; the start is measured as for a lobby race.
pub(super) fn race_start_hub(mode: screens::QrMode, fps: u32) -> StartAt {
    race_start_impl(mode, fps, 0, true, false, Hub::Create, false)
}

/// [`race_start_hub`] with Quick match making the lobby (#776): no lobby fits, so one is made with the usual settings.
pub(super) fn race_start_quick(mode: screens::QrMode, fps: u32) -> StartAt {
    race_start_impl(mode, fps, 0, true, false, Hub::Quick, false)
}

/// [`race_start_with`]; with `challenge` (#779) the race is a player challenge from free roam: the guest bot challenges
/// the host game, the game's challenge popup (UI_OL_Challenge) opens over free roam and its Accept answers; the race
/// that loads is the challenge's. After the start both end the race: the results and the server's verdict come, the
/// results on a tick, and the game is back in free roam.
pub(super) fn race_start_run(mode: screens::QrMode, fps: u32, stall_ms: u64, lobby: bool, restart: bool, challenge: bool) -> StartAt {
    race_start_impl(mode, fps, stall_ms, lobby, restart, Hub::No, challenge)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Hub {
    No,
    Create,
    Quick,
}

/// How a wait of [`race_start_impl`] went so far.
#[derive(Clone, Copy, Default)]
struct Waited {
    looks: u32,
    real: Duration,
    /// What [`Wait`] counted of it.
    counted: Duration,
    /// The longest time between two looks: a stop of the test process, or a slow step.
    longest: Duration,
}

/// Where the host's game and its guest stand, for a wait that ran out.
fn start_words(game: &Game, bot: &Bot, w: Waited) -> String {
    let link = |n: &Net| {
        format!(
            "{:?}, me {:?}, host {}, players {}, server silent for {:?}, room race {:?}",
            n.link,
            n.me,
            n.is_host(),
            n.player_count(),
            n.client().silent_for(),
            n.room.as_ref().map(|r| r.race)
        )
    };
    format!(
        "waited {:.1} s ({:.1} s counted, {} looks, longest gap {:.2} s); the game: {}, {:?}, stage {:?}, notice {:?}, net {}; the guest: {}, last events {:?}",
        w.real.as_secs_f32(),
        w.counted.as_secs_f32(),
        w.looks,
        w.longest.as_secs_f32(),
        game.input_tag(),
        game.online_doing(),
        game.online_play.stage,
        game.online_play.notice(),
        game.online_play.net.as_ref().map_or("none".into(), link),
        link(&bot.net),
        &bot.events[bot.events.len().saturating_sub(12)..],
    )
}

fn race_start_impl(mode: screens::QrMode, fps: u32, stall_ms: u64, lobby: bool, restart: bool, hub: Hub, challenge: bool) -> StartAt {
    let dir = std::env::temp_dir().join(format!(
        "ob-online-fps-{}-{mode:?}-{fps}-{stall_ms}-{lobby}-{restart}-{hub:?}-{challenge}",
        std::process::id()
    ));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    let _hub_server: Option<ob_server::ServerHandle>;
    let mut bot = if hub != Hub::No {
        let (h, code) = super::server_lobby::server(&game);
        _hub_server = Some(h);
        let mut game2 = super::server_lobby::game_in_hub(&dir, "Host", &code);
        game2.quick.car = Some("350Z".into());
        game = game2;
        super::server_lobby::entered(&mut game);
        if hub == Hub::Quick {
            // The usual settings: the mode and four players, then the Join button with no row chosen.
            game.online_play.quick_last = ob_menus::frontend::screens::LobbyMode::from_qr(mode).map(|m| (m, Default::default()));
            // The player's own Quick Race record for the mode names the track (a track the test's game data has).
            let track = game.quick_track_select(mode, 0.0).unwrap().tracks[0].number;
            game.settings.qr[ob_menus::frontend::quick_race::race_type(mode)].track = track;
            game.lan_create_setup_named("Quick".into(), mode, Default::default()).expect("the usual settings make a lobby");
            super::lan_create::key(&mut game, Key::Right);
            super::lan_create::key(&mut game, Key::Accept);
            if matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Notice) {
                super::lan_create::key(&mut game, Key::Accept);
            }
        } else {
            super::lan_create::create_with(&mut game, Some("Hub race"), mode, false, false, 4);
        }
        let mut end = Wait::secs(10);
        while !matches!(game.mode, Mode::Menu(Menu::LanRoom(_))) {
            assert!(!end.out(), "no room");
            game.step_for(1.0 / 60.0).unwrap();
            std::thread::sleep(Duration::from_millis(5));
        }
        super::lan_create::until(&mut game, "the room's state", |g| g.online_play.net.as_ref().is_some_and(|n| n.room.is_some() && n.game_number.is_some()));
        let number = game.online_play.net.as_ref().and_then(|n| n.game_number).expect("the game's number");
        let (net, rx) = Net::connect_bot_game("Guest", code_of(&code), 2, 0x112233, names(), number).unwrap();
        let mut players = RemotePlayers::default();
        players.attach(rx);
        Bot::from_net(net, players)
    } else {
        _hub_server = None;
        if lobby {
            // The lobby query's port of this run's own (runs go side by side; no broadcast on the real one).
            let quiet = std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();
            ob_online::lan::TEST_DISCOVERY.with(|c| c.set(Some(quiet)));
            game.drop_drive();
            let now = game.now();
            game.mode = game.lan_online_open(now);
        } else {
            game.race_flow.quick_free_run = true;
            game.explore(None).unwrap();
        }
        let cfg = OnlineConfig {
            name: "Host".into(),
            role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
            rendezvous: None,
            relay: true,
            connection_file: None,
            pass: None,
        };
        game.online_net_begin(cfg);
        let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
        for _ in 0..1000 {
            game.step_for(1.0 / 60.0).unwrap();
            if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online), "the host is online");
            Bot::join("Guest", &code, 2)
    };
    let frame = Duration::from_secs_f64(1.0 / f64::from(fps));
    // Paced like the window's frame loop: each frame waits for its slot after the last one and then steps by the
    // time that really passed. A fixed step per frame on an absolute schedule would run the world faster than the
    // clock while it caught up after a slow frame (a race load), and the held start would end early in clock time.
    let mut last = Instant::now();
    let mut longest = Duration::ZERO;
    #[derive(Default)]
    struct Seen {
        arm_tick: Option<u64>,
        need_s: f64,
        run_tick: Option<u64>,
        go: u64,
        green: Option<(f64, f32)>,
        green_tick: u64,
        after: Option<f32>,
        countdown_late_us: Option<i64>,
        countdowns: Vec<u32>,
        released: Option<u32>,
        results_tick: Option<u64>,
    }
    let mut seen = Seen::default();
    let waited = std::cell::Cell::new(Waited::default());
    // What a wait that ran out found.
    let words = |g: &Game, b: &Bot| format!("{mode:?} at {fps} fps, stall {stall_ms} ms: {}", start_words(g, b, waited.get()));
    let mut play = |game: &mut Game, bot: &mut Bot, secs: f32, done: &mut dyn FnMut(&Game, &Bot, &Seen) -> bool| {
        let mut end = Wait::secs_f(f64::from(secs));
        let (began, mut looked) = (Instant::now(), Instant::now());
        waited.set(Waited::default());
        while !end.out() {
            let mut w = waited.get();
            w.looks += 1;
            w.real = began.elapsed();
            w.counted = Duration::from_secs_f32(secs).saturating_sub(end.left());
            w.longest = w.longest.max(looked.elapsed());
            looked = Instant::now();
            waited.set(w);
            if let Some(w) = (last + frame).checked_duration_since(Instant::now()) {
                std::thread::sleep(w);
            }
            let now = Instant::now();
            let elapsed = now - last;
            last = now;
            if seen.arm_tick.is_some() && seen.green.is_none() {
                longest = longest.max(elapsed);
            }
            game.step_for_each(elapsed.as_secs_f32(), |g, _| {
                let tick = g.next_tick();
                if let Some(c) = g.online_lobby_countdown() {
                    if seen.countdowns.last() != Some(&c.number) {
                        seen.countdowns.push(c.number);
                    }
                    if c.released && seen.countdown_late_us.is_none() {
                        seen.countdown_late_us = Some(g.online_tick_time_us() as i64 - c.release_us as i64);
                        seen.released = Some(c.number);
                    }
                }
                if seen.results_tick.is_none() && g.online_play.results.is_some() {
                    seen.results_tick = Some(tick);
                }
                match g.online_play.stage {
                    Stage::Armed { go_at_us, lead, arm_us, .. } if seen.arm_tick.is_none() => {
                        seen.arm_tick = Some(tick);
                        seen.go = go_at_us;
                        seen.need_s = (go_at_us as f64 - f64::from(lead) * 1.0e6 - arm_us as f64) / 1.0e6;
                    }
                    Stage::Running if seen.run_tick.is_none() => seen.run_tick = Some(tick),
                    _ => {}
                }
                if let (Mode::Race(r), Some(_)) = (&g.mode, seen.run_tick) {
                    let now = g.online_tick_time_us();
                    if seen.green.is_none() && r.timing.clock >= 0.0 {
                        seen.green = Some(((now as f64 - seen.go as f64) / 1000.0, r.timing.clock));
                        seen.green_tick = tick;
                    }
                    if seen.green.is_some() && seen.after.is_none() && tick >= seen.green_tick + 60 {
                        seen.after = Some(r.timing.clock);
                    }
                }
                Ok(())
            })
            .unwrap();
            bot.pump(Some(&car_at(5.0)));
            if done(game, bot, &seen) {
                return true;
            }
        }
        false
    };
    // In the front end the host has no car on the road for the guest to draw.
    assert!(play(&mut game, &mut bot, 30.0, &mut |g, b, _| g.online.active()
        && g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)
        && (lobby || b.players.drawn().count() == 1)), "the guest is in the room: {}", words(&game, &bot));
    let track = game.quick_track_select(mode, 0.0).unwrap().tracks[0].number;
    let kind = crate::online_race::race_mode(mode).unwrap();
    let setup = RaceSetup { mode: kind, track: u32::from(track), laps: if kind.lapped() { 2 } else { 1 }, options: 0 };
    if hub != Hub::No {
        hub_start(&mut game, &mut bot, &mut |g, b, secs, done| play(g, b, secs, &mut |g, b, _| done(g, b)));
    } else if restart {
        lobby_restart(&mut game, &mut bot, setup, &mut |g, b, secs, done| play(g, b, secs, &mut |g, b, _| done(g, b)));
    } else if lobby {
        lobby_start(&mut game, &mut bot, setup, &mut |g, b, secs, done| play(g, b, secs, &mut |g, b, _| done(g, b)));
    } else if challenge {
        challenge_accepted(&mut game, &mut bot, setup, &mut |g, b, secs, done| play(g, b, secs, &mut |g, b, _| done(g, b)));
    } else {
        game.online_play.net.as_ref().unwrap().pick_race(setup);
    }
    assert!(play(&mut game, &mut bot, 40.0, &mut |g, b, _| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))), "both load the race: {}", words(&game, &bot));
    bot.net.race_ready();
    std::thread::sleep(Duration::from_millis(stall_ms));
    assert!(play(&mut game, &mut bot, 60.0, &mut |_, _, s| s.after.is_some()), "the race started: {}", words(&game, &bot));
    if lobby {
        assert!(game.online_play.from_lobby, "the race came from the lobby");
    }
    if restart || challenge {
        // Both end the race (a believable finish needs the whole route): the results come, taken on a tick.
        game.online_report_did_not_finish();
        bot.net.did_not_finish();
        assert!(play(&mut game, &mut bot, 20.0, &mut |g, _, s| s.results_tick.is_some() && g.online_play.results.is_some()), "the results came: {}", words(&game, &bot));
    }
    if challenge {
        // Back in free roam, and the server's verdict on the challenge reaches both (nobody finished: not counted).
        assert!(matches!(game.mode, Mode::Explore), "the challenge race returns to free roam");
        let verdict = |e: &NetEvent| matches!(e, NetEvent::Challenge(ob_net_proto::ChallengeEvent::Result { .. }));
        assert!(play(&mut game, &mut bot, 10.0, &mut |g, b, _| b.events.iter().any(verdict)
            && g.online_play.challenges.racing.is_none()), "the verdict came: {}", words(&game, &bot));
        assert!(game.online_play.notice().is_some_and(|t| t.starts_with("Challenge not counted")), "{:?}", game.online_play.notice());
    }
    let (green_err_ms, clock_at_green) = seen.green.unwrap();
    let out = StartAt {
        fps,
        countdown_late_us: seen.countdown_late_us,
        held_ticks: seen.run_tick.unwrap() - seen.arm_tick.unwrap(),
        need_s: seen.need_s,
        green_err_ms,
        clock_at_green,
        clock_after: seen.after.unwrap(),
        longest_frame_ms: longest.as_secs_f64() * 1000.0,
        countdowns: seen.countdowns.clone(),
        released: seen.released,
        results_tick: seen.results_tick,
    };
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// A player challenge's way to a race (#779), from free roam: the guest bot challenges the host game to `setup`; the
/// game shows the original's challenge popup with the race's rows over free roam and its Accept (focused first)
/// answers; the server loads the race for the two of them only.
pub(super) fn challenge_accepted(
    game: &mut Game,
    bot: &mut Bot,
    setup: RaceSetup,
    play: &mut dyn FnMut(&mut Game, &mut Bot, f32, &mut dyn FnMut(&Game, &Bot) -> bool) -> bool,
) {
    use ob_net_proto::{ChallengeEvent, ChallengeRace, Direction};
    assert!(game.online_play.net.as_ref().unwrap().challenges_on(), "the host's join took challenges");
    assert!(bot.net.challenges_on(), "the bot's join took challenges");
    assert!(game.challenge_offered(), "the pause menu offers Challenge");
    let host = game.online_play.net.as_ref().unwrap().me.unwrap();
    let race = ChallengeRace { mode: setup.mode, track: setup.track, laps: setup.laps, direction: Direction::Forward };
    bot.net.challenge(host, race);
    assert!(
        play(game, bot, 10.0, &mut |g, b| matches!(g.mode, Mode::Menu(Menu::PlayerChallenge(..)))
            && b.events.iter().any(|e| matches!(e, NetEvent::Challenge(ChallengeEvent::Sent { .. })))),
        "the challenge popup opens over free roam and the bot is told it went out"
    );
    let Mode::Menu(Menu::PlayerChallenge(p, under)) = &game.mode else { unreachable!() };
    assert!(matches!(**under, Mode::Explore));
    assert_eq!(p.name, "Guest");
    assert_eq!(p.rows.laps, setup.mode.lapped().then_some(setup.laps));
    assert!(p.accept_focused(), "Accept is focused first");
    // The popup holds free roam as the pause does: the server may load the race.
    assert_eq!(game.online_activity(), Activity::Paused);
    assert!(bot.events.iter().any(|e| matches!(e, NetEvent::Challenge(ChallengeEvent::Sent { .. }))), "the bot was told it went out");
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Explore), "the popup closed");
}

/// The lobby's way to a race (#751), from a host on the lobby's screen with a guest bot: the game enters the lobby
/// (the room learns it can be loaded there), stages the race, the guest marks itself ready, the host presses Start
/// (the Game Room's Start calls the same), and the server's countdown loads it: until the race is loaded and held.
pub(super) fn lobby_start(
    game: &mut Game,
    bot: &mut Bot,
    setup: RaceSetup,
    play: &mut dyn FnMut(&mut Game, &mut Bot, f32, &mut dyn FnMut(&Game, &Bot) -> bool) -> bool,
) {
    use ob_net_proto::{Access, LobbySetup, LobbyState};
    game.online_lobby_enter();
    let me_loadable = |g: &Game| {
        let n = g.online_play.net.as_ref().unwrap();
        n.room.as_ref().is_some_and(|r| r.players.iter().any(|p| Some(p.id) == n.me && p.activity.loadable()))
    };
    assert!(play(game, bot, 10.0, &mut |g, _| me_loadable(g)), "the room knows the lobby's screen can be loaded");
    game.online_lobby_stage(LobbySetup { name: "Lobby race".into(), race: setup, max_players: 8, access: Access::Open });
    assert!(
        play(game, bot, 10.0, &mut |g, _| g.online_play.net.as_ref().unwrap().room.as_ref().and_then(|r| r.lobby.as_ref()).is_some_and(|l| l.setup.race == setup)),
        "the race is staged"
    );
    bot.net.set_ready(true);
    let bot_id = bot.net.me.unwrap();
    assert!(
        play(game, bot, 10.0, &mut |g, _| g.online_play.net.as_ref().unwrap().room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == bot_id && p.state == LobbyState::Ready))),
        "the guest is ready"
    );
    game.online_lobby_start();
    assert!(play(game, bot, 10.0, &mut |g, _| g.online_lobby_countdown().is_some()), "the Start's countdown runs");
    assert!(
        play(game, bot, 40.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
            && matches!(g.online_play.stage, Stage::Ready { .. })
            && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))),
        "the lobby's race is loaded and held"
    );
    // The Waiting panel's rows: both racers in grid order; the host is loaded.
    let rows = game.online_waiting_rows();
    assert_eq!(rows.len(), 2, "{rows:?}");
    assert_eq!(rows.iter().map(|r| r.number).collect::<Vec<_>>(), vec![1, 2]);
    assert!(rows.iter().any(|r| r.name == "Host"), "{rows:?}");
}

/// The Server Lobby's way to a race (#773): the host is in the Game Room of the lobby it made on the server, the guest
/// bot joined it and marks itself ready, the host's Start Race counts down and loads the race: until it is loaded and held.
fn hub_start(
    game: &mut Game,
    bot: &mut Bot,
    play: &mut dyn FnMut(&mut Game, &mut Bot, f32, &mut dyn FnMut(&Game, &Bot) -> bool) -> bool,
) {
    use ob_net_proto::LobbyState;
    let bot_id = bot.net.me.unwrap_or(0);
    assert!(play(game, bot, 15.0, &mut |_, b| b.net.me.is_some()), "the guest is in the room");
    let bot_id = bot.net.me.unwrap_or(bot_id);
    assert!(
        play(game, bot, 15.0, &mut |g, _| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)),
        "both players are in the room"
    );
    bot.net.set_ready(true);
    assert!(
        play(game, bot, 10.0, &mut |g, _| g.online_play.net.as_ref().unwrap().room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == bot_id && p.state == LobbyState::Ready))),
        "the guest is ready"
    );
    {
        let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode else { panic!("in the Game Room") };
        r.focus = ob_menus::frontend::screens::RoomFocus::Button;
    }
    assert!(game.lan_room_view().can_start, "Start Race is open");
    game.menu_key(Key::Accept).unwrap();
    assert!(play(game, bot, 10.0, &mut |g, _| g.online_lobby_countdown().is_some()), "the Start's countdown runs");
    assert!(
        play(game, bot, 40.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
            && matches!(g.online_play.stage, Stage::Ready { .. })
            && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))),
        "the lobby's race is loaded and held"
    );
}

fn code_of(text: &str) -> JoinCode {
    JoinCode::parse(text).expect("the server's code")
}

/// The Game Room's way to a race with a restarted countdown (#750): the host in the room, the race staged, the guest
/// ready; Start Race (the room's button) starts a countdown; the guest takes its mark back, which stops it; the guest
/// marks itself ready again and Start Race starts a new one (a new number), which loads the race.
pub(super) fn lobby_restart(
    game: &mut Game,
    bot: &mut Bot,
    setup: RaceSetup,
    play: &mut dyn FnMut(&mut Game, &mut Bot, f32, &mut dyn FnMut(&Game, &Bot) -> bool) -> bool,
) {
    use ob_net_proto::{Access, LobbySetup, LobbyState};
    let now = game.now();
    let car = game.quick.car.clone();
    game.lan_room_open(Box::new(screens::LanLobby::new(now)), now);
    game.quick.car = car;
    let me_loadable = |g: &Game| {
        let n = g.online_play.net.as_ref().unwrap();
        n.room.as_ref().is_some_and(|r| r.players.iter().any(|p| Some(p.id) == n.me && p.activity.loadable()))
    };
    assert!(play(game, bot, 10.0, &mut |g, _| me_loadable(g)), "the room knows the Game Room can be loaded");
    game.online_lobby_stage(LobbySetup { name: "Lobby race".into(), race: setup, max_players: 8, access: Access::Open });
    assert!(
        play(game, bot, 10.0, &mut |g, _| g.online_play.net.as_ref().unwrap().lobby().is_some_and(|l| l.setup.race == setup)),
        "the race is staged"
    );
    let bot_id = bot.net.me.unwrap();
    let guest = |g: &Game| {
        g.online_play.net.as_ref().unwrap().room.as_ref().and_then(|r| r.players.iter().find(|p| p.id == bot_id)).map(|p| p.state)
    };
    bot.net.set_ready(true);
    assert!(play(game, bot, 10.0, &mut |g, _| guest(g) == Some(LobbyState::Ready)), "the guest is ready");
    let start = |g: &mut Game| {
        let Mode::Menu(Menu::LanRoom(r)) = &mut g.mode else { panic!("in the Game Room") };
        r.focus = ob_menus::frontend::screens::RoomFocus::Button;
        assert!(g.lan_room_view().can_start, "Start Race is open");
        g.menu_key(Key::Accept).unwrap();
    };
    start(game);
    assert!(play(game, bot, 10.0, &mut |g, _| g.online_lobby_countdown().is_some()), "the first countdown runs");
    let first = game.online_lobby_countdown().unwrap().number;
    assert!(game.lan_room_view().countdown.is_some(), "the room shows Race Countdown");
    bot.net.set_ready(false);
    assert!(play(game, bot, 10.0, &mut |g, _| g.online_lobby_countdown().is_none()), "the countdown stopped");
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "no race was loaded");
    bot.net.set_ready(true);
    assert!(play(game, bot, 10.0, &mut |g, _| guest(g) == Some(LobbyState::Ready)), "ready again");
    start(game);
    assert!(
        play(game, bot, 10.0, &mut |g, _| g.online_lobby_countdown().is_some_and(|c| c.number != first)),
        "a new countdown"
    );
    assert!(
        play(game, bot, 40.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
            && matches!(g.online_play.stage, Stage::Ready { .. })
            && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))),
        "the race is loaded and held"
    );
}

/// The held start of an online race is the same at every display rate: the race is released on the tick the go
/// time falls on (its length in ticks is the wait, whatever the frames did), the green comes at the go time, and the
/// race clock reads the same afterwards.
pub(super) fn the_start_is_the_same_at_every_rate(mode: screens::QrMode) {
    // A slow frame as the go time arrives (the last run): the ticks the next frame catches up on stand for the time
    // before it.
    let runs = start_runs(mode, &[(30, 0, false), (60, 0, false), (120, 0, false), (200, 0, false), (60, 400, false)]);
    check_starts(mode, &runs);
}

/// Start runs of `mode` at (fps, stall ms, from the lobby): independent (each its own game, server and folder), so
/// they go side by side, each in its own thread holding a slot of its own (the caller holds none, so it never waits
/// on a slot its runs need). The results come in the order asked.
pub(super) fn start_runs(mode: screens::QrMode, runs: &[(u32, u64, bool)]) -> Vec<StartAt> {
    std::thread::scope(|s| {
        let runs: Vec<_> = runs
            .iter()
            .map(|&(fps, stall_ms, lobby)| {
                s.spawn(move || {
                    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                    race_start_at(mode, fps, stall_ms, lobby)
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    })
}

/// The checks of one start against its go time, and every run's race clock against the first run's.
pub(super) fn check_starts(mode: screens::QrMode, runs: &[StartAt]) {
    for r in runs {
        eprintln!("{mode:?} {r:?}");
        // The wait in whole ticks: the one the go time falls in (a tick is 1/60 s on average; the native pattern
        // alternates 30, 29, 31 of 1/1800 s, so allow a tick of slack).
        let ticks = r.held_ticks as f64;
        // The server's default countdown leaves the start scene room: the race is held a while before it starts.
        assert!(r.need_s >= 1.0, "{} fps: only {:.3} s to hold: the countdown is shorter than the start scene", r.fps, r.need_s);
        assert!((ticks - r.need_s * 60.0).abs() <= 1.5, "{} fps: held {ticks} ticks for {:.3} s", r.fps, r.need_s);
        // The green on the server clock: the moment the green tick stands for (the clock less the time not yet
        // ticked), less how far past zero the race clock already was on that tick, is the go time to within the
        // tick the release falls on (it is released on the first tick that reaches the go time, so never before it)
        // and 5 ms for the clock sync and the 1/1800 s steps of the tick pattern. Not the frame: the ticks follow
        // the clock whatever the frames do, a slow frame included.
        let green = r.green_err_ms - f64::from(r.clock_at_green) * 1000.0;
        let late = 1000.0 / 60.0 + 5.0;
        assert!(
            (-5.0..=late).contains(&green),
            "{} fps (longest frame {:.1} ms): green {green:.1} ms from the go time (allowed -5..{late:.1})",
            r.fps,
            r.longest_frame_ms
        );
        // The clock at green is within a tick of zero, and a second of ticks later it reads the same everywhere.
        assert!(r.clock_at_green.abs() <= 1.0 / 60.0 + 1e-3, "{} fps: clock {}", r.fps, r.clock_at_green);
        assert!(
            (r.clock_after - runs[0].clock_after).abs() <= 1.0 / 60.0 + 1e-3,
            "{} fps: clock {}",
            r.fps,
            r.clock_after
        );
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_sprint_starts_the_same_at_30_60_120_and_200_fps() {
    the_start_is_the_same_at_every_rate(screens::QrMode::Sprint);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_circuit_starts_the_same_at_30_60_120_and_200_fps() {
    the_start_is_the_same_at_every_rate(screens::QrMode::Circuit);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_url_race_starts_the_same_at_30_60_120_and_200_fps() {
    the_start_is_the_same_at_every_rate(screens::QrMode::Url);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_street_x_race_starts_the_same_at_30_60_120_and_200_fps() {
    the_start_is_the_same_at_every_rate(screens::QrMode::StreetX);
}

/// A drag's staging and start lights are the common countdown (the original has no staging or Christmas tree of its
/// own: docs/formats/career-2.md): the held start is released on the tick the go time falls on, at every display rate,
/// and the race clock's green (the lights' end) is on the go time.
/// #779: a player challenge from free roam (a circuit, laps 2) starts the same at every display rate: released on the
/// go time's tick, green at the go time, the race clock the same a second later; the results come on a tick and the
/// game is back in free roam with the server's verdict.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_player_challenge_starts_and_ends_the_same_at_30_60_120_and_200_fps() {
    let runs: Vec<StartAt> = std::thread::scope(|s| {
        let runs: Vec<_> = [(30, 0), (60, 0), (120, 0), (200, 0), (60, 400)]
            .into_iter()
            .map(|(fps, stall)| {
                s.spawn(move || {
                    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
                    race_start_run(screens::QrMode::Circuit, fps, stall, false, false, true)
                })
            })
            .collect();
        runs.into_iter().map(|r| r.join().unwrap_or_else(|e| std::panic::resume_unwind(e))).collect()
    });
    check_starts(screens::QrMode::Circuit, &runs);
    for r in &runs {
        assert!(r.results_tick.is_some(), "{} fps: the results on a tick", r.fps);
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_drag_staging_and_start_lights_fall_on_the_same_step_at_30_60_120_and_200_fps() {
    the_start_is_the_same_at_every_rate(screens::QrMode::Drag);
}

/// Both games finish a drag run: `blown` the host's engine blows after the green (the original's racer status 8: the
/// race is over for it with no finish time), else the host's game jumps the light (the test driver's forced false
/// start, before the green). The bot finishes. Both results lists, the host's own and the bot's, show the host as
/// "did not finish" with no time, after the bot's finish.
fn a_drag_racer_who_did_not_finish(blown: bool) {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = host_with_bot(if blown { "drag-blown" } else { "drag-false-start" });
    let track = game.quick_track_select(screens::QrMode::Drag, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Drag, track: u32::from(track), laps: 1, options: 0 };
    game.online_play.net.as_ref().unwrap().pick_race(setup);
    assert!(play_until(&mut game, &mut bot, 60.0, |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { setup: s, .. } if *s == setup))));
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    let Stage::Armed { go_at_us, .. } = game.online_play.stage else { unreachable!() };
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running));
    let clock = |g: &Game| if let Mode::Race(r) = &g.mode { r.timing.clock } else { f32::NAN };
    if blown {
        assert!(play_until(&mut game, &mut bot, 30.0, |g, _| clock(g) >= 0.5), "the green has passed");
        let t = clock(&game);
        let Mode::Race(r) = &mut game.mode else { unreachable!() };
        r.racers.me.dropped = Some(8);
        r.racers.me.finished = Some(t);
        assert!(game.online_race_finished(t).is_some(), "the blown engine ends the race for the game");
    } else {
        assert!(clock(&game) < 0.0, "before the green");
        assert!(matches!(game.online_report_did_not_finish(), crate::update::Flow::Stop));
    }
    assert!(matches!(game.mode, Mode::Explore), "back in free roam");
    assert_eq!(game.online_play.stage, Stage::DidNotFinish);
    // The bot finishes once a believable time has passed (the host's server knows the track's shortest time).
    let min_ms = game.online_track_table().min_race_ms(&setup).expect("the track is known");
    let bot_ms = min_ms.max(2_000) + 500;
    assert!(play_until(&mut game, &mut bot, 90.0, |g, _| g.online_play.net.as_ref().unwrap().server_time_us()
        >= go_at_us + u64::from(bot_ms) * 1000 + 1_500_000));
    let nb = bot.events.len();
    bot.net.finish(bot_ms);
    assert!(play_until(&mut game, &mut bot, 30.0, |g, b| g.online_play.results.is_some()
        && b.events[nb..].iter().any(|e| matches!(e, NetEvent::Results { .. }))));
    let shown = |lines: &[ResultLine]| -> Vec<(String, u8, FinishStatus, Option<u32>)> {
        lines.iter().map(|l| (l.name.clone(), l.place, l.status, l.time_ms)).collect()
    };
    let want = vec![
        ("Guest".to_string(), 1, FinishStatus::Finished, Some(bot_ms)),
        ("Host".to_string(), 2, FinishStatus::DidNotFinish, None),
    ];
    assert_eq!(shown(&game.online_play.results.clone().unwrap().0), want, "the game's own list");
    let theirs = bot.events[nb..].iter().find_map(|e| if let NetEvent::Results { lines, .. } = e { Some(lines.clone()) } else { None });
    assert_eq!(shown(&theirs.unwrap()), want, "the other game's list");
    assert_eq!(game.online_play.stage, Stage::None, "the results end the wait");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_blown_engine_in_an_online_drag_is_a_did_not_finish_in_both_results_lists() {
    a_drag_racer_who_did_not_finish(true);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_false_start_in_an_online_drag_is_a_did_not_finish_in_both_results_lists() {
    a_drag_racer_who_did_not_finish(false);
}

/// A real game hosting in its own room with a bot guest in it, both drawn (the games' tests below start from here).
pub(super) fn host_with_bot(tag: &str) -> (Game, Bot, std::path::PathBuf) {
    let dir = std::env::temp_dir().join(format!("ob-online-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    };
    game.online_net_begin(cfg);
    let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
    for _ in 0..1000 {
        game.step_for(1.0 / 60.0).unwrap();
        if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut bot = Bot::join("Guest", &code, 2);
    let mut end = Wait::secs(30);
    while !end.out() {
        game.step_for(1.0 / 60.0).unwrap();
        bot.pump(Some(&car_at(5.0)));
        if game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2) && bot.players.drawn().count() == 1 {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2), "both are in the room");
    (game, bot, dir)
}

/// Steps the game and the bot at 60 Hz for up to `secs` or until `done`.
pub(super) fn play_until(game: &mut Game, bot: &mut Bot, secs: f32, mut done: impl FnMut(&mut Game, &mut Bot) -> bool) -> bool {
    let mut end = Wait::secs_f(f64::from(secs));
    while !end.out() {
        game.step_for(1.0 / 60.0).unwrap();
        bot.pump(Some(&car_at(5.0)));
        if done(game, bot) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    false
}

/// The host's pause menu, "Online Race": the mode strip with the five modes that race online, the track list, the
/// options of the race (laps and direction, nothing of the single-player field), and the room is told the pick. Back
/// walks the same way out, to the pause menu.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_pause_menu_picks_a_circuit_with_its_laps() {
    use ob_menus::frontend::options::RowId;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = host_with_bot("menu");
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    game.act(Action::OnlineRace, MenuKind::ExplorePause).unwrap();
    let strip = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Icons(m, MenuKind::QrMode)) => Some(m.options.iter().map(|o| o.action).collect::<Vec<_>>()),
        _ => None,
    };
    assert_eq!(
        strip(&game).expect("the mode strip"),
        vec![
            Action::QrMode(screens::QrMode::Circuit),
            Action::QrMode(screens::QrMode::Sprint),
            Action::QrMode(screens::QrMode::Drag),
            Action::QrMode(screens::QrMode::Drift),
            Action::QrMode(screens::QrMode::StreetX),
            Action::QrMode(screens::QrMode::Url),
        ],
        "the modes that race online, in the strip's own order"
    );
    // Back out the same way it came: the track list, the mode strip, the pause menu.
    game.act(Action::QrMode(screens::QrMode::Circuit), MenuKind::QrMode).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::QuickRace(_))), "the circuit track list");
    game.menu_key(Key::Back).unwrap();
    assert!(strip(&game).is_some(), "Back from the track list: the mode strip");
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::ExplorePause))), "Back from the strip: the pause menu");
    assert!(!game.online_play.picking);
    // Again, to the end: Circuit, its first track, laps up by one.
    game.act(Action::OnlineRace, MenuKind::ExplorePause).unwrap();
    game.act(Action::QrMode(screens::QrMode::Circuit), MenuKind::QrMode).unwrap();
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::QrOptions(o)) = &game.mode else { panic!("the options screen, not {}", "another") };
    assert!(o.online);
    let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Circuit);
    let rows = o.rows(&game.game_data.career, &game.settings.qr[ty], true);
    assert!(
        rows.iter().all(|r| matches!(r.id, RowId::QrDirection | RowId::QrLaps)) && rows.iter().any(|r| r.id == RowId::QrLaps),
        "only the rows an online race has: {:?}",
        rows.iter().map(|r| r.id).collect::<Vec<_>>()
    );
    game.settings.qr[ty].lap_ko = true;
    let laps = game.settings.qr[ty].laps;
    // The Laps row is the first enabled row after Direction (if any): walk to it.
    for _ in 0..2 {
        let Mode::Menu(Menu::QrOptions(o)) = &game.mode else { unreachable!() };
        let rows = o.rows(&game.game_data.career, &game.settings.qr[ty], true);
        if rows.get(o.selected).is_some_and(|r| r.id == RowId::QrLaps) {
            break;
        }
        game.menu_key(Key::Down).unwrap();
    }
    game.menu_key(Key::Right).unwrap();
    let want = if laps >= 10 { 1 } else { laps + 1 };
    assert_eq!(game.settings.qr[ty].laps, want, "Right raises the laps");
    game.menu_key(Key::Accept).unwrap();
    assert!(!game.online_play.picking);
    // The room is told: the bot sees a circuit with those laps (Lap KO is not part of an online race).
    let mut setup = None;
    assert!(play_until(&mut game, &mut bot, 60.0, |_, b| {
        setup = b.events.iter().find_map(|e| if let NetEvent::Load { setup, .. } = e { Some(*setup) } else { None });
        setup.is_some()
    }));
    let setup = setup.unwrap();
    assert_eq!((setup.mode, u16::from(setup.laps)), (RaceMode::Circuit, want));
    assert!(play_until(&mut game, &mut bot, 60.0, |g, _| matches!(g.mode, Mode::Race(_))), "the host loads it too");
    let Mode::Race(r) = &game.mode else { unreachable!() };
    assert_eq!(u16::from(r.laps as u8), want, "the race runs those laps");
    assert!(r.route.loops, "a circuit");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Each racer starts on its own grid slot (the humans in the server's racer order): a game that joined second takes
/// slot 1, and its car stands where the track's second slot is.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_guest_game_starts_on_its_own_grid_slot() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    let mut ann = Bot::join("Ann", &code, 0);
    assert!(run(&mut [&mut ann], 10, |b| b[0].net.link == Link::Online));
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    game.online_net_begin(OnlineConfig { name: "Guest".into(), role: Role::Join(ob_net::JoinTarget::Direct(code)), rendezvous: None, relay: true, connection_file: None, pass: None });
    assert!(play_until(&mut game, &mut ann, 30.0, |g, _| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)));
    assert!(!game.online_play.net.as_ref().unwrap().is_host());
    let track = game.quick_track_select(screens::QrMode::Circuit, 0.0).unwrap().tracks[0].number;
    ann.net.pick_race(RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 2, options: 0 });
    assert!(play_until(&mut game, &mut ann, 60.0, |g, _| matches!(g.online_play.stage, Stage::Ready { .. })));
    let Mode::Race(r) = &game.mode else { panic!("in the race") };
    assert!(r.route.grid.len() > 1, "the track has more than one slot");
    assert_eq!(r.grid_slot, 1, "second in the server's list: the second slot");
    let (at, _) = r.route.grid[1];
    let car = game.sim.drive.as_ref().unwrap().state.position;
    assert!(car.truncate().distance(at.truncate()) < 1.0, "the car stands on slot 1: {car:?} vs {at:?}");
    drop(ann);
    drop(game);
    server.stop();
}

/// The live order follows the others' poses: a bot driving the route ahead of the host is first, the host second;
/// once the host is across the line first (its own finish time earlier), the order reads the other way and the place
/// at the line is the first.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_live_order_follows_the_others_poses() {
    use crate::online_race::ME;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir) = host_with_bot("order");
    let track = game.quick_track_select(screens::QrMode::Circuit, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 2, options: 0 };
    game.online_play.net.as_ref().unwrap().pick_race(setup);
    assert!(play_until(&mut game, &mut bot, 60.0, |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    let (road, z, start_at, len) = {
        let Mode::Race(r) = &game.mode else { unreachable!() };
        (r.route.road.clone(), r.route.grid[0].0.z, r.route.start_at, r.route.road.length)
    };
    let bot_id = game.online_play.net.as_ref().unwrap().others()[0].0;
    // The bot waits a little before the start line until the green (laps count from there), then drives two laps and
    // stops behind the finish; the host stands still. Its speed is one the server believes: it takes a racer out of
    // the room that is too fast (150 m/s) or jumps too often. A step is short as well, so a stall of the machine does
    // not make it jump.
    const GRID_M: f32 = 20.0;
    const SPEED: f32 = 120.0;
    const STEP_M: f32 = 5.0;
    let way = GRID_M + 2.0 * len + 50.0;
    let driven = std::cell::Cell::new(0.0f32);
    let pump = |b: &mut Bot, speed: f32| {
        let p = road.point_at((start_at + len - GRID_M + driven.get()) % len);
        let mut car = car_at(0.0);
        car.position = [p.x, p.y, z];
        (car.speed, car.velocity) = (speed, [speed, 0.0, 0.0]);
        b.pump(Some(&car));
        let out = b.events.iter().find(|e| matches!(e, NetEvent::Notice(n) if n.contains("Removed")));
        assert!(out.is_none(), "the server took the bot out after {} m: {out:?}", driven.get());
    };
    bot.net.race_ready();
    let green = |g: &Game| {
        g.online_play.stage == Stage::Running
            && g.online_play.go_at_us.is_some_and(|t| g.online_play.net.as_ref().unwrap().server_time_us() >= t)
    };
    assert!(play_until_with(&mut game, &mut bot, 60.0, |_, b| pump(b, 0.0), |g| green(g)), "the race went green");
    let mut last = Instant::now();
    let done = play_until_with(
        &mut game,
        &mut bot,
        // 50 s of driving; a fully loaded machine was seen to take a quarter of a second for a step.
        900.0,
        |_, b| {
            let dt = std::mem::replace(&mut last, Instant::now()).elapsed().as_secs_f32();
            driven.set((driven.get() + (SPEED * dt).min(STEP_M)).min(way));
            pump(b, if driven.get() < way { SPEED } else { 0.0 });
        },
        |g| driven.get() >= way && g.online_play.order.runs.get(&bot_id).is_some_and(|r| r.finished.is_some()),
    );
    assert!(done, "the bot's two laps were seen");
    let o = &game.online_play.order;
    assert_eq!(o.order, vec![bot_id, ME], "the bot is ahead, the host second");
    assert_eq!(o.me_place, Some(2));
    // The host crosses its own line at an earlier race time than the bot did: it is first at the line.
    if let Mode::Race(r) = &mut game.mode {
        r.racers.me.finished = Some(0.5);
    }
    assert!(play_until(&mut game, &mut bot, 10.0, |g, _| g.online_play.order.at_line.is_some()));
    assert_eq!(game.online_play.order.order, vec![ME, bot_id]);
    assert_eq!(game.online_play.order.at_line, Some(1));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Like [`play_until`] with the bot's pose chosen by `drive` (called once per step before the check).
fn play_until_with(
    game: &mut Game,
    bot: &mut Bot,
    secs: f32,
    mut drive: impl FnMut(&mut Game, &mut Bot),
    mut done: impl FnMut(&mut Game) -> bool,
) -> bool {
    let mut end = Wait::secs_f(f64::from(secs));
    while !end.out() {
        game.step_for(1.0 / 60.0).unwrap();
        drive(game, bot);
        if done(game) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    false
}

#[test]
fn the_order_ranks_finishers_by_time_then_the_rest_by_progress() {
    use crate::online_race::rank_racers;
    // Two across the line (the earlier time first), then by laps done.
    let runs = [(1, 2.0, None), (2, 3.0, Some(95.0)), (3, 2.5, None), (4, 3.0, Some(90.0))];
    assert_eq!(rank_racers(&runs), vec![4, 2, 3, 1]);
    assert_eq!(rank_racers(&[]), Vec::<u32>::new());
    assert_eq!(crate::online_race::ordinal(1), "1st");
    assert_eq!(crate::online_race::ordinal(2), "2nd");
    assert_eq!(crate::online_race::ordinal(3), "3rd");
    assert_eq!(crate::online_race::ordinal(4), "4th");
    assert_eq!(crate::online_race::ordinal(11), "11th");
    assert_eq!(crate::online_race::ordinal(12), "12th");
}

/// A game hosting a sprint with a bot guest, both loaded and the race running (the green has passed on the server).
fn running_sprint(tag: &str) -> (Game, Bot, std::path::PathBuf, u16, u64) {
    let (mut game, mut bot, dir) = host_with_bot(tag);
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    game.online_play.net.as_ref().unwrap().pick_sprint(u32::from(track));
    assert!(play_until(&mut game, &mut bot, 30.0, |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    let Stage::Armed { go_at_us, .. } = game.online_play.stage else { unreachable!() };
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running));
    (game, bot, dir, track, go_at_us)
}

/// The game's own server holds a finish against the ground covered (it has the track's length from the game's data):
/// a guest that reports a believable time without having driven is flagged in the results. With no track data the
/// check would be off (`ob-server`'s own test covers that), so a flag here shows the game fills `ServerConfig::tracks`.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_game_hosted_server_checks_the_ground_covered() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, track, go_at_us) = running_sprint("progress");
    let min_ms = game.online_track_table().min_race_ms(&RaceSetup::sprint(u32::from(track))).expect("the track is known");
    let ms = min_ms.max(2_000) + 500;
    assert!(play_until(&mut game, &mut bot, 60.0, |g, _| g.online_play.net.as_ref().unwrap().server_time_us()
        >= go_at_us + u64::from(ms) * 1000 + 1_500_000));
    bot.net.finish(ms + 1_000);
    assert!(game.online_race_finished(ms as f32 / 1000.0).is_some());
    assert!(play_until(&mut game, &mut bot, 20.0, |_, b| b.events.iter().any(|e| matches!(e, NetEvent::Results { .. }))));
    let lines = bot.events.iter().find_map(|e| if let NetEvent::Results { lines, .. } = e { Some(lines.clone()) } else { None }).unwrap();
    let guest = lines.iter().find(|l| l.name == "Guest").expect("the guest is listed");
    assert_eq!(guest.status, FinishStatus::Finished);
    assert!(guest.flagged, "a finish with no ground covered is flagged: {lines:?}");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host's pause menu lists the players the server removed for flagged results and lets one back in: keyboard
/// (Accept, Back) and the pause menu's entry only while there is somebody to let in; the player can then join again.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_host_lets_a_removed_player_back_in_from_the_pause_menu() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, _track, _go) = running_sprint("letin");
    let has_entry = |g: &Game| matches!(&g.icon_menu(MenuKind::ExplorePause),
        Mode::Menu(Menu::Icons(m, _)) if m.options.iter().any(|o| o.action == Action::LetBackIn));
    assert!(!has_entry(&game), "nobody was removed: no entry");
    // The guest claims a speed no car reaches, over several seconds: flagged three times, more than a second apart.
    let mut fast = car_at(5.0);
    fast.speed = 400.0;
    fast.velocity = [400.0, 0.0, 0.0];
    let mut end = Wait::secs(60);
    let mut host_told = false;
    while !end.out() && !host_told {
        game.step_for(1.0 / 60.0).unwrap();
        bot.pump(Some(&fast));
        host_told = game.online_play.net.as_ref().is_some_and(|n| n.barred() == ["guest"]);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(host_told, "the host is told whom the server removed");
    assert!(bot.events.iter().any(|e| matches!(e, NetEvent::Notice(t) if t.contains("Removed from the room"))));
    assert!(has_entry(&game), "the pause menu offers it");
    // Open the list, back out, open again.
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    game.act(Action::LetBackIn, MenuKind::ExplorePause).unwrap();
    let Mode::Menu(Menu::Icons(m, MenuKind::RemovedPlayers)) = &game.mode else { panic!("the list of removed players") };
    assert_eq!(m.options.iter().map(|o| o.action).collect::<Vec<_>>(), vec![Action::LetBackInPlayer(0)]);
    assert_eq!(m.extra[0].iter().map(|e| e.1.as_str()).collect::<Vec<_>>(), vec!["guest"], "titled with the name");
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::ExplorePause))), "Back: the pause menu");
    game.act(Action::LetBackIn, MenuKind::ExplorePause).unwrap();
    game.menu_key(Key::Accept).unwrap();
    // Accept plays the strip's FORWARD first, then acts.
    for _ in 0..120 {
        if !matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::RemovedPlayers))) {
            break;
        }
        game.step_for(1.0 / 60.0).unwrap();
    }
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::ExplorePause))), "the pause menu again");
    let mut told = false;
    let mut end = Wait::secs(20);
    while !end.out() && !told {
        game.step_for(1.0 / 60.0).unwrap();
        told = game.online_play.net.as_ref().is_some_and(|n| n.barred().is_empty());
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(told, "the server cleared the list");
    assert!(!has_entry(&game), "nobody left to let in: the entry is gone");
    // The player joins again.
    drop(bot);
    let code = JoinCode::parse(game.online_play.net.as_ref().unwrap().code.as_deref().unwrap()).unwrap();
    let mut again = Bot::join("Guest", &code, 2);
    assert!(play_until(&mut game, &mut again, 30.0, |g, b| b.net.link == Link::Online
        && g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)));
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

/// With Online off nothing opens a socket: no `Net`, no network attempt, in the game and in building its menus.
#[test]
fn online_off_makes_no_network_attempt() {
    let before = ob_net::network_attempts_here();
    let keys = ob_net::player_key::key_store_uses_here();
    assert!(OnlineConfig::from_vars(|_| None).is_none());
    let p = crate::online_race::OnlinePlay::default();
    assert!(p.net.is_none());
    let v = screens::explore_pause_menu_online(false, false, false, true, false);
    assert!(v.iter().all(|o| o.action != Action::OnlineRace), "the native list is unchanged");
    assert_eq!(ob_net::network_attempts_here(), before);
    assert_eq!(ob_net::player_key::key_store_uses_here(), keys, "no verified-play key is read or made");
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_game_without_online_ticks_without_a_network_attempt() {
    let before = ob_net::network_attempts_here();
    let keys = ob_net::player_key::key_store_uses_here();
    let mut game = Game::new().unwrap();
    game.online_net_start();
    for _ in 0..30 {
        game.step_for(1.0 / 60.0).unwrap();
    }
    assert!(game.online_play.net.is_none());
    assert_eq!(ob_net::network_attempts_here(), before, "no socket was opened");
    assert_eq!(ob_net::player_key::key_store_uses_here(), keys, "no verified-play key was read or made");
}

/// A player busy in a career race, a shop or a shop scene is never pulled into the host's online race: its game does
/// not load it, its screen and its career stay as they were, the server leaves it out of the load and tells the room
/// (#767), the race runs with the others at once (the results list only them), and back in free roam the same player
/// loads the next one.
fn busy_guest_sits_out(enter: impl Fn(&mut Game), busy_still: impl Fn(&Game) -> bool) {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.countdown_us = 600_000;
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let server = s.start().expect("server starts");
    let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let mut ann = Bot::join("Ann", &code, 0);
    assert!(run(&mut [&mut ann], 10, |b| b[0].net.link == Link::Online));
    let mut cid = Bot::join("Cid", &code, 1);
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.profile = Some(Profile::new("Guest"));
    game.explore(None).unwrap();
    game.online_net_begin(OnlineConfig { name: "Guest".into(), role: Role::Join(ob_net::JoinTarget::Direct(code)), rendezvous: None, relay: true, connection_file: None, pass: None });
    let mut step = |game: &mut Game, ann: &mut Bot, cid: &mut Bot| {
        game.step_for(1.0 / 60.0).unwrap();
        ann.pump(Some(&car_at(5.0)));
        cid.pump(Some(&car_at(9.0)));
        std::thread::sleep(Duration::from_millis(8));
    };
    let mut end = Wait::secs(30);
    while !end.out() && !game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 3) {
        step(&mut game, &mut ann, &mut cid);
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 3), "all three are in the room");
    enter(&mut game);
    assert!(busy_still(&game), "the guest is busy");
    // The busy guest's game tells the room (a `step` also pumps the host and the third player); its message and the
    // host's pick travel on different connections, so the pick waits until the host's room state shows it.
    let mut n = 0;
    while n < 1200 {
        let me = game.online_play.net.as_ref().and_then(|n| n.me);
        if ann.net.room.as_ref().is_some_and(|r| r.players.iter().any(|p| Some(p.id) == me && !p.activity.loadable())) {
            break;
        }
        step(&mut game, &mut ann, &mut cid);
        n += 1;
    }
    let me = game.online_play.net.as_ref().and_then(|n| n.me).expect("joined");
    let told = ann.net.room.as_ref().and_then(|r| r.players.iter().find(|p| p.id == me).map(|p| p.activity));
    assert!(told.is_some_and(|a| !a.loadable()), "the host sees the guest busy: {told:?}");
    let before = format!("{:?}", game.profile);
    let track = game.quick_track_select(screens::QrMode::Circuit, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 2, options: 0 };
    let (na, nc) = (ann.events.len(), cid.events.len());
    ann.net.pick_race(setup);
    let (mut go, mut loaded) = (None, false);
    let mut end = Wait::secs(30);
    while !end.out() && go.is_none() {
        step(&mut game, &mut ann, &mut cid);
        assert_eq!(game.online_play.stage, Stage::None, "the busy guest is not pulled in");
        assert!(busy_still(&game), "its screen is untouched");
        if !loaded && ann.events[na..].iter().any(|e| matches!(e, NetEvent::Load { .. })) && cid.events[nc..].iter().any(|e| matches!(e, NetEvent::Load { .. })) {
            loaded = true;
            ann.net.race_ready();
            cid.net.race_ready();
        }
        go = ann.events[na..].iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
    }
    let go = go.expect("the race goes ahead without the guest");
    let load = ann.events[na..].iter().find_map(|e| if let NetEvent::Load { racers, .. } = e { Some(racers.clone()) } else { None });
    assert!(load.is_some_and(|r| !r.contains(&me)), "the guest is not in the load");
    assert!(
        ann.events[na..].iter().any(|e| matches!(e, NetEvent::SatOut { name, activity, .. } if name == "Guest" && Some(*activity) == told)),
        "the host is told the guest sat out and why"
    );
    let mut end = Wait::secs(10);
    while !end.out() && ann.net.server_time_us() < go + 2_000_000 {
        step(&mut game, &mut ann, &mut cid);
    }
    ann.net.finish_value(RaceValue::Time(1_900));
    cid.net.finish_value(RaceValue::Time(2_100));
    let mut lines = Vec::new();
    let mut end = Wait::secs(20);
    while !end.out() && lines.is_empty() {
        step(&mut game, &mut ann, &mut cid);
        lines = ann.events[na..]
            .iter()
            .find_map(|e| if let NetEvent::Results { lines, .. } = e { Some(lines.clone()) } else { None })
            .unwrap_or_default();
    }
    assert_eq!(lines.len(), 2, "only the racers are listed: {lines:?}");
    assert_eq!(lines.iter().filter(|l| l.status == FinishStatus::Finished).count(), 2);
    assert_eq!(game.online_play.stage, Stage::None);
    assert!(busy_still(&game));
    assert_eq!(format!("{:?}", game.profile), before, "the guest's career is untouched");

    // Back in free roam it joins the next race (once the room knows it is back).
    game.explore(None).unwrap();
    let mut n = 0;
    while n < 1200 && !ann.net.room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == me && p.activity.loadable())) {
        step(&mut game, &mut ann, &mut cid);
        n += 1;
    }
    let nc = cid.events.len();
    ann.net.pick_race(setup);
    let mut end = Wait::secs(60);
    while !end.out() && !matches!(game.online_play.stage, Stage::Ready { .. }) {
        step(&mut game, &mut ann, &mut cid);
        if cid.events[nc..].iter().any(|e| matches!(e, NetEvent::Load { .. })) {
            cid.net.race_ready();
        }
    }
    assert!(matches!(game.online_play.stage, Stage::Ready { .. }), "joins the next race from free roam");
    drop((ann, cid, game));
    server.stop();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_guest_in_a_career_race_is_not_pulled_into_the_online_race() {
    busy_guest_sits_out(
        |g| {
            let race = g
                .game_data
                .career
                .stage_events(&g.game_data.root, 1)
                .iter()
                .find(|e| {
                    e.kind == career::EventKind::Circuit
                        && g.game_data.career.tracks.get(&e.races[0].0).is_some_and(|t| t.region == EXPLORE_REGION)
                })
                .map(|e| e.index)
                .expect("a city circuit");
            g.start_race(race, false, false).unwrap();
        },
        |g| matches!(g.mode, Mode::Race(_)) && g.race_flow.event.is_some(),
    );
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_guest_in_a_shop_is_not_pulled_into_the_online_race() {
    busy_guest_sits_out(
        |g| g.mode = g.icon_menu(MenuKind::Graphics),
        |g| matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::Graphics))),
    );
}

/// A shop's drive-in scene plays out on its own in a few seconds, so it is checked at the load itself: while it
/// plays the game is busy, and a load that arrives then is not answered.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_guest_in_a_shop_scene_is_not_pulled_into_the_online_race() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.explore(None).unwrap();
    let n = game.game_data.career.shops.len();
    assert!((0..n).any(|i| game.start_shop_scene(ob_sim::shop_scene::SceneKind::Enter, i)), "a shop scene starts");
    assert!(game.sim.scene.is_some() && !game.online_free_roam(), "busy while the scene plays");
    let track = game.quick_track_select(screens::QrMode::Circuit, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Circuit, track: u32::from(track), laps: 2, options: 0 };
    game.online_event(NetEvent::Load { setup, racers: vec![1, 2] });
    assert_eq!(game.online_play.stage, Stage::None, "the load is not answered");
    assert!(game.sim.scene.is_some(), "the scene plays on");
}

/// The busy test: what counts as free roam.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn only_free_roam_and_its_pause_can_be_loaded_into_a_race() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.explore(None).unwrap();
    assert!(game.online_free_roam());
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    assert!(game.online_free_roam(), "the pause menu over free roam");
    game.mode = game.icon_menu(MenuKind::Graphics);
    assert!(!game.online_free_roam(), "a shop");
}

/// A stranger burns the hosted game's code: the host is told the new code and keeps its own connection.
#[test]
fn the_host_is_told_when_its_code_is_renewed() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.discovery = None;
    s.accept_long_codes = false;
    // All tries come from 127.0.0.1 here; through a relay they would come from one address too.
    s.limits = ob_net::Limits { failures_per_address: 100, ..ob_net::Limits::default() };
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().unwrap();
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let own = h.join_code(lo);
    let text = own.to_text();
    let (mut net, _rx) =
        Net::connect("Host", own, 0, 0, vec!["CAR".into()], Some((h, lo)), Some(text.clone())).unwrap();
    let mut end = Wait::secs(10);
    while net.link != Link::Online && !end.out() {
        net.poll();
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    assert_eq!(net.link, Link::Online);
    let ob_net::Auth::Secret(sec) = own.auth else { panic!() };
    for i in 1..=ob_net::pake::MAX_FAILURES {
        let wrong = JoinCode::with_secret(own.addr, ob_net::Secret::from_bits(sec.bits() ^ i));
        assert!(ob_net::discovery::probe(&wrong).is_err());
    }
    let mut notice = None;
    let mut end = Wait::secs(10);
    while notice.is_none() && !end.out() {
        notice = net.poll().into_iter().find_map(|e| match e {
            NetEvent::Notice(t) if t.starts_with("Code renewed") => Some(t),
            _ => None,
        });
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let notice = notice.expect("the host is told");
    assert!(notice.contains("(5 failed tries)"), "{notice}");
    let new = net.code.clone().unwrap();
    assert_ne!(new, text);
    assert!(notice.contains(&new), "{notice}");
    assert_eq!(net.link, Link::Online, "the host's own connection stays");
    net.close();
}


/// The host's game dies in free roam: the other two games carry on on the successor's server, in the same room, with the
/// same names (#719). The host is a game with its server inside; its server stops answering without a word.
#[test]
fn the_session_goes_on_when_the_host_game_dies_in_free_roam() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut s = ob_server::Server::new(SocketAddr::new(lo, 0));
    s.discovery = None;
    s.max_per_ip = 16;
    s.config.prepare_handover = true;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().unwrap();
    let code = h.join_code(lo);
    let text = code.to_text();
    let (hn, hrx) = Net::connect("Host", code, 0, 0, names(), Some((h, lo)), Some(text)).unwrap();
    let mut players = RemotePlayers::default();
    players.attach(hrx);
    let mut host = Bot { net: hn, players, events: Vec::new(), t0: Instant::now() };
    assert!(run(&mut [&mut host], 10, |b| b[0].net.link == Link::Online));
    let mut a = Bot::join("Ann", &code, 1);
    assert!(run(&mut [&mut host, &mut a], 10, |b| b[1].net.link == Link::Online));
    // Joined: now it says where it would host (the local network's address is not known to a test).
    a.net.test_standby(ob_net::reserve_port().unwrap());
    let mut b = Bot::join("Bob", &code, 2);
    assert!(run(&mut [&mut host, &mut a, &mut b], 10, |x| {
        x[2].net.link == Link::Online && x.iter().all(|k| k.net.client().handover_ready())
    }), "everybody holds the successor's key before the host goes");
    // Ann is the successor: the only one that can be reached.
    let ann_id = a.net.me.unwrap();
    let bob_id = b.net.me.unwrap();
    host.net.test_take_server().unwrap().crash();
    drop(host);
    assert!(
        run(&mut [&mut a, &mut b], 10, |x| {
            x.iter().all(|k| k.net.link == Link::Online && k.net.player_count() == 2)
                && x[0].net.is_host()
                && x[0].events.iter().any(|e| matches!(e, NetEvent::Notice(t) if t.contains("You are hosting now")))
                && x[1].events.iter().any(|e| matches!(e, NetEvent::Notice(t) if t.contains("Ann is hosting now")))
        }),
        "back in the room: ann {:?} bob {:?}",
        a.events,
        b.events
    );
    assert_eq!((a.net.me, b.net.me), (Some(ann_id), Some(bob_id)), "the same numbers");
    let names_of = |n: &Net| {
        let mut v: Vec<String> = n.room.as_ref().unwrap().players.iter().map(|p| p.profile.name.clone()).collect();
        v.sort();
        v
    };
    assert_eq!(names_of(&a.net), vec!["Ann".to_string(), "Bob".to_string()]);
    assert_eq!(names_of(&b.net), names_of(&a.net));
    // They see each other again (poses go through the new server).
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[0].players.drawn().count() == 1 && x[1].players.drawn().count() == 1));
    assert!(a.net.server().is_some() && b.net.server().is_none());
    b.net.close();
    a.net.close();
}

/// The host's game dies in the middle of a sprint (#720): the other two games carry on on the successor's server, the
/// race keeps its go time, the one that had finished is confirmed again by its own game, the other finishes there, and
/// both get the same results with the host's car as not finished.
#[test]
fn the_sprint_goes_on_when_the_host_game_dies_mid_race() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let mut s = ob_server::Server::new(SocketAddr::new(lo, 0));
    s.discovery = None;
    s.max_per_ip = 16;
    s.config.prepare_handover = true;
    s.config.countdown_us = 600_000;
    s.config = ob_online::test_net::patient_cfg(std::mem::take(&mut s.config));
    let h = s.start().unwrap();
    let code = h.join_code(lo);
    let text = code.to_text();
    let (hn, hrx) = Net::connect("Host", code, 0, 0, names(), Some((h, lo)), Some(text)).unwrap();
    let mut players = RemotePlayers::default();
    players.attach(hrx);
    let mut host = Bot { net: hn, players, events: Vec::new(), t0: Instant::now() };
    assert!(run(&mut [&mut host], 10, |b| b[0].net.link == Link::Online));
    let mut a = Bot::join("Ann", &code, 1);
    assert!(run(&mut [&mut host, &mut a], 10, |b| b[1].net.link == Link::Online));
    a.net.test_standby(ob_net::reserve_port().unwrap());
    let mut b = Bot::join("Bob", &code, 2);
    assert!(run(&mut [&mut host, &mut a, &mut b], 10, |x| {
        x[2].net.link == Link::Online && x.iter().all(|k| k.net.client().handover_ready())
    }));
    host.net.pick_sprint(4021);
    assert!(run(&mut [&mut host, &mut a, &mut b], 10, |x| x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Load { .. })))));
    for k in [&host, &a, &b] {
        k.net.race_ready();
    }
    let mut go = None;
    assert!(run(&mut [&mut host, &mut a, &mut b], 10, |x| {
        go = x[1].events.iter().find_map(|e| if let NetEvent::Go { go_at_us } = e { Some(*go_at_us) } else { None });
        go.is_some() && x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Go { .. })))
    }));
    let go = go.unwrap();
    // Bob finishes early, at the old host; a moment later the host's game dies.
    assert!(run(&mut [&mut host, &mut a, &mut b], 10, |x| x[2].net.server_time_us() >= go + 1_200_000));
    let bob_ms = ((b.net.server_time_us() - go) / 1000) as u32;
    b.net.finish(bob_ms);
    let _ = run(&mut [&mut host, &mut a, &mut b], 1, |_| false);
    assert!(a.net.client().handover_state().race.is_some(), "the successor was told the race");
    host.net.test_take_server().unwrap().crash();
    drop(host);
    assert!(
        run(&mut [&mut a, &mut b], 10, |x| {
            x.iter().all(|k| k.net.link == Link::Online && k.net.player_count() == 2) && x[0].net.is_host()
        }),
        "back in the room: ann {:?} bob {:?}",
        a.events,
        b.events
    );
    // Ann drives on and finishes on the new host's clock, which goes on from the old one's.
    assert!(run(&mut [&mut a, &mut b], 20, |x| x[0].net.server_time_us() >= go + 7_000_000));
    let ann_ms = ((a.net.server_time_us() - go) / 1000) as u32;
    a.net.finish(ann_ms);
    assert!(
        run(&mut [&mut a, &mut b], 15, |x| x.iter().all(|k| k.events.iter().any(|e| matches!(e, NetEvent::Results { .. })))),
        "results for both: ann {:?} bob {:?}",
        a.events,
        b.events
    );
    let lines = |k: &Bot| match k.events.iter().rev().find(|e| matches!(e, NetEvent::Results { .. })) {
        Some(NetEvent::Results { lines, .. }) => lines.clone(),
        _ => unreachable!(),
    };
    let (la, lb) = (lines(&a), lines(&b));
    let sum = |l: &[ResultLine]| l.iter().map(|x| (x.name.clone(), x.place, x.status, x.time_ms, x.flagged)).collect::<Vec<_>>();
    assert_eq!(sum(&la), sum(&lb), "one list");
    // The host's car is the third line, under its name although it left the room.
    assert_eq!(
        sum(&la),
        vec![
            ("Bob".to_string(), 1, FinishStatus::Finished, Some(bob_ms), false),
            ("Ann".to_string(), 2, FinishStatus::Finished, Some(ann_ms), false),
            ("Host".to_string(), 3, FinishStatus::Left, None, false),
        ]
    );
    // Both are free to race again: the room is idle and the host's pick works.
    assert!(run(&mut [&mut a, &mut b], 5, |x| x[1].net.room.as_ref().is_some_and(|r| r.race == RacePhase::Idle)));
    b.net.close();
    a.net.close();
}

/// #779, the challenger's side through the menus: the host game's pause menu offers Challenge, the strip lists the
/// guest, the race is picked on the Online Race screens and goes to the guest only; a decline comes back as a note and
/// the menu offers Challenge again; a second challenge the guest accepts loads the race in the game.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_pause_menu_challenges_a_player_who_declines_then_accepts() {
    use ob_net_proto::ChallengeEvent;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ob-online-challenge-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    };
    game.online_net_begin(cfg);
    let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
    for _ in 0..1000 {
        game.step_for(1.0 / 60.0).unwrap();
        if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let mut bot = Bot::join("Guest", &code, 2);
    let pump = |game: &mut Game, bot: &mut Bot, secs: f32, done: &mut dyn FnMut(&Game, &Bot) -> bool| -> bool {
        let mut end = Wait::secs_f(f64::from(secs));
        while !end.out() {
            game.step_for(1.0 / 60.0).unwrap();
            bot.pump(Some(&car_at(5.0)));
            if done(game, bot) {
                return true;
            }
            std::thread::sleep(Duration::from_millis(8));
        }
        false
    };
    assert!(pump(&mut game, &mut bot, 20.0, &mut |g, _| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)
        && g.challenge_offered()));
    let guest = bot.net.me.unwrap();
    // The pause menu, its Challenge, the strip of players.
    let challenge_once = |game: &mut Game| {
        game.mode = game.icon_menu(MenuKind::ExplorePause);
        let Mode::Menu(Menu::Icons(m, _)) = &game.mode else { panic!("the pause menu") };
        assert!(m.options.iter().any(|o| o.action == Action::Challenge), "the pause menu offers Challenge");
        game.act(Action::Challenge, MenuKind::ExplorePause).unwrap();
        let Mode::Menu(Menu::Icons(m, MenuKind::ChallengePlayers)) = &game.mode else { panic!("the players strip") };
        assert_eq!(m.options.len(), 1);
        game.act(Action::ChallengePlayer(0), MenuKind::ChallengePlayers).unwrap();
        assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::QrMode))), "the race is picked next");
        assert_eq!(game.online_play.challenges.picking_for, Some(guest));
        let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Sprint);
        game.settings.qr[ty].track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
        game.online_pick_done(screens::QrMode::Sprint);
        assert!(matches!(game.mode, Mode::Explore), "back in free roam");
    };
    let offered = |b: &Bot| {
        b.events.iter().rev().find_map(|e| match e {
            NetEvent::Challenge(ChallengeEvent::Offered { challenge, race, .. }) => Some((*challenge, *race)),
            _ => None,
        })
    };
    challenge_once(&mut game);
    assert!(pump(&mut game, &mut bot, 10.0, &mut |g, b| offered(b).is_some() && g.online_play.challenges.sent.is_some()));
    let (first, race) = offered(&bot).unwrap();
    assert_eq!(race.mode, RaceMode::Sprint);
    assert!(!game.challenge_offered(), "no second challenge while one is open");
    bot.net.answer_challenge(first, false);
    assert!(pump(&mut game, &mut bot, 10.0, &mut |g, _| g.online_play.challenges.sent.is_none()));
    assert_eq!(game.online_play.notice(), Some("Guest declined your challenge"));
    bot.events.clear();
    challenge_once(&mut game);
    assert!(pump(&mut game, &mut bot, 10.0, &mut |_, b| offered(b).is_some()));
    let (second, _) = offered(&bot).unwrap();
    assert_ne!(first, second);
    bot.net.answer_challenge(second, true);
    assert!(pump(&mut game, &mut bot, 30.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
        && matches!(g.online_play.stage, Stage::Ready { .. })
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))), "the accepted challenge's race loads");
    assert_eq!(game.online_play.challenges.racing, Some(second));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// #779: with online off the pause menu has no Challenge and nothing of it is reachable.
#[test]
fn online_off_offers_no_challenge() {
    let p = crate::online_race::OnlinePlay::default();
    assert!(p.net.is_none());
    for career in [false, true] {
        let v = screens::explore_pause_menu_online(career, false, false, false, false);
        let actions = |v: &[screens::IconOption]| v.iter().map(|o| o.action).collect::<Vec<_>>();
        assert_eq!(actions(&v), actions(&screens::explore_pause_menu(career, false)), "the native list");
    }
}

/// #779: the pause menu's Challenge comes after every native item (Quit included), so a career with a room attached
/// selects and steps its pause menu as offline (`online_career`'s equality).
#[test]
fn challenge_is_listed_after_the_native_pause_items() {
    for career in [false, true] {
        let native: Vec<_> = screens::explore_pause_menu(career, false).iter().map(|o| o.action).collect();
        let v: Vec<_> = screens::explore_pause_menu_online(career, false, false, false, true).iter().map(|o| o.action).collect();
        assert_eq!(&v[..native.len()], &native[..]);
        assert_eq!(v[native.len()..], [Action::Challenge]);
    }
}
