//! #788 and #789: an online race that counts for the career pays out exactly as the same offline career event. For a
//! Sprint, a Circuit, a URL race, a Street X, a Drag and a Drift event (placed by score) of the game's own career, won,
//! second and last: the offline race (the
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
use ob_net_proto::{FinishStatus, RaceSetup, RaceValue, Scoring};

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
        chat_filter: false,
        lobby_server: String::new(),
        career_counts: on,
        identity: "i".into(),
        session: "s".into(),
        connection: "c".into(),
    }
}

/// An event of `kind` that races online, with rivals (so second and last are places of their own). A drift event is one
/// whose board holds the player and the rivals only (no virtual rival of a downhill track), as the room's has humans only.
fn event_of(game: &Game, kind: OnlineKind) -> usize {
    let data = &game.game_data.career;
    let mut candidates = data.events.iter().filter(|e| {
        !solo_only(data, e) && OnlineRace::of_event(e).is_some_and(|r| r.kind == kind) && e.opponents.len() >= 2 && data.tracks.contains_key(&e.track)
    });
    if kind != OnlineKind::Drift {
        return candidates.next().unwrap_or_else(|| panic!("an event of {kind:?}")).index;
    }
    candidates
        .find(|e| {
            let mut g = Game::new().unwrap();
            g.profile = Some(fixture(&mut g, e.index));
            g.start_race(e.index, false, false).is_ok()
                && matches!(&g.mode, Mode::Race(r) if r.scoring.board.len() == 1 + r.racers.rivals.len() && r.racers.rivals.iter().all(|x| x.style.is_some()))
        })
        .unwrap_or_else(|| panic!("an event of {kind:?}"))
        .index
}

/// Whether the event is a drift one (placed by score).
fn by_score(game: &Game, event: usize) -> bool {
    game.game_data.career.events[event].kind == career::EventKind::Drift
}

/// The player's score in a drift race.
const SCORE: f32 = 6000.0;

/// The rivals' scores for a place (the player's is `SCORE`): 1 a win, 2 second, anything else last.
fn rival_scores(place: usize, rivals: usize) -> Vec<f32> {
    (0..rivals)
        .map(|i| match place {
            1 => SCORE - 2000.0 - 500.0 * i as f32,
            2 if i == 0 => SCORE + 1500.0,
            2 => SCORE - 1000.0 - 500.0 * i as f32,
            _ => SCORE + 1000.0 + 500.0 * i as f32,
        })
        .collect()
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
    let drift = by_score(&game, event);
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
        if drift {
            // A drift race places by the banked drift points (0x56DDE0 takes them from each racer's style manager).
            let bank = |s: &mut Option<ob_sim::drift::StyleManager>, v: f32| {
                s.as_mut().and_then(|s| s.tricks.get_mut(ob_sim::drift::DRIFT)).and_then(Option::as_mut).expect("a drift trick").banked = v;
            };
            bank(&mut race.scoring.style, SCORE);
            for (r, v) in race.racers.rivals.iter_mut().zip(rival_scores(place, times.len())) {
                bank(&mut r.style, v);
            }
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
    lines_for(place, rivals, false)
}

/// The room's lines of a race ranked by time or, for a drift race, by score (highest first, no time on the line).
fn lines_for(place: usize, rivals: usize, drift: bool) -> Vec<ResultLine> {
    if drift {
        let mut runs: Vec<(u32, f32)> = vec![(ME, SCORE)];
        runs.extend(rival_scores(place, rivals).into_iter().enumerate().map(|(i, v)| (ME + 1 + i as u32, v)));
        runs.sort_by(|a, b| b.1.total_cmp(&a.1));
        return runs
            .iter()
            .enumerate()
            .map(|(i, &(player, v))| ResultLine {
                player,
                name: format!("P{player}"),
                car: None,
                place: i as u8 + 1,
                status: FinishStatus::Finished,
                value: Some(RaceValue::Score(v as u32)),
                time_ms: None,
                flagged: false,
            })
            .collect();
    }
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
    for kind in [OnlineKind::Sprint, OnlineKind::Circuit, OnlineKind::Url, OnlineKind::StreetX, OnlineKind::Drag, OnlineKind::Drift] {
        let probe = Game::new().unwrap();
        let event = event_of(&probe, kind);
        let name = probe.game_data.career.events[event].name.clone();
        let drift = by_score(&probe, event);
        drop(probe);
        for (place, what) in [(1usize, "won"), (2, "second"), (0, "last")] {
            let (off, rivals) = offline(event, place);
            let (mut game, setup) = online_game(event);
            assert_eq!(setup.mode.scoring() == Scoring::Score, drift, "{kind:?}: the room ranks a drift by score");
            let before = payload(game.profile.as_ref().unwrap());
            game.online_event(NetEvent::Results { setup, lines: lines_for(place, rivals, drift) });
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
        let (mut game, setup) = online_game(event);
        game.online_play.stage = Stage::DidNotFinish;
        let mut l = lines_for(0, rivals, drift);
        let mine = l.iter_mut().find(|l| l.player == ME).unwrap();
        (mine.status, mine.value, mine.time_ms) = (FinishStatus::DidNotFinish, None, None);
        game.online_event(NetEvent::Results { setup, lines: l });
        assert_eq!(aside(game.profile.as_ref().unwrap(), &off), payload(&off), "{kind:?}: a drop is the offline loss");
    }
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn no_result_or_a_plain_race_leaves_the_save_byte_identical() {
    super::testkit::game();
    for kind in [OnlineKind::Circuit, OnlineKind::Drag, OnlineKind::Drift] {
        no_result_leaves_the_save(kind);
    }
}

fn no_result_leaves_the_save(kind: OnlineKind) {
    let probe = Game::new().unwrap();
    let event = event_of(&probe, kind);
    let drift = by_score(&probe, event);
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
        let (mut game, setup) = online_game(event);
        let before = payload(game.profile.as_ref().unwrap());
        case(&mut game);
        let mut l = lines_for(1, 3, drift);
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
        game.online_event(NetEvent::Results { setup, lines: l });
        assert_eq!(payload(game.profile.as_ref().unwrap()), before, "{kind:?} {what}: the save is untouched");
        assert!(game.online_play.career_note.is_none() && !game.online_play.career_save_due, "{kind:?} {what}: nothing said, no save point");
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

/// A drift race: a flagged score ahead of everybody does not push you to second, and the margin is on the counted scores.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_flagged_drift_score_ahead_does_not_push_you_to_second() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Drift);
    drop(probe);
    let (off, rivals) = offline(event, 1);
    let (mut game, setup) = online_game(event);
    let mut l = lines_for(1, rivals, true);
    for x in l.iter_mut() {
        x.place += 1;
    }
    l.insert(0, ResultLine { player: 99, name: "Fast".into(), car: None, place: 1, status: FinishStatus::Finished, value: Some(RaceValue::Score(900_000)), time_ms: None, flagged: true });
    game.online_event(NetEvent::Results { setup, lines: l });
    assert_eq!(aside(game.profile.as_ref().unwrap(), &off), payload(&off), "a counted win, as offline");
    assert!(game.online_play.career_note.as_deref().is_some_and(|n| n.starts_with("Counted for your career: won")));
}

/// The room's results handed in on simulation tick `at` (the tick the connection brought them on): applied on that very
/// tick at every display rate, with the same save.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_result_is_applied_on_the_same_tick_at_30_60_120_and_200_fps() {
    super::testkit::game();
    for kind in [OnlineKind::Circuit, OnlineKind::Drag, OnlineKind::Drift] {
        same_tick_at_every_rate(kind);
    }
}

fn same_tick_at_every_rate(kind: OnlineKind) {
    let probe = Game::new().unwrap();
    let event = event_of(&probe, kind);
    let drift = by_score(&probe, event);
    drop(probe);
    let mut seen: Vec<(u32, u64, Vec<u8>)> = Vec::new();
    for hz in [30u32, 60, 120, 200] {
        let (mut game, setup) = online_game(event);
        let at = game.pacing.clocks.tick + 45;
        game.online_play.test_events.push((at, NetEvent::Results { setup, lines: lines_for(1, 3, drift) }));
        for _ in 0..hz * 2 {
            game.advance(1.0 / hz as f32).unwrap();
        }
        assert!(game.online_play.test_events.is_empty(), "{kind:?} {hz} fps: handed in");
        let applied = game.online_play.career_applied_at.unwrap_or_else(|| panic!("{kind:?} {hz} fps: applied"));
        assert_eq!(applied, at, "{kind:?} {hz} fps: applied on the tick the results came");
        seen.push((hz, applied, payload(game.profile.as_ref().unwrap())));
    }
    for w in seen.windows(2) {
        assert_eq!(w[0].2, w[1].2, "{kind:?} {} and {} fps: the same save", w[0].0, w[1].0);
    }
}

// ---- #790: a counted race survives the host leaving ------------------------------------------------------------------

/// What a counted result changes in a career (#788's field-by-field list): cash, reputation, stage, the events won, filed
/// and tried, the races entered, the open events.
fn progress(p: &career::Profile) -> String {
    format!("{:?}", (p.cash, p.reputation, p.stage, &p.completed, &p.filed, &p.tried, p.races_entered, &p.open))
}

/// The old host's line in the successor's results: its car is not driven any more, so it left (#720).
fn host_left_line(place: u8) -> ResultLine {
    ResultLine { player: 50, name: "Host".into(), car: None, place, status: FinishStatus::Left, value: None, time_ms: None, flagged: false }
}

/// The host left mid-race and the room was carried on (at the successor's, or by this game as the new host after the
/// host said goodbye): the successor's results count as the offline win, on the tick they came, with the same save at
/// 30, 60, 120 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_successors_results_count_as_the_offline_event_at_every_frame_rate() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Sprint);
    drop(probe);
    let (off, rivals) = offline(event, 1);
    let mut seen: Vec<(String, u64, Vec<u8>)> = Vec::new();
    for (goodbye, hosting) in [(false, false), (true, false), (true, true)] {
        for hz in [30u32, 60, 120, 200] {
            let (mut game, _) = online_game(event);
            let t = game.pacing.clocks.tick;
            let mut l = lines(1, rivals);
            l.push(host_left_line(rivals as u8 + 2));
            let ev = &mut game.online_play.test_events;
            ev.push((t + 10, NetEvent::HostLeft { goodbye }));
            ev.push((t + 30, NetEvent::CarriedOn { hosting }));
            ev.push((t + 45, NetEvent::Results { setup: RaceSetup::sprint(0), lines: l }));
            for _ in 0..hz * 2 {
                game.advance(1.0 / hz as f32).unwrap();
            }
            let what = format!("goodbye {goodbye} hosting {hosting} at {hz} fps");
            assert!(game.online_play.test_events.is_empty(), "{what}: handed in");
            assert_eq!(game.online_play.career_applied_at, Some(t + 45), "{what}: applied on the tick the results came");
            let on = game.profile.as_ref().unwrap();
            assert_eq!(aside(on, &off), payload(&off), "{what}: the offline win: {}", first_difference(&off, on));
            assert!(game.online_play.career_note.as_deref().is_some_and(|n| n.starts_with("Counted for your career: won")), "{what}");
            seen.push((what, t + 45, payload(on)));
        }
    }
    for w in seen.windows(2) {
        assert_eq!(w[0].2, w[1].2, "{} and {}: the same save", w[0].0, w[1].0);
    }
}

/// This game, the successor, carried the room on after the host only went quiet, and nobody came back to it: its own
/// link may be what failed, so the results of its room count for nothing. Once another player is back they count.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_successor_nobody_came_back_to_counts_nothing() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Sprint);
    drop(probe);
    let (mut game, _) = online_game(event);
    let before = payload(game.profile.as_ref().unwrap());
    game.online_event(NetEvent::HostLeft { goodbye: false });
    game.online_event(NetEvent::CarriedOn { hosting: true });
    let mut l = lines(1, 0);
    l.push(host_left_line(2));
    game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: l.clone() });
    assert_eq!(payload(game.profile.as_ref().unwrap()), before, "the save is untouched");
    assert!(game.online_play.career_note.is_none() && !game.online_play.career_save_due);
    assert_eq!(game.online_play.notice(), Some("Not counted for your career: nobody else came back after the host left"));

    // The same, with another player back in the new host's room: counted.
    let (mut game, _) = online_game(event);
    game.online_event(NetEvent::HostLeft { goodbye: false });
    game.online_event(NetEvent::CarriedOn { hosting: true });
    game.online_play.takeover.as_mut().unwrap().others_back = true;
    game.online_event(NetEvent::Results { setup: RaceSetup::sprint(0), lines: l });
    assert_ne!(payload(game.profile.as_ref().unwrap()), before, "counted once somebody is back");
}

/// No successor: the room is gone mid-race. The race is over for this game, the player is back in career free roam
/// with the career loaded, the save is byte-identical, and results that might still come apply nothing.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_a_successor_the_save_is_unchanged_and_the_player_is_back_in_free_roam() {
    super::testkit::game();
    let probe = Game::new().unwrap();
    let event = event_of(&probe, OnlineKind::Sprint);
    drop(probe);
    for hz in [30u32, 60, 120, 200] {
        let mut game = Game::new().unwrap();
        game.profile = Some(fixture(&mut game, event));
        game.online_play.settings = Some(settings(true));
        game.online_play.test_me = Some(ME);
        game.explore(None).unwrap();
        let e = game.game_data.career.events[event].clone();
        let setup = game.online_career_setup(&OnlineRace::of_event(&e).unwrap()).expect("a setup");
        game.online_event(NetEvent::Load { setup, racers: vec![ME, 2, 50] });
        assert!(matches!(game.mode, Mode::Race(_)), "{hz} fps: the room's race loaded");
        game.online_event(NetEvent::CareerEvent { event: e.unlock });
        assert!(game.online_play.career_pick.is_some(), "{hz} fps: it counts for this save");
        game.online_play.stage = Stage::Running;
        let before_profile = game.profile.clone().unwrap();
        let t = game.pacing.clocks.tick;
        let ev = &mut game.online_play.test_events;
        ev.push((t + 20, NetEvent::Notice("The host left. Carrying on without them...".into())));
        ev.push((t + 20, NetEvent::HostLeft { goodbye: false }));
        ev.push((t + 40, NetEvent::Closed("the host left and no other player could take the game over".into())));
        for _ in 0..hz {
            game.advance(1.0 / hz as f32).unwrap();
        }
        assert!(matches!(game.mode, Mode::Explore), "{hz} fps: back in free roam");
        assert_eq!(game.online_play.stage, Stage::None, "{hz} fps: no race held");
        assert!(game.online_play.setup.is_none() && game.online_play.career_pick.is_none(), "{hz} fps: the race is gone");
        assert!(game.profile.is_some(), "{hz} fps: the career is still loaded");
        // The career as a counted result would change it (free roam's own clocks, the hints' driving clock, the outrun
        // timer and the car's place in the city, move on as offline while the player drives).
        let now = game.profile.as_ref().unwrap();
        assert_eq!(progress(now), progress(&before_profile), "{hz} fps: the career is untouched");
        // Results that still arrive (a stale message) apply nothing.
        let held = payload(game.profile.as_ref().unwrap());
        game.online_event(NetEvent::Results { setup, lines: lines(1, 2) });
        assert_eq!(payload(game.profile.as_ref().unwrap()), held, "{hz} fps: stale results apply nothing");
        assert!(game.online_play.career_applied_at.is_none());
    }
}
