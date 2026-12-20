//! The one online session, whichever entry starts it (#745).
//!
//! Two entries start a game's online session: the launcher's Play (with its Online page's Host or Join; the game is
//! started with the room and adopts the claim the launcher made) and the game's own LAN tab (Host Game, Join Game).
//! Both go through [`Game::online_session_begin`], which claims the one session file (`ob_net::session`) before it
//! connects: a second start, from either entry, is refused with the holder named, and each entry shows the other's.
//! The LAN tab builds its request from the settings the game was started with and reads it through the same
//! `OnlineConfig::from_vars` the launcher's variables go through.
//!
//! With Online off (no settings, no variables) none of this runs and nothing opens.

use crate::online_net::{Link, OnlineConfig};
use crate::*;
use ob_net::session::{Busy, Entry, Room, SessionFile, SessionInfo};
use std::time::{Duration, Instant};

/// The session this game holds; it is given back when the game lets go of it (leaving, or quitting).
pub(crate) struct SessionHold {
    file: SessionFile,
    pid: u32,
    pub(crate) entry: Entry,
}

impl Drop for SessionHold {
    fn drop(&mut self) {
        self.file.release(self.pid);
    }
}

/// Why a session did not start.
#[derive(Debug)]
pub(crate) enum StartError {
    /// Another one is held: this game's, or the other entry's.
    Busy(Busy),
    /// The choices cannot be followed, or the connection could not be made; the words for the player.
    Failed(String),
}

impl std::fmt::Display for StartError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            StartError::Busy(b) => b.fmt(f),
            StartError::Failed(e) => f.write_str(e),
        }
    }
}

impl Game {
    /// Online is on (the launcher switched it on): the LAN tab offers Host Game and Join Game.
    pub(crate) fn online_on(&self) -> bool {
        self.online_play.settings.is_some()
    }

    /// Starts the session `cfg` asks for as `entry` ("the same function" for both entries): the session is claimed
    /// first (a launcher's claim for this game is adopted), then the connection is made; a failure gives the claim back.
    pub(crate) fn online_session_begin(&mut self, entry: Entry, cfg: OnlineConfig) -> Result<(), StartError> {
        self.online_session_drop_closed();
        let kind = match cfg.role {
            crate::online_net::Role::Host { .. } => ob_net::session::Kind::Host,
            crate::online_net::Role::Join(_) => ob_net::session::Kind::Join,
            crate::online_net::Role::Server { ref ask, .. } if ask.hosts() => ob_net::session::Kind::Host,
            crate::online_net::Role::Server { .. } | crate::online_net::Role::World { .. } => ob_net::session::Kind::Join,
        };
        let pid = std::process::id();
        if self.online_play.net.is_some() {
            if let Some(i) = self.online_session_view() {
                return Err(StartError::Busy(Busy(i)));
            }
            return Err(StartError::Failed("You are already in a game. Leave it first.".into()));
        }
        // Without the session file (variables set by hand) the game still runs; the other entry just cannot see it.
        let file = self.online_play.settings.as_ref().map(|s| s.session_file());
        if let Some(f) = &file {
            f.adopt(entry, kind, pid).map_err(StartError::Busy)?;
            self.online_play.hold = Some(SessionHold { file: f.clone(), pid, entry });
        }
        let host_identity = match &cfg.role {
            crate::online_net::Role::Host { identity, .. } => Some(identity.clone()),
            _ => None,
        };
        self.online_net_begin(cfg);
        if self.online_play.net.is_none() {
            self.online_play.hold = None;
            let why = self.online_play.notice_text().unwrap_or_else(|| "The game could not be started.".into());
            return Err(StartError::Failed(why));
        }
        if let Some(id) = host_identity {
            // A hosted room's code is used up once it started: the next one is new.
            ob_net::session::host_started(&id);
        }
        self.online_play.last_beat = Some(Instant::now());
        Ok(())
    }

    /// The LAN tab's Host Game and Join Game: the settings the game was started with, the room the player chose, the
    /// same variables the launcher would have made, the same start.
    pub(crate) fn online_session_start(&mut self, room: Room) -> Result<(), StartError> {
        let Some(settings) = self.online_play.settings.clone() else {
            return Err(StartError::Failed("Online play is off. Switch it on in the launcher.".into()));
        };
        if let Some(why) = settings.problem(&room) {
            return Err(StartError::Failed(why));
        }
        #[allow(unused_mut)]
        let mut vars = settings.to_env(Some(&room));
        // Tests host on a port of their own, not the default one.
        #[cfg(test)]
        if let Some(p) = TEST_PORT.with(|c| c.get()) {
            vars.push((crate::online_net::env::PORT.to_string(), p.to_string()));
        }
        // The developer harness's two-process lobby check hosts on a port of its own (a dev-harness build only).
        #[cfg(feature = "dev-harness")]
        if let Some(p) = std::env::var("OB_LOBBY_ROOM_PORT").ok().and_then(|v| v.trim().parse::<u16>().ok()) {
            vars.push((crate::online_net::env::PORT.to_string(), p.to_string()));
        }
        let cfg = match OnlineConfig::from_vars(|k| vars.iter().find(|(n, _)| n == k).map(|(_, v)| v.clone())) {
            Some(Ok(cfg)) => cfg,
            Some(Err(e)) => return Err(StartError::Failed(e)),
            None => return Err(StartError::Failed("Nothing to start.".into())),
        };
        self.online_session_begin(Entry::Game, cfg)
    }

    /// The LAN tab's internet games (#764): creates a game on the lobby server the settings name, or joins one there.
    /// The same one session, claimed first, and the same `Net`; the connection is made through `online_internet::Route`.
    pub(crate) fn online_session_start_server(
        &mut self,
        ask: crate::online_internet::ServerAsk,
    ) -> Result<(), StartError> {
        let Some(settings) = self.online_play.settings.clone() else {
            return Err(StartError::Failed("Online play is off. Switch it on in the launcher.".into()));
        };
        // From the Online Main Menu (#769) the server and the name are the ones that screen was entered with.
        let from_menu = self.fe.online_main.as_ref().is_some_and(|m| m.link.is_some());
        if !from_menu && let Some(why) = settings.name_problem() {
            return Err(StartError::Failed(why));
        }
        let server = match self.hub_route() {
            Some(code) => code,
            None => match settings.lobby_server_code() {
                Some(Err(why)) => return Err(StartError::Failed(why)),
                _ => return Err(StartError::Failed(ob_menus::frontend::online_text::get("internet.no_server").into())),
            },
        };
        let cfg = OnlineConfig {
            name: if from_menu { self.hub_name() } else { settings.name.trim().to_string() },
            role: crate::online_net::Role::Server { route: crate::online_internet::Route::to(server), ask },
            rendezvous: None,
            relay: false,
            connection_file: Some(settings.connection.clone()),
            pass: None,
        };
        self.online_session_begin(Entry::Game, cfg)
    }

    /// Leaves the session (the host's server stops with it, or hands the room over). Only from the front end: a race in
    /// progress is left through its own menus.
    pub(crate) fn online_session_leave(&mut self) {
        if let Some(net) = self.online_play.net.take() {
            net.close();
        }
        self.online.detach();
        self.lan_room_chat_reset();
        self.online_play.stage = crate::online_race::Stage::None;
        self.online_play.lobby = false;
        self.online_play.from_lobby = false;
        self.online_play.left_unsaid = false;
        self.online_play.lobby_countdown = None;
        self.online_play.hold = None;
        self.online_play.last_beat = None;
    }

    /// A connection that ended (the host left and nobody carries on) is not a session any more.
    fn online_session_drop_closed(&mut self) {
        if self.online_play.net.as_ref().is_some_and(|n| matches!(n.link, Link::Closed(_))) {
            self.online_session_leave();
        }
    }

    /// The session held now, by either entry (what both entries show).
    pub(crate) fn online_session_view(&self) -> Option<SessionInfo> {
        self.online_play.settings.as_ref()?.session_file().current()
    }

    /// Whether this game holds the session itself.
    pub(crate) fn online_session_is_mine(&self) -> bool {
        self.online_play.net.is_some()
    }

    /// Once per tick: the holder says it is still there. Only while the connection lives, so a game whose connection
    /// ended stops holding the session.
    pub(crate) fn online_session_beat(&mut self) {
        let Some(hold) = &self.online_play.hold else { return };
        if self.online_play.net.as_ref().is_some_and(|n| matches!(n.link, Link::Closed(_))) {
            return;
        }
        let due = self.online_play.last_beat.is_none_or(|t| t.elapsed() >= Duration::from_millis(ob_net::session::BEAT_MS));
        if due {
            hold.file.beat(hold.pid);
            self.online_play.last_beat = Some(Instant::now());
        }
    }
}

#[cfg(test)]
thread_local! {
    pub(crate) static TEST_PORT: std::cell::Cell<Option<u16>> = const { std::cell::Cell::new(None) };
}
