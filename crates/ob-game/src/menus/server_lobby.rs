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
use ob_online::internet::{Route, server_unreachable};
use ob_online::net::{ChatIn, clean_remote_chat};
use crate::*;
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::{ChatKind, Dialog, HubGame, HubIntent, HubPlayer, HubState, HubWhere, LanLobby, LobbyMode, QuickChoice, ServerLobby, ServerLobbyAction, quick_choice};
use ob_net::{Client, ClientEvent, ClientOptions, GameAsk, JoinRequest};
use ob_net_proto::{Access, ClientMsg, GamePhase, GameEntry, PresenceEntry, PresenceState, Profile, RefuseReason, ServerMsg};
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How long entering the Server Lobby may take (connect, hello, entry).
pub(crate) const ENTER_MS: u64 = 8_000;

/// The connection of the open Server Lobby screen and what the server last told it.
pub struct HubSession {
    client: Option<Client>,
    /// The server answered the entry: the lists are the server's.
    entered: bool,
    started: Instant,
    hello_at: Option<Instant>,
    games: BTreeMap<u32, GameEntry>,
    players: BTreeMap<u32, PresenceEntry>,
    /// This player's number in the presence list (`HubEntered`).
    pub me: Option<u32>,
    /// Moves on with every change of the lists or the invitations (a screen kept over a dialog compares it).
    pub version: u32,
    /// The invitations this player got and has not answered, and those already put to it in a dialog.
    invites: Vec<ob_net_proto::InviteInfo>,
    asked: std::collections::BTreeSet<u32>,
    /// The chat events since the last tick (#774).
    chat_in: Vec<ChatIn>,
    /// The players whose chat lines this player hides (the lobby has no host: a mute is each player's own).
    pub(crate) hidden: std::collections::BTreeSet<u32>,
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

    /// Chat is on in the lobby: the server offers it and this game took it.
    pub fn chat_on(&self) -> bool {
        self.client.as_ref().is_some_and(|c| c.chat_on())
    }

    /// The server's operator takes chat reports (#761): the lobby's connection has `REPORT`.
    pub fn reports_on(&self) -> bool {
        self.client.as_ref().is_some_and(|c| c.reports_on())
    }

    /// Reports a member of the Server Lobby to the server's operator (only after the player confirmed it).
    pub(crate) fn report(&self, player: u32) -> bool {
        self.client.as_ref().is_some_and(|c| c.report(player))
    }

    /// Sends the typed line to the lobby.
    pub(crate) fn chat_send(&self, text: &str) -> bool {
        self.client.as_ref().is_some_and(|c| c.chat(text))
    }

    /// The name of a player of the presence list, cleaned for the font.
    pub(crate) fn name_of(&self, id: u32) -> String {
        self.players
            .get(&id)
            .map(|p| p.profile.name.chars().filter(|c| ob_net_proto::remote_glyph(*c)).take(24).collect::<String>().trim().to_string())
            .unwrap_or_default()
    }

    /// The presence entry of a player.
    pub(crate) fn player(&self, id: u32) -> Option<&PresenceEntry> {
        self.players.get(&id)
    }

    /// The lobby game's name as the list shows it.
    pub(crate) fn game_name(&self, id: u32) -> Option<String> {
        self.games.get(&id).map(|g| g.setup.name.chars().filter(|c| ob_net_proto::remote_glyph(*c)).collect())
    }

    /// An invitation not yet put to the player: the first one still open.
    pub(crate) fn next_invite(&mut self) -> Option<ob_net_proto::InviteInfo> {
        let i = self.invites.iter().find(|i| !self.asked.contains(&i.invite))?.clone();
        self.asked.insert(i.invite);
        Some(i)
    }

    /// The invitation with this number, when it is still open.
    pub(crate) fn invite(&self, id: u32) -> Option<&ob_net_proto::InviteInfo> {
        self.invites.iter().find(|i| i.invite == id)
    }

    /// Whether an invitation from this player is open.
    pub(crate) fn invited_by(&self, player: u32) -> bool {
        self.invites.iter().any(|i| i.from == player)
    }

    /// Answers an invitation: a decline goes out here; an accept is the game's start (it takes the connection).
    pub(crate) fn decline(&mut self, id: u32) {
        if let Some(c) = &self.client {
            c.send(ClientMsg::AnswerInvite { invite: id, accept: false });
        }
        self.invites.retain(|i| i.invite != id);
        self.version += 1;
    }

    /// The chat events the connection brought since the last call.
    pub(crate) fn take_chat(&mut self) -> Vec<ChatIn> {
        std::mem::take(&mut self.chat_in)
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
        Ok(HubSession {
            client: Some(client),
            entered: false,
            started: Instant::now(),
            hello_at: None,
            games: BTreeMap::new(),
            players: BTreeMap::new(),
            me: None,
            version: 1,
            invites: Vec::new(),
            asked: Default::default(),
            chat_in: Vec::new(),
            hidden: Default::default(),
        })
    }

    /// What the server said since the last call: whether the lists changed, and a state the screen goes to.
    fn poll(&mut self, entered: bool) -> (bool, Option<HubState>, Option<u32>) {
        let (mut changed, mut state, mut ping) = (false, None, None);
        let events = self.client.as_ref().map(|c| c.poll_events()).unwrap_or_default();
        for ev in events {
            match ev {
                ClientEvent::Msg(ServerMsg::Hello { .. }) => self.hello_at = Some(Instant::now()),
                ClientEvent::Msg(ServerMsg::HubEntered { player }) => {
                    self.me = Some(player);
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
                // The lobby's chat (#774): each line is cleaned again, whatever the server checked.
                ClientEvent::Msg(ServerMsg::Chat { player, text }) => {
                    let text = clean_remote_chat(&text);
                    if !text.trim().is_empty() && self.chat_on() {
                        let name = self.name_of(player);
                        if self.chat_in.len() >= 400 {
                            self.chat_in.remove(0);
                        }
                        self.chat_in.push(ChatIn::Line { player, name, text });
                    }
                }
                ClientEvent::Msg(ServerMsg::ChatRefused(why)) => self.chat_in.push(ChatIn::Refused(why)),
                // Invitations (#774): kept until answered or ended; the screen puts each to the player.
                ClientEvent::Msg(ServerMsg::Invited(info)) => {
                    if !self.invites.iter().any(|i| i.invite == info.invite) && self.invites.len() < 16 {
                        self.invites.push(info);
                        changed = true;
                    }
                }
                ClientEvent::Msg(ServerMsg::InviteEnded { invite, .. }) => {
                    self.invites.retain(|i| i.invite != invite);
                    self.asked.remove(&invite);
                    changed = true;
                }
                ClientEvent::Msg(ServerMsg::HubRefused(why) | ServerMsg::Refused(why)) => {
                    state = Some(HubState::Failed(match why {
                        RefuseReason::NoHub => tx::get("hub.no_hub").to_string(),
                        RefuseReason::NameTaken => tx::get("internet.name_taken").to_string(),
                        other => ob_online::internet::refused_words(&other),
                    }));
                }
                ClientEvent::Msg(ServerMsg::Kicked(_)) => {
                    state = Some(HubState::Failed(tx::fill("hub.dropped", &[("why", tx::get("internet.dropped"))])));
                }
                // The end of a connection the server refused or ended with a reason: that reason stays.
                ClientEvent::Closed(_) if matches!(state, Some(HubState::Failed(_))) => {}
                ClientEvent::Closed(why) => {
                    let words = if entered { tx::fill("hub.dropped", &[("why", &ob_net::status::plain_reason(&why))]) } else { server_unreachable(&why) };
                    state = Some(HubState::Failed(words));
                }
                _ => {}
            }
        }
        if changed {
            self.version += 1;
        }
        (changed, state, ping)
    }
}

impl Game {
    /// The screen's first opening: connecting, the focus on Create lobby. (The entry from the Online Main Menu.)
    pub fn server_lobby_open(&mut self, now: f32) -> Mode {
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

    /// The screen, a dialog over it, or a screen of Create lobby's or Join's that carries it (their Back returns here), is
    /// up: the player stays in the Server Lobby's presence meanwhile.
    fn hub_wanted(&self) -> bool {
        let is_hub = |m: &Mode| matches!(m, Mode::Menu(Menu::ServerLobby(_)));
        match &self.mode {
            Mode::Menu(Menu::ServerLobby(_)) => true,
            Mode::Menu(Menu::Dialog(_, outcomes)) => outcomes.iter().any(is_hub),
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
        if on_screen {
            // Back on the screen: what an Invite had queued for a lobby that was not made is dropped.
            self.online_play.pending_invite.clear();
        }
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
                Ok(h) => {
                    // A new visit: the box starts empty.
                    self.lan_room_chat_reset();
                    self.online_play.hub = Some(h)
                }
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
        let timed_out = !h.entered && h.started.elapsed() > Duration::from_millis(ENTER_MS) + test_credit();
        let entered = h.entered;
        let (me, chat) = (h.me, h.take_chat());
        if !chat.is_empty() {
            self.hub_chat_in(chat, me);
        }
        let version = self.online_play.hub.as_ref().map_or(0, |h| h.version);
        let failed = matches!(state, Some(HubState::Failed(_)));
        let count = if changed { self.online_play.hub.as_ref().map(|h| h.players.len()) } else { None };
        if let Some(n) = count {
            self.online_main_note_players(u16::try_from(n).unwrap_or(u16::MAX));
        }
        if on_screen {
            let stale = matches!(&self.mode, Mode::Menu(Menu::ServerLobby(s)) if s.seen != version) || (connecting && entered);
            let lists = stale.then(|| (self.hub_games(), self.hub_players()));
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
            if let Some((g, p)) = lists {
                s.games = g;
                s.players = p;
                s.seen = version;
                s.changed();
            }
            let pending = s.pending.take();
            if matches!(s.state, HubState::Failed(_)) {
                self.online_play.hub = None;
                // A connection that was up and ended is the Online Main Menu's lost connection.
                if was_entered {
                    self.online_main_connection_lost();
                }
            } else if let Some(i) = pending {
                self.hub_intent(i);
            } else {
                self.hub_invite_dialog();
            }
        } else if failed {
            self.online_play.hub = None;
        }
    }

    /// The lobby's chat events into the box, lines of players this one hides left out.
    fn hub_chat_in(&mut self, events: Vec<ChatIn>, me: Option<u32>) {
        let hidden = self.online_play.hub.as_ref().map(|h| h.hidden.clone()).unwrap_or_default();
        let events = events.into_iter().filter(|e| !matches!(e, ChatIn::Line { player, .. } if hidden.contains(player) && Some(*player) != me)).collect();
        self.lan_room_chat_apply(events, me);
    }

    /// Hides (or shows again) the chat of the player on the players page's selected row: this player's own mute.
    pub(crate) fn hub_chat_toggle_hidden(&mut self) {
        let Mode::Menu(Menu::ServerLobby(s)) = &self.mode else { return };
        let Some(id) = s.selected_player() else { return };
        let Some(h) = self.online_play.hub.as_mut() else { return };
        if Some(id) == h.me {
            return;
        }
        let name = h.name_of(id);
        let on = h.hidden.insert(id);
        if !on {
            h.hidden.remove(&id);
        }
        h.version += 1;
        let text = if on { format!("{name} is hidden") } else { format!("{name} is not hidden") };
        self.lan_room_chat_line(ChatKind::Note, "", &text);
    }

    /// An invitation the player has not been asked about yet: the dialog (Accept / Decline) over the screen.
    fn hub_invite_dialog(&mut self) {
        let Mode::Menu(Menu::ServerLobby(s)) = &self.mode else { return };
        let Some(h) = self.online_play.hub.as_mut() else { return };
        if !h.entered {
            return;
        }
        let Some(info) = h.next_invite() else { return };
        let who = Some(h.name_of(info.from)).filter(|n| !n.is_empty()).unwrap_or_else(|| "A player".to_string());
        let game: String = info.game.setup.name.chars().filter(|c| ob_net_proto::remote_glyph(*c)).collect();
        let text = if game.trim().is_empty() {
            tx::fill("invite.received_plain", &[("name", &who)])
        } else {
            tx::fill("invite.received", &[("name", &who), ("game", game.trim())])
        };
        let (mut yes, mut no) = ((**s).clone(), (**s).clone());
        yes.pending = Some(HubIntent::Accept(info.invite));
        no.pending = Some(HubIntent::Decline(info.invite));
        let d = Dialog::new(
            screens::dialog_package(&self.game_data.assets, &text),
            &text,
            &[tx::get("invite.accept"), tx::get("invite.decline")],
            self.now(),
        );
        // The invitation comes unasked, over whatever the player is pressing: it opens on Decline (as the original's
        // questions open on No), so a key press meant for the list never takes it.
        self.mode = crate::menus::dialogs::focus_no(crate::menus::dialogs::dialog_over(
            Mode::Menu(Menu::Dialog(d, vec![Mode::Menu(Menu::ServerLobby(Box::new(yes))), Mode::Menu(Menu::ServerLobby(Box::new(no)))])),
            false,
            None,
        ));
    }

    /// What a dialog over the screen asked for.
    pub fn hub_intent(&mut self, intent: HubIntent) {
        let now = self.now();
        let Mode::Menu(Menu::ServerLobby(s)) = &self.mode else { return };
        let hub = (**s).clone();
        match intent {
            HubIntent::Decline(id) => {
                if let Some(h) = self.online_play.hub.as_mut() {
                    h.decline(id);
                }
            }
            HubIntent::Accept(id) => {
                let Some(info) = self.online_play.hub.as_ref().and_then(|h| h.invite(id)).cloned() else {
                    // It ran out while the dialog was up.
                    let back = Mode::Menu(Menu::ServerLobby(Box::new(hub)));
                    self.mode = self.lan_create_refused(&ob_online::internet::invite_gone_words(), back);
                    return;
                };
                let _ = info;
                self.online_play.friend = None;
                self.lan_server_go(Self::hub_carrier(&hub), ob_online::internet::ServerAsk::Invite(id), now);
            }
            HubIntent::InviteCreate(id, name) => {
                self.online_play.pending_invite = vec![(id, name)];
                self.lan_create_open(*Self::hub_carrier(&hub), now);
            }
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
    pub fn hub_players(&self) -> Vec<HubPlayer> {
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
                game: match p.state {
                    PresenceState::InGame { game } | PresenceState::Racing { game } => game,
                    _ => None,
                },
                invited_me: h.invited_by(p.id),
                muted: h.hidden.contains(&p.id),
            })
            .collect()
    }

    pub(crate) fn server_lobby_key(&mut self, key: Key, now: f32) -> Result<()> {
        // The chat box (#774) first: it has the focus while typing, and takes its own button and Hide.
        if self.lan_room_chat_key(key) {
            return Ok(());
        }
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
            ServerLobbyAction::JoinFriend(id) => self.hub_join_friend(hub, id, now),
            ServerLobbyAction::Invite(id) => self.hub_invite(hub, id, now),
            // Accept on another member's row (#761): the Report question, when the server takes reports.
            ServerLobbyAction::Report(id) => {
                let Some(h) = self.online_play.hub.as_ref() else { return Ok(()) };
                if !h.reports_on() || Some(id) == h.me || h.player(id).is_none() {
                    return Ok(());
                }
                let name = h.name_of(id);
                let back = Mode::Menu(Menu::ServerLobby(Box::new(hub)));
                self.online_report_ask(id, &name, crate::online_report::ReportVia::Hub, back);
            }
            ServerLobbyAction::QuickMatch => self.hub_quick_match(hub, now),
            ServerLobbyAction::Join(id) => {
                // The mode of a lobby the player chose is what a later Quick match goes by.
                if let Some(g) = hub.games.iter().find(|g| g.id == id) {
                    let rows = self.online_play.quick_last.map(|l| l.1).unwrap_or_default();
                    self.online_play.quick_last = Some((g.mode, rows));
                }
                let locked = hub.games.iter().any(|g| g.id == id && g.locked);
                let carrier = Self::hub_carrier(&hub);
                if locked {
                    // A lobby with a code takes the code (the same box as the LAN tab's).
                    self.lan_lobby_dialog(*carrier, LanPage::Code, now);
                } else {
                    self.lan_server_go(carrier, ob_online::internet::ServerAsk::Listed(id), now);
                }
            }
        }
        Ok(())
    }

    /// A one-button dialog over the screen (`words`), the screen back on OK.
    fn hub_say(&mut self, hub: ServerLobby, words: &str) {
        let back = Mode::Menu(Menu::ServerLobby(Box::new(hub)));
        self.mode = self.lan_create_refused(words, back);
    }

    /// Join friend: the selected player's lobby. The player must still be in the lobby list, and in a lobby game; the
    /// server has the last word (it closed, full, locked) and its answer is a failure dialog in the friend's words.
    pub fn hub_join_friend(&mut self, hub: ServerLobby, id: Option<u32>, now: f32) {
        let Some(id) = id else {
            if let Some(s) = self.server_lobby_mut() {
                s.notice = Some(tx::get("hub.pick_friend").to_string());
            }
            return;
        };
        let Some(h) = self.online_play.hub.as_ref() else { return };
        if Some(id) == h.me {
            return self.hub_say(hub, tx::get("friend.self"));
        }
        let name = h.name_of(id);
        let name = if name.is_empty() { "That player".to_string() } else { name };
        let Some(p) = h.player(id) else {
            // The list moved on: the player left the Server Lobby (or the server).
            return self.hub_say(hub, &tx::fill("friend.gone", &[("name", &name)]));
        };
        let game = match p.state {
            PresenceState::InGame { game: Some(g) } | PresenceState::Racing { game: Some(g) } if h.game_name(g).is_some() => g,
            _ => return self.hub_say(hub, &tx::fill("friend.not_in_lobby", &[("name", &name)])),
        };
        self.online_play.friend = Some(name);
        self.lan_server_go(Self::hub_carrier(&hub), ob_online::internet::ServerAsk::Listed(game), now);
    }

    /// Invite: the selected player is asked into the lobby this player makes next (invites are sent from inside a
    /// lobby game, so the question leads to Create lobby).
    fn hub_invite(&mut self, hub: ServerLobby, id: Option<u32>, now: f32) {
        let Some(id) = id else {
            if let Some(s) = self.server_lobby_mut() {
                s.notice = Some(tx::get("hub.pick_player").to_string());
            }
            return;
        };
        let Some(h) = self.online_play.hub.as_ref() else { return };
        if Some(id) == h.me {
            return self.hub_say(hub, tx::get("invite.self"));
        }
        let name = h.name_of(id);
        if h.player(id).is_none() || name.is_empty() {
            let name = if name.is_empty() { "That player".to_string() } else { name };
            return self.hub_say(hub, &tx::fill("friend.gone", &[("name", &name)]));
        }
        let text = tx::fill("invite.ask", &[("name", &name)]);
        let (mut yes, mut no) = (hub.clone(), hub);
        yes.pending = Some(HubIntent::InviteCreate(id, name));
        no.pending = None;
        let d = Dialog::new(screens::dialog_package(&self.game_data.assets, &text), &text, &[tx::get("invite.make"), tx::get("invite.cancel")], now);
        self.mode = crate::menus::dialogs::dialog_over(
            Mode::Menu(Menu::Dialog(d, vec![Mode::Menu(Menu::ServerLobby(Box::new(yes))), Mode::Menu(Menu::ServerLobby(Box::new(no)))])),
            false,
            None,
        );
    }

    /// Quick match (#776): the best open lobby of the list the server pushed ([`quick_choice`]: a free slot, no code, not
    /// started, the mode of the last choice), else a new lobby with the usual settings (the last lobby's mode and rows, the
    /// player's own Quick Race record for the track and laps). The words go on the status dialog; Cancel there leaves.
    /// What the server refuses (full, too many games, too fast, a lobby filled meanwhile) is said in a dialog over the
    /// lobby, as for Create lobby and Join.
    fn hub_quick_match(&mut self, hub: ServerLobby, now: f32) {
        if hub.state != HubState::In {
            if let Some(s) = self.server_lobby_mut() {
                s.notice = Some(tx::get("hub.quick_wait").to_string());
            }
            return;
        }
        let last = self.online_play.quick_last;
        let carrier = Self::hub_carrier(&hub);
        match quick_choice(&hub.games, last.map(|l| l.0)) {
            QuickChoice::Join(id) => {
                let name = hub.games.iter().find(|g| g.id == id).map(|g| g.name.clone()).unwrap_or_default();
                self.online_play.quick_note = Some(tx::fill("hub.quick_join", &[("name", &name)]));
                self.lan_server_go(carrier, ob_online::internet::ServerAsk::Listed(id), now);
            }
            QuickChoice::Create => {
                let (mode, rows) = last.unwrap_or((LobbyMode::Circuit, Default::default()));
                let mut name = self.lan_create_default_name();
                if name.is_empty() {
                    name = tx::get("hub.quick_name").to_string();
                }
                match self.lan_create_setup_named(name.clone(), mode.qr_mode(), rows) {
                    Ok(setup) => {
                        self.online_play.quick_last = Some((mode, rows));
                        self.online_play.quick_note = Some(tx::fill("hub.quick_create", &[("name", &name)]));
                        self.lan_server_go(carrier, ob_online::internet::ServerAsk::Create(setup), now);
                    }
                    Err(why) => {
                        let words = tx::fill("hub.quick_failed", &[("why", &why)]);
                        // The dialog's OK returns to the screen, which connects afresh (the dialog dropped the connection).
                        let mut hub = hub;
                        hub.reopen(now);
                        let back = Mode::Menu(Menu::ServerLobby(Box::new(hub)));
                        self.mode = self.lan_create_refused(&words, back);
                    }
                }
            }
        }
    }

    pub(crate) fn server_lobby_help(l: &ServerLobby) -> (Option<u32>, f32) {
        // Back is Logoff: with the network up the original's bar turns Quit Game (0x1) into Logoff (0x2), traced at 0x54E6F0
        // (see ui/help_bar.rs); the EA Messenger slot (0x4000) is not shown, as in the LAN lobby.
        (screens::help_mask(screens::LOBBY_PACKAGE).map(|m| (m & !0x4001) | 0x2), l.opened)
    }
}

/// Tests: the stalls of the test process so far, which a wall-clock wait of the game's does not count against the server.
#[cfg(any(all(test, feature = "dev-harness"), feature = "test-hooks"))]
fn test_credit() -> Duration {
    ob_online::test_net::stall_credit()
}

#[cfg(not(any(all(test, feature = "dev-harness"), feature = "test-hooks")))]
fn test_credit() -> Duration {
    Duration::ZERO
}
