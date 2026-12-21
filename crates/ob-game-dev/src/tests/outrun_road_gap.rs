//! Outrun Road Gap (`enh.outrun_road_gap`, opt-in, not native; docs/notes/outrun/gap-measure.md): the outrun's
//! gap along the leader's path instead of the original's straight car-to-car line.
use crate::*;
use ob_world::encounters::{Encounters, Outrun};

/// The leader's U bend: 100 m north, 70 m east, 100 m south at 30 m/s, a chaser parked at its start. The
/// gap the race reads each frame at display rate `fps` with the option `on`: every frame's gap, and the
/// state hash's parts at the end. The straight line across the bend is 70 m; the road is 270 m.
fn run(on: bool, fps: u32) -> (Vec<f32>, Vec<f32>, [u64; 5]) {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("ROAD_GAP_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let sim = &mut game.sim;
    let e = sim.encounters.as_mut().unwrap();
    e.ready();
    e.road_gap = on;
    e.outrun = Some(Outrun { opponent: 0, clock: 0.0, start_tick: 4000, player: 0.0, rival: 0.0, player_leads: false });
    e.state = 4;
    let dt = 1.0 / fps as f32;
    let (mut gaps, mut native) = (Vec::new(), Vec::new());
    let mut leader = 0.0f32;
    loop {
        let (x, y) = match leader {
            s if s <= 100.0 => (0.0, s),
            s if s <= 170.0 => (s - 100.0, 100.0),
            s => (70.0, 100.0 - (s - 170.0)),
        };
        if leader > 270.0 {
            break;
        }
        let d = sim.drive.as_mut().unwrap();
        d.state.position = Vec3::new(0.0, 0.0, 0.0);
        d.state.velocity = Vec3::ZERO;
        d.state.publish_forward_speed();
        e.cars[0].state.position = Vec3::new(x, y, 0.0);
        let d = sim.drive.as_ref().unwrap();
        let (pv, rv) = (Encounters::view(&d.state), Encounters::view(&e.cars[0].state));
        native.push(ob_sim::outrun::behind(&pv, &rv, None));
        assert!(e.race(d, None, false, dt).is_none());
        gaps.push(e.outrun.as_ref().unwrap().player);
        leader += 30.0 * dt;
    }
    (gaps, native, crate::dev::state_hash::components(&game))
}

/// Option off: every frame's gap is the original's straight line (`behind`), at 30 / 60 / 120 / 200 fps,
/// the leader's path never recorded. Option on: the gap ends at the road length at every rate, never
/// less than the straight line.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_road_gap_is_off_native_and_on_the_road() {
    for fps in [30, 60, 120, 200] {
        let (off, native, hash) = run(false, fps);
        let (_, _, again) = run(false, fps);
        assert_eq!(hash, again, "the off state hash is the native run's at {fps} fps");
        assert_eq!(off, native, "option off at {fps} fps: the straight line, frame for frame");
        let (on, native, _) = run(true, fps);
        assert!(on.iter().zip(&native).all(|(g, n)| g >= n), "never below the straight line at {fps} fps");
        let end = *on.last().unwrap();
        assert!(
            (end - 270.0).abs() < 2.5,
            "{end} m at {fps} fps (road 270 m, straight line {})",
            native.last().unwrap()
        );
        assert!(*native.last().unwrap() < 75.0);
    }
}

/// A chaser far from the leader's path keeps the straight line with the option on.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_chaser_off_the_path_keeps_the_straight_line() {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("ROAD_GAP_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    game.explore(None).unwrap();
    let sim = &mut game.sim;
    let e = sim.encounters.as_mut().unwrap();
    e.ready();
    e.road_gap = true;
    e.outrun = Some(Outrun { opponent: 0, clock: 0.0, start_tick: 4000, player: 0.0, rival: 0.0, player_leads: false });
    e.state = 4;
    for i in 0..400 {
        let d = sim.drive.as_mut().unwrap();
        d.state.position = Vec3::new(100.0, 0.0, 0.0);
        d.state.velocity = Vec3::ZERO;
        d.state.publish_forward_speed();
        e.cars[0].state.position = Vec3::new(0.0, i as f32 * 0.5, 0.0);
        let d = sim.drive.as_ref().unwrap();
        let (pv, rv) = (Encounters::view(&d.state), Encounters::view(&e.cars[0].state));
        let native = ob_sim::outrun::behind(&pv, &rv, None);
        assert!(e.race(d, None, false, 1.0 / 60.0).is_none());
        assert_eq!(e.outrun.as_ref().unwrap().player, native, "frame {i}");
    }
}

/// The option reaches the street racers through a real update (`TickSettings` → `Session::roam`): on when set
/// offline, off when unset; the online guard alone forces it off.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_road_gap_option_reaches_free_roam_through_an_update() {
    ob_game::test_isolation::exclusive();
    for option in [false, true] {
        let mut game = Game::new().unwrap();
        let mut profile = Profile::new("ROAD_GAP_TEST");
        profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        game.profile = Some(profile);
        game.explore(None).unwrap();
        assert!(game.settings.enh.parse("enh.outrun_road_gap", if option { "1" } else { "0" }));
        game.settings.apply_enhancements();
        game.step_for(1.0 / 60.0).unwrap();
        assert_eq!(game.pacing.tick_settings.outrun_road_gap, option, "the tick's settings");
        assert_eq!(game.sim.encounters.as_ref().unwrap().road_gap, option, "the street racers' flag");
        // The store is the process's: back to native for the tests after.
        assert!(game.settings.enh.parse("enh.outrun_road_gap", "0"));
        game.settings.apply_enhancements();
    }
}
