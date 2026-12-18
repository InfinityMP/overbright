//! When a race's countdown starts and when its green comes, after a start
//! scene (docs/formats/session-log.md, "The countdown's start").

use crate::*;
use ob_world::race::Race;

/// A Quick Race circuit with its start scene, just loaded.
fn quick_circuit() -> Game {
    let mut game = Game::new().unwrap();
    game.settings.custom[5] = 1;
    let mode = screens::QrMode::Circuit;
    game.quick.tracks = game.quick_track_select(mode, 0.0);
    let event = game.quick_event(mode);
    game.quick.car = Some("350Z".into());
    game.start_race(event, true, false).unwrap();
    assert!(game.sim.scene.is_some(), "the race has its start scene");
    game
}

fn race(game: &Game) -> &Race {
    let Mode::Race(r) = &game.mode else { panic!("left the race") };
    r
}

fn race_mut(game: &mut Game) -> &mut Race {
    let Mode::Race(r) = &mut game.mode else { panic!("left the race") };
    r
}

fn world_tick(game: &Game) -> u32 {
    game.sim.drive.as_ref().unwrap().world_clock.tick
}

/// Steps the race tick by tick to the update that passes the scene's cut;
/// the world tick that update ends on.
fn to_the_cut(game: &mut Game) -> u32 {
    for _ in 0..60 * 30 {
        game.advance_ticks(1).unwrap();
        if race(game).timing.countdown_start.is_some() {
            return world_tick(game);
        }
    }
    panic!("no countdown within 30 s");
}

/// The scene's StartCountdown calls 0x5FC910(3), which sets race status 3
/// and its +0x08 to the world clock 0x865188 after the update's world step:
/// under Wine the first record with race status 3 carries the world tick
/// that +0x08 holds (a career sprint: 35451 both; a career drag: 31315
/// both), not the tick the update passing the cut started from.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_countdown_starts_from_the_tick_the_cut_update_ends_on() {
    let mut game = quick_circuit();
    let before = world_tick(&game);
    let end = to_the_cut(&mut game);
    assert_ne!(before, end);
    assert_eq!(race(&game).timing.countdown_start, Some(end));
}

/// Replays the original's countdowns from the update that passed the cut:
/// its frames' 1/1800 s tick counts (the cave's fixed 1/60 s, 31, 30, 29 in
/// turn) and its step, then counts the updates to the green. Under Wine
/// (recorded from the start scene's first frame): the career's first sprint
/// played IntroNis12 (step 1.355556, marks 322 / 200), its first status-3
/// record 199 and its first status-4 record 444, the ticks from 31 on: the
/// green 245 updates after the cut's; the career's first drag played
/// IntroNis25 (step 0.922222, marks 263 / 180), status 3 from record 179,
/// status 4 from record 347, the ticks from 29 on: 168 updates; the
/// career's first circuit a scene of step 0.944444 (85 frames, IntroNis13),
/// status 3 from record 179, status 4 from 351, from 29 on: 172 updates; a
/// Quick Race circuit (Lap KO) a scene of step 1.077778 (97 frames), status
/// 3 from record 179, status 4 from 375, from 29 on: 196 updates.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_green_comes_after_the_originals_count_of_updates() {
    for (gap, first, native) in [(122.0f32, 31u32, 245u32), (83.0, 29, 168), (85.0, 29, 172), (97.0, 29, 196)] {
        let mut game = quick_circuit();
        to_the_cut(&mut game);
        race_mut(&mut game).timing.countdown_step = gap / ob_assets::world::SCENE_FPS / 3.0;
        let cycle = [31u32, 30, 29];
        let at = cycle.iter().position(|&t| t == first).unwrap();
        let mut green = None;
        for k in 0..400u32 {
            let ticks = cycle[(at + k as usize) % 3];
            crate::dev::ticks::off_cadence(|| game.step(ticks as f32 / 1800.0)).unwrap();
            if race(&game).timing.clock >= 0.0 {
                green = Some(k + 1);
                break;
            }
        }
        assert_eq!(green, Some(native), "the step of {gap} scene frames");
    }
}

/// The countdown's start, its green and the race clock from there are the
/// same whatever the display's frame rate: the world ticks at its own
/// cadence (1/30 s under the scene's camera, then 29, 30, 31 / 1800 s), so
/// each update sees the same ticks at 30, 60, 120 and 200 frames a second.
/// The green is the first update that starts three steps or more past the
/// start (0x5EEA50 reads the tick before the update's step).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_countdown_is_the_same_at_any_frame_rate() {
    type Seen = std::collections::BTreeMap<i32, (u32, u32, f32)>;
    // (fps, the green update's and the update before it's starting ticks
    // when one update ran in the call that saw the green, the updates seen,
    // the countdown's start and step)
    let mut runs: Vec<(u32, Option<(u32, u32)>, Seen, (u32, f32))> = Vec::new();
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let mut game = quick_circuit();
        let mut seen = Seen::new();
        let mut last = (world_tick(&game), f32::NEG_INFINITY);
        let (mut before, mut updates) = (last.0, game.sim.drive.as_ref().unwrap().world_clock.update);
        let mut green_from = None;
        for _ in 0..(fps as usize) * 20 {
            game.advance(1.0 / fps).unwrap();
            let d = game.sim.drive.as_ref().unwrap();
            let r = race(&game);
            let (tick, clock) = (d.world_clock.tick, r.timing.clock);
            seen.insert(d.world_clock.update, (tick, r.timing.countdown_start.unwrap_or(0), clock));
            if clock >= 0.0 && last.1 < 0.0 && green_from.is_none() && d.world_clock.update == updates + 1 {
                green_from = Some((last.0, before));
            }
            if tick != last.0 {
                before = last.0;
            }
            updates = d.world_clock.update;
            last = (tick, clock);
            if clock > 1.0 {
                break;
            }
        }
        assert!(last.1 > 1.0, "{fps} fps: no green within 20 s");
        let r = race(&game);
        runs.push((fps as u32, green_from, seen, (r.timing.countdown_start.unwrap(), r.timing.countdown_step)));
    }
    // Every update seen at two rates saw the same ticks, start and clock.
    let (_, _, base, at60) = &runs[1];
    for (fps, _, seen, at) in &runs {
        assert_eq!(at, at60, "{fps} fps: the countdown's start and step");
        let mut common = 0;
        for (n, v) in seen {
            if let Some(b) = base.get(n) {
                assert_eq!(v, b, "{fps} fps against 60 fps at update {n}");
                common += 1;
            }
        }
        assert!(common > 100, "{fps} fps: {common} updates in common");
    }
    // At 60 and 120 fps every update is seen: the green's update started
    // three steps or more past the start, the one before it did not.
    for (fps, green_from, _, (start, step)) in &runs[1..3] {
        let (start, step) = (*start, *step);
        let (from, before) = green_from.unwrap_or_else(|| panic!("{fps} fps: the green's update not seen alone"));
        let t = |tick: u32| tick.wrapping_sub(start) as i32 as f32 * 0.00025;
        assert!(
            f64::from(t(from)) >= f64::from(step) * 3.0,
            "{fps} fps: green from {from}, start {start}, step {step}"
        );
        assert!(f64::from(t(before)) < f64::from(step) * 3.0, "{fps} fps: the green came an update late");
    }
}
