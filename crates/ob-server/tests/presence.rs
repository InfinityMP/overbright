//! The Server Lobby (protocol version 5, #772) on the Hub with a fake clock: presence with each player's state, the
//! lobby games pushed to the lobby, invites (accept, decline, expiry, the other side leaving, the game closing), the
//! limits (an invite flood, open invites, the decline cooldown, the server's player cap), an unknown player id,
//! oversized lists in batches, the push rate, and refusals that keep a lobby member connected. The malformed
//! messages never get past the decoder (`ob-net-proto`'s `tests/fuzz.rs`).

use ob_net_proto::limits::{HUB_BATCH, MAX_LISTED_GAMES};
use ob_net_proto::*;
use ob_server::{GameLimits, Hub, HubLimits, Out, ServerConfig, TrackRules, TrackTable, mode_bit};
use std::net::IpAddr;

const MS: u64 = 1000;
const S: u64 = 1_000_000;
const HUB: u32 = features::HUB | features::GAME_ROOMS | features::WORLD;

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

fn cfg() -> ServerConfig {
    let tracks = TrackTable(
        [(4021, TrackRules { length_m: 3000, reversible: true, modes: mode_bit(RaceMode::Circuit) })]
            .into_iter()
            .collect(),
    );
    ServerConfig {
        hub: true,
        game_rooms: true,
        world: true,
        tracks: Some(tracks),
        max_rooms: 256,
        max_players: 1024,
        // The tests drive many messages a second from one connection; the general limit has its own test.
        control_per_sec: 1000.0,
        game_limits: GameLimits { per_addr: 64, create_burst: 64, create_burst_all: 256, ..GameLimits::default() },
        ..ServerConfig::default()
    }
}

fn setup(access: Access) -> LobbySetup {
    LobbySetup {
        name: "Jo's game".into(),
        race: RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 },
        max_players: 4,
        access,
    }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
    /// Every message the hub sent, for the validity check.
    all: Vec<Out>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new(), all: Vec::new() }
    }
    fn pull(&mut self) {
        let d = self.hub.drain();
        self.all.extend(d.iter().cloned());
        self.log.extend(d);
    }
    fn advance(&mut self, us: u64) {
        self.now += us;
        self.hub.tick(self.now);
        self.pull();
    }
    /// Lets one push round go out.
    fn push(&mut self) {
        self.advance(S);
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.pull();
    }
    fn greet(&mut self, c: u64) {
        self.hub.connect(c, self.now);
        // Each connection its own address, so the per-address game limits stay out of the way.
        self.hub.peer(c, format!("10.0.{}.{}", c / 256, c % 256).parse::<IpAddr>().unwrap());
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.take(c);
    }
    /// A greeted connection that enters the Server Lobby; its presence number.
    fn enter(&mut self, c: u64, name: &str) -> u32 {
        self.greet(c);
        self.ctl(c, ClientMsg::EnterHub { profile: profile(name), features: HUB });
        let m = self.take(c);
        m.iter()
            .find_map(|m| if let ServerMsg::HubEntered { player } = m { Some(*player) } else { None })
            .unwrap_or_else(|| panic!("not entered: {m:?}"))
    }
    /// The member creates a game; its number and code.
    fn create(&mut self, c: u64, access: Access) -> (u32, u64) {
        self.ctl(c, ClientMsg::CreateGame { profile: self.name_of(c), setup: setup(access), features: HUB });
        self.take(c)
            .iter()
            .find_map(|m| if let ServerMsg::GameCreated { game, code } = m { Some((*game, *code)) } else { None })
            .expect("game created")
    }
    fn name_of(&self, c: u64) -> Profile {
        profile(&format!("p{c}"))
    }
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        let mut mine = Vec::new();
        self.log.retain(|o| match o {
            Out::Control(to, m) if *to == c => {
                mine.push(m.clone());
                false
            }
            _ => true,
        });
        mine
    }
    fn closed(&self, c: u64) -> bool {
        self.all.iter().any(|o| *o == Out::Close(c))
    }
    fn all_valid(&self) {
        for o in &self.all {
            if let Out::Control(_, m) = o {
                m.validate().unwrap_or_else(|e| panic!("{m:?}: {e}"));
                let f = ob_net_proto::codec::encode_control(m).expect("encodes");
                assert!(f.len() - 2 <= MAX_CONTROL);
            }
        }
    }
}

fn presence(msgs: &[ServerMsg]) -> Vec<PresenceUpdate> {
    msgs.iter().filter_map(|m| if let ServerMsg::Presence(u) = m { Some(u.clone()) } else { None }).collect()
}

fn lobbies(msgs: &[ServerMsg]) -> Vec<LobbyUpdate> {
    msgs.iter().filter_map(|m| if let ServerMsg::Lobbies(u) = m { Some(u.clone()) } else { None }).collect()
}

fn state_of(msgs: &[ServerMsg], id: u32) -> Option<PresenceState> {
    presence(msgs).iter().rev().find_map(|u| u.players.iter().find(|p| p.id == id).map(|p| p.state))
}

fn refusals(msgs: &[ServerMsg]) -> Vec<InviteRefusal> {
    msgs.iter().filter_map(|m| if let ServerMsg::InviteRefused(r) = m { Some(*r) } else { None }).collect()
}

fn ended(msgs: &[ServerMsg]) -> Vec<(u32, InviteEnd)> {
    msgs.iter()
        .filter_map(|m| if let ServerMsg::InviteEnded { invite, why } = m { Some((*invite, *why)) } else { None })
        .collect()
}

fn invited(msgs: &[ServerMsg]) -> Option<InviteInfo> {
    msgs.iter().find_map(|m| if let ServerMsg::Invited(i) = m { Some(i.clone()) } else { None })
}

fn sent(msgs: &[ServerMsg]) -> Option<u32> {
    msgs.iter().find_map(|m| if let ServerMsg::InviteSent { invite, .. } = m { Some(*invite) } else { None })
}

/// A server without the lobby (the default, and a game's own server) does not offer it and says so without closing
/// the connection; a request that does not take the bit is refused the same way.
#[test]
fn no_hub_unless_the_operator_runs_one() {
    let mut t = T::new(ServerConfig { hub: false, ..cfg() });
    t.hub.connect(1, 0);
    t.ctl(1, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    assert!(matches!(t.take(1)[0], ServerMsg::Hello { features, .. } if features & features::HUB == 0));
    t.ctl(1, ClientMsg::EnterHub { profile: profile("Ann"), features: HUB });
    assert_eq!(t.take(1), vec![ServerMsg::HubRefused(RefuseReason::NoHub)]);
    assert!(!t.closed(1));
    let mut t = T::new(cfg());
    t.greet(1);
    t.ctl(1, ClientMsg::EnterHub { profile: profile("Ann"), features: features::GAME_ROOMS });
    assert_eq!(t.take(1), vec![ServerMsg::HubRefused(RefuseReason::NoHub)]);
    t.ctl(1, ClientMsg::Invite { player: 1 });
    assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::Off]);
    assert_eq!(t.hub.hub_members(), 0);
    // The game's own server (the default config) offers no lobby either.
    assert_eq!(ServerConfig::default().offered_features() & features::HUB, 0);
    assert_ne!(cfg().offered_features() & features::HUB, 0);
}

/// Entering: the number, then the whole presence list and the games; the others learn of the newcomer on the next
/// push round, not before; names are unique in the lobby; a bad name and a second entry.
#[test]
fn entering_the_lobby_lists_who_is_there() {
    let mut t = T::new(cfg());
    t.greet(1);
    t.ctl(1, ClientMsg::EnterHub { profile: profile("Ann"), features: HUB });
    let m = t.take(1);
    let ann = match m[0] {
        ServerMsg::HubEntered { player } => player,
        ref x => panic!("{x:?}"),
    };
    let p = presence(&m);
    assert_eq!(p.len(), 1);
    assert_eq!(p[0].count, 1);
    assert_eq!(p[0].players, vec![PresenceEntry { id: ann, profile: profile("Ann"), state: PresenceState::InHub }]);
    assert_eq!(lobbies(&m), vec![LobbyUpdate { count: 0, games: vec![], closed: vec![] }]);
    t.push();
    t.take(1);
    let bo = t.enter(2, "Bo");
    assert!(presence(&t.take(1)).is_empty(), "no push before the round");
    t.push();
    let m = t.take(1);
    assert_eq!(state_of(&m, bo), Some(PresenceState::InHub));
    assert_eq!(presence(&m)[0].count, 2);
    // A taken name (any case), a bad one; the connection stays.
    t.greet(3);
    t.ctl(3, ClientMsg::EnterHub { profile: profile("ANN"), features: HUB });
    assert_eq!(t.take(3), vec![ServerMsg::HubRefused(RefuseReason::NameTaken)]);
    t.ctl(3, ClientMsg::EnterHub { profile: profile(" Cy"), features: HUB });
    assert_eq!(t.take(3), vec![ServerMsg::HubRefused(RefuseReason::BadName)]);
    assert!(!t.closed(3));
    // A second entry changes the look and keeps the number.
    t.log.clear();
    t.ctl(2, ClientMsg::EnterHub { profile: Profile { car: 9, ..profile("Bo") }, features: HUB });
    assert_eq!(t.take(2), vec![ServerMsg::HubEntered { player: bo }]);
    t.push();
    let m = t.take(1);
    assert_eq!(presence(&m)[0].players[0].profile.car, 9);
    // Leave in the lobby leaves it: the others see it go.
    t.ctl(2, ClientMsg::Leave);
    t.push();
    let m = t.take(1);
    assert_eq!(presence(&m)[0].left, vec![bo]);
    assert_eq!(presence(&m)[0].count, 1);
    assert_eq!(t.hub.hub_members(), 1);
    t.all_valid();
}

/// The states: in the lobby, in a game (with its number), racing in its race, in the shared world (with the
/// instance); back in the lobby after Leave, with the whole lists again. A member plays under its presence number.
#[test]
fn presence_follows_what_each_member_does() {
    let mut t = T::new(cfg());
    let ann = t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.push();
    t.take(1);
    t.take(2);
    let (game, _) = t.create(2, Access::Open);
    assert_eq!(t.hub.world_of(bo), None);
    t.push();
    assert_eq!(state_of(&t.take(1), bo), Some(PresenceState::InGame { game: Some(game) }));
    // Bo's player number in the game is its presence number.
    t.ctl(2, ClientMsg::PickRace(RaceSetup { mode: RaceMode::Circuit, track: 4021, laps: 3, options: 0 }));
    let m = t.take(2);
    assert!(
        m.iter().any(|m| matches!(m, ServerMsg::Race(RaceEvent::Load { racers, .. }) if racers == &vec![bo])),
        "{m:?}"
    );
    t.push();
    assert_eq!(state_of(&t.take(1), bo), Some(PresenceState::Racing { game: Some(game) }));
    t.ctl(1, ClientMsg::JoinWorld { profile: profile("p1"), resume: None, instance: None, features: HUB });
    let m = t.take(1);
    assert!(m.contains(&ServerMsg::Joined {
        player: ann,
        token: match m[0] {
            ServerMsg::Joined { token, .. } => token,
            _ => panic!("{m:?}"),
        }
    }));
    assert_eq!(t.hub.world_of(ann), Some(1));
    t.push();
    // A member that is not in the lobby screen gets no pushes; one that is does.
    assert!(presence(&t.take(1)).is_empty());
    t.greet(3);
    t.ctl(3, ClientMsg::EnterHub { profile: profile("p3"), features: HUB });
    let m = t.take(3);
    assert_eq!(state_of(&m, ann), Some(PresenceState::FreeRoam { instance: 1 }));
    assert_eq!(state_of(&m, bo), Some(PresenceState::Racing { game: Some(game) }));
    // Back in the lobby: the whole lists at once.
    t.ctl(1, ClientMsg::Leave);
    let m = t.take(1);
    assert_eq!(presence(&m)[0].count, 3);
    assert_eq!(state_of(&m, ann), Some(PresenceState::InHub));
    assert_eq!(lobbies(&m)[0].games.len(), 1);
    t.all_valid();
}

/// A member waits in the lobby as long as it likes: the join timeout of a greeted connection does not end it
/// (a greeted connection that did not enter still times out).
#[test]
fn lobby_members_are_not_timed_out() {
    let mut t = T::new(cfg());
    t.enter(1, "Ann");
    t.greet(2);
    for _ in 0..120 {
        t.advance(S);
    }
    assert!(!t.closed(1), "a lobby member was timed out");
    assert!(t.closed(2), "a plain greeted connection still times out");
    assert_eq!(t.hub.hub_members(), 1);
}

/// Only lobby members are listed: a player that joined a room another way (the LAN tab) is not shown, and its
/// room is not a listed game.
#[test]
fn players_outside_the_lobby_are_not_listed() {
    let mut t = T::new(cfg());
    t.enter(1, "Ann");
    t.push();
    t.take(1);
    t.greet(2);
    t.ctl(2, ClientMsg::Join { room: "lan".into(), profile: profile("Bo"), resume: None, features: 0 });
    t.greet(3);
    t.ctl(3, ClientMsg::JoinWorld { profile: profile("Cy"), resume: None, instance: None, features: features::WORLD });
    t.push();
    let m = t.take(1);
    assert!(presence(&m).is_empty(), "nobody new in the lobby: {m:?}");
    assert!(lobbies(&m).is_empty(), "a plain room is not a lobby game");
    assert_eq!(t.hub.hub_members(), 1);
}

/// The lobby games are pushed: a new game, its changes (racers, phase), and its end.
#[test]
fn lobby_games_are_pushed_to_the_lobby() {
    let mut t = T::new(cfg());
    t.enter(1, "Ann");
    t.enter(2, "p2");
    t.push();
    t.take(1);
    let (open, _) = t.create(2, Access::Open);
    t.greet(3);
    t.ctl(
        3,
        ClientMsg::CreateGame { profile: profile("p3"), setup: setup(Access::Code), features: features::GAME_ROOMS },
    );
    t.push();
    let l = lobbies(&t.take(1));
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].count, 2);
    assert_eq!(l[0].games.len(), 2);
    assert_eq!(l[0].games[0].game, open);
    assert_eq!(l[0].games[0].racers, 1);
    assert_eq!(l[0].games[1].setup.access, Access::Code, "a code game shows its lock");
    // A second racer: one changed entry.
    t.enter(4, "p4");
    t.ctl(4, ClientMsg::JoinGame { target: GameTarget::Listed { game: open }, profile: profile("p4"), features: HUB });
    t.push();
    let l = lobbies(&t.take(1));
    assert_eq!(l.len(), 1);
    assert_eq!(l[0].games.len(), 1);
    assert_eq!((l[0].games[0].game, l[0].games[0].racers), (open, 2));
    // Nothing changed: no round.
    t.push();
    assert!(lobbies(&t.take(1)).is_empty());
    // The game closes when its last player leaves.
    t.ctl(2, ClientMsg::Leave);
    t.ctl(4, ClientMsg::Leave);
    t.push();
    let l = lobbies(&t.take(1));
    assert_eq!(l[0].closed, vec![open]);
    assert_eq!(l[0].count, 1);
    t.all_valid();
}

/// An invite into a code game: the inviter learns its number, the invited one gets the game as the list shows it
/// and joins without the code; the inviter is told it was accepted.
#[test]
fn an_accepted_invite_joins_a_code_game() {
    let mut t = T::new(cfg());
    let ann = t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    let (game, _) = t.create(1, Access::Code);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).expect("sent");
    let i = invited(&t.take(2)).expect("invited");
    assert_eq!((i.invite, i.from, i.game.game, i.game.setup.access), (n, ann, game, Access::Code));
    assert_eq!(t.hub.open_invites(), 1);
    t.ctl(2, ClientMsg::AnswerInvite { invite: n, accept: true });
    let m = t.take(2);
    assert!(matches!(m[0], ServerMsg::Joined { player, .. } if player == bo), "{m:?}");
    assert_eq!(ended(&t.take(1)), vec![(n, InviteEnd::Accepted)]);
    assert_eq!(t.hub.open_invites(), 0);
    // The same answer again: no such invite any more.
    t.ctl(2, ClientMsg::AnswerInvite { invite: n, accept: true });
    assert_eq!(refusals(&t.take(2)), vec![InviteRefusal::NoSuchInvite]);
    t.all_valid();
}

/// A decline tells the inviter and starts a cooldown for that pair; after it, the invite may go out again.
#[test]
fn a_decline_holds_off_the_same_inviter() {
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    let cy = t.enter(3, "p3");
    t.create(1, Access::Open);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    // Declining works from anywhere; another member cannot answer Bo's invite.
    t.ctl(3, ClientMsg::AnswerInvite { invite: n, accept: false });
    assert_eq!(refusals(&t.take(3)), vec![InviteRefusal::NoSuchInvite]);
    t.ctl(2, ClientMsg::AnswerInvite { invite: n, accept: false });
    assert_eq!(ended(&t.take(1)), vec![(n, InviteEnd::Declined)]);
    t.ctl(1, ClientMsg::Invite { player: bo });
    assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::Cooldown]);
    // Somebody else may still be invited.
    t.ctl(1, ClientMsg::Invite { player: cy });
    assert!(sent(&t.take(1)).is_some());
    t.advance(HubLimits::default().decline_cooldown_us + S);
    t.take(1);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let m = t.take(1);
    assert!(sent(&m).is_some(), "after the cooldown: {m:?}");
}

/// An unknown player id, oneself, an inviter in no game, a player in the game already, a second invite to the same
/// player, an answer to an invite that does not exist, and accepting outside the lobby.
#[test]
fn bad_invites_are_refused() {
    let mut t = T::new(cfg());
    let ann = t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.ctl(1, ClientMsg::Invite { player: bo });
    assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::NotInGame]);
    let (game, _) = t.create(1, Access::Open);
    for unknown in [0, 99_999, u32::MAX] {
        t.ctl(1, ClientMsg::Invite { player: unknown });
        assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::NoSuchPlayer], "{unknown}");
    }
    t.ctl(1, ClientMsg::Invite { player: ann });
    assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::Yourself]);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    t.ctl(1, ClientMsg::Invite { player: bo });
    assert_eq!(refusals(&t.take(1)), vec![InviteRefusal::AlreadyInvited]);
    for unknown in [0, n + 1, u32::MAX] {
        t.ctl(2, ClientMsg::AnswerInvite { invite: unknown, accept: true });
        assert_eq!(refusals(&t.take(2)), vec![InviteRefusal::NoSuchInvite]);
    }
    // In the shared world Bo may not accept (leave it first); the invite stays open.
    t.ctl(2, ClientMsg::JoinWorld { profile: profile("p2"), resume: None, instance: None, features: HUB });
    t.take(2);
    t.ctl(2, ClientMsg::AnswerInvite { invite: n, accept: true });
    assert_eq!(refusals(&t.take(2)), vec![InviteRefusal::NotInHub]);
    t.ctl(2, ClientMsg::Leave);
    t.ctl(2, ClientMsg::AnswerInvite { invite: n, accept: true });
    t.take(2);
    // Bo is in the game: a new invite to it is pointless.
    t.enter(3, "p3");
    t.ctl(3, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("p3"), features: HUB });
    t.take(3);
    t.ctl(3, ClientMsg::Invite { player: bo });
    assert_eq!(refusals(&t.take(3)), vec![InviteRefusal::AlreadyThere]);
    assert!(!t.closed(1) && !t.closed(2) && !t.closed(3));
    t.all_valid();
}

/// An invite flood: the inviter's allowance (a burst, then a few a minute), its open invites, the invited player's
/// open invites; and a raw flood of messages is cut off by the connection's general limit.
#[test]
fn an_invite_flood_is_held_to_the_limits() {
    let lim = HubLimits::default();
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    t.create(1, Access::Open);
    let targets: Vec<u32> = (10..40).map(|c| t.enter(c, &format!("p{c}"))).collect();
    let mut ok = 0;
    let mut too_fast = 0;
    for &p in &targets {
        t.ctl(1, ClientMsg::Invite { player: p });
        let m = t.take(1);
        if sent(&m).is_some() {
            ok += 1;
        } else {
            assert_eq!(refusals(&m), vec![InviteRefusal::TooFast]);
            too_fast += 1;
        }
    }
    assert_eq!(ok, lim.invite_burst as usize, "only the burst goes out at once");
    assert_eq!(too_fast, targets.len() - ok);
    // A minute later the allowance has refilled; past the open-invite cap the inviter is told so.
    let mut total = ok;
    for (k, &p) in targets.iter().enumerate().skip(ok) {
        t.now += 60 * S / u64::from(lim.invites_per_minute);
        t.ctl(1, ClientMsg::Invite { player: p });
        let m = t.take(1);
        if total < lim.max_sent {
            assert!(sent(&m).is_some(), "invite {k}: {m:?}");
            total += 1;
        } else {
            assert_eq!(refusals(&m), vec![InviteRefusal::TooMany], "invite {k}");
        }
    }
    assert_eq!(t.hub.open_invites(), lim.max_sent);
    // Many inviters on one player: its open invites are capped too.
    let mut t = T::new(cfg());
    let victim = t.enter(1, "victim");
    let mut got = 0;
    for c in 100..100 + lim.max_received as u64 + 3 {
        t.enter(c, &format!("p{c}"));
        t.create(c, Access::Open);
        t.ctl(c, ClientMsg::Invite { player: victim });
        let m = t.take(c);
        if sent(&m).is_some() {
            got += 1;
        } else {
            assert_eq!(refusals(&m), vec![InviteRefusal::TooMany]);
        }
    }
    assert_eq!(got, lim.max_received);
    assert_eq!(t.take(1).iter().filter(|m| matches!(m, ServerMsg::Invited(_))).count(), lim.max_received);
    // At the default general limit a raw flood ends with the connection.
    let mut t = T::new(ServerConfig { control_per_sec: ServerConfig::default().control_per_sec, ..cfg() });
    let target = t.enter(2, "p2");
    t.enter(1, "p1");
    for _ in 0..200 {
        t.ctl(1, ClientMsg::Invite { player: target });
    }
    assert!(t.all.iter().any(|o| *o == Out::Control(1, ServerMsg::Kicked(KickReason::RateLimit))));
    assert!(t.closed(1));
    t.all_valid();
}

/// An invite ends when nobody answers in time, when the inviter leaves its game, when the invited player leaves the
/// server, and when the game closes; each side that is still there is told.
#[test]
fn invites_end_with_time_and_with_either_side() {
    let lim = HubLimits::default();
    // Time.
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.create(1, Access::Open);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    t.take(2);
    t.advance(lim.invite_ttl_us - 10 * MS);
    let m = t.take(1);
    assert!(ended(&m).is_empty(), "{m:?}");
    t.advance(20 * MS);
    assert_eq!(ended(&t.take(1)), vec![(n, InviteEnd::Expired)]);
    assert_eq!(ended(&t.take(2)), vec![(n, InviteEnd::Expired)]);
    // The inviter leaves its game (the game stays with another player).
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.enter(3, "p3");
    let (game, _) = t.create(1, Access::Open);
    t.ctl(3, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("p3"), features: HUB });
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    t.take(2);
    t.ctl(1, ClientMsg::Leave);
    t.advance(MS);
    assert_eq!(ended(&t.take(2)), vec![(n, InviteEnd::Left)]);
    // The invited player's connection goes.
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.create(1, Access::Open);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    t.hub.disconnect(2, t.now);
    t.advance(MS);
    assert_eq!(ended(&t.take(1)), vec![(n, InviteEnd::Left)]);
    assert_eq!(t.hub.open_invites(), 0);
    // The game closes (its only player drops).
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let bo = t.enter(2, "p2");
    t.create(1, Access::Open);
    t.ctl(1, ClientMsg::Invite { player: bo });
    let n = sent(&t.take(1)).unwrap();
    t.take(2);
    t.hub.disconnect(1, t.now);
    t.advance(MS);
    assert_eq!(ended(&t.take(2)), vec![(n, InviteEnd::GameClosed)]);
    t.all_valid();
}

/// A join from the lobby that is refused keeps the connection, in the lobby: a full game by its number, an
/// accepted invite into a full game (the inviter is told it did not join). The same join from a connection outside
/// the lobby is refused and closed as before.
#[test]
fn refused_joins_from_the_lobby_keep_the_connection() {
    let mut t = T::new(cfg());
    t.enter(1, "p1");
    let (game, _) = t.create(1, Access::Open);
    t.ctl(1, ClientMsg::StageSetup(LobbySetup { max_players: 2, ..setup(Access::Open) }));
    t.enter(2, "p2");
    t.ctl(2, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("p2"), features: HUB });
    let cy = t.enter(3, "p3");
    t.ctl(1, ClientMsg::Invite { player: cy });
    let n = sent(&t.take(1)).unwrap();
    assert!(invited(&t.take(3)).is_some());
    t.ctl(3, ClientMsg::JoinGame { target: GameTarget::Listed { game }, profile: profile("p3"), features: HUB });
    assert_eq!(t.take(3), vec![ServerMsg::HubRefused(RefuseReason::RoomFull)]);
    assert!(!t.closed(3));
    t.ctl(3, ClientMsg::AnswerInvite { invite: n, accept: true });
    assert!(t.take(3).contains(&ServerMsg::HubRefused(RefuseReason::RoomFull)));
    assert_eq!(ended(&t.take(1)), vec![(n, InviteEnd::NotJoined)]);
    assert!(!t.closed(3));
    // Still in the lobby: it gets the next round.
    t.push();
    assert!(!presence(&t.take(3)).is_empty());
    // Outside the lobby the old rule holds.
    t.greet(4);
    t.ctl(
        4,
        ClientMsg::JoinGame {
            target: GameTarget::Listed { game },
            profile: profile("p4"),
            features: features::GAME_ROOMS,
        },
    );
    assert_eq!(t.take(4), vec![ServerMsg::Refused(RefuseReason::RoomFull)]);
    assert!(t.closed(4));
    t.all_valid();
}

/// Lobby members waiting in the lobby count against the server's player cap, for the lobby and for joins.
#[test]
fn lobby_members_count_against_the_player_cap() {
    let mut t = T::new(ServerConfig { max_players: 2, ..cfg() });
    t.enter(1, "p1");
    t.enter(2, "p2");
    t.greet(3);
    t.ctl(3, ClientMsg::EnterHub { profile: profile("p3"), features: HUB });
    assert_eq!(t.take(3), vec![ServerMsg::HubRefused(RefuseReason::ServerFull)]);
    t.ctl(3, ClientMsg::Join { room: "lan".into(), profile: profile("p3"), resume: None, features: 0 });
    assert_eq!(t.take(3), vec![ServerMsg::Refused(RefuseReason::ServerFull)]);
    // A member moving into a game does not count twice.
    t.create(1, Access::Open);
    assert_eq!(t.hub.player_count(), 1);
    t.ctl(2, ClientMsg::JoinWorld { profile: profile("p2"), resume: None, instance: None, features: HUB });
    assert_eq!(t.hub.player_count(), 2);
}

/// Oversized lists go out in batches: 70 members and 40 games make three presence and two lobby updates, each
/// within its batch and a control message, and the counts say the whole.
#[test]
fn big_lists_go_out_in_batches() {
    let mut t = T::new(cfg());
    for c in 1..=40 {
        t.greet(c);
        t.ctl(
            c,
            ClientMsg::CreateGame {
                profile: profile(&format!("g{c}")),
                setup: setup(Access::Open),
                features: features::GAME_ROOMS,
            },
        );
    }
    for c in 100..170 {
        t.enter(c, &format!("p{c}"));
    }
    t.push();
    t.log.clear();
    t.greet(500);
    t.ctl(500, ClientMsg::EnterHub { profile: profile("last"), features: HUB });
    let m = t.take(500);
    let p = presence(&m);
    assert_eq!(p.len(), 3);
    assert!(p.iter().all(|u| u.count == 71 && u.players.len() <= HUB_BATCH));
    assert_eq!(p.iter().map(|u| u.players.len()).sum::<usize>(), 71);
    let l = lobbies(&m);
    assert_eq!(l.len(), 2);
    assert!(l.iter().all(|u| u.count == 40 && u.games.len() <= MAX_LISTED_GAMES));
    assert_eq!(l.iter().map(|u| u.games.len()).sum::<usize>(), 40);
    // 70 leave at once: the round names them in batches too.
    for c in 100..170 {
        t.ctl(c, ClientMsg::Leave);
    }
    t.push();
    let p = presence(&t.take(500));
    assert_eq!(p.iter().map(|u| u.left.len()).sum::<usize>(), 70);
    assert!(p.iter().all(|u| u.left.len() <= HUB_BATCH && u.count == 1));
    t.all_valid();
}

/// Many changes within a round make one round: a member flipping between the lobby and the world many times a
/// second costs each other member at most one presence update a second.
#[test]
fn changes_go_out_at_most_once_a_round() {
    let mut t = T::new(cfg());
    t.enter(1, "watcher");
    t.enter(2, "flipper");
    t.push();
    t.take(1);
    for _ in 0..50 {
        t.ctl(2, ClientMsg::JoinWorld { profile: profile("flipper"), resume: None, instance: None, features: HUB });
        t.advance(10 * MS);
        t.ctl(2, ClientMsg::Leave);
        t.advance(10 * MS);
    }
    // 50 flips took about 1 s plus 100 ms of messages: one or two rounds.
    let rounds = presence(&t.take(1)).len();
    assert!((1..=2).contains(&rounds), "{rounds} rounds");
}
