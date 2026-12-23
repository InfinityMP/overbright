//! #786: online never writes, locks or delays a career save. The career segment of #784 (`dev::playthrough::
//! career_segment`) runs offline, then in a room with the guest's connection cut at the worst moments: in a career
//! race, in a shop, right before an autosave and in free roam. A cut is a network kill (every packet both ways
//! dropped for good), a stalled socket (dropped, then carried again) or the host's game dying with its server inside
//! (the room carries on at the successor's, #719); and once, the room's server stopping right before an autosave. The
//! guest's connection goes through a UDP wire the test cuts (`online_career::Wire`). The test's ticks give the order,
//! not the wall clock: the cut, the next tick (the save's), then the end of the connection (`online_career::Way::lose`).
//! That a silent wire ends a connection by QUIC's own idle time is a test of its own here.
//!
//! Each run must equal the offline run: per tick its state hashes and its activity (the game stays in its mode), the
//! save written at the same ticks, every save whole when written (it parses, no temporary file left), and at the end
//! every file of its data folder byte for byte. The save right after a cut is written while the cut is on and the
//! connection still open (it did not wait for the network to give up). A cut connection ends in the game with a note
//! (the reason) and the player plays on offline. With and without Durable Saves.

use super::Wait;
use super::online_busy::Room;
use super::online_career::{Cut, Fault, Lobby, Opts, Run, Wire, segment_with};
use super::online_e2e::{Bot, SERIAL, car_at};
use crate::online_race::Doing;
use ob_online::net::Link;
use std::time::Instant;

/// The first stretch of `what` from tick `from`: its first and last tick.
fn stretch(doing: &[Doing], from: usize, what: Doing, at_least: usize) -> Option<(usize, usize)> {
    let mut i = from;
    while i < doing.len() {
        if doing[i] == what {
            let mut j = i;
            while j + 1 < doing.len() && doing[j + 1] == what {
                j += 1;
            }
            if j + 1 - i >= at_least {
                return Some((i, j));
            }
            i = j + 1;
        } else {
            i += 1;
        }
    }
    None
}

/// The worst moments of the offline run, in tick order: the middle of the first career race, the middle of the first
/// shop visit, the tick before the first save written after that race (the autosave falls in the cut) and the middle
/// of the first stretch of free roam (two seconds at least) after that save.
fn worst_moments(off: &Run, cut: Cut) -> Vec<Fault> {
    let d = &off.doing;
    let race = stretch(d, 0, Doing::CareerRace, 1).expect("a career race");
    let shop = stretch(d, 0, Doing::Shop, 1).expect("a shop");
    let save = off.writes.iter().find(|w| w.tick > race.1).expect("a save after the career race").tick;
    let roam = stretch(d, save + 1, Doing::FreeRoam, 120).expect("free roam after the autosave");
    let mut v = vec![
        Fault { tick: (race.0 + race.1) / 2, phase: "career race", cut },
        Fault { tick: (shop.0 + shop.1) / 2, phase: "shop", cut },
        Fault { tick: save - 1, phase: "autosave", cut },
        Fault { tick: (roam.0 + roam.1) / 2, phase: "free roam", cut },
    ];
    v.sort_by_key(|f| f.tick);
    v.dedup_by_key(|f| f.tick);
    v
}

/// The faulted run equals the offline run, and each fault was met as #786 asks.
fn check(hz: u32, durable: bool, off: &Run, on: &Run, plan: &[Fault]) {
    let tag = format!("{hz} fps, durable saves {}", if durable { "on" } else { "off" });
    if let Some(i) = (0..off.ticks.len().min(on.ticks.len())).find(|&i| on.ticks[i] != off.ticks[i]) {
        panic!("{tag}: the state differs at tick {i}: offline {:x?}, with the faults {:x?}", off.ticks[i], on.ticks[i]);
    }
    assert_eq!(on.ticks.len(), off.ticks.len(), "{tag}: the same number of ticks");
    if let Some(i) = (0..off.doing.len()).find(|&i| on.doing[i] != off.doing[i]) {
        panic!(
            "{tag}: the game left its mode at tick {i}: offline {:?}, with the faults {:?}",
            off.doing[i], on.doing[i]
        );
    }
    assert_eq!(on.covered, off.covered, "{tag}: the same steps covered at the same bot steps");
    // The save written at the same ticks, each with the Durable Saves asked for.
    let ticks = |r: &Run| r.writes.iter().map(|w| w.tick).collect::<Vec<_>>();
    assert_eq!(ticks(on), ticks(off), "{tag}: the save written at the same ticks");
    assert!(
        on.writes.iter().chain(&off.writes).all(|w| w.durable == durable),
        "{tag}: Durable Saves {durable} in force at every write"
    );
    let names = |r: &Run| r.files.iter().map(|f| f.0.clone()).collect::<Vec<_>>();
    assert_eq!(names(on), names(off), "{tag}: the same files");
    assert!(off.files.iter().any(|f| f.1.len() > 10_000), "{tag}: the career's save is among them: {:?}", names(off));
    for (a, b) in off.files.iter().zip(&on.files) {
        assert!(a.1 == b.1, "{tag}: {} differs", a.0);
    }
    assert_eq!(on.faults.len(), plan.len(), "{tag}: every fault was met: {:?}", on.faults);
    for (i, (f, seen)) in plan.iter().zip(&on.faults).enumerate() {
        let what = format!("{tag}: {:?} in the {} (tick {})", f.cut, f.phase, f.tick);
        match f.cut {
            Cut::Kill | Cut::Stall | Cut::ServerStops => {
                let why =
                    seen.closed.as_deref().unwrap_or_else(|| panic!("{what}: the connection did not end: {seen:?}"));
                assert_eq!(seen.note.as_deref(), Some(why), "{what}: the note names why the connection ended");
            }
            Cut::HostDies => assert!(seen.carried_on, "{what}: the room carried on at the next host: {seen:?}"),
        }
        if f.phase == "autosave" {
            let w = on.writes.iter().find(|w| w.tick > f.tick).expect("the autosave");
            assert_eq!(w.tick, f.tick + 1, "{what}: the autosave is the tick after the cut");
            // A stopped server tells its players at once, so the connection may have closed before the save: that the
            // save came in the next tick is the proof there.
            let want = Some((i, true, f.cut != Cut::ServerStops));
            let got = w.during.map(|(j, cut, open)| (j, cut, open && f.cut != Cut::ServerStops));
            assert_eq!(got, want, "{what}: the save was written while the cut was on and the connection open");
        }
    }
    assert_eq!(off.attempts, 0, "{tag}: online off opened no socket");
}

/// A wire gone silent ends the connection by QUIC's idle time (the product's 6 s), with no word from either end. How long
/// it takes is not looked at: only that it ends, and why.
#[test]
fn a_silent_wire_ends_the_connection() {
    let room = Room::open_real_timing();
    let mut code = room.server.join_code(std::net::Ipv4Addr::LOCALHOST.into());
    let wire = Wire::to(code.addr);
    code.addr = wire.addr;
    let mut bot = Bot::join("Bob", &code, 2);
    let mut end = Wait::secs(40);
    while !matches!(bot.net.link, Link::Closed(_)) {
        assert!(!end.out(), "the connection outlived the silence: {:?}", bot.net.link);
        if bot.net.link == Link::Online {
            wire.set_cut(true);
        }
        bot.pump(Some(&car_at(7.0)));
        std::thread::sleep(std::time::Duration::from_millis(8));
    }
    let Link::Closed(why) = &bot.net.link else { unreachable!() };
    assert!(why.contains("connection lost"), "{why}");
}

/// The kill and the stall at each worst moment, with Durable Saves off (at 30 fps) and on (at 120 fps).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_save_is_the_offline_one_when_the_connection_is_killed_or_stalls_at_each_worst_moment() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    for (hz, durable) in [(30u32, false), (120, true)] {
        let t = Instant::now();
        let (off, _) = segment_with(hz, None, Opts { durable: Some(durable), ..Default::default() });
        let t_off = t.elapsed().as_secs_f32();
        for cut in [Cut::Kill, Cut::Stall] {
            let plan = worst_moments(&off, cut);
            let t1 = Instant::now();
            let room = Lobby::Plain(Room::open());
            let (on, room) =
                segment_with(hz, Some(room), Opts { durable: Some(durable), wire: true, faults: plan.clone() });
            eprintln!(
                "{hz} fps, durable {durable}, {cut:?}: faults {:?}; writes {:?}; seen {:?}; notes {:?} ({t_off:.1} s offline, {:.1} s faulted)",
                plan.iter().map(|f| (f.phase, f.tick)).collect::<Vec<_>>(),
                on.writes.iter().map(|w| (w.tick, w.during)).collect::<Vec<_>>(),
                on.faults.iter().map(|s| (s.fault.phase, s.closed.clone(), s.note.clone())).collect::<Vec<_>>(),
                on.notes,
                t1.elapsed().as_secs_f32()
            );
            check(hz, durable, &off, &on, &plan);
            if let Some(Lobby::Plain(Room { server, ann, cid, .. })) = room {
                drop((ann, cid));
                server.stop();
            }
        }
    }
}

/// The host's game dies at each worst moment in turn (the room carries on at its successor's each time, #719), with
/// Durable Saves on, at 60 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_save_is_the_offline_one_when_the_host_game_dies_at_each_worst_moment() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (hz, durable) = (60u32, true);
    let t = Instant::now();
    let (off, _) = segment_with(hz, None, Opts { durable: Some(durable), ..Default::default() });
    let plan = worst_moments(&off, Cut::HostDies);
    let t1 = Instant::now();
    let (on, _room) = segment_with(
        hz,
        Some(Lobby::hosted(plan.len())),
        Opts { durable: Some(durable), wire: false, faults: plan.clone() },
    );
    eprintln!(
        "{hz} fps, the host dies: faults {:?}; writes {:?}; seen {:?} ({:.1} s offline, {:.1} s faulted)",
        plan.iter().map(|f| (f.phase, f.tick)).collect::<Vec<_>>(),
        on.writes.iter().map(|w| (w.tick, w.during)).collect::<Vec<_>>(),
        on.faults.iter().map(|s| (s.fault.phase, s.carried_on, s.note.clone())).collect::<Vec<_>>(),
        t1.duration_since(t).as_secs_f32(),
        t1.elapsed().as_secs_f32()
    );
    check(hz, durable, &off, &on, &plan);
}

/// The room's server stops right before an autosave (its players are told it is closing): the guest's game says so
/// and plays on offline, its save as offline's. Durable Saves off, at 60 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_save_is_the_offline_one_when_the_server_stops_right_before_an_autosave() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (hz, durable) = (60u32, false);
    let (off, _) = segment_with(hz, None, Opts { durable: Some(durable), ..Default::default() });
    let plan: Vec<Fault> =
        worst_moments(&off, Cut::ServerStops).into_iter().filter(|f| f.phase == "autosave").collect();
    let (on, _) = segment_with(
        hz,
        Some(Lobby::Plain(Room::open())),
        Opts { durable: Some(durable), wire: false, faults: plan.clone() },
    );
    eprintln!(
        "{hz} fps, the server stops: writes {:?}; seen {:?}",
        on.writes.iter().map(|w| (w.tick, w.during)).collect::<Vec<_>>(),
        on.faults.iter().map(|s| (s.fault.phase, s.closed.clone(), s.note.clone())).collect::<Vec<_>>()
    );
    check(hz, durable, &off, &on, &plan);
}

/// A connection that ended is no session (#786): Free Nitrous Purge and Outrun Road Gap, held off while in the room,
/// are the player's own choice again a tick after the room's server stopped, and the remote players' feed is gone.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_opt_ins_held_off_online_come_back_when_the_connection_ends() {
    use ob_online::net::{Link, OnlineConfig, Role};
    use crate::*;
    use std::net::{IpAddr, Ipv4Addr};
    use std::time::Duration;
    // Free Nitrous Purge and Outrun Road Gap are the process's values in force: this test alone while it changes them
    // (docs/developing/test-determinism.md), on its own thread (a game made on another thread would wait for the
    // shared hold this one excludes), and without an online slot (nothing else runs beside it; a slot's holders may
    // wait for the shared hold this one excludes).
    ob_game::test_isolation::exclusive();
    let mut game = Game::new().unwrap();
    game.quick.car = Some("350Z".into());
    game.profile = Some(Profile::new("Guest"));
    game.explore(None).unwrap();
    let own = game.settings.enh;
    assert!(game.settings.enh.parse("enh.free_purge", "1") && game.settings.enh.parse("enh.outrun_road_gap", "1"));
    game.settings.apply_enhancements();
    let held = |g: &Game| (g.pacing.tick_settings.free_purge, g.pacing.tick_settings.outrun_road_gap);
    // One step of 0.1 s holds several ticks (a 1/60 s step may hold none: the tick clock carries the rest).
    let tick = |g: &mut Game| g.step_for(0.1).unwrap();
    tick(&mut game);
    assert_eq!(held(&game), (true, true), "the player's own choice offline");
    let mut room = Room::open();
    let code = room.server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    game.online_net_begin(OnlineConfig {
        name: "Guest".into(),
        role: Role::Join(ob_net::JoinTarget::Direct(code)),
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    });
    let mut end = Wait::secs(30);
    while !end.out() && !game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online && n.player_count() == 3) {
        tick(&mut game);
        room.pump();
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| n.player_count() == 3), "joined");
    tick(&mut game);
    assert_eq!(held(&game), (false, false), "held off in the room");
    let Room { server, ann, cid, .. } = room;
    server.stop();
    drop((ann, cid));
    let mut end = Wait::secs(20);
    while !end.out() && !game.online_play.net.as_ref().is_some_and(|n| matches!(n.link, Link::Closed(_))) {
        tick(&mut game);
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(game.online_play.net.as_ref().is_some_and(|n| matches!(n.link, Link::Closed(_))), "the connection ended");
    // Back within the next ticks; waited for (up to 10 s of game time) rather than counted, so a slow machine's
    // thread order cannot fail it.
    let mut steps = 0;
    while held(&game) != (true, true) && steps < 100 {
        tick(&mut game);
        steps += 1;
    }
    assert_eq!(held(&game), (true, true), "the player's own choice is back in the ticks after the connection ended ({steps} steps of 0.1 s)");
    assert!(!game.online.active(), "the remote players' feed is gone");
    game.settings.enh = own;
    game.settings.apply_enhancements();
}
