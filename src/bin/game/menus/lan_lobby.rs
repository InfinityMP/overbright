//! The LAN tab with online play on (#747): the original's own lobby screen (PC_OL_Lobby, `screens::LanLobby`) with
//! the games found on this network, and its four buttons: Create Game, Join Game, Refresh, Join code.
//!
//! Online off (the default) never reaches this: UI_Main's LAN opens the original's UI_PC_LAN_ServerSelect and opens
//! no socket. With online on, opening the tab asks the local network once (`ob_net::discovery::find_games`, on a
//! thread of its own, the frame loop never waits on it), and Refresh asks again; nothing else opens a socket until the
//! player creates or joins a game. A found game is listed only when this game has its track (`career.tracks`) and
//! reads its mode; the list shows the game's name, mode, racers, track, answer time and whether it needs its join
//! code, never a player's name.
//!
//! Create Game hosts through the one session path (`online_session_start`, #745) and sets up the room's lobby game
//! (the name the player goes by online, the Quick Race record's Circuit, four players, open on this network) once the
//! room names this game the host; Create Game's own screens are #748. Join Game opens the join code box for the
//! selected game: the code's secret proves the host, the address is the one the game answered from. Join code opens the
//! same box without a game: the room code finds its host on the network (#744). The dialogs stand over the lobby and
//! Back returns to it.

use crate::menus::lan_online::{LanOnline, LanPage};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{LanLobby, LobbyAction, LobbyMode, LobbyRow};
use ob_net::discovery::FoundGame;
use ob_net_proto::{Access, LobbySetup, RaceMode};

/// How long one search listens for answers (ms). A host on the same network answers within a few ms; the original's
/// search dialog stayed up to 5 s, its list re-read every 3 s.
pub(crate) const SEARCH_MS: u64 = 800;

/// The lobby query's port, and the one a hosted game answers on (tests use one of their own).
pub(crate) fn discovery_port() -> u16 {
    #[cfg(test)]
    if let Some(p) = TEST_DISCOVERY.with(|c| c.get()) {
        return p;
    }
    // The developer harness's two-process check (scripts/checks/online_two_hosts.sh, case lan-lobby) names a port of its
    // own, so it never takes the game's. Without the harness build the variable is not read.
    #[cfg(feature = "dev-harness")]
    if let Some(p) = std::env::var("OB_LOBBY_DISCOVERY_PORT").ok().and_then(|v| v.trim().parse::<u16>().ok()) {
        return p;
    }
    ob_net::discovery::DISCOVERY_PORT
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_DISCOVERY: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
}

pub(crate) fn lobby_mode(m: RaceMode) -> LobbyMode {
    match m {
        RaceMode::Sprint => LobbyMode::Sprint,
        RaceMode::Circuit => LobbyMode::Circuit,
        RaceMode::Url => LobbyMode::Url,
        RaceMode::StreetX => LobbyMode::StreetX,
        RaceMode::Drag => LobbyMode::Drag,
        RaceMode::Drift => LobbyMode::Drift,
    }
}

impl Game {
    /// UI_Main's LAN with online play on: the lobby, its first search running.
    pub(crate) fn lan_lobby_open(&mut self, now: f32) -> Mode {
        self.lan_lobby_search();
        Mode::Menu(Menu::LanLobby(Box::new(LanLobby::new(now))))
    }

    /// One lobby query on a thread of its own (a running one is dropped: its answers are not wanted any more).
    fn lan_lobby_search(&mut self) {
        let (tx, rx) = std::sync::mpsc::channel();
        let port = discovery_port();
        let spawned = std::thread::Builder::new().name("lan-lobby-search".into()).spawn(move || {
            let r = ob_net::discovery::find_games(port, std::time::Duration::from_millis(SEARCH_MS))
                .map_err(|e| e.to_string());
            let _ = tx.send(r);
        });
        self.online_play.lan_search = spawned.is_ok().then_some(rx);
    }

    /// Refresh on the lobby shown now: a new search, the list marked searching.
    pub(crate) fn lan_lobby_refresh(&mut self) {
        self.lan_lobby_search();
        if let Some(l) = self.lan_lobby_mut() {
            l.searching = true;
            l.notice = None;
        }
    }

    /// The lobby shown now: the screen itself, or the one under its dialog.
    fn lan_lobby_mut(&mut self) -> Option<&mut LanLobby> {
        match &mut self.mode {
            Mode::Menu(Menu::LanLobby(l)) => Some(l),
            Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref_mut(),
            _ => None,
        }
    }

    /// The games a search found, as the list shows them: only those whose track this game has.
    pub(crate) fn lan_lobby_rows(&self, found: &[FoundGame]) -> Vec<LobbyRow> {
        let career = &self.game_data.career;
        found
            .iter()
            .filter_map(|f| {
                let track = u16::try_from(f.game.track).ok().filter(|t| career.tracks.contains_key(t))?;
                Some(LobbyRow {
                    name: f.game.name.clone(),
                    mode: lobby_mode(f.game.mode),
                    racers: f.game.racers,
                    max_players: f.game.max_players,
                    course: ob_menus::frontend::quick_race::track_name(&self.game_data.assets, career, track, false),
                    ping_ms: f.answer_ms,
                    locked: f.game.access == Access::Code,
                    racing: f.game.phase != ob_net::discovery::LanPhase::Waiting,
                    addr: Some(f.addr),
                })
            })
            .collect()
    }

    /// Once per front-end tick: a finished search fills the list.
    pub(crate) fn lan_lobby_poll(&mut self) {
        let Some(rx) = &self.online_play.lan_search else { return };
        let result = match rx.try_recv() {
            Ok(r) => r,
            Err(std::sync::mpsc::TryRecvError::Empty) => return,
            Err(std::sync::mpsc::TryRecvError::Disconnected) => Err("the search stopped".into()),
        };
        self.online_play.lan_search = None;
        let rows = result.as_ref().map(|f| self.lan_lobby_rows(f));
        if let Some(l) = self.lan_lobby_mut() {
            match rows {
                Ok(rows) => l.found(rows),
                Err(why) => {
                    l.found(Vec::new());
                    l.notice = Some(tx::fill("lobby.search_failed", &[("why", &why)]));
                }
            }
        }
    }

    /// The lobby game Create Game sets up: the player's online name, the Quick Race record's Circuit (else its
    /// Sprint), four players, open on this network.
    pub(crate) fn lan_default_lobby(&self) -> Option<LobbySetup> {
        let name: String = self
            .online_play
            .settings
            .as_ref()
            .map(|s| {
                s.name
                    .chars()
                    .filter(|c| u32::from(*c) < 0x100 && !c.is_control())
                    .take(ob_net_proto::limits::GAME_NAME_CHARS)
                    .collect()
            })
            .unwrap_or_default();
        let name = name.trim().to_string();
        let race =
            self.online_setup(screens::QrMode::Circuit).or_else(|| self.online_setup(screens::QrMode::Sprint))?;
        let setup = LobbySetup { name, race, max_players: 4, access: Access::Open };
        use ob_net_proto::Validate;
        setup.validate().is_ok().then_some(setup)
    }

    /// A dialog over the lobby.
    fn lan_lobby_dialog(&mut self, lobby: LanLobby, page: LanPage, now: f32) -> &mut LanOnline {
        let held = self.online_session_view().is_some() || self.online_play.net.is_some();
        let mut o = LanOnline::new(now, if held { LanPage::InGame } else { page });
        o.lobby = Some(Box::new(lobby));
        self.mode = Mode::Menu(Menu::LanOnline(Box::new(o)));
        match &mut self.mode {
            Mode::Menu(Menu::LanOnline(o)) => o,
            _ => unreachable!(),
        }
    }

    pub(crate) fn lan_lobby_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::LanLobby(l)) = &mut self.mode else { return Ok(()) };
        let Some(action) = l.key(key, now) else { return Ok(()) };
        let lobby = (**l).clone();
        match action {
            LobbyAction::Back => {
                self.online_play.lan_search = None;
                self.mode = self.icon_menu(MenuKind::Main);
            }
            LobbyAction::Refresh => self.lan_lobby_refresh(),
            // Create Game's screens (#748): the notice when due, the name box, the race, the options.
            LobbyAction::Create => self.lan_create_open(lobby, now),
            LobbyAction::JoinCode => {
                self.lan_lobby_dialog(lobby, LanPage::Code, now);
            }
            LobbyAction::Join(None) => {
                if let Some(l) = self.lan_lobby_mut() {
                    l.notice = Some(tx::get("lobby.pick_row").to_string());
                }
            }
            LobbyAction::Join(Some(i)) => {
                let target = lobby.rows.get(i).and_then(|r| r.addr.map(|a| (a, r.name.clone())));
                let o = self.lan_lobby_dialog(lobby, LanPage::Code, now);
                o.target = target;
            }
        }
        Ok(())
    }

    /// The help bar's mask and opening time for the lobby: record 0x7F8DF8's 0x4401 is Back, Quit Game and EA
    /// Messenger (0x4000); in LAN mode the original shows only Back and Quit Game (**observed** under Wine, frame 06;
    /// the code that drops the messenger is not traced).
    pub(crate) fn lan_lobby_help(l: &LanLobby) -> (Option<u32>, f32) {
        (screens::help_mask(screens::LOBBY_PACKAGE).map(|m| m & !0x4000), l.opened)
    }
}
