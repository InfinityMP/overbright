//! The lobby of a room (protocol version 4, #743): the game the host sets up, every player's ready mark, the host's
//! Start with a countdown released by 1/60 s ticks, and then the race flow of `race.rs`.
//!
//! Every rule is the server's: a player's ready mark is always the sender's own (the message names no player), only
//! the host stages and starts, a Start needs every other player ready, a second Start does not restart the
//! countdown, and every lobby message is rate limited because each makes a room state for everybody.

use crate::hub::{ConnId, Hub, Player, Room};
use ob_net_proto::limits::{MAX_COUNTDOWN_TICKS, MAX_ROOM_PLAYERS};
use ob_net_proto::*;

impl Hub {
    /// How many players the room takes: the server's limit, the grid's eight slots, and the lobby game's size.
    pub(crate) fn capacity(&self, r: &Room) -> usize {
        let lobby = r.lobby.as_ref().map_or(MAX_ROOM_PLAYERS, |l| usize::from(l.setup.max_players));
        self.cfg.room_capacity.min(MAX_ROOM_PLAYERS).min(lobby)
    }

    /// The lowest slot nobody in the room holds (0 for a new room).
    pub(crate) fn free_slot(&self, room: &str) -> u8 {
        let used: u32 = self
            .rooms
            .get(room)
            .map(|r| r.players.iter().filter_map(|p| self.players.get(p)).fold(0, |m, p| m | 1 << p.slot))
            .unwrap_or(0);
        (0..MAX_ROOM_PLAYERS as u8).find(|s| used & 1 << s == 0).unwrap_or(0)
    }

    /// What the local network's lobby query is answered with (#744): the first room (by name) with a lobby game, its
    /// name, mode, track, racers and state; nothing about the players. None while no room has one, and while the
    /// server is closing.
    pub fn lan_game(&self) -> Option<ob_net::discovery::LanGame> {
        use ob_net::discovery::{LanGame, LanPhase};
        if self.closing {
            return None;
        }
        let r = self.rooms.values().find(|r| r.lobby.is_some() && !r.players.is_empty())?;
        let lobby = r.lobby.as_ref()?;
        let phase = if r.race.is_some() {
            LanPhase::Racing
        } else if lobby.countdown.is_some() {
            LanPhase::Countdown
        } else {
            LanPhase::Waiting
        };
        let max = self.capacity(r).max(1) as u8;
        Some(LanGame {
            name: lobby.setup.name.clone(),
            mode: lobby.setup.race.mode,
            track: lobby.setup.race.track,
            racers: (r.players.len() as u8).min(max),
            max_players: max,
            phase,
            access: lobby.setup.access,
        })
    }

    /// Where a player is in the lobby's round, as the room state shows it.
    pub(crate) fn lobby_state(r: &Room, p: &Player) -> LobbyState {
        if let Some(s) = r.race.as_ref().and_then(|x| x.lobby_state(p.id)) {
            return s;
        }
        match (p.results, p.ready) {
            (true, _) => LobbyState::Results,
            (false, true) => LobbyState::Ready,
            (false, false) => LobbyState::NotReady,
        }
    }

    /// Takes one lobby message from the player's allowance; answers `TooFast` when there is none.
    fn lobby_allowance(&mut self, cid: ConnId, pid: u32, now: u64) -> bool {
        let ok = self.players.get_mut(&pid).is_some_and(|p| p.lobby.take(now));
        if !ok {
            self.send(cid, ServerMsg::Error(ErrorCode::TooFast));
        }
        ok
    }

    /// The host sets up or edits the lobby game.
    pub(crate) fn stage_setup(&mut self, cid: ConnId, pid: u32, room: &str, setup: LobbySetup, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if !self.lobby_allowance(cid, pid, now) {
            return;
        }
        let Some(r) = self.rooms.get(room) else { return };
        if r.race.is_some() {
            return self.send(cid, ServerMsg::Error(ErrorCode::RaceBusy));
        }
        // The decoder checked the ranges (laps for the mode, 2 to 8 players, the name); the server's track data
        // checks the track, where it has it.
        if let Err(e) = self.cfg.tracks.as_ref().map_or(Ok(()), |t| t.check(&setup.race)) {
            return self.send(cid, ServerMsg::Error(e));
        }
        if r.players.len() > usize::from(setup.max_players) {
            return self.send(cid, ServerMsg::Error(ErrorCode::TooManyPlayers));
        }
        let race_changed = r.lobby.as_ref().is_none_or(|l| l.setup.race != setup.race);
        let players = r.players.clone();
        let Some(r) = self.rooms.get_mut(room) else { return };
        let countdown = r.lobby.as_ref().and_then(|l| l.countdown);
        // A changed race is a new question to everybody: the ready marks and a running countdown are taken back.
        r.lobby = Some(Lobby { setup, countdown: if race_changed { None } else { countdown } });
        if race_changed {
            for p in players {
                if let Some(p) = self.players.get_mut(&p) {
                    p.ready = false;
                }
            }
        }
        self.send_room(room);
    }

    /// A player marks itself ready or not ready. Only its own mark: the message names nobody.
    pub(crate) fn set_ready(&mut self, cid: ConnId, pid: u32, room: &str, ready: bool, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.lobby.is_none() {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoLobby));
        }
        if r.race.as_ref().is_some_and(|x| x.is_racing(pid)) {
            return self.send(cid, ServerMsg::Error(ErrorCode::RaceBusy));
        }
        if !self.lobby_allowance(cid, pid, now) {
            return;
        }
        let Some(p) = self.players.get_mut(&pid) else { return };
        let was = (p.ready, p.results);
        p.ready = ready;
        p.results = false;
        if was == (ready, false) {
            return; // nothing changed: no room state for everybody
        }
        // Not ready while the countdown runs stops it (the host's own "not ready" is its cancel).
        if !ready {
            if let Some(l) = self.rooms.get_mut(room).and_then(|r| r.lobby.as_mut()) {
                l.countdown = None;
            }
        }
        self.send_room(room);
    }

    /// The host's Start: every other player must be ready; the countdown starts once and is not restarted.
    pub(crate) fn lobby_start(&mut self, cid: ConnId, pid: u32, room: &str, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        let Some(l) = &r.lobby else {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoLobby));
        };
        if l.countdown.is_some() {
            return self.send(cid, ServerMsg::Error(ErrorCode::CountdownRunning));
        }
        if r.race.is_some() {
            return self.send(cid, ServerMsg::Error(ErrorCode::RaceBusy));
        }
        let all_ready = r.players.iter().filter(|&&p| p != pid).all(|p| self.players.get(p).is_some_and(|p| p.ready));
        if !all_ready {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotAllReady));
        }
        if !self.lobby_allowance(cid, pid, now) {
            return;
        }
        let ticks = self.cfg.lobby_countdown_ticks.clamp(1, MAX_COUNTDOWN_TICKS);
        if let Some(p) = self.players.get_mut(&pid) {
            p.ready = true;
            p.results = false;
        }
        let Some(r) = self.rooms.get_mut(room) else { return };
        r.countdowns = r.countdowns.wrapping_add(1);
        let number = r.countdowns;
        if let Some(l) = r.lobby.as_mut() {
            l.countdown = Some(Countdown { number, from_us: now, ticks });
        }
        self.send_room(room);
    }

    /// Countdowns that have run out: the room loads the staged race with the players that are ready (a player who
    /// came in during the countdown waits in the room for the next one).
    pub(crate) fn release_countdowns(&mut self, now: u64) {
        let due: Vec<String> = self
            .rooms
            .iter()
            .filter(|(_, r)| r.lobby.as_ref().and_then(|l| l.countdown).is_some_and(|c| now >= c.release_us()))
            .map(|(n, _)| n.clone())
            .collect();
        for room in due {
            let Some(r) = self.rooms.get_mut(&room) else { continue };
            let Some(l) = r.lobby.as_mut() else { continue };
            l.countdown = None;
            let setup = l.setup.race;
            let busy = r.race.is_some();
            let racers: Vec<u32> =
                r.players.iter().copied().filter(|p| self.players.get(p).is_some_and(|p| p.ready)).collect();
            let allowed = self.cfg.tracks.as_ref().is_none_or(|t| t.check(&setup).is_ok());
            if busy || racers.is_empty() || !allowed {
                self.send_room(&room);
                continue;
            }
            self.start_race(&room, setup, None, racers, now);
        }
    }

    /// The host's Kick (#750): the player is taken out of the room and told so ([`RemovedReason::Kicked`]); the room
    /// refuses it by its name and its connection until the room ends or the host lets it in again
    /// ([`ClientMsg::LetRejoin`], the same list as a removal for flags). From the host only (`NotHost`), never the host
    /// itself; a player not in the room is ignored. A kick takes from the host's lobby allowance (it makes a room state
    /// for everybody). In a running race the player's result is "left", as for any leave.
    pub(crate) fn host_kick(&mut self, cid: ConnId, pid: u32, room: &str, target: u32, now: u64) {
        let Some(r) = self.rooms.get(room) else { return };
        if r.host != pid {
            return self.send(cid, ServerMsg::Error(ErrorCode::NotHost));
        }
        if target == pid || !r.players.contains(&target) {
            return;
        }
        if !self.lobby_allowance(cid, pid, now) {
            return;
        }
        let Some(p) = self.players.get(&target) else { return };
        let (tcid, name) = (p.conn, p.profile.name.to_lowercase());
        log::info!("lobby: the host of {room} took player {target} out of the room");
        self.send(tcid, ServerMsg::Removed(RemovedReason::Kicked));
        if let Some(r) = self.rooms.get_mut(room) {
            r.barred.retain(|(n, _)| *n != name);
            r.barred.push((name, tcid));
            // The host's list holds at most `MAX_PLAYERS` names (`ServerMsg::Barred`): the oldest goes.
            let extra = r.barred.len().saturating_sub(ob_net_proto::limits::MAX_PLAYERS);
            r.barred.drain(..extra);
        }
        self.remove_player(target, now, false);
        self.greeted_again(tcid);
        self.send_barred(room);
    }
}
