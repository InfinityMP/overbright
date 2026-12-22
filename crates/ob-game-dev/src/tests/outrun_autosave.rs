//! Outrun Autosave (`enh.outrun_autosave`, opt-in, #541; docs/playing/native-deviations.md): the profile file is
//! written when an outrun ends, win or loss. Natively (option off) the end of an outrun writes no file (0x541330
//! only changes the career in memory; observed under Wine with Autosave on).
use crate::dev::selftest::free_roam::{outrun_challenge, outrun_line_up, outrun_take_lead};
use crate::*;
use ob_world::encounters::ai::reset_encounter;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

const NAME: &str = "OUTRUNSAVETEST";

/// A stage-1 career in free roam with an unsaved profile, the option as given.
fn career(option: bool) -> Game {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new(NAME);
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    profile.stage = 1;
    profile.perf.extend(
        game.game_data
            .career
            .packages
            .iter()
            .filter(|p| p.category == 2 && p.level == 1)
            .flat_map(|p| p.parts.iter().map(|x| x.id)),
    );
    game.profile = Some(profile);
    assert!(game.settings.enh.parse("enh.outrun_autosave", if option { "1" } else { "0" }));
    game.profile.as_mut().unwrap().cash = 5000;
    game.explore(None).unwrap();
    // The racers' cars load in the background: wait for them.
    game.sim.encounters.as_mut().unwrap().ready();
    assert!(!profiles::exists(NAME), "the test starts with no file");
    game
}

/// Wait for the manager to try to engage (state 3), then put racer 0 on the road at the player: the search for a
/// place 250 m away finds none from the start spot, which is not what this test is about.
fn place_racer(game: &mut Game) -> usize {
    for _ in 0..60 * 45 {
        game.advance_ticks(1).unwrap();
        if game.sim.encounters.as_ref().is_some_and(|e| e.state == 3) {
            break;
        }
    }
    let d = game.sim.drive.as_ref().unwrap();
    let e = game.sim.encounters.as_mut().unwrap();
    assert_eq!(e.state, 3, "the manager tries to engage");
    for c in &mut e.cars {
        c.active = false;
    }
    let r = &mut e.cars[0];
    r.active = true;
    r.state = CarState::placed(&r.car.car_type, &d.world, d.state.position, 0.0);
    r.route = ob_sim::ai::route::RacerRoute::start(&e.routes, r.state.position, r.state.forward().truncate());
    assert!(reset_encounter(&d.world, r, &e.routes, 1));
    0
}

/// The saved file's wins of the stage-1 outruns and its bank.
fn saved(game: &Game) -> Option<(u32, u32)> {
    let s = profiles::read(NAME).ok()?;
    let p = Profile::from_native(&s, ob_menus::frontend::career::NativeContext::get()?);
    let _ = game;
    Some((p.outrun_wins.get(&1).copied().unwrap_or(0), p.cash))
}

/// Native (option off): a lost and a won outrun leave no profile file. Option on: the loss writes it (no wins
/// yet, the bank taken), the win writes it again (one win, the bank paid). Either way the career in memory is the
/// same, and a tick later nothing else was written.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_outrun_writes_the_profile_only_with_the_option() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    let mut memory = Vec::new();
    for option in [false, true] {
        let mut game = career(option);
        let i = place_racer(&mut game);
        outrun_challenge(&mut game, i).unwrap();
        let cash0 = game.profile.as_ref().unwrap().cash;
        // The challenged car 400 m ahead: the player is over 300 m behind and loses.
        outrun_line_up(&mut game, i, 400.0, 20.0);
        game.advance_ticks(1).unwrap();
        assert!(game.sim.encounters.as_ref().unwrap().result.is_some_and(|r| !r.0), "the outrun is lost");
        let lost_cash = game.profile.as_ref().unwrap().cash;
        assert!(lost_cash < cash0, "a loss takes the bank ({cash0} -> {lost_cash})");
        assert_eq!(profiles::exists(NAME), option, "after the loss, option {option}");
        if option {
            assert_eq!(saved(&game), Some((0, lost_cash)), "the loss is in the file");
        }
        // The next outrun, won: the player leads, the challenged car 400 m behind.
        let i = place_racer(&mut game);
        outrun_challenge(&mut game, i).unwrap();
        outrun_take_lead(&mut game, i).unwrap();
        outrun_line_up(&mut game, i, -400.0, 20.0);
        game.advance_ticks(1).unwrap();
        assert!(game.sim.encounters.as_ref().unwrap().result.is_some_and(|r| r.0), "the outrun is won");
        let p = game.profile.as_ref().unwrap();
        let (wins, cash) = (p.outrun_wins.get(&1).copied(), p.cash);
        assert_eq!(wins, Some(1));
        assert_eq!(profiles::exists(NAME), option, "after the win, option {option}");
        if option {
            assert_eq!(saved(&game), Some((1, cash)), "the win is in the file");
        }
        memory.push((wins, cash, lost_cash));
    }
    assert_eq!(memory[0], memory[1], "the career in memory does not depend on the option");
}

/// With the option on, drawn at 30, 60, 120 and 200 fps: the file holds a lost outrun as soon as the frame that ends
/// it is done, the same at every rate.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_outrun_autosave_writes_the_same_at_any_frame_rate() {
    testkit::game();
    ob_game::test_isolation::exclusive();
    for fps in [30u64, 60, 120, 200] {
        // A profile file of its own for each rate.
        let name = format!("{NAME}{fps}");
        let mut game = career(true);
        game.profile.as_mut().unwrap().name = name.clone();
        let i = place_racer(&mut game);
        outrun_challenge(&mut game, i).unwrap();
        assert!(!profiles::exists(&name), "{fps} fps: nothing is written while the outrun runs");
        let cash = game.profile.as_ref().unwrap().cash;
        outrun_line_up(&mut game, i, 400.0, 20.0);
        let ended = (0..fps).any(|_| {
            game.advance_ns(1_000_000_000 / fps).unwrap();
            game.sim.encounters.as_ref().unwrap().result.is_some()
        });
        assert!(ended, "{fps} fps: the outrun ends");
        let bank = game.game_data.career.stages[1].outrun_bank.max(0) as u32;
        let s = profiles::read(&name).unwrap_or_else(|e| panic!("{fps} fps: the file: {e:#}"));
        let p = Profile::from_native(&s, ob_menus::frontend::career::NativeContext::get().unwrap());
        assert_eq!((p.outrun_wins.get(&1).copied().unwrap_or(0), p.cash), (0, cash - bank), "{fps} fps");
    }
}
