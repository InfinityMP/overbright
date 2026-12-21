//! The shared world room (protocol version 5, feature `WORLD`, #759): a free roam for many players with no host.
//!
//! - **No host, no game in charge.** A world room belongs to the server: nobody hosts it, nobody's game has to stay
//!   open for it, and it has no lobby game, no race and no handover. A request that needs a host or a race is
//!   `Error(InWorld)`; quick chat (`Say`), the profile, what the player is doing and its poses work as in a room.
//!   Typed chat reaches the whole instance (#761, `chat.rs`), with no host to mute.
//! - **Instances.** The operator sets how many players one instance takes (`ServerConfig::world_capacity`, default
//!   64; no fixed cap in the project, only the protocol's `u16`) and how many instances the server runs
//!   (`world_instances`). A joiner without a pick goes to the lowest-numbered instance that has room for it (and no
//!   player of its name); when every running one is full, a new instance starts; when the server runs all it may,
//!   the joiner is told the server is full. A pick (a friend's instance) is taken or refused (`RoomFull`).
//! - **What a player sees.** No room state (a world has more players than a race grid has slots): `Joined`, then the
//!   instance's players in updates of at most `WORLD_BATCH` (itself in the first), then one update per change
//!   (joined, changed, left), each with the instance's number, its player count and capacity. `WorldList` answers
//!   every running instance with its count, for the lobby, joined or not.
//! - **Rates.** Every control message is under the connection's general limit; a changed activity or profile makes an
//!   update for everybody in the instance and takes from the player's lobby allowance, as in a room. Poses are
//!   passed on by distance under a cap per receiver (interest management, `interest.rs`, #770).

use crate::hub::{ConnId, Hub, Player, Room};
use ob_net_proto::*;

/// The key of a world instance in the hub's room table: a control character no client room name can hold (the
/// remote-text rule refuses it), so a client's `Join` can never reach a world room by its name.
pub(crate) fn world_key(instance: u16) -> String {
    format!("\u{1}world {instance}")
}

impl Hub {
    /// The instance's capacity as the protocol carries it.
    pub(crate) fn world_capacity(&self) -> u16 {
        self.cfg.world_capacity.clamp(1, usize::from(u16::MAX)) as u16
    }

    fn world_instances_max(&self) -> u16 {
        self.cfg.world_instances.min(usize::from(u16::MAX)) as u16
    }

    /// The world instance a player is in (`None`: a room, or not joined).
    pub fn world_of(&self, player: u32) -> Option<u16> {
        let p = self.players.get(&player)?;
        self.rooms.get(&p.room)?.world
    }

    /// Players in each running world instance, by number (tests, logs and the lobby's list).
    pub fn world_counts(&self) -> Vec<(u16, usize)> {
        let mut v: Vec<(u16, usize)> =
            self.rooms.values().filter_map(|r| r.world.map(|w| (w, r.players.len()))).collect();
        v.sort_unstable();
        v
    }

    fn name_free(&self, r: &Room, name: &str, except: Option<u32>) -> bool {
        let lower = name.to_lowercase();
        !r.players
            .iter()
            .any(|&id| Some(id) != except && self.players.get(&id).is_some_and(|p| p.profile.name.to_lowercase() == lower))
    }

    /// The instance a joiner goes to, or why not.
    fn pick_instance(&self, name: &str, pick: Option<u16>, back_to: Option<u16>) -> Result<u16, RefuseReason> {
        let cap = usize::from(self.world_capacity());
        let max = self.world_instances_max();
        let fits = |n: u16| match self.rooms.get(&world_key(n)) {
            None => Ok(()),
            Some(r) if r.players.len() >= cap => Err(RefuseReason::RoomFull),
            Some(r) if !self.name_free(r, name, None) => Err(RefuseReason::NameTaken),
            Some(_) => Ok(()),
        };
        if let Some(n) = pick {
            if n == 0 || n > max {
                return Err(RefuseReason::RoomFull);
            }
            return fits(n).map(|()| n);
        }
        // A player taking its slot back returns to its instance when it still has room.
        if let Some(n) = back_to.filter(|&n| fits(n).is_ok()) {
            return Ok(n);
        }
        let mut name_taken = false;
        for n in 1..=max {
            if !self.rooms.contains_key(&world_key(n)) {
                continue;
            }
            match fits(n) {
                Ok(()) => return Ok(n),
                Err(RefuseReason::NameTaken) => name_taken = true,
                Err(_) => {}
            }
        }
        if let Some(n) = (1..=max).find(|n| !self.rooms.contains_key(&world_key(*n))) {
            return Ok(n);
        }
        Err(if name_taken { RefuseReason::NameTaken } else { RefuseReason::ServerFull })
    }

    /// `ClientMsg::JoinWorld` from a greeted connection.
    pub(crate) fn join_world(
        &mut self,
        cid: ConnId,
        profile: Profile,
        resume: Option<Resume>,
        pick: Option<u16>,
        features: u32,
        now: u64,
    ) {
        if !self.cfg.world {
            return self.refuse_join(cid, RefuseReason::NoWorld, now);
        }
        if profile.name.trim() != profile.name || profile.name.is_empty() {
            return self.refuse_join(cid, RefuseReason::BadName, now);
        }
        if let Some(why) = self.profile_refusal(&profile) {
            return self.refuse_conn(cid, why, now);
        }
        // Taken out for flagged poses a short while ago (#760): not back under that name yet.
        if self.world_name_barred(&profile.name, now) {
            return self.refuse_conn(cid, RefuseReason::Removed, now);
        }
        // Taking a slot back, as in a room: the token must match a held player or a reservation.
        let mut reuse_id = None;
        let mut back_to = None;
        if let Some(r) = resume {
            let held = self.players.get(&r.player).map(|p| (p.token, p.conn));
            if let Some((tok, old_conn)) = held {
                if tok == r.token && tok != [0; 16] {
                    back_to = self.world_of(r.player);
                    self.kick(old_conn, KickReason::Replaced, now);
                    reuse_id = Some(r.player);
                }
            } else if let Some(res) = self.reservations.get(&r.player) {
                let presented = if res.hashed { ob_net::resume_digest(&r.token) } else { r.token };
                if res.token == presented && res.token != [0; 16] && res.until_us > now {
                    back_to = res.room.strip_prefix("\u{1}world ").and_then(|n| n.parse().ok());
                    reuse_id = Some(r.player);
                }
            }
            if reuse_id.is_some() {
                self.reservations.remove(&r.player);
            }
        }
        if self.conn_resume_only(cid) && reuse_id.is_none() {
            return self.refuse_join(cid, RefuseReason::Other("this host takes new players only with its room code".into()), now);
        }
        if self.occupancy(cid) >= self.cfg.max_players {
            return self.refuse_join(cid, RefuseReason::ServerFull, now);
        }
        let instance = match self.pick_instance(&profile.name, pick, back_to) {
            Ok(n) => n,
            Err(why) => return self.refuse_join(cid, why, now),
        };
        let key = world_key(instance);
        let id = reuse_id.or_else(|| self.member_player_id(cid)).unwrap_or_else(|| {
            let id = self.next_player;
            self.next_player += 1;
            id
        });
        // A world player takes typed chat when the server offers it (#761, the join's features are already what both
        // have) and no handover.
        let player = self.new_player(id, cid, profile, key.clone(), 0, features, now);
        let token = player.token;
        self.players.insert(id, player);
        self.set_joined(cid, id);
        let r = self.rooms.entry(key.clone()).or_insert_with(|| Room { opened_us: now, ..Room::new(key.clone(), 0) });
        r.world = Some(instance);
        r.players.push(id);
        r.interest.entered();
        log::info!("player {id} enters world {instance} ({} players)", r.players.len());
        self.send(cid, ServerMsg::Joined { player: id, token });
        // The joiner gets the whole instance, itself first; the others get the joiner.
        let mut all: Vec<WorldPlayer> = vec![];
        if let Some(me) = self.world_player(id) {
            all.push(me);
        }
        let others: Vec<u32> = self.rooms[&key].players.iter().copied().filter(|&o| o != id).collect();
        all.extend(others.iter().filter_map(|&o| self.world_player(o)));
        for chunk in all.chunks(limits::WORLD_BATCH) {
            let u = self.world_update(&key, chunk.to_vec(), vec![]);
            self.send(cid, ServerMsg::World(u));
        }
        if let Some(me) = all.first().cloned() {
            self.world_tell_others(&key, id, vec![me], vec![]);
        }
    }

    fn world_player(&self, id: u32) -> Option<WorldPlayer> {
        let p = self.players.get(&id)?;
        Some(WorldPlayer { id, profile: p.profile.clone(), activity: p.activity })
    }

    fn world_update(&self, key: &str, players: Vec<WorldPlayer>, left: Vec<u32>) -> WorldUpdate {
        let r = &self.rooms[key];
        let capacity = self.world_capacity();
        WorldUpdate {
            instance: r.world.unwrap_or(1),
            count: (r.players.len().min(usize::from(capacity))) as u16,
            capacity,
            players,
            left,
        }
    }

    /// One update for everybody in the instance but `except`.
    fn world_tell_others(&mut self, key: &str, except: u32, players: Vec<WorldPlayer>, left: Vec<u32>) {
        let Some(r) = self.rooms.get(key) else { return };
        let conns: Vec<ConnId> =
            r.players.iter().filter(|&&o| o != except).filter_map(|o| self.players.get(o)).map(|p| p.conn).collect();
        if conns.is_empty() {
            return;
        }
        let m = ServerMsg::World(self.world_update(key, players, left));
        for c in conns {
            self.send(c, m.clone());
        }
    }

    /// A world player changed (name, car, colour, activity): everybody in the instance gets it, the player too.
    pub(crate) fn world_changed(&mut self, key: &str, pid: u32) {
        let Some(me) = self.world_player(pid) else { return };
        self.world_tell_others(key, u32::MAX, vec![me], vec![]);
    }

    /// A player left a world instance (already out of its player list).
    pub(crate) fn world_left(&mut self, key: &str, pid: u32) {
        self.world_tell_others(key, pid, vec![], vec![pid]);
    }

    /// `ClientMsg::WorldList`: the running instances and how full each is.
    pub(crate) fn world_list(&mut self, cid: ConnId) {
        if !self.cfg.world {
            return self.send(cid, ServerMsg::Error(ErrorCode::NoWorld));
        }
        let capacity = self.world_capacity();
        let instances = self
            .world_counts()
            .into_iter()
            .take(limits::MAX_WORLD_LIST)
            .map(|(instance, n)| WorldInstance { instance, players: n.min(usize::from(capacity)) as u16 })
            .collect();
        self.send(cid, ServerMsg::Worlds { capacity, instances });
    }

    /// A control message from a player in a world instance.
    pub(crate) fn world_msg(&mut self, cid: ConnId, pid: u32, key: &str, msg: ClientMsg, now: u64) {
        match msg {
            ClientMsg::SetProfile(profile) => {
                let ok = profile.name.trim() == profile.name
                    && self.rooms.get(key).is_some_and(|r| self.name_free(r, &profile.name, Some(pid)));
                if !ok {
                    return self.send(cid, ServerMsg::Error(ErrorCode::NameTaken));
                }
                if let Some(e) = self.profile_error(&profile) {
                    return self.send(cid, ServerMsg::Error(e));
                }
                let Some(p) = self.players.get_mut(&pid) else { return };
                p.profile = profile;
                // A changed look is an update for everybody: it takes from the lobby allowance, as a room state would.
                if p.lobby.take(now) {
                    p.activity_unsent = false;
                    self.world_changed(key, pid);
                } else {
                    p.activity_unsent = true;
                }
            }
            ClientMsg::Say { phrase } => {
                if self.players.get_mut(&pid).is_some_and(|p| p.say_take(now)) {
                    self.send_to_room(key, ServerMsg::Said { player: pid, phrase });
                } else {
                    self.send(cid, ServerMsg::Error(ErrorCode::SayTooFast));
                }
            }
            ClientMsg::SetActivity(a) => self.set_activity(cid, pid, key, a, now),
            ClientMsg::WorldList => self.world_list(cid),
            // Typed chat to the whole instance (#761).
            ClientMsg::Chat { text } => self.world_chat(cid, pid, key, text, now),
            // The player's key (#760): the world needs one, so that an operator's ban holds; chat lines go under it.
            ClientMsg::ChatKey(proof) => {
                let _ = self.prove_key(cid, pid, &proof, now);
            }
            // Sent by any game after a join; a world has no successor: nothing to keep.
            ClientMsg::Reach(_) => {}
            // Tuned cars (#791) are a room's: a world passes no looks on, and a game's look sent there is dropped
            // without an error (the others draw the stock car).
            ClientMsg::SetLook(_) => {}
            ClientMsg::Hello { .. }
            | ClientMsg::Join { .. }
            | ClientMsg::JoinWorld { .. }
            | ClientMsg::Leave
            | ClientMsg::ListGames { .. }
            | ClientMsg::CreateGame { .. }
            | ClientMsg::JoinGame { .. }
            | ClientMsg::TrafficTake { .. }
            | ClientMsg::TrafficGive { .. }
            | ClientMsg::EnterHub { .. }
            | ClientMsg::Invite { .. }
            | ClientMsg::AnswerInvite { .. }
            | ClientMsg::Challenge { .. }
            | ClientMsg::ChallengeAnswer { .. }
            | ClientMsg::ChallengeWithdraw { .. }
            | ClientMsg::ChatReport { .. } => unreachable!("handled before"),
            ClientMsg::PickRace(_)
            | ClientMsg::PickCareerRace { .. }
            | ClientMsg::RaceReady
            | ClientMsg::FinishReport(_)
            | ClientMsg::AbortRace
            | ClientMsg::LetRejoin { .. }
            | ClientMsg::DidNotFinish
            | ClientMsg::SuccessorKey { .. }
            | ClientMsg::SuccessorAck { .. }
            | ClientMsg::StageSetup(_)
            | ClientMsg::SetReady(_)
            | ClientMsg::Start
            | ClientMsg::ChatMute { .. }
            // The world has no host, so nobody kicks (#750's Kick is a room host's).
            | ClientMsg::Kick { .. } => self.send(cid, ServerMsg::Error(ErrorCode::InWorld)),
        }
    }
}

impl Player {
    pub(crate) fn say_take(&mut self, now: u64) -> bool {
        self.say.take(now)
    }
}
