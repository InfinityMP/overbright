//! `online_lobby`'s unit tests (were `crates/ob-game/src/online_lobby.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::online_lobby::*;

#[test]
fn the_countdown_shows_whole_seconds_rounded_up() {
    let c = |t| LobbyCountdown { number: 1, release_us: 0, ticks_left: t, released: t == 0 };
    assert_eq!((c(300).seconds(), c(241).seconds(), c(240).seconds(), c(1).seconds(), c(0).seconds()), (5, 5, 4, 1, 0));
}

#[test]
fn without_a_net_the_lobby_stays_shut() {
    let p = crate::online_race::OnlinePlay::default();
    assert!(!p.lobby && !p.from_lobby && p.lobby_countdown.is_none());
}
