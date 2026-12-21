//! `online_race`'s unit tests (were `crates/ob-game/src/online_race.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::online_race::*;

#[test]
fn times_read_as_minutes_seconds_hundredths() {
    assert_eq!(fmt_time(62_340), "1:02.34");
    assert_eq!(fmt_time(999), "0:00.99");
}

#[test]
fn a_drift_score_is_never_negative() {
    assert_eq!((drift_score(Some(-30)), drift_score(Some(8400)), drift_score(None)), (0, 8400, 0));
}

#[test]
fn without_a_net_nothing_happens() {
    let p = OnlinePlay::default();
    assert!(p.net.is_none() && !p.holds_race() && p.stage == Stage::None);
}
