//! Game rooms (protocol version 5, #762, feature `GAME_ROOMS`): lobby games that hosts create on a server players
//! run, each with a join code that this server makes and that only it resolves, and the list of games for the LAN
//! tab.
//!
//! - **Create.** `CreateGame { profile, setup, features }` from a connection that is not in a room: the server makes
//!   a room (`game N`, N counts up and is never reused while it runs) with the setup staged and the creator as its
//!   host, draws a code of 45 random bits for it (`ob_net_proto::game_code`) and tells the host alone
//!   (`GameCreated`). Limits: games one address holds at once, creations per address and on the whole server, and the
//!   server's room cap.
//! - **Join.** `JoinGame` by the game's number from the list (open games only) or by its code (any game). A code is
//!   looked up here and nowhere else. A legacy `Join` that names a game's room is refused unless it takes a dropped
//!   slot back with its resume token, so the code cannot be gone around.
//! - **Guessing.** A wrong code is a miss against the asker's address (an IPv6 address by its /64): after
//!   `misses_before_lockout` misses within `miss_window_us` the address gets no lookup for `lockout_us`
//!   (`LockedOut { seconds }`), also with a right code. All addresses together have a miss allowance
//!   (`misses_burst_all`, then `misses_per_sec_all`): while it is empty nobody's code is looked up (`Busy`), so many
//!   addresses cannot share the guessing either. A right code costs no allowance.
//! - **Expiry.** A game's code ends when its room closes (its last player left): it resolves no more, and codes are
//!   drawn afresh, so it does not come back with another game.
//! - **List.** `ListGames { from }`: the games from number `from` on, at most `MAX_LISTED_GAMES`, with their setup,
//!   players and phase; a code game shows its lock, never its code. Rate limited per connection.

use crate::hub::{Bucket, ConnId, Hub};
use ob_net_proto::limits::{MAX_GAME_CODE, MAX_LISTED_GAMES};
use ob_net_proto::*;
use std::collections::{BTreeMap, HashMap};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

/// The limits of game rooms; [`GameLimits::default`] is what `ob-server --game-rooms` runs with.
#[derive(Clone, Debug, PartialEq)]
pub struct GameLimits {
    /// Rooms one address may hold open at once (#763): the games it created and the named rooms its legacy joins
    /// opened (`ob-server --rooms-per-address`).
    pub per_addr: usize,
    /// Creations one address may make at once, and how many more a minute.
    pub create_burst: u32,
    pub creates_per_minute: u32,
    /// Creations on the whole server at once, and how many more a second.
    pub create_burst_all: u32,
    pub creates_per_sec_all: f64,
    /// Wrong codes from one address within `miss_window_us` that lock it out, and for how long.
    pub misses_before_lockout: u32,
    pub miss_window_us: u64,
    pub lockout_us: u64,
    /// Wrong codes the whole server takes at once, and how many more a second; past it no code is looked up.
    pub misses_burst_all: u32,
    pub misses_per_sec_all: f64,
    /// Game lists one connection may ask for at once, and how many more a second.
    pub list_burst: u32,
    pub lists_per_sec: f64,
    /// Addresses remembered for misses and creations (a full table refuses new addresses before it forgets locked
    /// ones).
    pub max_addrs: usize,
}

impl Default for GameLimits {
    fn default() -> Self {
        Self {
            per_addr: 2,
            create_burst: 3,
            creates_per_minute: 3,
            create_burst_all: 16,
            creates_per_sec_all: 1.0,
            misses_before_lockout: 5,
            miss_window_us: 600_000_000,
            lockout_us: 600_000_000,
            misses_burst_all: 20,
            misses_per_sec_all: 0.5,
            list_burst: 4,
            lists_per_sec: 0.5,
            max_addrs: 4096,
        }
    }
}

/// An address as the limits count it: IPv4 whole, IPv6 by its /64.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
struct AddrKey(IpAddr);

impl AddrKey {
    fn of(ip: IpAddr) -> Self {
        match ip.to_canonical() {
            IpAddr::V6(v6) => {
                let s = v6.segments();
                AddrKey(IpAddr::V6(Ipv6Addr::new(s[0], s[1], s[2], s[3], 0, 0, 0, 0)))
            }
            v4 => AddrKey(v4),
        }
    }
    /// A connection whose address the transport did not say (the Hub driven directly): all such share one.
    fn unknown() -> Self {
        AddrKey(IpAddr::V4(Ipv4Addr::UNSPECIFIED))
    }
}

struct AddrState {
    /// Misses in the current window, and when the window began.
    misses: u32,
    window_from: u64,
    locked_until: u64,
    creates: Bucket,
    last_us: u64,
}

struct Game {
    room: String,
    code: u64,
}

/// What the Hub keeps for game rooms.
pub(crate) struct GameRooms {
    games: BTreeMap<u32, Game>,
    by_code: HashMap<u64, u32>,
    by_room: HashMap<String, u32>,
    /// The address that opened each room (#763: rooms per address).
    owners: HashMap<String, AddrKey>,
    next: u32,
    peers: HashMap<ConnId, AddrKey>,
    addrs: HashMap<AddrKey, AddrState>,
    lists: HashMap<ConnId, Bucket>,
    all_creates: Option<Bucket>,
    all_misses: Option<Bucket>,
    /// The connection the server is letting into a game's room right now.
    admitting: Option<ConnId>,
    /// The lobby a game's room is made with (taken by the join that makes the room).
    pending: Option<(String, Lobby)>,
}

impl GameRooms {
    pub(crate) fn new() -> Self {
        Self {
            games: BTreeMap::new(),
            by_code: HashMap::new(),
            by_room: HashMap::new(),
            owners: HashMap::new(),
            next: 1,
            peers: HashMap::new(),
            addrs: HashMap::new(),
            lists: HashMap::new(),
            all_creates: None,
            all_misses: None,
            admitting: None,
            pending: None,
        }
    }

    /// Whether a join into `room` by `cid` may go ahead: any room that is not a game's, and a game's only through
    /// [`ClientMsg::JoinGame`] or [`ClientMsg::CreateGame`].
    pub(crate) fn admits(&self, cid: ConnId, room: &str) -> bool {
        !self.by_room.contains_key(room) || self.admitting == Some(cid)
    }

    /// The lobby a new room starts with: the staged setup of a game being created.
    pub(crate) fn take_pending(&mut self, room: &str) -> Option<Lobby> {
        if self.pending.as_ref().is_some_and(|(r, _)| r == room) {
            return self.pending.take().map(|(_, l)| l);
        }
        None
    }

    /// A room was opened by this connection's address.
    pub(crate) fn room_opened(&mut self, room: &str, cid: ConnId) {
        let key = self.key(cid);
        self.owners.insert(room.to_string(), key);
    }

    /// Rooms open now that this connection's address opened.
    pub(crate) fn rooms_held(&self, cid: ConnId) -> usize {
        let key = self.key(cid);
        self.owners.values().filter(|&&k| k == key).count()
    }

    /// The room closed: its game and its code end.
    pub(crate) fn room_closed(&mut self, room: &str) {
        self.owners.remove(room);
        if let Some(id) = self.by_room.remove(room) {
            if let Some(g) = self.games.remove(&id) {
                self.by_code.remove(&g.code);
                log::info!("game {id} closed; its code ended");
            }
        }
    }

    pub(crate) fn conn_gone(&mut self, cid: ConnId) {
        self.peers.remove(&cid);
        self.lists.remove(&cid);
    }

    /// Games open now.
    pub(crate) fn len(&self) -> usize {
        self.games.len()
    }

    /// The open games' numbers, ascending.
    pub(crate) fn ids(&self) -> impl Iterator<Item = u32> + '_ {
        self.games.keys().copied()
    }

    /// The game whose room this is.
    pub(crate) fn game_of_room(&self, room: &str) -> Option<u32> {
        self.by_room.get(room).copied()
    }

    /// The room of an open game.
    pub(crate) fn room_of_game(&self, game: u32) -> Option<String> {
        self.games.get(&game).map(|g| g.room.clone())
    }

    fn key(&self, cid: ConnId) -> AddrKey {
        self.peers.get(&cid).copied().unwrap_or_else(AddrKey::unknown)
    }

    /// The address's state, made if new; `None` when the table is full of addresses that cannot be forgotten.
    fn addr(&mut self, key: AddrKey, lim: &GameLimits, now: u64) -> Option<&mut AddrState> {
        if !self.addrs.contains_key(&key) && self.addrs.len() >= lim.max_addrs {
            // Forget addresses that are not locked out and whose misses and creations have run out.
            let idle = lim.miss_window_us.max(60_000_000);
            self.addrs.retain(|_, a| a.locked_until > now || now.saturating_sub(a.last_us) < idle);
            if self.addrs.len() >= lim.max_addrs {
                return None;
            }
        }
        let per_sec = f64::from(lim.creates_per_minute) / 60.0;
        let a = self.addrs.entry(key).or_insert_with(|| AddrState {
            misses: 0,
            window_from: now,
            locked_until: 0,
            creates: Bucket::new(f64::from(lim.create_burst), per_sec, now),
            last_us: now,
        });
        a.last_us = now;
        Some(a)
    }
}

impl Hub {
    /// The address a connection comes from (the transport says it right after [`Hub::connect_with_rtt`]). Game rooms
    /// count misses, lockouts and creations by it; a connection without one counts with every other such.
    pub fn peer(&mut self, cid: ConnId, ip: IpAddr) {
        self.games.peers.insert(cid, AddrKey::of(ip));
    }

    /// Game rooms open now (version 5).
    pub fn game_count(&self) -> usize {
        self.games.len()
    }

    fn game_refused(&mut self, cid: ConnId, why: GameRefusal) {
        self.send(cid, ServerMsg::GameRefused(why));
    }

    /// The server offers game rooms, and the request takes them.
    fn games_on(&self, features: Option<u32>) -> bool {
        self.offered_features() & features::GAME_ROOMS != 0 && features.is_none_or(|f| f & features::GAME_ROOMS != 0)
    }

    /// [`ClientMsg::ListGames`].
    pub(crate) fn list_games(&mut self, cid: ConnId, from: u32, now: u64) {
        if !self.games_on(None) {
            return self.game_refused(cid, GameRefusal::Off);
        }
        let lim = &self.cfg.game_limits;
        let (burst, rate) = (f64::from(lim.list_burst), lim.lists_per_sec);
        let ok = self.games.lists.entry(cid).or_insert_with(|| Bucket::new(burst, rate, now)).take(now);
        if !ok {
            return self.game_refused(cid, GameRefusal::TooFast);
        }
        let mut games = Vec::new();
        let mut more = false;
        for &id in self.games.games.range(from..).map(|(id, _)| id) {
            let Some(entry) = self.game_entry(id) else { continue };
            if games.len() == MAX_LISTED_GAMES {
                more = true;
                break;
            }
            games.push(entry);
        }
        self.send(cid, ServerMsg::GameList { games, more });
    }

    /// An open game as the lists show it (the game list, the Server Lobby's pushed list, an invite).
    pub(crate) fn game_entry(&self, id: u32) -> Option<GameEntry> {
        let g = self.games.games.get(&id)?;
        let r = self.rooms.get(&g.room)?;
        let l = r.lobby.as_ref()?;
        let phase = if r.race.is_some() {
            GamePhase::Racing
        } else if l.countdown.is_some() {
            GamePhase::Countdown
        } else {
            GamePhase::Waiting
        };
        let racers = (r.players.len() as u8).min(l.setup.max_players);
        Some(GameEntry { game: id, setup: l.setup.clone(), racers, phase })
    }

    /// Joins a game's room on the server's own say (an accepted invite, #772): the code is not asked.
    pub(crate) fn join_admitted(&mut self, cid: ConnId, room: String, profile: Profile, features: u32, now: u64) {
        self.games.admitting = Some(cid);
        self.join(cid, room, profile, None, features & self.offered_features(), now);
        self.games.admitting = None;
    }

    /// [`ClientMsg::CreateGame`].
    pub(crate) fn create_game(&mut self, cid: ConnId, profile: Profile, setup: LobbySetup, features: u32, now: u64) {
        if !self.games_on(Some(features)) || self.resume_only(cid) {
            return self.game_refused(cid, GameRefusal::Off);
        }
        if let Err(e) = self.cfg.tracks.as_ref().map_or(Ok(()), |t| t.check(&setup.race)) {
            return self.game_refused(cid, GameRefusal::Setup(e));
        }
        let key = self.games.key(cid);
        let lim = self.cfg.game_limits.clone();
        let held = self.games.rooms_held(cid);
        if held >= lim.per_addr || self.named_rooms() >= self.cfg.max_rooms {
            return self.game_refused(cid, GameRefusal::TooManyGames);
        }
        let all = self
            .games
            .all_creates
            .get_or_insert_with(|| Bucket::new(f64::from(lim.create_burst_all), lim.creates_per_sec_all, now));
        let all_ok = all.take(now);
        let own_ok = self.games.addr(key, &lim, now).is_some_and(|a| a.creates.take(now));
        if !all_ok || !own_ok {
            return self.game_refused(cid, GameRefusal::TooFast);
        }
        // A number whose room name no other room holds, and a code no open game has.
        let mut id = self.games.next;
        while self.rooms.contains_key(&format!("game {id}")) {
            id = id.wrapping_add(1).max(1);
        }
        self.games.next = id.wrapping_add(1).max(1);
        let Some(code) = fresh_code(&self.games.by_code) else {
            return self.game_refused(cid, GameRefusal::Busy);
        };
        let room = format!("game {id}");
        self.games.pending = Some((room.clone(), Lobby { setup, countdown: None }));
        self.games.games.insert(id, Game { room: room.clone(), code });
        self.games.by_code.insert(code, id);
        self.games.by_room.insert(room.clone(), id);
        self.games.admitting = Some(cid);
        self.join(cid, room.clone(), profile, None, features & self.offered_features(), now);
        self.games.admitting = None;
        self.games.pending = None;
        if self.joined_room(cid).as_deref() == Some(room.as_str()) {
            log::info!("game {id} created");
            self.send(cid, ServerMsg::GameCreated { game: id, code });
        } else {
            // The join was refused (and said why): the game was never open.
            self.games.room_closed(&room);
        }
    }

    /// [`ClientMsg::JoinGame`].
    pub(crate) fn join_game(&mut self, cid: ConnId, target: GameTarget, profile: Profile, features: u32, now: u64) {
        if !self.games_on(Some(features)) || self.resume_only(cid) {
            return self.game_refused(cid, GameRefusal::Off);
        }
        let id = match target {
            GameTarget::Listed { game } => {
                let Some(g) = self.games.games.get(&game) else {
                    return self.game_refused(cid, GameRefusal::NoSuchGame);
                };
                let open = self
                    .rooms
                    .get(&g.room)
                    .and_then(|r| r.lobby.as_ref())
                    .is_some_and(|l| l.setup.access == Access::Open);
                if !open {
                    return self.game_refused(cid, GameRefusal::NeedsCode);
                }
                game
            }
            GameTarget::Code { code } => match self.resolve_code(cid, code, now) {
                Ok(id) => id,
                Err(why) => return self.game_refused(cid, why),
            },
        };
        let Some(room) = self.games.games.get(&id).map(|g| g.room.clone()) else {
            return self.game_refused(cid, GameRefusal::NoSuchGame);
        };
        self.games.admitting = Some(cid);
        self.join(cid, room, profile, None, features & self.offered_features(), now);
        self.games.admitting = None;
    }

    /// Looks a code up for this connection's address: the lockout first, then the server's miss allowance, then the
    /// code. A miss counts against both.
    fn resolve_code(&mut self, cid: ConnId, code: u64, now: u64) -> Result<u32, GameRefusal> {
        let key = self.games.key(cid);
        let lim = self.cfg.game_limits.clone();
        let Some(a) = self.games.addr(key, &lim, now) else { return Err(GameRefusal::Busy) };
        if a.locked_until > now {
            let secs = (a.locked_until - now).div_ceil(1_000_000).clamp(1, u64::from(u16::MAX));
            return Err(GameRefusal::LockedOut { seconds: secs as u16 });
        }
        let all = self
            .games
            .all_misses
            .get_or_insert_with(|| Bucket::new(f64::from(lim.misses_burst_all), lim.misses_per_sec_all, now));
        if !all.peek(now) {
            return Err(GameRefusal::Busy);
        }
        if let Some(&id) = self.games.by_code.get(&code) {
            return Ok(id);
        }
        all.take(now);
        let Some(a) = self.games.addr(key, &lim, now) else { return Err(GameRefusal::NoSuchGame) };
        if now.saturating_sub(a.window_from) > lim.miss_window_us {
            a.misses = 0;
            a.window_from = now;
        }
        a.misses += 1;
        if a.misses >= lim.misses_before_lockout {
            a.misses = 0;
            a.window_from = now;
            a.locked_until = now.saturating_add(lim.lockout_us);
            log::info!("an address is locked out of game codes ({} wrong codes)", lim.misses_before_lockout);
        }
        Err(GameRefusal::NoSuchGame)
    }
}

/// 45 random bits that no open game has as its code; `None` without system randomness (a guessable code is not
/// made).
fn fresh_code(taken: &HashMap<u64, u32>) -> Option<u64> {
    for _ in 0..16 {
        let mut b = [0u8; 8];
        getrandom::fill(&mut b).ok()?;
        let code = u64::from_le_bytes(b) & MAX_GAME_CODE;
        if !taken.contains_key(&code) {
            return Some(code);
        }
    }
    None
}
