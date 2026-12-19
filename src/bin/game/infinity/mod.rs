//! Infinity in the game (docs/playing/infinity.md): public and friends' lobbies, friends and invitations, in menus built
//! from the game's own strips and dialogs.
//!
//! The game is played from the Infinity Launcher, which signs the player in: the game reads that sign-in
//! (`ob_infinity::account`) and has none of its own. Without the Launcher (or `OVERBRIGHT_INFINITY=1`) nothing here
//! exists: `Game::infinity` is `None` and the menus are the original's.
//!
//! The lobby itself is the online play of `online_net`: hosted by the player who makes it, found through the meeting
//! server by its room code, direct, punched or relayed. Infinity adds the list, the invitations and the proof of each
//! player's name (`online_net::Pass`).
pub(crate) mod config;
mod flow;
pub(crate) mod join;
mod records;
mod room;
mod start;

use config::Config;
use ob_infinity::service::{Service, Snapshot};
use start::Starting;

/// Which strip is up.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) enum Page {
    #[default]
    Home,
    Lobbies,
    Friends,
    Invitations,
    /// The player's own record, from the records server.
    Record,
}

/// What an entry of a strip does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Row {
    Go(Page),
    Refresh,
    Create {
        public: bool,
    },
    /// Join the lobby with this code.
    Join {
        code: String,
        public: bool,
    },
    /// Take this player's invitation.
    Take {
        from: String,
        code: String,
    },
    Invite(String),
    Accept(String),
    /// The lobby's Game Room.
    Room,
    /// Driving together in the lobby.
    Drive,
    Leave,
    /// Only tells something.
    Nothing,
}

/// The lobby this game is in through Infinity.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct InLobby {
    /// On the public list while this game hosts it.
    pub(crate) public: bool,
    /// The wait dialog is up until the room is joined.
    pub(crate) joining: bool,
}

/// The state behind the menus (a field of `Game`).
pub(crate) struct Infinity {
    pub(crate) cfg: Config,
    /// `None`: it could not start (or a picture's made-up one).
    pub(crate) service: Option<Service>,
    /// The service's last word, taken when its revision moved.
    pub(crate) seen: Snapshot,
    revision: u64,
    page: Page,
    /// The entries of the strip or list built last: text and deed. `Action::InfinityRow` is an index into it. In a list
    /// a tab in the text parts off the right column.
    pub(crate) rows: Vec<(String, Row)>,
    /// Opened from free roam's pause menu, not from the main menu.
    pub(crate) in_city: bool,
    /// The list was asked for and not answered since.
    asked_list: Option<u64>,
    starting: Option<Starting>,
    /// The lobby the Launcher started the game for.
    pub(crate) join: Option<join::Join>,
    pub(crate) lobby: Option<InLobby>,
    /// The online race this player ended, until the room's results come; and the stay in the lobby (`records`).
    race: Option<ob_infinity::records::Race>,
    stay: Option<records::Stay>,
    /// When the service was last told about the lobby.
    told: Option<std::time::Instant>,
    /// When this host last set the room's game up.
    staged: Option<std::time::Instant>,
}

impl Infinity {
    pub(crate) fn new(cfg: Config, service: Option<Service>) -> Infinity {
        Infinity {
            cfg,
            service,
            seen: Snapshot::default(),
            revision: 0,
            page: Page::Home,
            rows: Vec::new(),
            in_city: false,
            asked_list: None,
            starting: None,
            join: None,
            lobby: None,
            race: None,
            stay: None,
            told: None,
            staged: None,
        }
    }
}
