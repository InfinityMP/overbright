//! The Server Lobby (protocol version 5, feature `HUB`, #772): who is on the server and what each is doing, the open
//! lobby games pushed to the lobby, and invites.
//!
//! - **Members.** A greeted connection that is in no room enters with `EnterHub { profile, features }`; it is a member
//!   of the presence list from then on, under a number of its own that it also plays under in the games and the world
//!   it enters from the lobby. Only members are listed: a player that joined a room any other way (the LAN tab, a
//!   game's own server) is not shown to anybody. A member leaves with `Leave` in the lobby or with its connection.
//! - **States.** `InHub` (greeted, in the lobby), `InGame { game }` (in a room; the game's number when it is a listed
//!   game), `Racing { game }` (in its room's race), `FreeRoam { instance }` (in the shared world).
//! - **Pushes.** A member in the lobby gets the whole presence list and the whole list of lobby games when it enters
//!   (and when it comes back from a game or the world), in batches; then the changes, at most once per
//!   `HubLimits::push_us`, so a lobby of many players costs each one at most one presence and one list round a second.
//! - **Invites.** A member in a lobby game invites a member by its number; the invited one gets `Invited` wherever it
//!   is and accepts from the lobby (the invite admits it to a code game too) or declines from anywhere. Limits: an
//!   allowance per inviter, open invites per inviter and per invited player, one open invite per pair, a time to live,
//!   and a cooldown after a decline.
//! - **Refusals keep the connection.** A join made from the lobby (a game, the world, an invite) that is refused is
//!   `HubRefused(reason)`, not `Refused`: the member stays in the lobby.

use crate::hub::{Bucket, ConnId, Hub, Stage};
use ob_net_proto::limits::{HUB_BATCH, MAX_LISTED_GAMES};
use ob_net_proto::*;
use std::collections::{BTreeMap, HashMap};

/// The Server Lobby's limits; [`HubLimits::default`] is what `ob-server --hub` runs with.
#[derive(Clone, Debug, PartialEq)]
pub struct HubLimits {
    /// The shortest time between two rounds of presence and list changes.
    pub push_us: u64,
    /// Invites one member may send at once, and how many more a minute.
    pub invite_burst: u32,
    pub invites_per_minute: u32,
    /// Open invites one member may have sent, and may have been sent.
    pub max_sent: usize,
    pub max_received: usize,
    /// How long an invite stays open.
    pub invite_ttl_us: u64,
    /// After a decline, how long the same inviter cannot invite the same player again.
    pub decline_cooldown_us: u64,
}

impl Default for HubLimits {
    fn default() -> Self {
        Self {
            push_us: 1_000_000,
            invite_burst: 3,
            invites_per_minute: 6,
            max_sent: 8,
            max_received: 8,
            invite_ttl_us: 60_000_000,
            decline_cooldown_us: 120_000_000,
        }
    }
}

pub(crate) struct Member {
    pub(crate) id: u32,
    pub(crate) profile: Profile,
    /// What the member's entry took of what the server offers; a game or world it joins from the lobby takes these
    /// unless the join names its own.
    pub(crate) features: u32,
    invites: Bucket,
    /// Chat lines it may still send in the lobby (the chat allowance, as a room player's).
    chat: Bucket,
}

struct Invite {
    from: u32,
    to: u32,
    game: u32,
    until_us: u64,
}

/// What the Hub keeps for the Server Lobby.
pub(crate) struct HubState {
    pub(crate) members: BTreeMap<ConnId, Member>,
    by_id: HashMap<u32, ConnId>,
    invites: BTreeMap<u32, Invite>,
    next_invite: u32,
    /// (inviter, invited) → until when the inviter may not invite that player again.
    cooldowns: HashMap<(u32, u32), u64>,
    /// What the members in the lobby were last told.
    presence_sent: BTreeMap<u32, PresenceEntry>,
    lobbies_sent: BTreeMap<u32, GameEntry>,
    last_push_us: u64,
}

impl HubState {
    pub(crate) fn new() -> Self {
        Self {
            members: BTreeMap::new(),
            by_id: HashMap::new(),
            invites: BTreeMap::new(),
            next_invite: 1,
            cooldowns: HashMap::new(),
            presence_sent: BTreeMap::new(),
            lobbies_sent: BTreeMap::new(),
            last_push_us: 0,
        }
    }

    /// The presence number of a connection's member, if it is one.
    pub(crate) fn id_of(&self, cid: ConnId) -> Option<u32> {
        self.members.get(&cid).map(|m| m.id)
    }
}

/// `count` as the wire's `u16`.
fn count16(n: usize) -> u16 {
    n.min(usize::from(u16::MAX)) as u16
}

/// Splits a diff into updates of at most `batch` changed and `batch` gone each; at least one update.
fn batches<T: Clone>(changed: &[T], gone: &[u32], batch: usize) -> Vec<(Vec<T>, Vec<u32>)> {
    let n = changed.len().div_ceil(batch).max(gone.len().div_ceil(batch)).max(1);
    (0..n)
        .map(|i| {
            let c = changed.iter().skip(i * batch).take(batch).cloned().collect();
            let g = gone.iter().skip(i * batch).take(batch).copied().collect();
            (c, g)
        })
        .collect()
}

impl Hub {
    /// The server offers the Server Lobby, and the request takes it.
    fn hub_on(&self, features: u32) -> bool {
        self.offered_features() & features::HUB != 0 && features & features::HUB != 0
    }

    /// Members of the presence list now.
    pub fn hub_members(&self) -> usize {
        self.hubs.members.len()
    }

    /// Open invites now.
    pub fn open_invites(&self) -> usize {
        self.hubs.invites.len()
    }

    /// Players and lobby members together, the connection `except` not counted: what `max_players` caps.
    pub(crate) fn occupancy(&self, except: ConnId) -> usize {
        let waiting = self
            .hubs
            .members
            .keys()
            .filter(|&&c| c != except && self.conns.get(&c).is_some_and(|c| c.stage == Stage::Greeted))
            .count();
        self.players.len() + waiting
    }

    /// The number a member's join takes (its presence number), when it is free.
    pub(crate) fn member_player_id(&self, cid: ConnId) -> Option<u32> {
        let id = self.hubs.id_of(cid)?;
        (!self.players.contains_key(&id) && !self.reservations.contains_key(&id)).then_some(id)
    }

    /// A join refusal: a member of the Server Lobby stays connected and in the lobby (`HubRefused`); any other
    /// connection is refused and closed as before.
    pub(crate) fn refuse_join(&mut self, cid: ConnId, why: RefuseReason, now: u64) {
        if self.hubs.members.contains_key(&cid) {
            return self.send(cid, ServerMsg::HubRefused(why));
        }
        self.refuse_conn(cid, why, now)
    }

    /// `ClientMsg::EnterHub` from a greeted connection.
    pub(crate) fn enter_hub(&mut self, cid: ConnId, profile: Profile, features: u32, now: u64) {
        if !self.hub_on(features) || self.resume_only(cid) {
            return self.send(cid, ServerMsg::HubRefused(RefuseReason::NoHub));
        }
        if profile.name.trim() != profile.name || profile.name.is_empty() {
            return self.send(cid, ServerMsg::HubRefused(RefuseReason::BadName));
        }
        // The operator's car table and name filter (#760) hold here as on every other way in.
        if let Some(why) = self.profile_refusal(&profile) {
            return self.send(cid, ServerMsg::HubRefused(why));
        }
        let lower = profile.name.to_lowercase();
        let taken = self.hubs.members.iter().any(|(&c, m)| c != cid && m.profile.name.to_lowercase() == lower);
        if taken {
            return self.send(cid, ServerMsg::HubRefused(RefuseReason::NameTaken));
        }
        let features = features & self.offered_features();
        if let Some(m) = self.hubs.members.get_mut(&cid) {
            // Already in: a new look.
            m.profile = profile;
            m.features = features;
            let id = m.id;
            return self.send(cid, ServerMsg::HubEntered { player: id });
        }
        if self.occupancy(cid) >= self.cfg.max_players {
            return self.send(cid, ServerMsg::HubRefused(RefuseReason::ServerFull));
        }
        let id = self.next_player;
        self.next_player += 1;
        let lim = &self.cfg.hub_limits;
        let invites = Bucket::new(f64::from(lim.invite_burst), f64::from(lim.invites_per_minute) / 60.0, now);
        let (burst, window) = (self.cfg.chat_burst, self.cfg.chat_window_us.max(1));
        let chat = Bucket::new(f64::from(burst), f64::from(burst) * 1e6 / window as f64, now);
        self.hubs.members.insert(cid, Member { id, profile, features, invites, chat });
        self.hubs.by_id.insert(id, cid);
        log::info!("player {id} enters the server lobby ({} there)", self.hubs.members.len());
        self.send(cid, ServerMsg::HubEntered { player: id });
        self.hub_snapshot(cid);
    }

    /// `ClientMsg::ChatKey` from a member in the lobby: the key it chats under (one per connection, as in a room).
    pub(crate) fn hub_chat_key(&mut self, cid: ConnId, proof: KeyProof, now: u64) {
        let Some(m) = self.hubs.members.get(&cid) else { return };
        if m.features & features::CHAT == 0 {
            return self.send(cid, ServerMsg::ChatRefused(ChatRefusal::Off));
        }
        let Some(conn) = self.conns.get_mut(&cid) else { return };
        if conn.key.is_some() {
            return;
        }
        if !conn.binding.is_some_and(|b| ob_net::player_key::room_key_proven(&proof, &b)) {
            log::info!("chat: a lobby member sent a key proof that does not hold");
            return self.strike_conn(cid, now);
        }
        conn.key = Some(proof.key);
    }

    /// `ClientMsg::Chat` from a member in the lobby: relayed to the members in the lobby screen that have chat. The
    /// same rules as a room's (key, operator bans, the chat allowance); nobody is muted by a host (the lobby has none:
    /// every player hides the lines it does not want to see, on its own side).
    pub(crate) fn hub_chat(&mut self, cid: ConnId, text: String, now: u64) {
        let on = self.hubs.members.get(&cid).is_some_and(|m| m.features & features::CHAT != 0);
        let key = self.conns.get(&cid).and_then(|c| c.key);
        let why = if !on {
            Some(ChatRefusal::Off)
        } else if let Some(key) = key {
            if self.banned_key(&key) {
                Some(ChatRefusal::Banned)
            } else if self.admin_muted_conn(cid) {
                Some(ChatRefusal::Muted)
            } else if !self.hubs.members.get_mut(&cid).is_some_and(|m| m.chat.take(now)) {
                Some(ChatRefusal::TooFast)
            } else {
                None
            }
        } else {
            Some(ChatRefusal::NoKey)
        };
        if let Some(why) = why {
            return self.send(cid, ServerMsg::ChatRefused(why));
        }
        let Some(id) = self.hubs.members.get(&cid).map(|m| m.id) else { return };
        for c in self.viewers() {
            if self.hubs.members.get(&c).is_some_and(|m| m.features & features::CHAT != 0) {
                self.send(c, ServerMsg::Chat { player: id, text: text.clone() });
            }
        }
        // Kept for a Report only when the operator takes reports (#761).
        if let Some(key) = key {
            self.report_note(id, key, crate::report::HUB_PLACE, &text, now);
        }
    }

    /// The lobby number of the member on connection `cid` while it is in the lobby screen (not in a game or the world).
    pub(crate) fn hub_viewer_id(&self, cid: ConnId) -> Option<u32> {
        let m = self.hubs.members.get(&cid)?;
        self.conns.get(&cid).is_some_and(|c| c.stage == Stage::Greeted).then_some(m.id)
    }

    /// The connection of lobby member `id` while it is in the lobby screen.
    pub(crate) fn hub_viewer_conn(&self, id: u32) -> Option<ConnId> {
        let cid = *self.hubs.by_id.get(&id)?;
        self.hub_viewer_id(cid).map(|_| cid)
    }

    /// `Leave` from a member in the lobby: out of the presence list (its open invites end).
    pub(crate) fn leave_hub(&mut self, cid: ConnId) {
        let Some(m) = self.hubs.members.remove(&cid) else { return };
        self.hubs.by_id.remove(&m.id);
        self.prune_invites(u64::MAX - 1, false);
    }

    /// A member's connection is gone.
    pub(crate) fn hub_conn_gone(&mut self, cid: ConnId) {
        self.leave_hub(cid);
    }

    /// A member came back to the lobby (left its game or the world, or was taken out): the whole lists again.
    pub(crate) fn back_in_hub(&mut self, cid: ConnId) {
        if self.hubs.members.contains_key(&cid) {
            self.hub_snapshot(cid);
        }
    }

    fn presence_entry(&self, cid: ConnId, m: &Member) -> PresenceEntry {
        let mut profile = m.profile.clone();
        let state = match self.conns.get(&cid).map(|c| c.stage) {
            Some(Stage::Joined(pid)) => {
                let p = self.players.get(&pid);
                if let Some(p) = p {
                    profile = p.profile.clone();
                }
                match p.and_then(|p| self.rooms.get(&p.room).map(|r| (p, r))) {
                    Some((_, r)) if r.world.is_some() => {
                        PresenceState::FreeRoam { instance: r.world.unwrap_or(1).max(1) }
                    }
                    Some((p, r)) => {
                        let game = self.games.game_of_room(&r.name);
                        if Self::lobby_state(r, p) == LobbyState::Loading
                            || Self::lobby_state(r, p) == LobbyState::Racing
                        {
                            PresenceState::Racing { game }
                        } else {
                            PresenceState::InGame { game }
                        }
                    }
                    None => PresenceState::InHub,
                }
            }
            _ => PresenceState::InHub,
        };
        PresenceEntry { id: m.id, profile, state }
    }

    fn presence_now(&self) -> BTreeMap<u32, PresenceEntry> {
        self.hubs.members.iter().map(|(&c, m)| (m.id, self.presence_entry(c, m))).collect()
    }

    fn lobbies_now(&self) -> BTreeMap<u32, GameEntry> {
        self.games.ids().filter_map(|id| self.game_entry(id).map(|e| (id, e))).collect()
    }

    /// Members in the lobby screen (greeted): the ones the pushes go to.
    fn viewers(&self) -> Vec<ConnId> {
        self.hubs
            .members
            .keys()
            .copied()
            .filter(|c| self.conns.get(c).is_some_and(|c| c.stage == Stage::Greeted))
            .collect()
    }

    /// The whole presence list and the whole list of games, to one member.
    fn hub_snapshot(&mut self, cid: ConnId) {
        let presence: Vec<PresenceEntry> = self.presence_now().into_values().collect();
        let count = count16(presence.len());
        for (players, left) in batches(&presence, &[], HUB_BATCH) {
            self.send(cid, ServerMsg::Presence(PresenceUpdate { count, players, left }));
        }
        let games: Vec<GameEntry> = self.lobbies_now().into_values().collect();
        let count = count16(games.len());
        for (games, closed) in batches(&games, &[], MAX_LISTED_GAMES) {
            self.send(cid, ServerMsg::Lobbies(LobbyUpdate { count, games, closed }));
        }
    }

    /// The tick's part: the changes since the last round to every member in the lobby (at most once per
    /// `push_us`), and invites that ended.
    pub(crate) fn hub_tick(&mut self, now: u64) {
        if self.hubs.members.is_empty() && self.hubs.invites.is_empty() && self.hubs.presence_sent.is_empty() {
            return;
        }
        self.prune_invites(now, true);
        if now.saturating_sub(self.hubs.last_push_us) < self.cfg.hub_limits.push_us {
            return;
        }
        self.hubs.last_push_us = now;
        self.hubs.cooldowns.retain(|_, until| *until > now);
        let presence = self.presence_now();
        let lobbies = self.lobbies_now();
        let viewers = self.viewers();
        let changed: Vec<PresenceEntry> =
            presence.values().filter(|e| self.hubs.presence_sent.get(&e.id) != Some(e)).cloned().collect();
        let left: Vec<u32> = self.hubs.presence_sent.keys().copied().filter(|id| !presence.contains_key(id)).collect();
        let games: Vec<GameEntry> =
            lobbies.values().filter(|g| self.hubs.lobbies_sent.get(&g.game) != Some(g)).cloned().collect();
        let closed: Vec<u32> = self.hubs.lobbies_sent.keys().copied().filter(|id| !lobbies.contains_key(id)).collect();
        if !viewers.is_empty() {
            if !changed.is_empty() || !left.is_empty() {
                let count = count16(presence.len());
                for (players, left) in batches(&changed, &left, HUB_BATCH) {
                    let m = ServerMsg::Presence(PresenceUpdate { count, players, left });
                    for &c in &viewers {
                        self.send(c, m.clone());
                    }
                }
            }
            if !games.is_empty() || !closed.is_empty() {
                let count = count16(lobbies.len());
                for (games, closed) in batches(&games, &closed, MAX_LISTED_GAMES) {
                    let m = ServerMsg::Lobbies(LobbyUpdate { count, games, closed });
                    for &c in &viewers {
                        self.send(c, m.clone());
                    }
                }
            }
        }
        self.hubs.presence_sent = presence;
        self.hubs.lobbies_sent = lobbies;
    }

    /// The lobby game a member's connection is in (its number), if any.
    fn member_game(&self, cid: ConnId) -> Option<u32> {
        let room = self.joined_room(cid)?;
        self.games.game_of_room(&room)
    }

    fn invite_refused(&mut self, cid: ConnId, why: InviteRefusal) {
        self.send(cid, ServerMsg::InviteRefused(why));
    }

    /// `ClientMsg::Invite`.
    pub(crate) fn invite(&mut self, cid: ConnId, to: u32, now: u64) {
        let Some(from) = self.hubs.id_of(cid) else { return self.invite_refused(cid, InviteRefusal::Off) };
        let Some(game) = self.member_game(cid) else { return self.invite_refused(cid, InviteRefusal::NotInGame) };
        if to == from {
            return self.invite_refused(cid, InviteRefusal::Yourself);
        }
        let Some(&to_cid) = self.hubs.by_id.get(&to) else {
            return self.invite_refused(cid, InviteRefusal::NoSuchPlayer);
        };
        if self.member_game(to_cid) == Some(game) {
            return self.invite_refused(cid, InviteRefusal::AlreadyThere);
        }
        if self.hubs.invites.values().any(|i| i.from == from && i.to == to) {
            return self.invite_refused(cid, InviteRefusal::AlreadyInvited);
        }
        if self.hubs.cooldowns.get(&(from, to)).is_some_and(|&u| u > now) {
            return self.invite_refused(cid, InviteRefusal::Cooldown);
        }
        let lim = self.cfg.hub_limits.clone();
        let sent = self.hubs.invites.values().filter(|i| i.from == from).count();
        let received = self.hubs.invites.values().filter(|i| i.to == to).count();
        if sent >= lim.max_sent || received >= lim.max_received {
            return self.invite_refused(cid, InviteRefusal::TooMany);
        }
        if !self.hubs.members.get_mut(&cid).is_some_and(|m| m.invites.take(now)) {
            return self.invite_refused(cid, InviteRefusal::TooFast);
        }
        let Some(entry) = self.game_entry(game) else { return self.invite_refused(cid, InviteRefusal::NotInGame) };
        let mut n = self.hubs.next_invite;
        while self.hubs.invites.contains_key(&n) {
            n = n.wrapping_add(1).max(1);
        }
        self.hubs.next_invite = n.wrapping_add(1).max(1);
        self.hubs.invites.insert(n, Invite { from, to, game, until_us: now.saturating_add(lim.invite_ttl_us) });
        self.send(cid, ServerMsg::InviteSent { invite: n, to });
        self.send(to_cid, ServerMsg::Invited(InviteInfo { invite: n, from, game: entry }));
    }

    /// `ClientMsg::AnswerInvite`.
    pub(crate) fn answer_invite(&mut self, cid: ConnId, invite: u32, accept: bool, now: u64) {
        let Some(me) = self.hubs.id_of(cid) else { return self.invite_refused(cid, InviteRefusal::Off) };
        if !self.hubs.invites.get(&invite).is_some_and(|i| i.to == me) {
            return self.invite_refused(cid, InviteRefusal::NoSuchInvite);
        }
        let in_lobby = self.conns.get(&cid).is_some_and(|c| c.stage == Stage::Greeted);
        if accept && !in_lobby {
            return self.invite_refused(cid, InviteRefusal::NotInHub);
        }
        let Some(inv) = self.hubs.invites.remove(&invite) else { return };
        let from_cid = self.hubs.by_id.get(&inv.from).copied();
        if !accept {
            let until = now.saturating_add(self.cfg.hub_limits.decline_cooldown_us);
            self.hubs.cooldowns.insert((inv.from, inv.to), until);
            if let Some(f) = from_cid {
                self.send(f, ServerMsg::InviteEnded { invite, why: InviteEnd::Declined });
            }
            return;
        }
        let Some(room) = self.games.room_of_game(inv.game) else {
            if let Some(f) = from_cid {
                self.send(f, ServerMsg::InviteEnded { invite, why: InviteEnd::GameClosed });
            }
            return self.send(cid, ServerMsg::InviteEnded { invite, why: InviteEnd::GameClosed });
        };
        let Some((profile, features)) = self.hubs.members.get(&cid).map(|m| (m.profile.clone(), m.features)) else {
            return;
        };
        self.join_admitted(cid, room.clone(), profile, features, now);
        let joined = self.joined_room(cid).as_deref() == Some(room.as_str());
        if let Some(f) = from_cid {
            let why = if joined { InviteEnd::Accepted } else { InviteEnd::NotJoined };
            self.send(f, ServerMsg::InviteEnded { invite, why });
        }
    }

    /// Ends invites whose sides or game are gone, or (with `expire`) whose time ran out, and tells the sides.
    fn prune_invites(&mut self, now: u64, expire: bool) {
        let mut ended = Vec::new();
        for (&n, i) in &self.hubs.invites {
            let from = self.hubs.by_id.get(&i.from).copied();
            let to = self.hubs.by_id.get(&i.to).copied();
            let why = if self.games.room_of_game(i.game).is_none() {
                Some(InviteEnd::GameClosed)
            } else if from.is_none_or(|c| self.member_game(c) != Some(i.game)) || to.is_none() {
                Some(InviteEnd::Left)
            } else if expire && i.until_us <= now {
                Some(InviteEnd::Expired)
            } else {
                None
            };
            if let Some(why) = why {
                ended.push((n, why, from, to));
            }
        }
        for (n, why, from, to) in ended {
            self.hubs.invites.remove(&n);
            for c in [from, to].into_iter().flatten() {
                self.send(c, ServerMsg::InviteEnded { invite: n, why });
            }
        }
    }
}
