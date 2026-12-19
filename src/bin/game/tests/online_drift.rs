//! Drift online (#726): the game reports its own drift score, the server holds it to a ceiling, the results say the
//! score is not checked, the held start is the same at every display rate, and the score itself does not depend on
//! the display rate.

use super::online_e2e::{Bot, SERIAL, host_with_bot, play_until};
use crate::online_net::{NetEvent, ResultLine};
use crate::online_race::Stage;
use crate::*;
use ob_world::ai::autopilot::Autopilot;
use ob_net_proto::{FinishStatus, RaceMode, RaceSetup, RaceValue};

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_online_drift_race_starts_the_same_at_30_60_120_and_200_fps() {
    super::online_e2e::the_start_is_the_same_at_every_rate(screens::QrMode::Drift);
}

/// A hosted Drift race with a guest bot, both loaded and the race running; `laps` as the setup says.
fn running_drift(tag: &str, laps: u8) -> (Game, Bot, std::path::PathBuf, u64) {
    let (mut game, mut bot, dir) = host_with_bot(tag);
    let track = game.quick_track_select(screens::QrMode::Drift, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Drift, track: u32::from(track), laps, options: 0 };
    game.online_play.net.as_ref().unwrap().pick_race(setup);
    assert!(play_until(&mut game, &mut bot, 40.0, |g, b| matches!(g.mode, Mode::Race(_))
        && b.events.iter().any(|e| matches!(e, NetEvent::Load { .. }))));
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| matches!(g.online_play.stage, Stage::Armed { .. })));
    let Stage::Armed { go_at_us, .. } = game.online_play.stage else { unreachable!() };
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running));
    (game, bot, dir, go_at_us)
}

/// The host's game reports the drift score its own scoring has worked out (not a time); the game-hosted server
/// refuses the guest's forged score above the ceiling (the guest is flagged), and the results list, in score order,
/// carries both scores and says they are not checked.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_drift_race_reports_each_games_own_score_and_the_server_refuses_a_forged_one() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, go_at_us) = running_drift("drift", 1);
    // Four seconds past the green, so the ceiling (125,000 a second) allows a believable score of its own.
    assert!(play_until(&mut game, &mut bot, 60.0, |g, _| g.online_play.net.as_ref().unwrap().server_time_us()
        >= go_at_us + 4_000_000));
    let nb = bot.events.len();
    bot.net.finish_value(RaceValue::Score(ob_net_proto::limits::MAX_SCORE));
    assert!(play_until(&mut game, &mut bot, 10.0, |_, b| b.events[nb..].iter().any(|e| matches!(e, NetEvent::Notice(_)))));
    // The host's race has a drift score of its own: the style manager's total, which the finish reports.
    {
        let Mode::Race(r) = &mut game.mode else { panic!("racing") };
        assert!(r.scoring.drift.is_some(), "a drift race has a drift manager");
        r.scoring.style.as_mut().expect("a style manager").total = 4321.0;
    }
    assert!(game.online_race_finished(30.0).is_some());
    assert_eq!(game.online_play.reported_score, Some(4321));
    assert!(matches!(game.mode, Mode::Explore), "back in free roam");
    bot.net.finish_value(RaceValue::Score(10_000));
    assert!(play_until(&mut game, &mut bot, 20.0, |g, b| g.online_play.results.is_some()
        && b.events.iter().any(|e| matches!(e, NetEvent::Results { .. }))));
    let (lines, _) = game.online_play.results.clone().unwrap();
    let key = |l: &ResultLine| (l.place, l.name.clone(), l.status, l.value, l.flagged);
    assert_eq!(
        lines.iter().map(key).collect::<Vec<_>>(),
        vec![
            (1, "Guest".to_string(), FinishStatus::Finished, Some(RaceValue::Score(10_000)), true),
            (2, "Host".to_string(), FinishStatus::Finished, Some(RaceValue::Score(4321)), false),
        ],
        "highest score first; the forger is flagged"
    );
    assert_eq!(crate::online_race::results_title(&lines), "Race results - score not checked");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn a_time_race_keeps_the_plain_results_title() {
    let line = ResultLine {
        player: 1,
        name: "Ann".into(),
        car: None,
        place: 1,
        status: FinishStatus::Finished,
        value: Some(RaceValue::Time(61_000)),
        time_ms: Some(61_000),
        flagged: false,
    };
    assert_eq!(crate::online_race::results_title(&[line]), "Race results");
}

/// What a drift race left after `secs` of race clock, taken at the same simulation tick whatever the frames did.
#[derive(Debug, PartialEq)]
struct DriftRun {
    tick: u64,
    score: Option<i32>,
    position: [u32; 3],
}

/// An offline drift race of the online kind (one car, no rivals or traffic, the AI controller at the wheel), played
/// at `fps` frames a second: the score and the car's place at the tick the race clock passes `secs`.
fn drift_run(fps: u32, secs: f32) -> DriftRun {
    let mut game = Game::new().unwrap();
    let mode = screens::QrMode::Drift;
    let ty = ob_menus::frontend::quick_race::race_type(mode);
    let track = game.quick_track_select(mode, 0.0).unwrap().tracks[0].number;
    {
        let r = &mut game.settings.qr[ty];
        r.track = track;
        r.opponents = 0;
        r.traffic = 0;
        r.lap_ko = false;
        r.laps = 1;
    }
    let event = game.quick_event(mode);
    game.quick.car = Some("350Z".into());
    game.drop_drive();
    game.start_race(event, true, false).unwrap();
    let mut out = None;
    let mut last_clock = f32::NAN;
    let frame = 1.0 / fps as f32;
    for _ in 0..(fps * 600) {
        game.advance_for_each(frame, |g, _| {
            let tick = g.next_tick();
            let (Mode::Race(r), Some(d)) = (&mut g.mode, g.sim.drive.as_mut()) else { return Ok(()) };
            if r.autopilot.is_none()
                && let Some(routes) = r.racers.ai_routes.as_ref()
            {
                r.autopilot = Some(Autopilot::new(d, routes, d.car.car_type.handling.race.drift()));
            }
            last_clock = r.timing.clock;
            if out.is_none() && r.timing.clock >= secs {
                let p = d.state.position;
                out = Some(DriftRun { tick, score: r.score(), position: [p.x, p.y, p.z].map(f32::to_bits) });
            }
            Ok(())
        })
        .unwrap();
        if out.is_some() {
            break;
        }
    }
    out.unwrap_or_else(|| panic!("the race clock did not reach {secs} s at {fps} fps (last {last_clock}, mode race: {})", matches!(game.mode, Mode::Race(_))))
}

/// The drift score is worked out on the simulation tick, so it is the same at every display rate: the same score and
/// the same car at the same tick at 30, 60, 120 and 200 frames a second.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_drift_score_is_the_same_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let runs: Vec<(u32, DriftRun)> = [30, 60, 120, 200].into_iter().map(|fps| (fps, drift_run(fps, 20.0))).collect();
    for (fps, r) in &runs {
        eprintln!("{fps} fps: {r:?}");
        assert_eq!(r, &runs[0].1, "{fps} fps against {} fps", runs[0].0);
    }
    assert!(runs[0].1.score.is_some_and(|s| s > 0), "the AI controller scored some points: {:?}", runs[0].1);
}

/// The server's default score ceiling is not under what the table's DRIFT trick can earn at the values the docs
/// derive it from (docs/developing/ob-server.md, "Drift scores").
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_servers_score_ceiling_covers_the_drift_tricks_best_rate() {
    let root = ob_core::game_root();
    let globalb = ob_assets::car::shared_file(&root.join("GLOBAL/GLOBALB.BUN")).unwrap();
    let defs = ob_sim::drift::parse_tricks(&globalb);
    let drift = &defs[ob_sim::drift::DRIFT];
    // The multiplier is at most the DRIFT trick's ceiling, the off-road factor at most the wheel count 4, the
    // rate (speed / 8.3333) squared times the slip at 60 m/s and 1 rad.
    let rate = (60.0f32 / 8.333_334).powi(2) * 1.0;
    let best = drift.points * drift.max_multiplier * 4.0 * rate;
    let ceiling = ob_server::ServerConfig::default().max_score_per_s as f32;
    assert!(ceiling >= best, "ceiling {ceiling} under the table's best {best}");
    assert!(ceiling < best * 1.01, "ceiling {ceiling} is no longer the rounded-up {best}: update the docs with it");
}
