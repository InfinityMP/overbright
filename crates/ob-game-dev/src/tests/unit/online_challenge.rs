//! `online_challenge`'s unit tests (were `crates/ob-game/src/online_challenge.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::online_challenge::*;
use ob_net_proto::ChallengeVerdict;
use ob_net_proto::NotCounted;

#[test]
fn the_nearest_player_comes_first_and_undrawn_ones_last_in_room_order() {
    let at = |id: u32| match id {
        1 => Some(Vec3::new(100.0, 0.0, 0.0)),
        2 => Some(Vec3::new(10.0, 0.0, 0.0)),
        _ => None,
    };
    assert_eq!(nearest_first(&[3, 1, 4, 2], Some(Vec3::ZERO), at), vec![2, 1, 3, 4]);
    assert_eq!(nearest_first(&[3, 1, 2], None, at), vec![3, 1, 2]);
}

#[test]
fn every_verdict_has_words() {
    let n = |id: u32| format!("P{id}");
    assert_eq!(verdict_words(ChallengeVerdict::Won { winner: 7 }, Some(7), n), "You won the challenge");
    assert_eq!(verdict_words(ChallengeVerdict::Won { winner: 3 }, Some(7), n), "P3 won the challenge");
    for nc in [NotCounted::NotSeen, NotCounted::NoFinish, NotCounted::Flagged] {
        assert!(verdict_words(ChallengeVerdict::NotCounted(nc), None, n).starts_with("Challenge not counted"));
    }
}
