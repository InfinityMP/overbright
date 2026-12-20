//! #788: an online race that counts for the career pays out exactly as the same offline career event. For a Sprint,
//! a Circuit, a URL race and a Street X event of the game's own career, won, second and last: the offline race (the
//! career race started, its racers' times set, the race's end and the post-race settle) and the online race's results
//! (the room's lines through `online_event`) on the same fixture save give the same save bytes, the race's track
//! records, totals and the car's place in the city aside (a plain online race keeps those as it always did). Aborted,
//! host gone, quit, timed out, flagged, setting off, online off and a plain race leave the save byte-identical; the
//! result is applied on the same simulation tick at 30, 60, 120 and 200 fps.

use crate::online_net::{NetEvent, ResultLine};
use crate::online_race::Stage;
use crate::*;
use career::online::{OnlineKind, OnlineRace, solo_only};
use ob_net::session::Settings;
use ob_net_proto::{FinishStatus, RaceSetup, RaceValue};

const ME: u32 = 1;
const TIME: f32 = 60.0;

fn settings(on: bool) -> Settings {
    Settings {
        name: "T".into(),
        rendezvous: String::new(),
        relay: true,
        portmap: false,
        address: String::new(),
        chat_log: false,
        lobby_server: String::new(),
        career_counts: on,
        identity: "i".into(),
        session: "s".into(),
        connection: "c".into(),
    }
}

/// An event of `kind` that races online, with rivals (so second and last are places of their own).
fn event_of(game: &Game, kind: OnlineKind) -> usize {
    let data = &game.game_data.career;
    data.events
        .iter()
        .find(|e| {
            !solo_only(data, e)
                && OnlineRace::of_event(e).is_some_and(|r| r.kind == kind)
                && e.opponents.len() >= 2
                && data.tracks.contains_key(&e.track)
        })
        .unwrap_or_else(|| panic!("an event of {kind:?}"))
        .index
}

/// The fixture save: a career past the intro, at the event's stage, the event open and not won.
fn fixture(game: &mut Game, event: usize) -> career::Profile {
    let mut p = career::Profile::new("PARITY");
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    let e = &game.game_data.career.events[event];
    p.stage = e.stage.max(1);
    p.completed.remove(&e.index);
    p.filed.remove(&e.index);
    if !p.open.contains(&e.unlock) {
        p.open.push(e.unlock);
    }
    p
}

/// The rivals' times for a place: 1 a win, 2 second, anything else last.
fn rival_times(place: usize, rivals: usize) -> Vec<f32> {
    (0..rivals)
        .map(|i| match place {
            1 => TIME + 1.0 + i as f32,
            2 if i == 0 => TIME - 1.5,
            2 => TIME + 2.0 + i as f32,
            _ => TIME - 10.0 + i as f32,
        })
        .collect()
}

/// The offline career race: started from its marker (not the World Map), the player at `TIME` and the rivals at their
/// times, the race's end through the production transition, then the post-race exit's settle.
fn offline(event: usize, place: usize) -> (career::Profile, usize) {
    let mut game = Game::new().unwrap();
    game.profile = Some(fixture(&mut game, event));
    game.start_race(event, false, false).unwrap();
    game.sim.scene = None;
    let rivals = {
        let Mode::Race(race) = &mut game.mode else { panic!("a career race") };
        assert!(!race.quick);
        race.timing.clock = TIME + 0.5;
        race.over = 100.0;
        race.racers.me.finished = Some(TIME);
        let times = rival_times(place, race.racers.rivals.len());
        for (r, t) in race.racers.rivals.iter_mut().zip(&times) {
            r.progress.finished = Some(*t);
        }
        times.len()
    };
    game.advance_for(1.0 / 60.0).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Results(..))), "the results");
    assert!(game.race_flow.result.as_ref().is_some_and(|r| r.won == (place == 1)), "the outcome kept for the exit");
    game.settle_race();
    (game.profile.take().unwrap(), rivals)
}

/// The room's lines: this player at `TIME`, the others at the rivals' times, placed by time.
fn lines(place: usize, rivals: usize) -> Vec<ResultLine> {
    let mut runs: Vec<(u32, f32)> = vec![(ME, TIME)];
    runs.extend(rival_times(place, rivals).into_iter().enumerate().map(|(i, t)| (ME + 1 + i as u32, t)));
    runs.sort_by(|a, b| a.1.total_cmp(&b.1));
    runs.iter()
        .enumerate()
        .map(|(i, &(player, t))| ResultLine {
            player,
            name: format!("P{player}"),
            car: None,
            place: i as u8 + 1,
            status: FinishStatus::Finished,
            value: Some(RaceValue::Time((t * 1000.0).round() as u32)),
            time_ms: Some((t * 1000.0).round() as u32),
            flagged: false,
        })
        .collect()
}

/// A game on the fixture save that raced the event online as a counted career race and reported `TIME`.
fn online_game(event: usize) -> (Game, RaceSetup) {
    let mut game = Game::new().unwrap();
    game.profile = Some(fixture(&mut game, event));
    let e = game.game_data.career.events[event].clone();
    let setup = game.online_career_setup(&OnlineRace::of_event(&e).unwrap()).expect("a setup");
    game.online_play.settings = Some(settings(true));
    game.online_play.test_me = Some(ME);
    // The room's word after the load (the `CareerEvent` path needs the setup the load left).
    game.online_play.setup = Some(setup);
    game.online_event(NetEvent::CareerEvent { event: e.unlock });
    assert!(game.online_play.career_pick.is_some(), "the race counts for this save");
    game.online_play.setup = None;
    game.online_play.stage = Stage::Finished { time_ms: (TIME * 1000.0) as u32 };
    (game, setup)
}

fn payload(p: &career::Profile) -> Vec<u8> {
    p.native_payload().expect("the save")
}

/// The online profile with the race's own statistics and the city place taken from the offline one (time and records
/// aside), as save bytes.
fn aside(online: &career::Profile, offline: &career::Profile) -> Vec<u8> {
    let mut p = online.clone();
    p.totals = offline.totals.clone();
    p.records = offline.records.clone();
    p.explore_pos = offline.explore_pos;
    p.explore_set = offline.explore_set;
    payload(&p)
}

fn first_difference(a: &career::Profile, b: &career::Profile) -> String {
    let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
    a.lines().zip(b.lines()).find(|(x, y)| x != y).map(|(x, y)| format!("offline `{x}` / online `{y}`")).unwrap_or_default()
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_counted_online_race_changes_the_save_as_the_offline_event() {
    super::testkit::game();
    for kind in [OnlineKind::Sprint, OnlineKind::Circuit, OnlineKind::Url, OnlineKind::StreetX] {
        let probe = Game::new().unwrap();
        let event = event_of(&probe, kind);
        let name = probe.game_data.career.events[event].name.clone();
        drop(probe);
        for (place, what) in [(1usize, "won"), (2, "second"), (0, "last")] {
            let (off, rivals) = offline(event, place);
            let (mut game, _) = online_game(event);
            let before = payload(game.profile.as_ref().unwrap());
            game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: lines(place, rivals) });
            let on = game.profile.take().unwrap();
            assert_ne!(payload(&on), before, "{kind:?} {name} {what}: the result was applied");
            assert_eq!(
                aside(&on, &off),
                payload(&off),
                "{kind:?} {name} {what}: online and offline saves differ: {}",
                first_difference(&off, &on)
            );
            // The career's fields one by one, for the report.
            assert_eq!(
                (on.cash, on.reputation, on.stage, &on.completed, &on.filed, &on.tried, on.races_entered),
                (off.cash, off.reputation, off.stage, &off.completed, &off.filed, &off.tried, off.races_entered),
                "{kind:?} {what}"
            );
            eprintln!("{kind:?} {name} {what}: cash {} rep {} entered {} — saves equal", on.cash, on.reputation, on.races_entered);
        }
        // A blown or totaled car (the room's "did not finish", this game's own drop) is the offline loss.
        let (off, rivals) = offline(event, 0);
        let (mut game, _) = online_game(event);
        game.online_play.stage = Stage::DidNotFinish;
        let mut l = lines(0, rivals);
        let mine = l.iter_mut().find(|l| l.player == ME).unwrap();
        (mine.status, mine.value, mine.time_ms) = (FinishStatus::DidNotFinish, None, None);
        game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: l });
        assert_eq!(aside(game.profile.as_ref().unwrap(), &off), payload(&off), "{kind:?}: a drop is the offline loss");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn no_result_or_a_plain_race_leaves_the_save_byte_identical() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Circuit);
    drop(probe);
    type Case = (&'static str, fn(&mut Game));
    let cases: [Case; 9] = [
        ("aborted", |g| g.online_event(NetEvent::Aborted)),
        ("host gone", |g| g.online_event(NetEvent::Closed("The host left".into()))),
        ("quit", |g| g.online_play.stage = Stage::None),
        ("timed out", |g| g.online_play.stage = Stage::Running),
        ("flagged", |_| {}),
        ("setting off", |g| g.online_play.settings = Some(settings(false))),
        ("online off", |g| g.online_play.settings = None),
        ("plain race", |g| g.online_play.career_pick = None),
        ("event won since", |_| {}),
    ];
    for (what, case) in cases {
        let (mut game, _) = online_game(event);
        let before = payload(game.profile.as_ref().unwrap());
        case(&mut game);
        let mut l = lines(1, 3);
        match what {
            "flagged" => l.iter_mut().find(|l| l.player == ME).unwrap().flagged = true,
            "timed out" => {
                let mine = l.iter_mut().find(|l| l.player == ME).unwrap();
                (mine.status, mine.value, mine.time_ms) = (FinishStatus::TimedOut, None, None);
            }
            _ => {}
        }
        if what == "event won since" {
            // Won offline (and its stage not done) while the room raced: it no longer counts here.
            let e = game.game_data.career.events[event].clone();
            let p = game.profile.as_mut().unwrap();
            p.completed.insert(e.index);
            p.open.retain(|&h| h != e.unlock);
        }
        let before = if what == "event won since" { payload(game.profile.as_ref().unwrap()) } else { before };
        game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: l });
        assert_eq!(payload(game.profile.as_ref().unwrap()), before, "{what}: the save is untouched");
        assert!(game.online_play.career_note.is_none() && !game.online_play.career_save_due, "{what}: nothing said, no save point");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_flagged_finisher_ahead_does_not_push_you_to_second() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Sprint);
    drop(probe);
    let (off, rivals) = offline(event, 1);
    let (mut game, _) = online_game(event);
    let mut l = lines(1, rivals);
    // A cheat "finished" ahead of everybody, flagged by the server.
    for x in l.iter_mut() {
        x.place += 1;
    }
    l.insert(0, ResultLine { player: 99, name: "Fast".into(), car: None, place: 1, status: FinishStatus::Finished, value: Some(RaceValue::Time(10_000)), time_ms: Some(10_000), flagged: true });
    game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: l });
    assert_eq!(aside(game.profile.as_ref().unwrap(), &off), payload(&off), "a counted win, as offline");
    assert!(game.online_play.career_note.as_deref().is_some_and(|n| n.starts_with("Counted for your career: won")));
}

/// The room's results handed in on simulation tick `at` (the tick the connection brought them on): applied on that very
/// tick at every display rate, with the same save.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_result_is_applied_on_the_same_tick_at_30_60_120_and_200_fps() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Circuit);
    drop(probe);
    let mut seen: Vec<(u32, u64, Vec<u8>)> = Vec::new();
    for hz in [30u32, 60, 120, 200] {
        let (mut game, _) = online_game(event);
        let at = game.pacing.clocks.tick + 45;
        game.online_play.test_events.push((at, NetEvent::Results { setup: RaceSetup::sprint(0), lines: lines(1, 3) }));
        for _ in 0..hz * 2 {
            game.advance(1.0 / hz as f32).unwrap();
        }
        assert!(game.online_play.test_events.is_empty(), "{hz} fps: handed in");
        let applied = game.online_play.career_applied_at.unwrap_or_else(|| panic!("{hz} fps: applied"));
        assert_eq!(applied, at, "{hz} fps: applied on the tick the results came");
        seen.push((hz, applied, payload(game.profile.as_ref().unwrap())));
    }
    for w in seen.windows(2) {
        assert_eq!(w[0].2, w[1].2, "{} and {} fps: the same save", w[0].0, w[1].0);
    }
}
