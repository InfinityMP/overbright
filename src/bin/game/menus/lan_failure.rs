//! #754 (from #752): the failure cases of the LAN lobby's session, each ending at the LAN Lobby with a dialog of its own:
//!
//! - **version mismatch**: the host speaks another online version; the joiner is refused with the words that say which
//!   side is older (`ob_net_proto::version_words`);
//! - **connection lost** (the server is gone and nobody carries the room on): "The connection has been lost", the
//!   original's words (observed, `docs/notes/front-end/lan-online-flow.md` screen 8; the string's id was not found, so
//!   the words are Overbright's copy of what was seen);
//! - **lost while loading**: the same while the race loads or is held on the grid;
//! - **load timeout**: the server counted this game out because its race load took too long; the race started without it.
//!
//! A host that left while the room carries on (a successor hosts, #719/#720) is not a failure: the race goes on with
//! the note "The host left. NAME is hosting now." and the results list the host as left.
//!
//! Every dialog is a one-button OK over the lobby (as the kicked game's, #750); OK leaves for the LAN Lobby, which is
//! already the screen the session ended on.

use crate::*;

/// The failure cases that end a LAN lobby session with a dialog.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum LanFailure {
    /// The host's online version differs from this game's; the text is the refusal's words.
    Version(String),
    /// The session's connection ended while the room, or the race, was up.
    Lost,
    /// The connection ended while the race loaded or waited on the grid for the others.
    LostLoading,
    /// The server started the race without this game (its load took too long).
    LoadTimeout,
}

/// "The connection has been lost" (observed in the original, screen 8).
pub(crate) const LOST_WORDS: &str = "The connection has been lost";
pub(crate) const LOST_LOADING_WORDS: &str = "The connection was lost while the race was loading.";
pub(crate) const LOAD_TIMEOUT_WORDS: &str = "The race started without you: your game took too long to load it.";

impl LanFailure {
    pub(crate) fn words(&self) -> &str {
        match self {
            LanFailure::Version(w) => w,
            LanFailure::Lost => LOST_WORDS,
            LanFailure::LostLoading => LOST_LOADING_WORDS,
            LanFailure::LoadTimeout => LOAD_TIMEOUT_WORDS,
        }
    }
}

impl Game {
    /// The one-button dialog of `failure` over `back` (the LAN Lobby), drawn over it as the kicked game's.
    pub(crate) fn lan_failure_dialog(&self, failure: &LanFailure, back: Mode) -> Mode {
        let mut mode = self.lan_create_refused(failure.words(), back);
        if let Mode::Menu(Menu::Dialog(d, outcomes)) = &mut mode
            && matches!(outcomes.first(), Some(Mode::Menu(Menu::LanLobby(_))))
        {
            d.under = Some(0);
        }
        mode
    }

    /// A session of the lobby (the room, or a race the room started) ended in `failure`: the race and its world go,
    /// the session is left and the LAN Lobby opens under the failure's dialog.
    pub(crate) fn online_lobby_failed(&mut self, failure: LanFailure) {
        let link = self.online_play.net.as_ref().map(|n| n.link.clone());
        log::warn!("online: the lobby session ended ({failure:?}; connection {link:?})");
        self.online_end_race();
        self.online_play.back_to = None;
        self.drop_drive();
        self.sim.paused_race = None;
        if self.infinity_race_failed(&failure) {
            return;
        }
        self.online_lobby_exit();
        self.online_session_leave();
        let now = self.now();
        let lobby = self.lan_lobby_open(now);
        self.mode = self.lan_failure_dialog(&failure, lobby);
    }

    /// This game's lobby race was lost to a connection that ended: while it loaded or held the grid, or later.
    pub(crate) fn online_lobby_lost(&mut self) {
        use crate::online_race::Stage;
        let loading = matches!(self.online_play.stage, Stage::None | Stage::Ready { .. } | Stage::Armed { .. });
        self.online_lobby_failed(if loading { LanFailure::LostLoading } else { LanFailure::Lost });
    }

    /// Once per tick in a lobby race: the server counted this game out of the race (its load took too long: the room
    /// is past the load and this player is no racer of it) while the game holds or runs the race. The race started
    /// without it, so its result would never count.
    pub(crate) fn online_lobby_load_timeout_tick(&mut self) {
        use crate::online_race::Stage;
        use ob_net_proto::RacePhase;
        if !self.online_play.from_lobby || !matches!(self.online_play.stage, Stage::Ready { .. } | Stage::Armed { .. } | Stage::Running) {
            return;
        }
        let Some(n) = self.online_play.net.as_ref() else { return };
        let Some(room) = n.room.as_ref() else { return };
        let past_load = matches!(room.race, RacePhase::Countdown { .. } | RacePhase::Running { .. });
        let counted_out = room.players.iter().find(|p| Some(p.id) == n.me).is_some_and(|p| !p.in_race());
        if past_load && counted_out {
            self.online_lobby_failed(LanFailure::LoadTimeout);
        }
    }
}
