//! Event Results after a race from the LAN lobby (#752): the original's own UI_PostRaceResults in its online form.
//!
//! **Traced** in SPEED2.EXE: the LAN and online game modes (0x850078 = 0x200 / 8) use the same results screen as
//! the offline races, UI_PostRaceResults (setup 0x4E9640, refresh 0x4E97E0), with these differences:
//!
//! - the rows are filled by 0x4D7240 as offline (RANKING_DATA_n the place, PLAYER_DATA_n the name, CAR_DATA_n the
//!   car's CAR_NAME_<car> label), and TIME_DATA_n by 0x4A4020's online branch (0x5F0100): "Blown Engine" /
//!   "Totaled" (0x01E66364 / 0xB7B75185) for a drag racer whose race ended that way, "Disconnected" (0xA7DB717F) for
//!   a racer whose connection was lost (status 0xC), else the finish time (0x577250 flag 0, as offline);
//! - no "Time Behind" alternation (0x4E9B8B runs only offline);
//! - the host (0x5FE510) gets the help bar's Restart (mask bit 0x1000000, label 0x80833FC2) and its RESTART text
//!   reads "Restart" with GROUP_BUTTON1 shown; a client's GROUP_BUTTON1 is hidden (0x4E97E0);
//! - NEXT (0x0019DE3E) reads "Quit Race" (0xFE4B4CFA) in the LAN race types (0x4E971E; "Next" only for Outrun).
//!
//! **Observed** under Wine (docs/evidence/lan-menus/23-results-host.jpg, 24-results-client.jpg): the title "Event
//! Results", columns Name / Car / Finish Time, the own row highlighted, the host's help bar Restart and Continue, the
//! client's Continue alone.
//!
//! Overbright's additions, each marked in the rows: a racer that timed out or reported no finish shows "--:--.--"
//! (the protocol carries no reason; the original shows a reason only for the drag cases above), and players who sat
//! the race out (#767) follow the racers with no place and what they were doing.

use super::*;
use crate::frontend::fe_ids;

/// "Blown Engine" (0x4A4020, drag status 8).
pub const BLOWN_ENGINE: u32 = 0x01E6_6364;
/// "Totaled" (0x4A4020, drag status 9).
pub const TOTALED: u32 = 0xB7B7_5185;
/// "Disconnected" (0x4A4020, status 0xC).
pub const DISCONNECTED: u32 = 0xA7DB_717F;
/// "Quit Race": NEXT's text in the LAN race types (0x4E971E).
pub const QUIT_RACE: u32 = 0xFE4B_4CFA;
/// UI_PostRaceResults' help-bar mask (its screen record), as offline: Continue, the in-game layout.
pub const RESULTS_MASK: u32 = 0x8001_0004;
/// The host's Restart (0x4E97AB: the mask | 0x1000000).
pub const RESTART_BIT: u32 = 0x100_0000;

/// What a row's Finish Time column shows.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum OnlineTime {
    /// A finish time, ms.
    Time(u32),
    /// A drift score.
    Score(u32),
    /// A language label: [`BLOWN_ENGINE`], [`TOTALED`], [`DISCONNECTED`].
    Label(u32),
    /// No finish and no reason: "--:--.--" (Overbright).
    NoTime,
    /// A player who sat the race out: what it was doing (Overbright, #767).
    SatOut(String),
}

/// One row of the online results.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnlineResultRow {
    /// The place, 1-based; `None` for a player who sat the race out.
    pub place: Option<u8>,
    pub name: String,
    /// The car type's name (the `CAR_NAME_<car>` label); empty when the game does not know the car.
    pub car: String,
    pub time: OnlineTime,
}

/// UI_PostRaceResults after a lobby race.
#[derive(Clone, Debug, PartialEq)]
pub struct OnlineResults {
    /// By place, then the players who sat out. At most six are drawn ([`OnlineResults::shown`]).
    pub rows: Vec<OnlineResultRow>,
    /// The local player's row.
    pub player: Option<usize>,
    /// This game hosts the room: the help bar's Restart and GROUP_BUTTON1 (0x5FE510).
    pub host: bool,
    /// The host's Restart can be taken: shown only then.
    pub restart: bool,
    pub opened: f32,
}

/// The package's rows.
pub const ROWS: usize = 6;

impl OnlineResults {
    /// The help bar: Continue, and the host's Restart.
    pub fn help_mask(&self) -> u32 {
        if self.host && self.restart { RESULTS_MASK | RESTART_BIT } else { RESULTS_MASK }
    }

    /// The rows drawn (indices into `rows`): the first six; when the local player's row is past them, it takes the
    /// sixth line (a room holds up to eight players, the package six rows).
    pub fn shown(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.rows.len().min(ROWS)).collect();
        if let Some(p) = self.player.filter(|&p| p >= ROWS && p < self.rows.len()) {
            v[ROWS - 1] = p;
        }
        v
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package("UI_PostRaceResults") else { return Vec::new() };
        let mut state = ScreenState::default();
        // The panel's fade-in, as offline (post_race.rs).
        state.chained.insert(0x8D7E_0C53);
        footer(&mut state, package, "Next");
        state.text.insert(fe_ids::HEADER_TEXT_3, assets.strings.get(0xC97A_2D22).unwrap_or("").to_string());
        if self.rows.iter().any(|r| matches!(r.time, OnlineTime::Score(_))) {
            state
                .text
                .insert(fe_ids::HEADER_TEXT_3, assets.strings.get(fe_ids::OBJ_C03F9F19).unwrap_or("Score").to_string());
        }
        let shown = self.shown();
        for n in 1..=ROWS {
            let field = |f: &str| fe_hash(&format!("{f}_DATA_{n}"));
            match shown.get(n - 1).and_then(|&i| self.rows.get(i)) {
                Some(row) => {
                    match row.place {
                        Some(p) => {
                            state.text.insert(field("RANKING"), p.to_string());
                            state.shown.insert(field("RANKING"));
                        }
                        None => {
                            state.hidden.insert(field("RANKING"));
                        }
                    }
                    state.text.insert(field("PLAYER"), row.name.clone());
                    let car = if row.car.is_empty() {
                        String::new()
                    } else {
                        assets.strings.label(&format!("CAR_NAME_{}", row.car))
                    };
                    state.text.insert(field("CAR"), car);
                    let time = match &row.time {
                        OnlineTime::Time(ms) => {
                            crate::frontend::hud::time_text((*ms).min(i32::MAX as u32 / 4) as i32 * 4)
                        }
                        OnlineTime::Score(s) => crate::frontend::hud::grouped_int((*s).min(i32::MAX as u32) as i32),
                        OnlineTime::Label(l) => assets.strings.get(*l).unwrap_or("").to_string(),
                        OnlineTime::NoTime => assets.strings.get(fe_ids::NO_LAP_TIME).unwrap_or("--:--.--").to_string(),
                        OnlineTime::SatOut(words) => words.clone(),
                    };
                    state.text.insert(field("TIME"), time);
                    state.hidden.insert(field("PLAYER_POINT"));
                }
                None => {
                    for f in ["RANKING", "PLAYER", "CAR", "TIME", "PLAYER_POINT"] {
                        state.hidden.insert(field(f));
                    }
                }
            }
        }
        // The row backings: only the local player's, by its RANKING_DATA_n's HIGHLIGHT (as offline). A sat-out own
        // row has no ranking to run it on, so it has none.
        state.chained.extend((0..ROWS as u32).map(|n| 0x949F_4946u32 + n));
        if let Some(n) = self.player.and_then(|p| shown.iter().position(|&i| i == p))
            && self.rows[shown[n]].place.is_some()
        {
            state.run(fe_hash(&format!("RANKING_DATA_{}", n + 1)), "HIGHLIGHT", 0.0);
        }
        // 0x4E97E0: RESTART reads "Restart" and GROUP_BUTTON1 shows for the host; a client's is hidden.
        if self.host && self.restart {
            state.text.insert(fe_hash("RESTART"), assets.strings.get(fe_ids::RESTART_LABEL).unwrap_or("").to_string());
        } else {
            state.hidden.insert(fe_hash("GROUP_BUTTON1"));
        }
        // 0x4E971E: NEXT reads "Quit Race" in the LAN race types.
        state.text.insert(fe_hash("NEXT"), assets.strings.get(QUIT_RACE).unwrap_or("").to_string());
        // The online timer ("45 sec") and the "disconnected" line: not in the observed frames (both INIT to HIDE or
        // stay empty there); the tournament's authentication line as offline.
        state.hidden.insert(0x9B8C_9D7A);
        state.hidden.insert(0xC18C_12FD);
        state.hidden.insert(fe_hash("OverTime"));
        state.hidden.insert(0x1F10_5857);
        layout(assets, package, &state, now - self.opened)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(place: Option<u8>, name: &str) -> OnlineResultRow {
        OnlineResultRow { place, name: name.into(), car: "RX8".into(), time: OnlineTime::Time(60_000) }
    }

    fn results(n: usize, player: Option<usize>, host: bool, restart: bool) -> OnlineResults {
        OnlineResults {
            rows: (0..n).map(|i| row(Some(i as u8 + 1), &format!("P{i}"))).collect(),
            player,
            host,
            restart,
            opened: 0.0,
        }
    }

    #[test]
    fn restart_only_for_a_host_that_can_restart() {
        assert_eq!(results(2, Some(0), false, true).help_mask(), RESULTS_MASK);
        assert_eq!(results(2, Some(0), true, false).help_mask(), RESULTS_MASK);
        assert_eq!(results(2, Some(0), true, true).help_mask(), RESULTS_MASK | RESTART_BIT);
    }

    #[test]
    fn the_own_row_is_always_drawn() {
        assert_eq!(results(4, Some(3), false, false).shown(), vec![0, 1, 2, 3]);
        assert_eq!(results(8, Some(2), false, false).shown(), vec![0, 1, 2, 3, 4, 5]);
        assert_eq!(results(8, Some(7), false, false).shown(), vec![0, 1, 2, 3, 4, 7]);
        assert_eq!(results(8, None, false, false).shown(), vec![0, 1, 2, 3, 4, 5]);
    }
}
