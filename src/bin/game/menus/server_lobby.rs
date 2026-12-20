//! The Server Lobby hub screen (#773): the game's side of `screens::ServerLobby`.
//!
//! The screen opens as [`Menu::ServerLobby`] in the state "connecting"; the front-end tick ([`Game::server_lobby_tick`])
//! then opens the one connection that screen lives on (`GameAsk::Hub`: the server's greeting, then [`ClientMsg::EnterHub`]
//! with the player's online name) and keeps the lists from what the server pushes: `HubEntered`, `Presence`, `Lobbies`.
//! The connection exists only while the screen is up: any other screen (Create lobby's, a join's, a room) drops it, and the
//! screen connects afresh when it comes back (the lists are pushed whole on entering).
//!
//! Create lobby is Create Game's screens (`lan_create_open`), Join is the join of the LAN tab's server games
//! (`lan_server_go`), both over a [`LanLobby`] that carries this screen (`LanLobby::hub`) so their Back and their end
//! return here. Free roam is #771's; until it lands the button says so. Invites ([`ServerMsg::Invited`]) are not shown yet.
//! With online play off the screen is not reachable and nothing here runs.

use crate::menus::lan_lobby::lobby_mode;
use crate::menus::lan_online::LanPage;
use crate::online_internet::{Route, server_unreachable};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{HubGame, HubPlayer, HubState, HubWhere, LanLobby, ServerLobby, ServerLobbyAction};
use ob_net::{Client, ClientEvent, ClientOptions, GameAsk, JoinRequest};
use ob_net_proto::{Access, GamePhase, GameEntry, PresenceEntry, PresenceState, Profile, RefuseReason, ServerMsg};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long entering the Server Lobby may take (connect, hello, entry).
pub(crate) const ENTER_MS: u64 = 8_000;

/// The connection of the open Server Lobby screen and what the server last told it.
pub(crate) struct HubSession {
    client: Option<Client>,
    /// The server answered the entry: the lists are the server's.
    entered: bool,
    started: Instant,
    hello_at: Option<Instant>,
    games: BTreeMap<u32, GameEntry>,
    players: BTreeMap<u32, PresenceEntry>,
}

impl Drop for HubSession {
    fn drop(&mut self) {
        if let Some(c) = &self.client {
            c.close();
        }
    }
}

impl HubSession {
    /// The connection, for a game made or joined from the lobby (the session ends here, the connection goes on).
    pub(crate) fn take_client(&mut self) -> Option<Client> {
        self.client.take()
    }

    fn start(route: Route, name: &str, key: Option<std::sync::Arc<ob_net::player_key::PlayerKey>>) -> Result<HubSession, String> {
        let profile = Profile { name: name.to_string(), car: 0, color: 0 };
        let join = JoinRequest { room: String::new(), profile, resume: None };
        // The options a lobby server's game takes (`Net`): chat and shared traffic asked for, never a successor, so the
        // connection can become the game's own.
        let opts = ClientOptions {
            build: ob_core::build_info::VERSION.to_string(),
            games: Some(GameAsk::Hub),
            chat: true,
            traffic: true,
            reach: Some(ob_net_proto::Reach::unreachable()),
            // The player's key for this server (#768), as the shared world's connection proves it (#771).
            chat_key: key,
            ..ClientOptions::default()
        };
        let client = route.connect(join, opts).map_err(|e| server_unreachable(&e.to_string()))?;
        Ok(HubSession { client: Some(client), entered: false, started: Instant::now(), hello_at: None, games: BTreeMap::new(), players: BTreeMap::new() })
    }

    /// What the server said since the last call: whether the lists changed, and a state the screen goes to.
    fn poll(&mut self, entered: bool) -> (bool, Option<HubState>, Option<u32>) {
        let (mut changed, mut state, mut ping) = (false, None, None);
        let events = self.client.as_ref().map(|c| c.poll_events()).unwrap_or_default();
        for ev in events {
            match ev {
                ClientEvent::Msg(ServerMsg::Hello { .. }) => self.hello_at = Some(Instant::now()),
                ClientEvent::Msg(ServerMsg::HubEntered { .. }) => {
                    self.entered = true;
                    ping = self.hello_at.map(|t| t.elapsed().as_millis().min(9_999) as u32);
                    state = Some(HubState::In);
                    changed = true;
                }
                ClientEvent::Msg(ServerMsg::Presence(u)) => {
                    for id in u.left {
                        self.players.remove(&id);
                    }
                    for p in u.players {
                        self.players.insert(p.id, p);
                    }
                    changed = true;
                }
                ClientEvent::Msg(ServerMsg::Lobbies(u)) => {
                    for id in u.closed {
                        self.games.remove(&id);
                    }
                    for g in u.games {
                        self.games.insert(g.game, g);
                    }
                    changed = true;
                }
                ClientEvent::Msg(ServerMsg::HubRefused(why) | ServerMsg::Refused(why)) => {
                    state = Some(HubState::Failed(match why {
                        RefuseReason::NoHub => tx::get("hub.no_hub").to_string(),
                        RefuseReason::NameTaken => tx::get("internet.name_taken").to_string(),
                        other => crate::online_internet::refused_words(&other),
                    }));
                }
                ClientEvent::Msg(ServerMsg::Kicked(_)) => {
                    state = Some(HubState::Failed(tx::fill("hub.dropped", &[("why", tx::get("internet.dropped"))])));
                }
                ClientEvent::Closed(why) => {
                    let words = if entered { tx::fill("hub.dropped", &[("why", &ob_net::status::plain_reason(&why))]) } else { server_unreachable(&why) };
                    state = Some(HubState::Failed(words));
                }
                _ => {}
            }
        }
        (changed, state, ping)
    }
}

impl Game {
    /// The screen's first opening: connecting, the focus on Create lobby. (The entry from the Online Main Menu.)
    pub(crate) fn server_lobby_open(&mut self, now: f32) -> Mode {
        self.online_play.hub = None;
        Mode::Menu(Menu::ServerLobby(Box::new(ServerLobby::new(now))))
    }

    /// The Server Lobby screen again after another screen stood over it (a `LanLobby` that carries it).
    pub(crate) fn lobby_screen(&self, lobby: Box<LanLobby>, now: f32) -> Mode {
        match lobby.hub {
            Some(mut hub) => {
                hub.reopen(now);
                Mode::Menu(Menu::ServerLobby(hub))
            }
            None => Mode::Menu(Menu::LanLobby(lobby)),
        }
    }

    /// A game or lobby screen of the lobby server that carries the Server Lobby (Create lobby, Join).
    fn hub_carrier(hub: &ServerLobby) -> Box<LanLobby> {
        let mut l = LanLobby::new(hub.opened);
        l.hub = Some(Box::new(hub.clone()));
        l.searching = false;
        Box::new(l)
    }

    fn server_lobby_mut(&mut self) -> Option<&mut ServerLobby> {
        match &mut self.mode {
            Mode::Menu(Menu::ServerLobby(s)) => Some(s),
            _ => None,
        }
    }

    /// The server the Server Lobby is on: the one the Online Main Menu was entered with (#769: its address and the key
    /// accepted for it), else the launcher's lobby server (the tests and the shots).
    pub(crate) fn hub_route(&self) -> Option<ob_net::JoinCode> {
        if let Some(link) = self.fe.online_main.as_ref().and_then(|m| m.link.as_ref()) {
            return Some(ob_net::JoinCode { addr: link.addr, auth: ob_net::Auth::Fingerprint(link.pin()) });
        }
        match self.online_play.settings.as_ref()?.lobby_server_code() {
            Some(Ok(code)) => Some(code),
            _ => None,
        }
    }

    /// The name the player goes by on the server: the profile brought to it (Choose profile), else the online name.
    pub(crate) fn hub_name(&self) -> String {
        let profile = self.fe.online_main.as_ref().filter(|m| m.link.is_some()).map(|m| m.profile.trim().to_string());
        match profile {
            Some(p) if !p.is_empty() => p,
            _ => self.online_play.settings.as_ref().map(|s| s.name.trim().to_string()).unwrap_or_default(),
        }
    }

    /// The screen, or a screen of Create lobby's or Join's that carries it (their Back returns here), is up: the player
    /// stays in the Server Lobby's presence meanwhile.
    fn hub_wanted(&self) -> bool {
        match &self.mode {
            Mode::Menu(Menu::ServerLobby(_)) => true,
            Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_ref().is_some_and(|l| l.hub.is_some()),
            _ => self.online_play.create.as_ref().is_some_and(|c| c.lobby.hub.is_some()),
        }
    }

    /// Once per front-end tick: the connection opens while the screen waits for it, takes what the server pushed, and is
    /// dropped when no screen of the hub's is up.
    pub(crate) fn server_lobby_tick(&mut self) {
        if !self.hub_wanted() {
            self.online_play.hub = None;
            return;
        }
        let on_screen = matches!(self.mode, Mode::Menu(Menu::ServerLobby(_)));
        let connecting = matches!(&self.mode, Mode::Menu(Menu::ServerLobby(s)) if s.state == HubState::Connecting);
        if self.online_play.hub.is_none() {
            // Only the screen itself connects; a screen of Create / Join that lost the connection goes on without it.
            if !(on_screen && connecting) {
                return;
            }
            let started = match (self.hub_route(), self.hub_name()) {
                (Some(code), name) => {
                    let key = self.fe.online_main.as_ref().and_then(|m| m.link.as_ref()).and_then(|l| l.key.clone());
                    HubSession::start(Route::to(code), &name, key)
                }
                (None, _) => Err(match self.online_play.settings.as_ref().and_then(|s| s.lobby_server_code()) {
                    Some(Err(why)) => why,
                    _ => tx::get("internet.no_server").to_string(),
                }),
            };
            match started {
                Ok(h) => self.online_play.hub = Some(h),
                Err(why) => {
                    if let Some(s) = self.server_lobby_mut() {
                        s.state = HubState::Failed(why);
                    }
                }
            }
            return;
        }
        let Some(h) = self.online_play.hub.as_mut() else { return };
        let was_entered = h.entered;
        let (changed, state, ping) = h.poll(was_entered);
        let timed_out = !h.entered && h.started.elapsed() > Duration::from_millis(ENTER_MS);
        let entered = h.entered;
        let (games, players) = if changed || (connecting && entered) { (Some(self.hub_games()), Some(self.hub_players())) } else { (None, None) };
        let failed = matches!(state, Some(HubState::Failed(_)));
        let count = if changed { self.online_play.hub.as_ref().map(|h| h.players.len()) } else { None };
        if let Some(n) = count {
            self.online_main_note_players(u16::try_from(n).unwrap_or(u16::MAX));
        }
        if on_screen {
            let Some(s) = self.server_lobby_mut() else { return };
            if let Some(st) = state {
                s.state = st;
            } else if timed_out {
                s.state = HubState::Failed(tx::get("internet.no_answer").to_string());
            } else if connecting && entered {
                // The connection kept while Create lobby's or Join's screens stood over this one is still in.
                s.state = HubState::In;
            }
            if let Some(p) = ping {
                s.ping_ms = Some(p);
            }
            if let (Some(g), Some(p)) = (games, players) {
                s.games = g;
                s.players = p;
                s.changed();
            }
            if matches!(s.state, HubState::Failed(_)) {
                self.online_play.hub = None;
                // A connection that was up and ended is the Online Main Menu's lost connection.
                if was_entered {
                    self.online_main_connection_lost();
                }
            }
        } else if failed {
            self.online_play.hub = None;
        }
    }

    /// The lobbies as the list shows them: those this game can join (its track and a name the font draws).
    fn hub_games(&self) -> Vec<HubGame> {
        use ob_net_proto::Validate;
        let (Some(h), career) = (self.online_play.hub.as_ref(), &self.game_data.career) else { return Vec::new() };
        h.games
            .values()
            .filter(|g| g.setup.validate().is_ok() && g.setup.name.chars().all(ob_net_proto::remote_glyph))
            .filter_map(|g| {
                let track = u16::try_from(g.setup.race.track).ok().filter(|t| career.tracks.contains_key(t))?;
                Some(HubGame {
                    id: g.game,
                    name: g.setup.name.clone(),
                    mode: lobby_mode(g.setup.race.mode),
                    racers: g.racers,
                    max_players: g.setup.max_players,
                    course: ob_menus::frontend::quick_race::track_name(&self.game_data.assets, career, track, false),
                    locked: g.setup.access == Access::Code,
                    racing: g.phase != GamePhase::Waiting,
                })
            })
            .collect()
    }

    /// The presence list as the list shows it: names the font draws, where each player is.
    fn hub_players(&self) -> Vec<HubPlayer> {
        let Some(h) = self.online_play.hub.as_ref() else { return Vec::new() };
        let game_name = |g: Option<u32>| g.and_then(|g| h.games.get(&g)).map(|g| g.setup.name.chars().filter(|c| ob_net_proto::remote_glyph(*c)).collect::<String>());
        h.players
            .values()
            .map(|p| HubPlayer {
                id: p.id,
                name: p.profile.name.chars().filter(|c| ob_net_proto::remote_glyph(*c)).take(24).collect::<String>().trim().to_string(),
                at: match p.state {
                    PresenceState::InHub => HubWhere::InHub,
                    PresenceState::InGame { game } => HubWhere::InGame(game_name(game)),
                    PresenceState::Racing { game } => HubWhere::Racing(game_name(game)),
                    PresenceState::FreeRoam { instance } => HubWhere::FreeRoam(instance),
                },
            })
            .collect()
    }

    pub(crate) fn server_lobby_key(&mut self, key: Key, now: f32) -> Result<()> {
        let Mode::Menu(Menu::ServerLobby(s)) = &mut self.mode else { return Ok(()) };
        s.notice = None;
        // A lobby that could not be entered: Select tries again, Back leaves.
        if matches!(s.state, HubState::Failed(_)) && key == Key::Accept {
            s.reopen(now);
            self.online_play.hub = None;
            return Ok(());
        }
        let Some(action) = s.key(key, now) else { return Ok(()) };
        let hub = (**s).clone();
        match action {
            // Back: the connection ends; the Online Main Menu is back (its Back asks the Logoff question), or the main menu
            // when the screen was opened without it.
            ServerLobbyAction::Back => {
                self.online_play.hub = None;
                self.mode = self.icon_menu(if self.fe.online_main.is_some() { MenuKind::OnlineMain } else { MenuKind::Main });
            }
            ServerLobbyAction::Create => self.lan_create_open(*Self::hub_carrier(&hub), now),
            // Free roam (#771): the shared world opens its own connection, so the hub's ends first (the player is then
            // listed as in free roam, not as in the hub). Its dialog and Cancel answer over the Online Main Menu.
            ServerLobbyAction::FreeRoam => {
                self.online_play.hub = None;
                let kind = self.shared_world_default();
                self.mode = self.enter_shared_world(kind);
            }
            ServerLobbyAction::Join(None) => {
                if let Some(s) = self.server_lobby_mut() {
                    s.notice = Some(tx::get("hub.pick_lobby").to_string());
                }
            }
            ServerLobbyAction::Join(Some(id)) => {
                let locked = hub.games.iter().any(|g| g.id == id && g.locked);
                let carrier = Self::hub_carrier(&hub);
                if locked {
                    // A lobby with a code takes the code (the same box as the LAN tab's).
                    self.lan_lobby_dialog(*carrier, LanPage::Code, now);
                } else {
                    self.lan_server_go(carrier, crate::online_internet::ServerAsk::Listed(id), now);
                }
            }
        }
        Ok(())
    }

    pub(crate) fn server_lobby_help(l: &ServerLobby) -> (Option<u32>, f32) {
        // Back is Logoff: with the network up the original's bar turns Quit Game (0x1) into Logoff (0x2), traced at 0x54E6F0
        // (see ui/help_bar.rs); the EA Messenger slot (0x4000) is not shown, as in the LAN lobby.
        (screens::help_mask(screens::LOBBY_PACKAGE).map(|m| (m & !0x4001) | 0x2), l.opened)
    }
}
