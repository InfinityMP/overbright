//! The server's boards in the original's rankings screen (#780): UI_OLRankings_Overall, the Online tab's table of
//! ten rows (rank, name, points and three count columns) with the mode's name above it and the points-to-next-class
//! line under it.
//!
//! **Traced** (the package, read from the game's own FrontB.lzc): the ten rows' strings `RANK_TEXT_n`, `RANK_NAME_n`
//! and `RANK_POINTS_n` and each row's three count strings, the column headings (Rank, NAME, Points, Games, Wins,
//! Loss), the mode's name (`TRACKMODE_TYPE`, "Street X" as authored), the title (the string "Rankings") and the
//! "Points To Next Class:" line with its bar, the arrows beside the mode, the two scroll bars. **Inferred** (the
//! original's rankings were never observed running, its service is gone): everything the screen's code does with
//! them, the selected row's colour included.
//!
//! **Changed** (the clone's boards are time boards, not win counts): the columns are Rank, NAME, Time and Checked
//! (how the server checked the run: the Games column's place); the Wins and Loss columns, the mode arrows, the
//! horizontal scroller and the points bar have nothing to say and are not drawn; the mode's name is the trial's; the
//! line under the table says what the board is. The selected row's text takes the menus' highlight colour.

use super::*;

/// The rows' strings of the package: the rank, the name, the points and the three count columns, in the file's order
/// Loss, Wins, Games for rows 1-9 and Games, Wins, Loss for row 10 (a row's counts are named by their hashes only;
/// rows 1-9 follow a rule, row 10 has its own three; found by drawing each with a letter).
fn row_hashes(n: usize) -> [u32; 6] {
    let k = n as u32;
    let counts = if n == 10 {
        [0x9F1C_62A5, 0x9B11_D184, 0x9707_4063]
    } else {
        [0x792F_67D4 + k, 0x04B2_F6D3 + k, 0x9036_85D2 + k]
    };
    [
        fe_hash(&format!("RANK_TEXT_{n}")),
        fe_hash(&format!("RANK_NAME_{n}")),
        fe_hash(&format!("RANK_POINTS_{n}")),
        counts[0],
        counts[1],
        counts[2],
    ]
}

/// The selected row's text colour: the menus' highlight (the dialogs' selected label, R 0xCC G 0xF4 B 0x8A).
const SELECTED: [f32; 4] = [0xCC as f32 / 255.0, 0xF4 as f32 / 255.0, 0x8A as f32 / 255.0, 1.0];

/// The count strings of a row: Games (drawn as Checked), Wins and Loss (not drawn).
const GAMES: usize = 5;

impl TrialBoard {
    pub(super) fn ranking_quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package("UI_OLRankings_Overall") else { return Vec::new() };
        let mut state = ScreenState::default();
        footer(&mut state, package, "Select");
        // The headings: Rank and NAME as authored; Points is the time, Games the check; Wins and Loss go.
        state.text.insert(0x0000_DAF7, "Time".to_string());
        state.text.insert(0x03A3_8127, "Checked".to_string());
        state.hidden.extend([0x03A3_8128, 0x03A3_8129]);
        // The mode's name is the trial's; the line under the table says what the board is, in the place of the points
        // line, and the bar beside it goes with the other things a time board has no use for.
        state.text.insert(fe_hash("TRACKMODE_TYPE"), self.heading());
        state.text.insert(0xFA96_51BE, self.label.clone());
        state.hidden.extend([
            0xC52B_2B1A,
            fe_hash("performance_corner"),
            fe_hash("performance_bar4"),
            fe_hash("performance_tab"),
            fe_hash("performance_backing"),
            fe_hash("PC_LTrigger_Icon"),
            fe_hash("PC_RTrigger_Icon"),
            // The horizontal scroller under the rows.
            0x96CF_6DB5,
            0xA21C_7598,
            0x7DDB_CA45,
            0x7DDB_CA44,
            // The corners of the scroll bars (the pair of the horizontal one, and the vertical one's).
            0xECD9_AFD7,
            0xECD9_AFD8,
            0xBC1A_E95E,
            0xBC1A_E95F,
        ]);
        for n in 1..=Self::RANKING_ROWS {
            let h = row_hashes(n);
            match self.rows.get(self.top + n - 1) {
                Some(r) => {
                    let texts = [(h[0], &r.place), (h[1], &r.name), (h[2], &r.time), (h[GAMES], &r.checked)];
                    for (o, t) in texts {
                        state.text.insert(o, t.clone());
                        if self.top + n - 1 == self.selected {
                            state.color.insert(o, SELECTED);
                        }
                    }
                    // Wins and Loss.
                    state.hidden.extend([h[3], h[4]]);
                }
                None => state.hidden.extend(h),
            }
        }
        // The rows' scroll bar (a time board past ten rows): the handle follows the window; with all rows in sight
        // the bar goes.
        let total = self.rows.len();
        scroll_bar_at(&mut state, package, "ScrollBar", false, Self::RANKING_ROWS, total, self.top + 1);
        if total <= Self::RANKING_ROWS {
            state.hidden.insert(fe_hash("ScrollBar_Backing"));
        }
        layout(assets, package, &state, now - self.opened)
    }
}
