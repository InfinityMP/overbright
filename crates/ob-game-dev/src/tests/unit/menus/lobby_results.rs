//! `menus::lobby_results`'s unit tests (were `crates/ob-game/src/menus/lobby_results.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use ob_game::menus::lobby_results::*;
use ob_menus::frontend::screens::DISCONNECTED;
use ob_menus::frontend::screens::OnlineTime;
use ob_net_proto::Activity;
use ob_net_proto::FinishStatus;
use ob_net_proto::RaceValue;
use ob_online::net::ResultLine;

fn line(player: u32, place: u8, status: FinishStatus, value: Option<RaceValue>) -> ResultLine {
    ResultLine {
        player,
        name: format!("P{player}"),
        car: Some(player as u16),
        place,
        status,
        value,
        time_ms: match value {
            Some(RaceValue::Time(t)) => Some(t),
            _ => None,
        },
        flagged: false,
    }
}

fn cars(c: u16) -> Option<String> {
    ["RX8", "SKYLINE", "GOLF"].get(usize::from(c)).map(|s| s.to_string())
}

#[test]
fn rows_follow_the_places_and_name_every_ending() {
    let lines = [
        line(2, 3, FinishStatus::Left, None),
        line(0, 1, FinishStatus::Finished, Some(RaceValue::Time(61_240))),
        line(1, 2, FinishStatus::TimedOut, None),
        line(7, 4, FinishStatus::DidNotFinish, None),
    ];
    let sat = [SatOutLine { name: "Mia".into(), car: Some(1), activity: Activity::CareerRace }];
    let (rows, me) = result_rows(&lines, &sat, Some(1), cars);
    let names: Vec<_> = rows.iter().map(|r| r.name.as_str()).collect();
    assert_eq!(names, ["P0", "P1", "P2", "P7", "Mia"]);
    assert_eq!(rows.iter().map(|r| r.place).collect::<Vec<_>>(), [Some(1), Some(2), Some(3), Some(4), None]);
    assert_eq!(rows[0].time, OnlineTime::Time(61_240));
    assert_eq!(rows[1].time, OnlineTime::NoTime);
    assert_eq!(rows[2].time, OnlineTime::Label(DISCONNECTED));
    assert_eq!(rows[3].time, OnlineTime::NoTime);
    assert_eq!(rows[4].time, OnlineTime::SatOut("In a career race".into()));
    assert_eq!(rows[0].car, "RX8");
    assert_eq!(rows[3].car, "", "a car this game does not have is left blank");
    assert_eq!(rows[4].car, "SKYLINE");
    assert_eq!(me, Some(1));
}

#[test]
fn a_drift_race_shows_scores() {
    let lines = [line(0, 1, FinishStatus::Finished, Some(RaceValue::Score(54_017)))];
    let (rows, me) = result_rows(&lines, &[], Some(9), cars);
    assert_eq!(rows[0].time, OnlineTime::Score(54_017));
    assert_eq!(me, None, "a player that did not race has no row of its own");
}
