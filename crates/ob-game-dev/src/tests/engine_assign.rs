use crate::*;

/// The engine sound with a mod pack's assignment (docs/modding/asset-format/audio.md §3.3): without one the car plays
/// its engine entry's recording, exactly as before; an assigned recording takes the accel layer's place, and the
/// next frame without it goes back to the entry's.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn an_assigned_recording_replaces_the_entrys_and_none_keeps_native() {
    crate::tests::testkit::game();
    let mut game = Game::new().unwrap();
    game.explore(None).unwrap();
    game.audio = Some(game.new_audio(Mixer::offline(48000)));
    game.engine_sound(0.0);
    let root = game.game_data.root.clone();
    let a = game.audio.as_mut().unwrap();
    let (entry, _, native_min) = *a.engine.as_ref().map(|e| (e.0, (), e.2)).as_ref().unwrap();
    assert!(a.engine_assigned.is_none(), "no pack: nothing assigned");
    let min_of = |name: &str| {
        let p = ob_audio::audio::engine::gin_file(&root, name).unwrap();
        ob_audio::audio::gin::Gin::parse(&std::fs::read(p).unwrap()).unwrap().min_rpm
    };
    let stock = ob_audio::audio::hybrid::HybridMotor::new(entry).rec80().gin;
    assert_eq!(native_min, min_of(stock));
    // A recording of another car (the format's assignment names any recording, the game's or a pack's).
    let other = ["GIN_Mazda_RX7.gin", "GIN_Hummer.gin"].into_iter().find(|g| !g.eq_ignore_ascii_case(stock)).unwrap();
    Game::engine_load(a, &root, entry, Some((other.to_string(), None)));
    assert_eq!(a.engine.as_ref().unwrap().2, min_of(other));
    assert_eq!(a.engine_assigned.as_ref().map(|x| x.0.as_str()), Some(other));
    // Back to no assignment: the entry's own recording again.
    Game::engine_load(a, &root, entry, None);
    assert_eq!(a.engine.as_ref().unwrap().2, native_min);
    assert!(a.engine_assigned.is_none());
}
