//! The Server Lobby hub screen (#773): the first screen after the player has connected to a server, in the lobby look
//! of the original (PC_OL_Lobby, drawn by the shared [`ListPanel`] component): the open lobbies, the players in the
//! Server Lobby, **Create lobby**, **Join**, **Free roam** and the page switch, with an empty state for each list.
//!
//! The two panels share the list: the fourth button reads **Players** on the lobbies page and **Lobbies** on the
//! players page and switches them (both counters stay on screen: Players Online, Games Created). **Join** takes the
//! selected lobby (on the players page it goes back to the lobbies); Accept on a lobby row joins it; **Back** leaves
//! the Server Lobby (the game decides where to: Logoff).
//!
//! **Inferred**: everything. The original has no server lobby; its lobby look (PC_OL_Lobby) is reused as the LAN tab's
//! is, with the Type / Racers / Ping / Course columns carrying the lobby's mode, racers, answer time and track, and on
//! the players page the status and where the player is.
//!
//! Nothing here opens a socket: the game feeds it from the server's messages and acts on what a key or click asked for.

use super::list_panel::*;
use super::*;
use crate::frontend::online_text as tx;
use super::lan_lobby::LobbyMode;

/// The Server Lobby's chat strip on the 640 × 480 canvas: left, top, right, bottom (**inferred**: the package has no chat
/// area of its own; the strip sits under the list), and the history rows it shows above the typing line.
pub const HUB_CHAT_AREA: [f32; 4] = [28.0, 431.0, 466.0, 477.0];
pub const HUB_CHAT_ROWS: usize = 1;

/// Which list the panel shows.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LobbyPage {
    Lobbies,
    Players,
}

/// Where a player of the presence list is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubWhere {
    InHub,
    /// In a lobby game (its name when the lobby list has it).
    InGame(Option<String>),
    Racing(Option<String>),
    FreeRoam(u16),
}

/// One player of the presence list.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubPlayer {
    pub id: u32,
    pub name: String,
    pub at: HubWhere,
    /// The lobby game the player is in (what Join friend asks for); `None` when it is in no listed game.
    pub game: Option<u32>,
    /// The player's invitation to this one is open: the row says so (#774).
    pub invited_me: bool,
    /// This player's chat lines are hidden here (its own mute: the lobby has no host).
    pub muted: bool,
}

/// One open lobby.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HubGame {
    /// Its number on the server (what Join asks for).
    pub id: u32,
    pub name: String,
    pub mode: LobbyMode,
    pub racers: u8,
    pub max_players: u8,
    pub course: String,
    pub locked: bool,
    pub racing: bool,
}

/// Where the connection to the Server Lobby is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubState {
    Connecting,
    In,
    /// Not in the lobby, with the words for the player.
    Failed(String),
}

/// What a key or click asked for.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ServerLobbyAction {
    Create,
    /// Join (or Accept on a row): the lobby's number, None when none is picked.
    Join(Option<u32>),
    FreeRoam,
    /// Join friend (the players page): the player's number.
    JoinFriend(Option<u32>),
    /// Invite (the players page): the player's number.
    Invite(Option<u32>),
    Back,
}

/// What an answered dialog over the screen asks the game to do when the screen is back (the dialogs' outcomes are
/// screens, so the answer travels in one).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum HubIntent {
    /// Take an invitation (its number).
    Accept(u32),
    Decline(u32),
    /// Make a lobby and invite this player (number, name) into it.
    InviteCreate(u32, String),
}

#[derive(Clone, Debug)]
pub struct ServerLobby {
    pub opened: f32,
    pub panel: ListPanel,
    pub page: LobbyPage,
    pub state: HubState,
    pub games: Vec<HubGame>,
    pub players: Vec<HubPlayer>,
    /// The connection's answer time, ms (shown in every lobby's Connection column).
    pub ping_ms: Option<u32>,
    pub notice: Option<String>,
    /// The answer of a dialog that stood over the screen, for the game to carry out.
    pub pending: Option<HubIntent>,
    /// The game's list version these lists are from (the lists are refreshed when it moved on).
    pub seen: u32,
}

impl ServerLobby {
    /// The screen as it opens: connecting, the focus on Create lobby, Up from the list to Join.
    pub fn new(now: f32) -> ServerLobby {
        ServerLobby {
            opened: now,
            panel: ListPanel::new(0, 1, now),
            page: LobbyPage::Lobbies,
            state: HubState::Connecting,
            games: Vec::new(),
            players: Vec::new(),
            ping_ms: None,
            notice: None,
            pending: None,
            seen: 0,
        }
    }

    /// Rows of the page shown.
    /// The screen again after a game's screens (Create lobby, a join, a room) stood over it: connecting afresh, the
    /// lists empty until the server's messages come, the focus where it was.
    pub fn reopen(&mut self, now: f32) {
        self.opened = now;
        self.panel.focus_since = now;
        self.state = HubState::Connecting;
        self.games.clear();
        self.players.clear();
        self.ping_ms = None;
        self.changed();
    }

    pub fn len(&self) -> usize {
        match self.page {
            LobbyPage::Lobbies => self.games.len(),
            LobbyPage::Players => self.players.len(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// The lists changed: the selection stays inside the page shown.
    pub fn changed(&mut self) {
        self.panel.resize(self.len());
    }

    pub fn set_page(&mut self, page: LobbyPage, now: f32) {
        if self.page != page {
            self.page = page;
            self.panel.reset(self.len());
            self.panel.focus_since = now;
        }
    }

    /// The selected lobby's number (the lobbies page only).
    pub fn selected_game(&self) -> Option<u32> {
        (self.page == LobbyPage::Lobbies).then(|| self.games.get(self.panel.selected).map(|g| g.id)).flatten()
    }

    /// The selected player's number (the players page only).
    pub fn selected_player(&self) -> Option<u32> {
        (self.page == LobbyPage::Players).then(|| self.players.get(self.panel.selected).map(|p| p.id)).flatten()
    }

    /// Keys as the lobby's: Left / Right along the buttons, Down into the list, Up from its first row back to Join;
    /// Accept presses the focused button or joins the selected lobby; Back leaves.
    pub fn key(&mut self, key: Key, now: f32) -> Option<ServerLobbyAction> {
        let len = self.len();
        Some(match self.panel.key(key, len, now)? {
            PanelKey::Back => ServerLobbyAction::Back,
            PanelKey::Button(0) => ServerLobbyAction::Create,
            PanelKey::Button(1) if self.page == LobbyPage::Players => ServerLobbyAction::JoinFriend(self.selected_player()),
            PanelKey::Button(1) => ServerLobbyAction::Join(self.selected_game()),
            PanelKey::Button(2) if self.page == LobbyPage::Players => ServerLobbyAction::Invite(self.selected_player()),
            PanelKey::Button(2) => ServerLobbyAction::FreeRoam,
            PanelKey::Button(_) => {
                let to = if self.page == LobbyPage::Lobbies { LobbyPage::Players } else { LobbyPage::Lobbies };
                self.set_page(to, now);
                return None;
            }
            PanelKey::Row(_) if self.page == LobbyPage::Lobbies => ServerLobbyAction::Join(self.selected_game()),
            PanelKey::Row(_) => return None,
        })
    }

    fn mode_word(assets: &Assets, m: LobbyMode) -> String {
        assets.strings.get(m.label()).unwrap_or("").to_string()
    }

    /// The rows of the page shown.
    pub fn rows(&self, assets: &Assets) -> Vec<PanelRow> {
        let dash = || tx::get("lobby.ping_unknown").to_string();
        match self.page {
            LobbyPage::Lobbies => self
                .games
                .iter()
                .map(|g| PanelRow {
                    cells: [
                        g.name.clone(),
                        Self::mode_word(assets, g.mode),
                        if g.racing { tx::get("lobby.racing").to_string() } else { format!("{}/{}", g.racers, g.max_players) },
                        self.ping_ms.map_or_else(dash, |ms| format!("{ms}ms")),
                        g.course.clone(),
                    ],
                    lock: Some(g.locked),
                })
                .collect(),
            LobbyPage::Players => self
                .players
                .iter()
                .map(|p| {
                    let (status, at) = match &p.at {
                        HubWhere::InHub => (tx::get("hub.status.lobby"), String::new()),
                        HubWhere::InGame(g) => (tx::get("hub.status.game"), g.clone().unwrap_or_default()),
                        HubWhere::Racing(g) => (tx::get("hub.status.racing"), g.clone().unwrap_or_default()),
                        HubWhere::FreeRoam(n) => {
                            (tx::get("hub.status.roam"), tx::fill("hub.where.roam", &[("n", &n.to_string())]))
                        }
                    };
                    // An open invitation to this player shows in the status; a hidden player says so in the next column.
                    let status = if p.invited_me { tx::get("hub.status.invited") } else { status };
                    let muted = if p.muted { tx::get("hub.muted").to_string() } else { String::new() };
                    PanelRow { cells: [p.name.clone(), status.to_string(), muted, String::new(), at], lock: None }
                })
                .collect(),
        }
    }

    pub fn quads(&self, assets: &Assets, now: f32) -> Vec<Quad> {
        let connected = self.state == HubState::In;
        let rows = if connected { self.rows(assets) } else { Vec::new() };
        let counters = if connected {
            (self.players.len().to_string(), self.games.len().to_string())
        } else {
            (String::new(), String::new())
        };
        let lobbies = self.page == LobbyPage::Lobbies;
        let empty = match (&self.state, &self.notice) {
            (HubState::Connecting, _) => [tx::get("hub.connecting").to_string(), String::new()],
            (HubState::Failed(w), _) => [w.clone(), tx::fill("hub.retry", &[("accept", &ob_settings::pad::extras::accept_name())])],
            (HubState::In, Some(n)) => [n.clone(), String::new()],
            (HubState::In, None) if lobbies => [tx::get("hub.empty.1").to_string(), tx::get("hub.empty.2").to_string()],
            (HubState::In, None) => [tx::get("hub.players_empty.1").to_string(), tx::get("hub.players_empty.2").to_string()],
        };
        // The lobbies page keeps the package's own column words (Type, Racers, Course, Connection).
        let headers = if lobbies {
            [None, None, None, None]
        } else {
            [Some(tx::get("hub.col_status").to_string()), Some(String::new()), Some(tx::get("hub.col_where").to_string()), Some(String::new())]
        };
        let view = PanelView {
            texts: Vec::new(),
            title: tx::get("hub.title"),
            counters,
            labels: [
                Some(tx::get("hub.create").to_string()),
                Some(tx::get(if lobbies { "hub.join" } else { "hub.join_friend" }).to_string()),
                Some(tx::get(if lobbies { "hub.free_roam" } else { "hub.invite" }).to_string()),
                Some(tx::get(if lobbies { "hub.players" } else { "hub.lobbies" }).to_string()),
            ],
            headers,
            rows: &rows,
            empty,
        };
        panel_quads(assets, &self.panel, &view, self.opened, now)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn game(i: u32) -> HubGame {
        HubGame { id: 100 + i, name: format!("G{i}"), mode: LobbyMode::Circuit, racers: 1, max_players: 4, course: "T".into(), locked: i % 2 == 0, racing: false }
    }

    fn player(i: u32) -> HubPlayer {
        HubPlayer { id: i, name: format!("P{i}"), at: HubWhere::InHub, game: None, invited_me: false, muted: false }
    }

    #[test]
    fn every_button_and_row_is_reached_by_keys() {
        let mut l = ServerLobby::new(0.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::Create));
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::Join(None)), "no lobby to join");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::FreeRoam));
        l.games = (0..20).map(game).collect();
        l.players = (0..3).map(player).collect();
        l.changed();
        l.key(Key::Left, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::Join(Some(100))));
        l.key(Key::Down, 2.0);
        for _ in 0..19 {
            l.key(Key::Down, 2.0);
        }
        assert_eq!((l.panel.selected, l.panel.top), (19, 5));
        assert_eq!(l.key(Key::Accept, 2.0), Some(ServerLobbyAction::Join(Some(119))), "Accept on a row joins it");
        assert_eq!(l.key(Key::Back, 2.0), Some(ServerLobbyAction::Back));
    }

    #[test]
    fn the_fourth_button_switches_the_two_panels() {
        let mut l = ServerLobby::new(0.0);
        l.games = (0..4).map(game).collect();
        l.players = (0..2).map(player).collect();
        l.changed();
        for _ in 0..3 {
            l.key(Key::Right, 1.0);
        }
        assert_eq!(l.key(Key::Accept, 1.0), None);
        assert_eq!(l.page, LobbyPage::Players);
        assert_eq!(l.len(), 2);
        l.key(Key::Down, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), None, "a player row takes nothing");
        l.key(Key::Up, 1.0);
        assert_eq!(l.panel.focus, PanelFocus::Button(1));
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::JoinFriend(Some(0))), "Join friend takes the selected player");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::Invite(Some(0))), "Invite takes the selected player");
        l.key(Key::Right, 1.0);
        assert_eq!(l.key(Key::Accept, 1.0), None);
        assert_eq!(l.page, LobbyPage::Lobbies, "the fourth button goes back to the lobbies");
        assert_eq!(l.selected_game(), Some(100));
        assert_eq!(l.key(Key::Left, 1.0), None);
        assert_eq!(l.key(Key::Accept, 1.0), Some(ServerLobbyAction::FreeRoam), "Free roam is on the lobbies page");
    }

    #[test]
    fn lists_that_shrink_keep_the_selection_inside() {
        let mut l = ServerLobby::new(0.0);
        l.games = (0..20).map(game).collect();
        l.changed();
        l.key(Key::Right, 0.0);
        l.key(Key::Down, 0.0);
        for _ in 0..19 {
            l.key(Key::Down, 0.0);
        }
        l.games.truncate(3);
        l.changed();
        assert_eq!((l.panel.selected, l.panel.top), (2, 0));
        l.games.clear();
        l.changed();
        assert_eq!(l.panel.focus, PanelFocus::Button(1));
        assert_eq!(l.selected_game(), None);
    }
}
