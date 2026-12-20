//! An Infinity lobby's Game Room: the original's screen as the LAN lobby runs it (`menus::lan_room`, its chat and the
//! race from the room), over Infinity's menu instead of the LAN tab.
//!
//! What differs from a LAN game: Back goes to Infinity's home strip and the lobby goes on (it is left there, friends are
//! invited there, free roam starts there), and a race ends in the room again, not outside it. Access in the host's
//! options is whether the lobby is on Infinity's public list.
use super::Page;
use crate::online_race::Stage;
use crate::*;
use ob_net_proto::{Access, LobbySetup, Validate, limits};
use std::time::{Duration, Instant};

/// How long the room has to show the game this one set up, before it is said again.
const STAGE_EVERY: Duration = Duration::from_secs(3);

impl Game {
    /// The room that is up, or was until just now, is an Infinity lobby's: its ways out lead to Infinity's menu.
    pub(crate) fn infinity_holds_room(&self) -> bool {
        self.infinity.as_ref().is_some_and(|i| i.lobby.is_some() || !self.online_on())
    }

    /// Into the Game Room of the lobby this game is in.
    pub(super) fn infinity_room(&mut self) {
        let now = self.now();
        self.lan_room_open(Box::new(screens::LanLobby::new(now)), now);
    }

    /// The same from free roam's pause, whose world goes. The car stays if the room can race it.
    pub(super) fn infinity_room_from_city(&mut self) -> Result<()> {
        let car = self.quick.car.clone();
        self.after_quit()?;
        self.quick.car = car;
        self.infinity_room();
        Ok(())
    }

    /// Whether free roam can be left for the room: not a career's, whose way out asks about saving.
    pub(super) fn infinity_room_near(&self) -> bool {
        let city = self.infinity.as_ref().is_some_and(|i| i.in_city);
        !city || (self.race_flow.quick_free_run && self.online_play.stage == Stage::None)
    }

    /// Back in the room: to Infinity's menu, still in the lobby. While the host's countdown runs it stops that.
    pub(crate) fn infinity_room_back(&mut self) {
        if self.online_lobby_countdown().is_some_and(|c| !c.released) {
            self.online_lobby_ready(false);
            return;
        }
        self.online_lobby_exit();
        if let Some(i) = self.infinity.as_mut() {
            i.in_city = false;
        }
        self.mode = self.infinity_page(Page::Home);
    }

    /// A race from the room is over for this game, its world put away: the room again, or Infinity's menu if the lobby
    /// ended meanwhile. `why`: what to say first. False: no Infinity lobby's race.
    pub(crate) fn infinity_after_race(&mut self, why: Option<String>) -> bool {
        if !self.infinity_holds_room() {
            return false;
        }
        self.online_play.stage = Stage::None;
        self.online_play.from_lobby = false;
        if let Some(i) = self.infinity.as_mut() {
            i.in_city = false;
        }
        let live = self.online_play.net.as_ref().is_some_and(crate::online_net::Net::live);
        if live && self.infinity.as_ref().is_some_and(|i| i.lobby.is_some()) {
            self.infinity_room();
        } else {
            self.mode = self.infinity_page(Page::Home);
        }
        if let Some(why) = why {
            let under = std::mem::replace(&mut self.mode, Mode::Explore);
            self.mode = self.infinity_dialog(&why, under);
        }
        true
    }

    /// A race from the room failed for this game (`menus::lan_failure`), its world put away. With the connection gone
    /// the lobby is over too; a race that started without this game leaves it in the lobby. Said in a dialog over the
    /// room or Infinity's menu. False: no Infinity lobby's race.
    pub(crate) fn infinity_race_failed(&mut self, failure: &crate::menus::lan_failure::LanFailure) -> bool {
        if !self.infinity_holds_room() {
            return false;
        }
        if self.online_play.net.as_ref().is_some_and(crate::online_net::Net::live) {
            let net = self.online_play.net.as_mut();
            self.online_play.left_unsaid = net.is_some_and(|n| {
                n.bump_epoch();
                n.racing()
            });
        } else {
            self.infinity_leave();
        }
        self.infinity_after_race(Some(failure.words().to_string()))
    }

    /// The player's name as their own race display and results show it: in an Infinity lobby the gamertag, which is
    /// what everybody else sees; else the career profile's.
    pub(crate) fn racer_name(&self) -> String {
        let lobby = self.infinity.as_ref().is_some_and(|i| i.lobby.is_some());
        match self.online_play.net.as_ref().filter(|_| lobby) {
            Some(n) => n.my_name().to_string(),
            None => self.profile.as_ref().map_or_else(|| "Player".to_string(), |p| p.name.clone()),
        }
    }

    /// Whether one of the room's own screens is up, which cannot stay without the lobby.
    fn infinity_room_up(&self) -> bool {
        matches!(self.mode, Mode::Menu(Menu::LanRoom(_)))
            || self.online_play.room_car.is_some()
            || self.lan_room_editing()
    }

    /// The lobby ended by itself and was left: in words, where the player is.
    pub(super) fn infinity_over(&mut self, why: &str, room_up: bool) {
        let kicked = std::mem::take(&mut self.online_play.kicked);
        self.online_play.create = None;
        self.online_play.room_car = None;
        let text = match kicked {
            true => crate::online_net::KICKED_WORDS.to_string(),
            false => format!("The lobby is over: {}", ob_net::status::plain_reason(why)),
        };
        if room_up {
            let back = self.infinity_page(Page::Home);
            self.mode = self.infinity_dialog(&text, back);
        } else {
            self.online_play.note(text);
        }
    }

    /// Leaves the ended lobby.
    pub(super) fn infinity_closed(&mut self, why: &str) {
        let room_up = self.infinity_room_up();
        self.infinity_leave();
        self.infinity_over(why, room_up);
    }

    /// The host's part, once per tick: the room has a game set up (a new one has none, nor has one just taken over),
    /// and the list follows the Access the host chose.
    pub(super) fn infinity_hosting(&mut self) {
        let Some(lobby) = self.infinity.as_ref().and_then(|i| i.lobby).filter(|l| !l.joining) else { return };
        let Some(net) = self.online_play.net.as_ref().filter(|n| n.is_host() && n.link == crate::online_net::Link::Online)
        else {
            return;
        };
        if let Some(l) = net.lobby() {
            let public = l.setup.access == Access::Open;
            if let Some(l) = self.infinity.as_mut().and_then(|i| i.lobby.as_mut()).filter(|l| l.public != public) {
                l.public = public;
            }
            return;
        }
        let said = self.infinity.as_ref().and_then(|i| i.staged).is_some_and(|t| t.elapsed() < STAGE_EVERY);
        if said || net.racing() {
            return;
        }
        let Some(setup) = self.infinity_first_game(lobby.public) else { return };
        if let Some(i) = self.infinity.as_mut() {
            i.staged = Some(Instant::now());
        }
        self.online_lobby_stage(setup);
    }

    /// The game a new lobby starts with: the player's own Quick Race circuit (else sprint), for as many as can come.
    fn infinity_first_game(&self, public: bool) -> Option<LobbySetup> {
        let race = self.online_setup(screens::QrMode::Circuit).or_else(|| self.online_setup(screens::QrMode::Sprint))?;
        let host = self.infinity.as_ref().and_then(|i| i.seen.name.clone()).unwrap_or_else(|| "Infinity".into());
        let name: String = format!("{host}'s lobby")
            .chars()
            .filter(|c| ob_net_proto::native_glyph(*c))
            .take(limits::GAME_NAME_CHARS)
            .collect();
        let access = if public { Access::Open } else { Access::Code };
        let setup = LobbySetup { name, race, max_players: limits::MAX_ROOM_PLAYERS as u8, access };
        setup.validate().is_ok().then_some(setup)
    }
}
