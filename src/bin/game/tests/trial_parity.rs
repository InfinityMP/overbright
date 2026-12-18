//! A time trial the game records is the one the server re-simulates (#734, closing #729's "game parity unproven"):
//! the window game's trial, driven at 30, 60, 120 and 200 frames a second, writes a run file that `ob_verify` accepts
//! `Identical` on the operator's world source (`ob_operator::OperatorSource`), the same file at every rate.
use super::*;
use crate::trials::start::Attempt;
use ob_net_proto::verified::TrialInfo;

pub(crate) fn trial(track: u16, backward: bool) -> TrialInfo {
    TrialInfo {
        id: format!("tt-{track}-{}.c2", if backward { 'b' } else { 'f' }),
        route: ob_operator::trial_id(track, backward),
        track,
        backward,
        laps: 1,
        class: 2,
        clock: None,
        settings: String::new(),
        opens: 0,
        closes: 0,
        daily: false,
    }
}

/// A pure-pursuit driver along the race's route (the server tests' bot).
pub(crate) fn bot(game: &Game) -> Controls {
    let Mode::Race(race) = &game.mode else { return Controls::default() };
    let d = &game.sim.drive.as_ref().unwrap().state;
    let road = &race.route.road;
    let p = d.position.truncate();
    let f = d.forward();
    let speed = d.velocity.length();
    let bi = (0..road.points.len())
        .min_by(|&a, &b| road.points[a].distance_squared(p).total_cmp(&road.points[b].distance_squared(p)))
        .unwrap_or(0);
    let (n, len) = (road.points.len(), road.length);
    let ahead = road.at[bi] + 12.0 + speed * 0.6;
    let mut j = bi;
    while j <= bi + n && road.at[j % n] + if j >= n { len } else { 0.0 } < ahead {
        j += 1;
    }
    let to = (road.points[j % n] - p).normalize_or_zero();
    let fwd = Vec2::new(f.x, f.y).normalize_or_zero();
    let ang = (fwd.x * to.y - fwd.y * to.x).atan2(fwd.dot(to));
    let (throttle, brake) = match ang.abs() {
        a if a > 0.5 && speed > 25.0 => (0.0, 0.6),
        a if a > 0.25 => (0.6, 0.0),
        _ => (1.0, 0.0),
    };
    Controls { throttle, brake, steer: -(ang * 2.0).clamp(-1.0, 1.0), ..Default::default() }
}

/// The attempt recorded in the window game at `fps`, `seconds` long at most (or to the finish): the run's text.
pub(crate) fn record(track: u16, fps: u32, seconds: f32, with_profile: bool) -> String {
    let mut game = Game::new().unwrap();
    if with_profile {
        let mut profile = Profile::new("TRIAL_PARITY");
        profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        game.profile = Some(profile);
    } else {
        game.profile = None;
    }
    let a = Attempt { trial: trial(track, false), token: [7; 32], car: "240SX".into(), seed: 0x5EED_0734 };
    game.start_trial(&a).unwrap();
    static CALLS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
    let n = CALLS.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let path = std::env::temp_dir().join(format!("ob-trial-{}-{n}.obrun", std::process::id()));
    game.start_trial_recording(&a, &path).unwrap();
    for _ in 0..(seconds * fps as f32) as usize {
        game.dev.replay_controls = Some(bot(&game));
        game.advance(1.0 / fps as f32).unwrap();
        if game.recorder.is_none() {
            break;
        }
    }
    game.dev.replay_controls = None;
    game.end_recording("quit");
    let text = std::fs::read_to_string(&path).unwrap();
    let _ = std::fs::remove_file(&path);
    text
}

pub(crate) fn verify_text(text: &str) -> ob_verify::Report {
    let data =
        ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(&ob_core::game_root()).unwrap()).unwrap();
    let mut src = ob_operator::OperatorSource { data: &data };
    let here = ob_verify::Here::this_build(ob_operator::OWN_DATA, "");
    let t = std::time::Instant::now();
    let r = ob_verify::verify(text.as_bytes(), &here, &mut src, &ob_verify::Limits::default());
    eprintln!("verify: {} ({} ticks, {:.2} s) {:?}", r.verdict.words(), r.ticks, t.elapsed().as_secs_f64(), r.outcome);
    r
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_trial_the_game_records_verifies_identical_on_the_operators_world() {
    let run = record(4701, 60, 25.0, false);
    eprintln!("{}", run.lines().next().unwrap());
    let r = verify_text(&run);
    assert_eq!(r.verdict, ob_verify::Verdict::Identical, "{}", r.verdict.words());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_whole_trial_recorded_at_any_frame_rate_verifies_identical() {
    // The first run also has a career save loaded (the trial lets it go for the load and hands it back).
    for (i, fps) in [30u32, 60, 120, 200].into_iter().enumerate() {
        let run = record(4701, fps, 400.0, i == 0);
        let r = verify_text(&run);
        assert_eq!(r.verdict, ob_verify::Verdict::Identical, "{fps} fps: {}", r.verdict.words());
        let o = r.outcome.expect("an outcome");
        assert!(o.finished && o.time.is_some(), "{fps} fps: the bot finished the trial: {o:?}");
        assert!(run.lines().last().unwrap().starts_with("END finish"), "{fps} fps: {}", run.lines().last().unwrap());
    }
}
