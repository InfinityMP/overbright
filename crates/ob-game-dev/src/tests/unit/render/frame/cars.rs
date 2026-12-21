//! `render::frame::cars`'s unit tests (were `crates/ob-game/src/render/frame/cars.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
/// 0x6317A2 (World_DrawCars): `mov al,[esi+0x550]; test al,al; je skip`
/// — an inactive car is not drawn, placed or not.
#[test]
fn world_draw_cars_skips_an_inactive_car() {
    assert!(ob_game::render::frame::cars::drawn(true, true));
    assert!(!ob_game::render::frame::cars::drawn(true, false));
    assert!(!ob_game::render::frame::cars::drawn(false, true));
    assert!(!ob_game::render::frame::cars::drawn(false, false));
}
