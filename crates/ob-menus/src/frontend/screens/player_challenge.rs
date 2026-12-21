//! UI_OL_Challenge, the original's challenge popup (#779), for a player challenge (#778).
//!
//! **Traced**: the package name "UI_OL_Challenge.fng" (0x7902DC) is the screen record at 0x7F8F64 with the factory
//! 0x4D6940, which builds class 0x4BE2C0 (vtable 0x794F9C). Its constructor labels the three buttons 0xDA473D2F
//! "Accept" (0x4F876B6F), 0xDA473D30 "Block" (0x308DB484) and 0xDA473D31 "Decline" (0x2C119933), then 0x4A2680 fills
//! the rows from the challenge's game record: the challenger's name to `CHALLENGE_NAME` (0x542610, the record's +0xC),
//! the labels 0x7248670A..0x7248670E "Race Mode:" (0xFD143578), "Game Type:" (0x145890EE), "Maximum Players:"
//! (0xFF1C4CFE), "Collision Detection:" (0x932538C3), "Car Performance Restrictions:" (0x480E0F39); the values
//! 0x0CA49D8B.. the mode's name by GAMEMODE (0 Circuit 0x93FDEE74, 1 Sprint 0xDCB9F861, 2 Drag 0x35102EDF, 3 Drift
//! 0xD7162CFA, 4 URL Race 0x75F903F4, 8 Outrun 0x613D3106, 10 Street X 0x30DA61E1), Ranked / Unranked, the players
//! "%d", Collision On / Off, the car class, Race Breaker On / Off; the track's name (TRKHASH) to 0x0CA49D91 and the laps
//! "%d" (NUMLAPS) to 0x0CA49D92 under the package's own labels 0x72486710 "Track Name:" and 0x72486711 "Number of
//! Laps:" (an Outrun relabels them points and time). The record's TRKDIR is read (+0x7C) but not shown. The message
//! 0x57AD6797 gets 0xD157C200 (unranked: "Entering a game room may cause you to lose any unread messages and game
//! session invites.") or 0xA53035DD (ranked).
//!
//! **Overbright**, by the issue's spec (only enumerated rows): Race Mode, Track Name, Number of Laps (the string
//! 0x7F2F7AD6 "N/A" for Sprint and Drag, as the Game Room shows them) and the direction ("Track Direction" 0xA88FFEB4,
//! "Forward" 0x9E4C4648 / "Reverse" 0x22F254AF) on the first four rows; the rows that have nothing to say here (Game
//! Type, Maximum Players, Collision Detection, Car Performance Restrictions) are hidden with their values, and so are
//! the Block button and the game-room message (no block list, no game room is entered). **Inferred**: the rows' order
//! (the original fills Race Mode first and keeps the track and laps on rows 7 and 8, so the four are moved up to rows
//! 1 to 4), and Accept focused first (the handler's first focus is not traced).

use super::*;

/// The challenger's name (the object `CHALLENGE_NAME`, its hash).
pub const NAME: u32 = 0xCC8D_0942;
pub const ACCEPT: u32 = 0xDA47_3D2F;
pub const BLOCK: u32 = 0xDA47_3D30;
pub const DECLINE: u32 = 0xDA47_3D31;
/// The game-room message under the rows.
pub const MESSAGE: u32 = 0x57AD_6797;
/// The rows' labels and values, eight each, top to bottom.
pub const LABEL_ROW: u32 = 0x7248_670A;
pub const VALUE_ROW: u32 = 0x0CA4_9D8B;
pub const ROWS: u32 = 8;
/// The rows' bands (groups, one per row), top to bottom.
pub const BAND_ROW: u32 = 0xFB67_2ABB;
/// "Challenged by:" (the object's string 0xA329D7BA; the package's own text is the German one).
pub const TITLE: u32 = 0x1637_406A;
/// The buttons' backings (groups at the buttons' places).
pub const ACCEPT_BACKING: u32 = 0x9E07_2202;
pub const BLOCK_BACKING: u32 = 0x9E07_2203;
pub const DECLINE_BACKING: u32 = 0x9E07_2204;

/// The race the popup lists, as the receiving game names it.
#[derive(Clone, Debug, PartialEq)]
pub struct ChallengeRows {
    /// The mode's name string (0x4A2680's table: Circuit 0x93FDEE74, Sprint 0xDCB9F861, Drag 0x35102EDF, Drift
    /// 0xD7162CFA, URL Race 0x75F903F4, Street X 0x30DA61E1).
    pub mode: u32,
    /// The track's name in this game's strings.
    pub track: String,
    /// `None`: an unlapped mode ("N/A").
    pub laps: Option<u8>,
    pub reverse: bool,
}

impl ChallengeRows {
    /// (label, value) of the four rows, as text.
    pub fn rows(&self, strings: &dyn Fn(u32, &str) -> String) -> [(String, String); 4] {
        let laps = match self.laps {
            Some(n) => n.to_string(),
            None => strings(0x7F2F_7AD6, "N/A"),
        };
        let direction = if self.reverse { strings(0x22F2_54AF, "Reverse") } else { strings(0x9E4C_4648, "Forward") };
        [
            (strings(0xFD14_3578, "Race Mode:"), strings(self.mode, "")),
            (strings(0xC419_592E, "Track Name:"), self.track.clone()),
            (strings(0x9C30_2C85, "Number of Laps:"), laps),
            (format!("{}:", strings(0xA88F_FEB4, "Track Direction")), direction),
        ]
    }
}

/// The popup of one offered challenge.
#[derive(Clone, Debug)]
pub struct PlayerChallenge {
    /// The server's number of the challenge (the answer names it).
    pub challenge: u32,
    /// The challenger's player number and name (the room state's).
    pub from: u32,
    pub name: String,
    pub rows: ChallengeRows,
    pub opened: f32,
    /// Accept (true) or Decline has the focus, and since when (ms).
    pub focus: (bool, f32),
}

impl PlayerChallenge {
    pub fn new(challenge: u32, from: u32, name: String, rows: ChallengeRows, now: f32) -> PlayerChallenge {
        PlayerChallenge { challenge, from, name, rows, opened: now, focus: (true, now) }
    }

    pub fn focus_accept(&mut self, accept: bool, now: f32) {
        if self.focus.0 != accept {
            self.focus = (accept, now);
        }
    }

    pub fn accept_focused(&self) -> bool {
        self.focus.0
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let Some(package) = assets.package("UI_OL_Challenge") else { return Vec::new() };
        let mut state = ScreenState::default();
        let s = |h: u32, or: &str| assets.strings.get(h).map_or_else(|| or.to_string(), str::to_string);
        state.text.insert(NAME, self.name.clone());
        state.text.insert(ACCEPT, s(0x4F87_6B6F, "Accept"));
        state.text.insert(DECLINE, s(0x2C11_9933, "Decline"));
        state.hidden.insert(BLOCK);
        state.hidden.insert(MESSAGE);
        let rows = self.rows.rows(&s);
        for i in 0..ROWS {
            let (label, value) = (LABEL_ROW + i, VALUE_ROW + i);
            match rows.get(i as usize) {
                Some((l, v)) => {
                    state.text.insert(label, l.clone());
                    state.text.insert(value, v.clone());
                }
                None => {
                    state.hidden.insert(label);
                    state.hidden.insert(value);
                }
            }
        }
        state.text.insert(TITLE, s(0xA329_D7BA, "Challenged by:"));
        // Block's backing goes with it; the bands of the rows left empty go with them.
        state.hidden.insert(BLOCK_BACKING);
        for i in 4..ROWS {
            state.hidden.insert(BAND_ROW + i);
        }
        // The focused button and its backing run HIGHLIGHT, the other UNHIGHLIGHT (the package's scripts; the code
        // that sends them is not traced, **inferred** from the scripts' names).
        let at = (self.focus.1 - self.opened).max(0.0);
        for (text, backing, on) in [(ACCEPT, ACCEPT_BACKING, self.focus.0), (DECLINE, DECLINE_BACKING, !self.focus.0)] {
            state.shown.insert(text);
            let script = if on { "HIGHLIGHT" } else { "UNHIGHLIGHT" };
            state.run(text, script, at);
            state.run(backing, script, at);
        }
        layout(assets, package, &state, now - self.opened)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_rows_say_mode_track_laps_and_direction() {
        let s = |h: u32, or: &str| if h == 0x3510_2EDF { "Drag".to_string() } else { or.to_string() };
        let r = ChallengeRows { mode: 0x3510_2EDF, track: "Main St".into(), laps: None, reverse: true };
        let rows = r.rows(&s);
        assert_eq!(rows[0], ("Race Mode:".to_string(), "Drag".to_string()));
        assert_eq!(rows[1], ("Track Name:".to_string(), "Main St".to_string()));
        assert_eq!(rows[2], ("Number of Laps:".to_string(), "N/A".to_string()));
        assert_eq!(rows[3], ("Track Direction:".to_string(), "Reverse".to_string()));
        let c = ChallengeRows { laps: Some(3), reverse: false, ..r };
        assert_eq!(c.rows(&s)[2].1, "3");
        assert_eq!(c.rows(&s)[3].1, "Forward");
    }
}
