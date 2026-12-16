//! The state hash's parts and its root (`state_hash::parts`, `root`): one changed field in a part changes that
//! part's sub-hash and the root, and no other sub-hash.
use crate::*;
// The test kit (tests/common/mod.rs, docs/developing/testing.md).
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

use super::state_hash::{PARTS, parts, root};

/// A stage-1 circuit race with a career profile, run for a few seconds so every part is populated.
fn race_game() -> Game {
    let mut game = Game::new().unwrap();
    let mut profile = Profile::new("STATE_HASH_TEST");
    profile.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    game.profile = Some(profile);
    let e = game
        .game_data
        .career
        .stage_events(&game.game_data.root, 1)
        .iter()
        .find(|e| e.kind == career::EventKind::Circuit)
        .map(|e| e.index)
        .expect("a stage-1 circuit");
    game.start_race(e, false, false).unwrap();
    for _ in 0..300 {
        game.advance(1.0 / 60.0).unwrap();
    }
    game
}

fn bump(v: f32) -> f32 {
    f32::from_bits(v.to_bits() + 1)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn one_changed_field_changes_exactly_its_part() {
    testkit::game();
    let mut game = race_game();
    let base = parts(&game);
    assert_eq!(base, parts(&game), "reading the parts twice gives the same hashes");
    let cases: Vec<(&str, Box<dyn Fn(&mut Game)>)> = vec![
        ("gsim", Box::new(|g| g.rng.0 = g.rng.0.wrapping_add(1))),
        ("player", Box::new(|g| {
            let d = g.sim.drive.as_mut().unwrap();
            d.state.position.x = bump(d.state.position.x);
        })),
        ("race", Box::new(|g| {
            if let Mode::Race(r) = &mut g.mode {
                r.timing.clock = bump(r.timing.clock);
            }
        })),
        ("rivals", Box::new(|g| {
            if let Mode::Race(r) = &mut g.mode {
                let v = &mut r.racers.rivals[0];
                v.controls.gas = bump(v.controls.gas);
            }
        })),
        ("traffic", Box::new(|g| {
            let t = match &mut g.mode {
                Mode::Race(r) => r.racers.traffic.as_mut(),
                _ => None,
            }
            .or(g.sim.traffic.as_mut())
            .expect("traffic in the race");
            t.cars[0].state.position.x = bump(t.cars[0].state.position.x);
        })),
        ("enc", Box::new(|g| g.sim.zone.0 = Some(g.sim.zone.0.map_or(5, |z| z + 1)))),
        ("hud", Box::new(|g| g.hud_state.rear_view_on = !g.hud_state.rear_view_on)),
        ("fe", Box::new(|g| g.fe.main_selection += 1)),
        ("fx", Box::new(|g| {
            let d = g.sim.drive.as_mut().unwrap();
            d.weather.wet = bump(d.weather.wet);
        })),
        ("vis", Box::new(|g| g.visuals.level.0 += 0.5)),
        ("envf", Box::new(|g| g.pacing.clocks.tick += 1)),
    ];
    for (name, change) in &cases {
        let mut g = race_game();
        assert_eq!(parts(&g), base, "the same race gives the same parts ({name})");
        change(&mut g);
        let now = parts(&g);
        let moved: Vec<&str> = PARTS.iter().zip(base.iter().zip(&now)).filter(|(_, (a, b))| a != b).map(|(n, _)| *n).collect();
        assert_eq!(moved, vec![*name], "a changed field in `{name}` moves exactly that part");
        assert_ne!(root(&base), root(&now), "and the root ({name})");
    }
}
