//! `menus::actions`'s unit tests (were `crates/ob-game/src/menus/actions/mod.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::menus::actions::*;

/// #676: the free-roam pause's Return to Explore Mode / Return to Free
/// Run leave by 0x5F4250(2), which purges nothing; a race pause's
/// Return to Explore Mode (message 0xB, 0x481210(9)) and the
/// post-race exits still purge.
#[test]
fn only_a_race_pause_or_post_race_return_purges_the_lines() {
    for a in [Action::ReturnToExplore, Action::ReturnToFreeRun] {
        assert!(!lines_purged_by(a, MenuKind::ExplorePause), "{a:?}");
        assert!(lines_purged_by(a, MenuKind::RacePause), "{a:?}");
        assert!(lines_purged_by(a, MenuKind::PostRace), "{a:?}");
    }
    for a in [Action::QuitToMainMenu, Action::JumpToGarage, Action::ReturnToWorldMap, Action::Restart] {
        assert!(lines_purged_by(a, MenuKind::ExplorePause), "{a:?}");
    }
    assert!(!lines_purged_by(Action::Options, MenuKind::ExplorePause));
}
