//! Online play end to end on loopback (experimental): a server, game clients (the transport adapter, and a real
//! `Game` where the player's files are there), poses through ob-presence, and a sprint from the pick to the results.

use crate::online_net::{Link, LocalCar, Net, NetEvent, OnlineConfig, ResultLine, Role};
use crate::online_sprint::Sprint;
use crate::*;
use ob_net::JoinCode;
use ob_net_proto::{Activity, FinishStatus, RaceMode, RaceSetup, RaceValue};
use ob_presence::RemotePlayers;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

/// The tests share the process-wide attempt counter: one at a time.
static SERIAL: std::sync::Mutex<()> = std::sync::Mutex::new(());

fn names() -> Vec<String> {
    vec!["350Z".into(), "COROLLA".into(), "240SX".into()]
}

fn start_server() -> (ob_server::ServerHandle, JoinCode) {
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.countdown_us = 600_000;
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

fn car_at(x: f32) -> LocalCar {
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

struct Bot {
    net: Net,
    players: RemotePlayers,
    events: Vec<NetEvent>,
    t0: Instant,
}

impl Bot {
    fn join(name: &str, code: &JoinCode, car: u16) -> Bot {
        let (net, rx) = Net::connect(name, *code, car, 0x112233, names(), None, None).unwrap();
        let mut players = RemotePlayers::default();
        players.attach(rx);
        Bot { net, players, events: Vec::new(), t0: Instant::now() }
    }
    fn pump(&mut self, car: Option<&LocalCar>) {
        let ev = self.net.poll();
        self.events.extend(ev);
        self.net.tick(car);
        self.players.step(self.t0.elapsed().as_secs_f64());
    }
}

/// Ticks every bot at 60 Hz until `done` or `secs` pass.
fn run(bots: &mut [&mut Bot], secs: u64, mut done: impl FnMut(&mut [&mut Bot]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    let mut x = 0.0f32;
    while Instant::now() < end {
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
    assert!(run(&mut [&mut a, &mut b], 10, |x| x.iter().all(|k| k.events.contains(&NetEvent::Load { setup: RaceSetup::sprint(4021) }))));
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
    assert!(run(&mut [a, b], 10, |x| x.iter().all(|k| k.events.contains(&NetEvent::Load { setup }))), "{setup:?} loads");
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

#[test]
fn a_leaver_disappears_for_the_others() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (server, code) = start_server();
    let mut a = Bot::join("Ann", &code, 0);
    let mut b = Bot::join("Bob", &code, 1);
    assert!(run(&mut [&mut a, &mut b], 10, |x| x[0].players.drawn().count() == 1));
    b.net.client().close();
    assert!(run(&mut [&mut a], 10, |x| x[0].players.drawn().count() == 0 && x[0].net.player_count() == 1));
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
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end {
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
    // The pause menu offers Online Sprint to the host.
    let menu = game.icon_menu(MenuKind::ExplorePause);
    assert!(
        matches!(&menu, Mode::Menu(Menu::Icons(m, _)) if m.options.iter().any(|o| o.action == Action::OnlineSprint))
    );
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    game.online_play.net.as_ref().unwrap().pick_sprint(u32::from(track));
    assert!(pump(&mut game, &mut bot, 30.0, &mut |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    bot.net.race_ready();
    assert!(pump(&mut game, &mut bot, 20.0, &mut |g, _| matches!(g.online_play.sprint, Sprint::Armed { .. })));
    let Sprint::Armed { go_at_us, .. } = game.online_play.sprint else { unreachable!() };
    // Held on the grid until the go time is near: the race clock does not run.
    let clock = |g: &Game| if let Mode::Race(r) = &g.mode { r.timing.clock } else { f32::NAN };
    let c0 = clock(&game);
    assert!(pump(&mut game, &mut bot, 3.0, &mut |_, _| false) || true);
    let held = matches!(game.online_play.sprint, Sprint::Armed { .. });
    if held {
        assert_eq!(clock(&game), c0, "the race waits for the go time");
    }
    assert!(pump(&mut game, &mut bot, 30.0, &mut |g, _| g.online_play.sprint == Sprint::Running));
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
struct StartAt {
    fps: u32,
    /// Ticks from the tick the game learned the go time to the tick the race was released on.
    held_ticks: u64,
    /// The seconds the race had to wait from learning the go time (as the game worked it out).
    need_s: f64,
    /// The server clock at the first tick the race clock read 0 (green), minus the go time, in milliseconds.
    green_err_ms: f64,
    /// The race clock at that tick.
    clock_at_green: f32,
    /// The race clock `1 s` of ticks after the green.
    clock_after: f32,
    /// The longest frame between learning the go time and the green, in milliseconds (the ticks of a frame are seen
    /// when it is drawn, so the green is seen up to a frame late).
    longest_frame_ms: f64,
}

/// Hosts a sprint in the real game with a bot, drawing at `fps` (the world ticks on its own fixed cadence, so a
/// frame holds 0, 1 or more ticks), and records when the held race is released against the server's go time.
/// `stall_ms`: the game stops for that long right after the guest says it is ready, so the go time arrives while
/// the game is away and the frame after holds many ticks at once (as after a slow frame).
fn sprint_start_at(fps: u32, stall_ms: u64) -> StartAt {
    let dir = std::env::temp_dir().join(format!("ob-online-fps-{}-{fps}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.race_flow.quick_free_run = true;
    game.explore(None).unwrap();
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host { identity: dir.join("id"), advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)), port: 0, portmap: None, status_file: None },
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
    let mut bot = Bot::join("Guest", &code, 2);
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
    }
    let mut seen = Seen::default();
    let mut play = |game: &mut Game, bot: &mut Bot, secs: f32, done: &mut dyn FnMut(&Game, &Bot, &Seen) -> bool| {
        let end = Instant::now() + Duration::from_secs_f32(secs);
        while Instant::now() < end {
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
                match g.online_play.sprint {
                    Sprint::Armed { go_at_us, lead, arm_us, .. } if seen.arm_tick.is_none() => {
                        seen.arm_tick = Some(tick);
                        seen.go = go_at_us;
                        seen.need_s = (go_at_us as f64 - f64::from(lead) * 1.0e6 - arm_us as f64) / 1.0e6;
                    }
                    Sprint::Running if seen.run_tick.is_none() => seen.run_tick = Some(tick),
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
    assert!(play(&mut game, &mut bot, 30.0, &mut |g, b, _| g.online.active()
        && g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)
        && b.players.drawn().count() == 1));
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    game.online_play.net.as_ref().unwrap().pick_sprint(u32::from(track));
    assert!(play(&mut game, &mut bot, 40.0, &mut |g, b, _| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    bot.net.race_ready();
    std::thread::sleep(Duration::from_millis(stall_ms));
    assert!(play(&mut game, &mut bot, 60.0, &mut |_, _, s| s.after.is_some()), "the race started at {fps} fps");
    let (green_err_ms, clock_at_green) = seen.green.unwrap();
    let out = StartAt {
        fps,
        held_ticks: seen.run_tick.unwrap() - seen.arm_tick.unwrap(),
        need_s: seen.need_s,
        green_err_ms,
        clock_at_green,
        clock_after: seen.after.unwrap(),
        longest_frame_ms: longest.as_secs_f64() * 1000.0,
    };
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
    out
}

/// The held start of an online sprint is the same at every display rate: the race is released on the tick the go
/// time falls on (its length in ticks is the wait, whatever the frames did), the green comes at the go time, and the
/// race clock reads the same afterwards.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_sprint_starts_the_same_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mut runs: Vec<StartAt> = [30, 60, 120, 200].into_iter().map(|fps| sprint_start_at(fps, 0)).collect();
    // A slow frame as the go time arrives: the ticks the next frame catches up on stand for the time before it.
    runs.push(sprint_start_at(60, 400));
    for r in &runs {
        eprintln!("{r:?}");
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

/// With Online off nothing opens a socket: no `Net`, no network attempt, in the game and in building its menus.
#[test]
fn online_off_makes_no_network_attempt() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let before = ob_net::network_attempts();
    assert!(OnlineConfig::from_vars(|_| None).is_none());
    let p = crate::online_sprint::OnlinePlay::default();
    assert!(p.net.is_none());
    let v = screens::explore_pause_menu_online(false, false, false);
    assert!(v.iter().all(|o| o.action != Action::OnlineSprint), "the native list is unchanged");
    assert_eq!(ob_net::network_attempts(), before);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_game_without_online_ticks_without_a_network_attempt() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let before = ob_net::network_attempts();
    let mut game = Game::new().unwrap();
    game.online_net_start();
    for _ in 0..30 {
        game.step_for(1.0 / 60.0).unwrap();
    }
    assert!(game.online_play.net.is_none());
    assert_eq!(ob_net::network_attempts(), before, "no socket was opened");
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
    let h = s.start().unwrap();
    let lo = IpAddr::V4(Ipv4Addr::LOCALHOST);
    let own = h.join_code(lo);
    let text = own.to_text();
    let (mut net, _rx) =
        Net::connect("Host", own, 0, 0, vec!["CAR".into()], Some((h, lo)), Some(text.clone())).unwrap();
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while net.link != Link::Online && std::time::Instant::now() < end {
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
    let end = std::time::Instant::now() + std::time::Duration::from_secs(10);
    while notice.is_none() && std::time::Instant::now() < end {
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

