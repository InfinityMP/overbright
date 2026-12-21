//! `menus::garage_view`'s unit tests (were `crates/ob-game/src/menus/garage_view.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::garage::request::GarageViewPhase;
use ob_game::menus::garage_view::*;

fn browser(package: &'static str, list: bool) -> GarageViewPhase {
    GarageViewPhase::Browser { package, list, sub: false }
}

/// 0x5683C2 / 0x56B8D0, 0x553547 / 0x56AA4B / 0x56AAD5.
#[test]
fn decal_and_neon_screens_return_the_base_view() {
    let other = GarageViewPhase::Other;
    assert!(screen_base_view_returns(browser("UI_DecalMain", false), other), "UI_DecalMain left");
    assert!(!screen_base_view_returns(browser("UI_DecalMain", true), browser("UI_DecalMain", false)), "a list closed");
    assert!(
        screen_base_view_returns(browser("UI_ICEMAIN", false), browser("UI_CustomNeonMain", false)),
        "neon's first tick"
    );
    assert!(screen_base_view_returns(browser("UI_CustomNeonMain", false), browser("UI_ICEMAIN", false)), "neon's Back");
    assert!(!screen_base_view_returns(browser("UI_CustomNeonMain", false), browser("UI_CustomNeonMain", true)));
    assert!(!screen_base_view_returns(browser("UI_ICEMAIN", false), browser("UI_ICEMAIN", true)));
}
