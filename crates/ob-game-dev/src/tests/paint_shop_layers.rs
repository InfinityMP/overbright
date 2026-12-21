//! The graphics shop's vinyl colours and decal preview against SPEED2.EXE
//! (issues #683, #684), on sandbox profiles (`test_isolation`).
use super::*;
#[path = "../../../../tests/common/mod.rs"]
mod testkit;

fn career(name: &str) -> Game {
    testkit::game();
    let mut game = Game::new().unwrap();
    let mut p = Profile::new(name);
    p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
    p.cash = 1_000_000;
    game.profile = Some(p);
    game.settings.autosave = false;
    game.settings.save_prompts = false;
    game
}

/// UI_Paint mode 1 on a vinyl of several colours: stepping along the
/// strip keeps the VINYL finish (0x50F5B0 on 0x4D–0x5C), so every colour
/// slot lists the vinyl swatches and takes a pick, not only the first
/// (#683).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn every_vinyl_colour_lists_swatches() {
    let mut game = career("VCOLS");
    let car = game.profile.as_ref().unwrap().car.clone();
    let vinyl = game
        .game_data
        .parts
        .parts_for(&car, 0x40)
        .into_iter()
        .map(|p| p.hash)
        .find(|&h| game.part_attr(0x40, h, graphics::NUMREMAPCOLOURS).is_some_and(|n| n >= 3))
        .expect("a vinyl of three or more colours");
    let n = game.part_attr(0x40, vinyl, graphics::NUMREMAPCOLOURS).unwrap().min(4) as usize;
    game.shop.vinyl_layer = 0x40;
    game.shop.vinyl = Some(vinyl);
    game.mode = game.vinyl_colours(0);
    let swatches = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Paint(p)) => (p.slot, p.finish, p.swatches.len()),
        _ => panic!("UI_Paint"),
    };
    let (slot, finish, first) = swatches(&game);
    assert_eq!((slot, finish), (0, graphics::VINYL_BRAND));
    assert!(first > 0, "the first colour lists swatches");
    for i in 1..n {
        game.menu_key(Key::Right).unwrap();
        let (slot, finish, count) = swatches(&game);
        assert_eq!(slot, i);
        assert_eq!(finish, graphics::VINYL_BRAND, "colour {}", i + 1);
        assert_eq!(count, first, "colour {} lists the vinyl swatches", i + 1);
    }
    // Pick a swatch on the last colour: Yes keeps it pending for its own
    // slot (0x53C170), Back puts it in the setup.
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(&game.mode, Mode::Menu(Menu::Paint(p)) if p.selected.is_some()), "in the swatches");
    game.menu_key(Key::Right).unwrap();
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(&game.mode, Mode::Menu(Menu::Dialog(..))), "Choose this vinyl color?");
    let steps = game.shop.dialog_steps.clone();
    let yes = steps.iter().position(|s| s.is_some()).expect("Yes");
    if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
        d.selected = yes;
    }
    game.menu_key(Key::Accept).unwrap();
    let slot = graphics::vinyl_colour_slot(0x40, n as u8);
    let picked = game.shop.vinyl_pending.iter().find(|p| p.0 == slot).map(|p| p.1);
    assert!(picked.is_some(), "colour {n} picked ({:?})", game.shop.vinyl_pending);
    // Yes leaves the strip up (0x55CEA0(0)); Back goes to the layers and
    // puts the colours in the setup (0x5638F1).
    assert!(matches!(&game.mode, Mode::Menu(Menu::Paint(p)) if p.selected.is_none() && p.slot == n - 1), "the strip");
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(&game.mode, Mode::Menu(Menu::Icons(_, MenuKind::VinylLayer))), "the layers");
    assert_eq!(game.shop.setup.get(slot), picked, "colour {n} in the setup");
}

/// UI_DecalsOverlay's step (0x560110) fits the highlighted decal on the
/// ride as shown — the car with the graphics setup — not on a copy of the
/// fitted car: a paint chosen before stays on while the decals list (#684).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn decal_list_previews_over_the_setup() {
    let mut game = career("DECPV");
    let installed = game.profile.as_ref().unwrap().installed.clone();
    let paint = game.paint_shop(0, None, None);
    let Mode::Menu(Menu::Paint(p)) = &paint else { panic!("UI_Paint") };
    let hash = p.swatches.iter().map(|s| s.0).find(|&h| installed.get(&0x3F) != Some(&h)).expect("another paint");
    game.shop.setup.put(0x3F, hash);
    game.mode = game.decal_shop(0, 0, Some(1));
    let Mode::Menu(Menu::Parts(b)) = &game.mode else { panic!("UI_DecalMain") };
    let (slot, decal) = (b.categories[0].slot, b.categories[0].parts.get(1).map(|p| p.0).expect("a decal"));
    assert_eq!(game.shop_preview_item(), Some((slot, decal)));
    let ride = game.preview_ride(&installed);
    assert_eq!(ride.get(&0x3F), Some(&hash), "the setup's paint stays on");
    assert_eq!(ride.get(&slot), Some(&decal), "the highlighted decal on");
    // The body shop still previews on the fitted car (0x55C180).
    game.mode = game.parts_browser_in(None, 0, None);
    if let Mode::Menu(Menu::Parts(b)) = &mut game.mode
        && let Some(c) = b.categories.iter().position(|c| !c.parts.is_empty() && c.action == screens::CategoryAction::Parts)
    {
        b.category = c;
        b.part = Some(0);
        let ride = game.preview_ride(&installed);
        assert_eq!(ride.get(&0x3F), installed.get(&0x3F), "body shop: the fitted paint");
    }
}

/// UI_Paint's strip (#866): a step along the slots keeps the screen open
/// (no new `opened`, so the opening script does not play again) and the
/// strip eases to the next slot over time, the same at any frame rate;
/// the finish changing inside a slot keeps the screen open and its swatch
/// fade too.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn paint_strip_step_keeps_the_screen_open() {
    let mut game = career("PSTRIP");
    game.pacing.clock = Some(5.0);
    game.mode = game.paint_shop(0, None, None);
    let state = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Paint(p)) => (p.opened, p.slot, p.strip, p.swatch_fade, p.selected),
        _ => panic!("UI_Paint"),
    };
    let (opened, ..) = state(&game);
    game.pacing.clock = Some(8.0);
    game.menu_key(Key::Right).unwrap();
    let (o2, slot, strip, ..) = state(&game);
    assert_eq!(o2, opened, "a step keeps the screen open");
    assert_eq!(slot, 1);
    assert_eq!(strip.value(8000.0).0, 0.0, "starts where the scroll was");
    // The same curve at any sampling rate: sample a frame at 30, 60, 120
    // and 200 fps up to 150 ms and compare with the curve's value.
    let at150 = strip.value(8150.0).0;
    assert!(at150 > 0.0 && at150 < 1.0, "mid-step {at150}");
    for fps in [30.0f32, 60.0, 120.0, 200.0] {
        let frames = (0.150 * fps).round();
        let t = 8000.0 + frames * 1000.0 / fps;
        assert!((strip.value(t).0 - strip.value(8150.0).0).abs() < 0.2, "{fps} fps");
    }
    assert_eq!(strip.value(8300.0).0, 1.0, "at rest on the slot");
    // Another step while moving carries the scroll on without a jump.
    game.pacing.clock = Some(8.1);
    let before = strip.value(8100.0).0;
    game.menu_key(Key::Right).unwrap();
    let (o3, slot, strip, ..) = state(&game);
    assert_eq!((o3, slot), (opened, 2));
    assert!((strip.value(8100.0).0 - before).abs() < 1e-4, "no jump");
    // Enter the Base-Paint-like finish slot and change the finish.
    game.menu_key(Key::Left).unwrap();
    game.menu_key(Key::Left).unwrap();
    game.pacing.clock = Some(9.0);
    game.menu_key(Key::Accept).unwrap();
    let (o4, _, strip4, fade, selected) = state(&game);
    assert_eq!(o4, opened, "entering a slot keeps the screen open");
    assert!(selected.is_some() && fade.is_some(), "in the swatches");
    game.pacing.clock = Some(9.5);
    game.menu_key(Key::RTrigger).unwrap();
    let (o5, _, strip5, fade5, _) = state(&game);
    assert_eq!(o5, opened, "a finish change keeps the screen open");
    assert_eq!(fade5, fade, "and the swatch panel's fade");
    assert_eq!(strip5, strip4, "and the strip at rest");
}

/// #866: a vinyl colour confirmed on the strip shows on the car at once,
/// not only after Back: the preview ride (and the garage's prefetch, which
/// builds on the same ride) holds the pending colours under the
/// highlighted swatch; the setup stays as it was until Back.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn confirmed_vinyl_colour_shows_in_the_preview() {
    let mut game = career("VPEND");
    let car = game.profile.as_ref().unwrap().car.clone();
    let vinyl = game
        .game_data
        .parts
        .parts_for(&car, 0x40)
        .into_iter()
        .map(|p| p.hash)
        .find(|&h| game.part_attr(0x40, h, graphics::NUMREMAPCOLOURS).is_some_and(|n| n >= 2))
        .expect("a vinyl of two or more colours");
    game.shop.vinyl_layer = 0x40;
    game.shop.vinyl = Some(vinyl);
    game.mode = game.vinyl_colours(0);
    let installed = game.profile.as_ref().unwrap().installed.clone();
    let slot1 = graphics::vinyl_colour_slot(0x40, 1);
    let slot2 = graphics::vinyl_colour_slot(0x40, 2);
    let confirm = |game: &mut Game, pick: usize| -> u32 {
        // Highlight swatch `pick`, ask, Yes.
        let Mode::Menu(Menu::Paint(p)) = &mut game.mode else { panic!("UI_Paint") };
        p.selected = Some(pick);
        let hash = p.swatches[pick].0;
        game.menu_key(Key::Accept).unwrap();
        let yes = game.shop.dialog_steps.iter().position(|s| s.is_some()).expect("Yes");
        if let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode {
            d.selected = yes;
        }
        game.menu_key(Key::Accept).unwrap();
        hash
    };
    game.menu_key(Key::Accept).unwrap();
    let first = confirm(&mut game, 1);
    assert!(matches!(&game.mode, Mode::Menu(Menu::Paint(p)) if p.selected.is_none()), "the strip");
    let ride = game.preview_ride_parts(&installed, game.shop_preview_item());
    assert_eq!(ride.get(&slot1), Some(&first), "colour 1 on the car on the strip");
    assert_eq!(game.shop.setup.get(slot1), None, "the setup waits for Back");
    // Colour 2's swatches: the highlighted one and colour 1 both show,
    // also in the prefetched neighbours.
    game.menu_key(Key::Right).unwrap();
    game.menu_key(Key::Accept).unwrap();
    let Mode::Menu(Menu::Paint(p)) = &mut game.mode else { panic!("UI_Paint") };
    p.selected = Some(2);
    let second = p.swatches[2].0;
    let ride = game.preview_ride_parts(&installed, game.shop_preview_item());
    assert_eq!(ride.get(&slot1), Some(&first));
    assert_eq!(ride.get(&slot2), Some(&second));
    for item in game.shop_preview_neighbours() {
        let r = game.preview_ride_with(&installed, Some(item));
        assert_eq!(r.get(&slot1), Some(&first), "neighbour keeps colour 1");
        assert_eq!(r.get(&slot2), Some(&item.1));
    }
    // Back to the strip, Back again: the pending colours go in the setup.
    game.menu_key(Key::Back).unwrap();
    game.menu_key(Key::Back).unwrap();
    assert_eq!(game.shop.setup.get(slot1), Some(first), "Back puts colour 1 in the setup");
}
