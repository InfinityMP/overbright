//! `render::native::cover`'s unit tests (were `crates/ob-game/src/render/native/cover.rs`'s `mod cover_texel_tests`; docs/developing/game-crate-split.md, step 4).
/// 0x5C3130: the capture keeps the back buffer's alpha.
#[test]
fn the_cover_read_back_keeps_the_shots_alpha() {
    assert_eq!(ob_game::render::native::cover::cover_texel(&[1, 2, 3, 77], true), [3, 2, 1, 77]);
    assert_eq!(ob_game::render::native::cover::cover_texel(&[1, 2, 3, 0], false), [1, 2, 3, 0]);
}

/// #238: the shot is taken from the supersampled screen and filtered
/// down to the window-sized rectangle, each pixel its samples' mean.
#[test]
fn the_cover_shot_is_box_filtered_from_its_supersampled_screen() {
    // A 4 × 2 image at k = 2: two output pixels, the left half's
    // samples 0 and 255 (an edge), the right's all 40.
    let px = |v: u8| [v, v, v, 255];
    let rows = [[px(0), px(255), px(40), px(40)], [px(255), px(0), px(40), px(40)]];
    let all: Vec<u8> = rows.iter().flatten().flatten().copied().collect();
    assert_eq!(
        ob_game::render::native::cover::box_down(&all, 4, (0, 0), (2, 1), 2),
        [128, 128, 128, 255, 40, 40, 40, 255]
    );
    assert_eq!(ob_game::render::native::cover::box_down(&all, 4, (2, 0), (1, 1), 2), [40, 40, 40, 255]);
    assert_eq!(ob_game::render::native::cover::box_down(&all, 4, (0, 0), (4, 2), 1), all);
}

/// The factor stays within the device's texture size and the read-back
/// budget, never below 1.
#[test]
fn the_cover_factor_fits_the_device() {
    assert_eq!(ob_game::render::native::cover::cover_factor((1440, 1080), 2, 8192), 2);
    assert_eq!(ob_game::render::native::cover::cover_factor((2880, 2160), 4, 16384), 2);
    assert_eq!(ob_game::render::native::cover::cover_factor((2880, 2160), 3, 8192), 2);
    assert_eq!(ob_game::render::native::cover::cover_factor((1440, 1080), 4, 4096), 2);
    assert_eq!(ob_game::render::native::cover::cover_factor((640, 480), 0, 8192), 1);
}
