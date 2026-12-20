//! The end of a race from the LAN lobby (#752): the original's Event Results (UI_PostRaceResults in its online form,
//! `screens::OnlineResults`) filled from the room's results, and Continue back to the LAN tab.
//!
//! The way back is the original's (**observed**, docs/notes/front-end/lan-online-flow.md screen 9): Continue, on each
//! game by itself, leaves the race for the **LAN Lobby**, not the game room; the room ends for the player who leaves
//! it. Here Continue leaves the online session and opens what UI_Main's LAN opens (`Action::Lan`), so it lands where
//! the LAN tab's lobby is (with online play on, the lobby of #747). The original's "Connecting to lobby..." step is
//! its reconnect to the lobby server, which Overbright's LAN lobby does not have.
//!
//! The race start (#751) opens it: `Game::online_lobby_results` (`online_lobby.rs`) calls [`Game::lobby_results_open`]
//! when the room's results of a race started from the lobby arrive (`NetEvent::Results` in `online_race.rs`), with the
//! players that sat that race out; until then the player waits on its race ("Waiting for final race results...").
//! Still open, marked `HOOK(#751)`:
//! - the host's Restart ([`RESTART_WIRED`]): the original restarts the same race for everybody still in the room
//!   ("The host has requested to restart the race."); it needs #751's start and is not shown until then.
//!
//! Online off (the default) never reaches this screen: only an online race's results open it.

// The host's Restart is not wired yet (below).
#![cfg_attr(not(any(test, feature = "dev-harness")), allow(dead_code))]

use crate::online_net::ResultLine;
use crate::online_race::Doing;
use crate::*;
use ob_menus::frontend::screens::{DISCONNECTED, OnlineResultRow, OnlineResults, OnlineTime};
use ob_net_proto::{Activity, FinishStatus, RaceValue};

/// HOOK(#751): the host's Restart starts the room's race again; until #751's start exists it is not offered (the
/// help bar shows Continue alone, as on a client).
pub(crate) const RESTART_WIRED: bool = false;

/// A player of the room that sat the race out (#767's `RaceEvent::SatOut`).
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct SatOutLine {
    pub(crate) name: String,
    pub(crate) car: Option<u16>,
    pub(crate) activity: Activity,
}

/// The screen's rows from the room's results: the racers in the server's order (place), then the players who sat
/// out. Also the local player's row. `car_name` maps a car number to the car type's name (`None`: not this game's).
pub(crate) fn result_rows(
    lines: &[ResultLine],
    sat_out: &[SatOutLine],
    me: Option<u32>,
    car_name: impl Fn(u16) -> Option<String>,
) -> (Vec<OnlineResultRow>, Option<usize>) {
    let mut racers: Vec<&ResultLine> = lines.iter().collect();
    racers.sort_by_key(|l| l.place);
    let car = |c: Option<u16>| c.and_then(&car_name).unwrap_or_default();
    let mut rows: Vec<OnlineResultRow> = racers
        .iter()
        .map(|l| OnlineResultRow {
            place: Some(l.place),
            name: l.name.clone(),
            car: car(l.car),
            time: match (l.status, l.value) {
                (FinishStatus::Finished, Some(RaceValue::Time(ms))) => OnlineTime::Time(ms),
                (FinishStatus::Finished, Some(RaceValue::Score(s))) => OnlineTime::Score(s),
                // 0x4A4020: a racer whose connection was lost (status 0xC).
                (FinishStatus::Left, _) => OnlineTime::Label(DISCONNECTED),
                // No reason crosses the network: the original's drag "Blown Engine" / "Totaled" cannot be told.
                _ => OnlineTime::NoTime,
            },
        })
        .collect();
    let player = me.and_then(|me| racers.iter().position(|l| l.player == me));
    rows.extend(sat_out.iter().map(|s| OnlineResultRow {
        place: None,
        name: s.name.clone(),
        car: car(s.car),
        time: OnlineTime::SatOut(sat_out_words(s.activity)),
    }));
    (rows, player)
}

/// What a player that sat out was doing, as the Finish Time column says it ("In a career race").
pub(crate) fn sat_out_words(a: Activity) -> String {
    let w = Doing::of_activity(a).words();
    let mut c = w.chars();
    c.next().map(|f| f.to_uppercase().chain(c).collect()).unwrap_or_default()
}

impl Game {
    /// The room's results of a race started from the lobby arrived (`Game::online_lobby_results`, #751): opens Event
    /// Results.
    pub(crate) fn lobby_results_open(&mut self, lines: &[ResultLine], sat_out: &[SatOutLine], now: f32) {
        let (me, host) = match &self.online_play.net {
            Some(n) => (n.me, n.is_host()),
            None => (None, false),
        };
        let types = &self.game_data.car_types;
        let (rows, player) = result_rows(lines, sat_out, me, |c| types.get(usize::from(c)).map(|t| t.name.clone()));
        self.mode = Mode::Menu(Menu::LobbyResults(Box::new(OnlineResults {
            rows,
            player,
            host,
            restart: RESTART_WIRED,
            opened: now,
        })));
    }

    /// Event Results' keys: Accept is Continue (help bar bit 4); the host's Restart is Button1 (bit 0x1000000,
    /// 0x52D180) once wired. The screen has no Back (UI_PostRaceResults, 0x4E9A20).
    pub(crate) fn lobby_results_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::LobbyResults(r)) = &self.mode else { return Ok(()) };
        match key {
            Key::Accept => self.lobby_results_continue(now)?,
            Key::Button1 if r.host && r.restart => self.lobby_results_restart(),
            _ => {}
        }
        Ok(())
    }

    /// Continue: out of the room and to the LAN tab's lobby (observed: the LAN Lobby, never the game room). A race of a
    /// lobby made on a server (the Online Main Menu's state holds the server, #775) ends at that server's Server Lobby
    /// (**choice**: the LAN Lobby would show none of the server's lobbies).
    pub(crate) fn lobby_results_continue(&mut self, now: f32) -> Result<()> {
        if self.infinity_after_race(None) {
            self.online_play.results = None;
            return Ok(());
        }
        if self.online_session_is_mine() {
            self.online_session_leave();
        }
        self.online_play.results = None;
        if self.fe.online_main.as_ref().is_some_and(|m| m.link.is_some()) {
            self.mode = self.server_lobby_open(now);
            return Ok(());
        }
        self.act(Action::Lan, MenuKind::Main)
    }

    /// HOOK(#751): the host's Restart (the same race again for the room). Not reachable while [`RESTART_WIRED`] is
    /// false.
    fn lobby_results_restart(&mut self) {
        log::warn!("lobby results: Restart is not wired yet (#751)");
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
}
