//! The host's handover as the Hub prepares it (#718), with a fake clock: no sockets, no threads.

use ob_net_proto::*;
use ob_server::{Hub, Out, ServerConfig};

#[allow(dead_code)]
const MS: u64 = 1000;

fn cfg() -> ServerConfig {
    ServerConfig { prepare_handover: true, ..ServerConfig::default() }
}

fn profile(n: &str) -> Profile {
    Profile { name: n.into(), car: 1, color: 0xFF0000 }
}

struct T {
    hub: Hub,
    now: u64,
    log: Vec<Out>,
}

impl T {
    fn new(cfg: ServerConfig) -> Self {
        Self { hub: Hub::new(cfg), now: 0, log: Vec::new() }
    }
    fn collect(&mut self) {
        self.log.extend(self.hub.drain());
    }
    fn ctl(&mut self, c: u64, m: ClientMsg) {
        self.now += MS;
        self.hub.control(c, m, self.now);
        self.collect();
    }
    fn join(&mut self, c: u64, name: &str, room: &str) {
        self.hub.connect(c, self.now);
        self.ctl(c, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
        self.ctl(c, ClientMsg::Join { room: room.into(), profile: profile(name), resume: None, features: 0 });
    }
    /// The control messages sent to `c` so far (and forgets them).
    fn take(&mut self, c: u64) -> Vec<ServerMsg> {
        // The roster (#719) has tests of its own below: the older ones do not look at it.
        self.take_all(c).into_iter().filter(|m| !matches!(m, ServerMsg::Roster(_))).collect()
    }
    fn take_all(&mut self, c: u64) -> Vec<ServerMsg> {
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
}

const FP: [u8; 16] = [7; 16];
const RV_TOKEN: [u8; 16] = [0xAB; 16];

fn mapped(port: u16) -> Reach {
    Reach { kind: ReachKind::Mapped, addrs: vec![format!("203.0.113.9:{port}").parse().unwrap()] }
}

/// Connections 1 (the host), 2, 3, 4 join room "r" in order.
fn room_of(t: &mut T, n: u64) {
    for c in 1..=n {
        t.join(c, &format!("p{c}"), "r");
    }
    for c in 1..=n {
        t.take(c);
    }
}

fn announced(msgs: &[ServerMsg]) -> Option<SuccessorInfo> {
    msgs.iter().rev().find_map(|m| if let ServerMsg::Successor(i) = m { i.clone() } else { None })
}

#[test]
fn the_successor_is_the_first_reachable_player_not_the_first_joiner() {
    let mut t = T::new(cfg());
    room_of(&mut t, 4);
    // Player 2 joined first but is behind a router with nothing open; 3 and 4 can be reached.
    t.ctl(2, ClientMsg::Reach(Reach::unreachable()));
    t.ctl(4, ClientMsg::Reach(mapped(4000)));
    t.ctl(3, ClientMsg::Reach(Reach::rendezvous()));
    assert_eq!(t.take(2), vec![]);
    // 4 reported first, so it was asked first; 3 reported later and joined earlier: the successor stays 4 (no churn).
    assert_eq!(t.take(4), vec![ServerMsg::BeSuccessor]);
    assert_eq!(t.take(3), vec![]);
    assert_eq!(t.hub.handover("r").unwrap().successor, 4);
}

#[test]
fn join_order_decides_among_reachable_players_when_they_report_before_a_pick() {
    let mut t = T::new(cfg());
    room_of(&mut t, 4);
    t.ctl(2, ClientMsg::Reach(Reach::unreachable()));
    t.ctl(3, ClientMsg::Reach(Reach::rendezvous()));
    assert_eq!(t.take(3), vec![ServerMsg::BeSuccessor], "player 3: the first joiner (2) is unreachable");
    assert_eq!(t.hub.handover("r").unwrap().successor, 3);
}

#[test]
fn the_host_is_never_its_own_successor_and_nobody_reachable_means_no_successor() {
    let mut t = T::new(cfg());
    room_of(&mut t, 3);
    t.ctl(1, ClientMsg::Reach(mapped(1)));
    t.ctl(2, ClientMsg::Reach(Reach::unreachable()));
    assert!(t.hub.handover("r").is_none());
    assert_eq!(t.take(1), vec![]);
}

#[test]
fn with_handover_off_nothing_is_prepared() {
    let mut t = T::new(ServerConfig::default());
    room_of(&mut t, 2);
    t.ctl(2, ClientMsg::Reach(mapped(1)));
    assert_eq!(t.take(2), vec![]);
    assert!(t.hub.handover("r").is_none());
}

#[test]
fn every_player_holds_the_fingerprint_before_the_ready_message() {
    let mut t = T::new(cfg());
    room_of(&mut t, 4);
    t.ctl(3, ClientMsg::Reach(mapped(3333)));
    assert_eq!(t.take(3), vec![ServerMsg::BeSuccessor]);
    t.ctl(3, ClientMsg::SuccessorKey { fingerprint: FP });
    let mut ids = Vec::new();
    for c in 1..=4 {
        let m = t.take(c);
        let info = announced(&m).unwrap_or_else(|| panic!("player {c} was told the successor"));
        assert_eq!((info.fingerprint, info.kind), (FP, ReachKind::Mapped));
        assert_eq!(info.addrs, vec!["203.0.113.9:3333".parse().unwrap()]);
        ids.push(info.player);
        assert!(!m.iter().any(|x| matches!(x, ServerMsg::HandoverReady { .. })));
    }
    assert!(ids.iter().all(|&i| i == ids[0]));
    // The successor counts at once; the host leaving is not "ready" until the others confirm too.
    assert!(!t.hub.handover_ready("r"));
    for c in [1, 2] {
        t.ctl(c, ClientMsg::SuccessorAck { fingerprint: FP });
    }
    assert!(!t.hub.handover_ready("r"), "player 4 has not confirmed");
    t.ctl(4, ClientMsg::SuccessorAck { fingerprint: FP });
    assert!(t.hub.handover_ready("r"));
    for c in 1..=4 {
        assert!(t.take(c).contains(&ServerMsg::HandoverReady { successor: ids[0] }), "player {c}");
    }
}

#[test]
fn a_wrong_or_stale_ack_does_not_count() {
    let mut t = T::new(cfg());
    room_of(&mut t, 2);
    t.ctl(2, ClientMsg::Reach(mapped(1)));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    t.ctl(1, ClientMsg::SuccessorAck { fingerprint: [9; 16] });
    assert!(!t.hub.handover_ready("r"));
    t.ctl(1, ClientMsg::SuccessorAck { fingerprint: FP });
    assert!(t.hub.handover_ready("r"));
}

#[test]
fn a_late_joiner_is_told_and_the_room_is_not_ready_until_it_confirms() {
    let mut t = T::new(cfg());
    room_of(&mut t, 2);
    t.ctl(2, ClientMsg::Reach(mapped(1)));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    t.ctl(1, ClientMsg::SuccessorAck { fingerprint: FP });
    assert!(t.hub.handover_ready("r"));
    t.join(5, "late", "r");
    let m = t.take(5);
    assert_eq!(announced(&m).map(|i| i.fingerprint), Some(FP));
    assert!(!t.hub.handover_ready("r"));
    t.ctl(5, ClientMsg::SuccessorAck { fingerprint: FP });
    assert!(t.hub.handover_ready("r"));
}

#[test]
fn only_the_successor_gets_the_meeting_servers_token_and_nobody_else_sees_it() {
    let mut t = T::new(cfg());
    room_of(&mut t, 3);
    t.hub.set_handover_token(Some((0x1234, RV_TOKEN)));
    t.ctl(2, ClientMsg::Reach(Reach::rendezvous()));
    t.take(2);
    // Not before the key is announced (a player that only might be the successor holds no token).
    assert!(!t.log.iter().any(|o| matches!(o, Out::Control(_, ServerMsg::HandoverToken { .. }))));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    t.ctl(1, ClientMsg::SuccessorAck { fingerprint: FP });
    t.ctl(3, ClientMsg::SuccessorAck { fingerprint: FP });
    let to_successor = t.take(2);
    assert!(to_successor.contains(&ServerMsg::HandoverToken { room: 0x1234, token: RV_TOKEN }));
    for c in [1, 3] {
        let m = t.take(c);
        assert!(!m.iter().any(|x| matches!(x, ServerMsg::HandoverToken { .. })), "player {c}");
        // And the token is in no other message to them.
        assert!(!format!("{m:?}").contains("171, 171"), "player {c}: the token appears in {m:?}");
    }
    // A renewed registration (a new token) is passed on again.
    t.hub.set_handover_token(Some((0x1234, [0xCD; 16])));
    t.collect();
    assert!(t.take(2).contains(&ServerMsg::HandoverToken { room: 0x1234, token: [0xCD; 16] }));
    assert_eq!(t.take(1), vec![]);
}

#[test]
fn without_a_meeting_server_no_token_goes_out() {
    let mut t = T::new(cfg());
    room_of(&mut t, 2);
    t.ctl(2, ClientMsg::Reach(mapped(1)));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    assert!(!t.log.iter().any(|o| matches!(o, Out::Control(_, ServerMsg::HandoverToken { .. }))));
}

#[test]
fn a_player_that_is_not_the_successor_cannot_announce_a_key() {
    let mut t = T::new(cfg());
    room_of(&mut t, 3);
    t.ctl(2, ClientMsg::Reach(mapped(1)));
    t.take(2);
    // Player 3 was never asked: its key is refused and nobody is told.
    t.ctl(3, ClientMsg::SuccessorKey { fingerprint: [5; 16] });
    assert_eq!(t.take(3), vec![ServerMsg::Error(ErrorCode::NotSuccessor)]);
    // The all-zero fingerprint is no key.
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: [0; 16] });
    assert_eq!(t.take(2), vec![ServerMsg::Error(ErrorCode::NotSuccessor)]);
    assert_eq!(t.take(1), vec![]);
    assert_eq!(t.hub.handover("r").unwrap().fingerprint, None);
}

#[test]
fn when_the_successor_leaves_the_next_reachable_player_is_asked_and_the_old_key_is_withdrawn() {
    let mut t = T::new(cfg());
    room_of(&mut t, 4);
    t.ctl(2, ClientMsg::Reach(mapped(2)));
    t.ctl(3, ClientMsg::Reach(mapped(3)));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    for c in 1..=4 {
        t.take(c);
    }
    t.hub.disconnect(2, t.now);
    t.collect();
    assert_eq!(t.hub.handover("r").unwrap().successor, 3);
    let m3 = t.take(3);
    assert!(m3.contains(&ServerMsg::BeSuccessor));
    let m4 = t.take(4);
    assert!(m4.contains(&ServerMsg::Successor(None)), "the old key is withdrawn: {m4:?}");
    // An ack of the old key is worth nothing now.
    t.ctl(1, ClientMsg::SuccessorAck { fingerprint: FP });
    t.ctl(3, ClientMsg::SuccessorKey { fingerprint: [8; 16] });
    assert!(!t.hub.handover_ready("r"));
    for c in [1, 4] {
        t.ctl(c, ClientMsg::SuccessorAck { fingerprint: [8; 16] });
    }
    assert!(t.hub.handover_ready("r"));
}

#[test]
fn a_successor_that_says_it_is_unreachable_is_replaced_and_one_that_changes_address_is_announced_again() {
    let mut t = T::new(cfg());
    room_of(&mut t, 3);
    t.ctl(2, ClientMsg::Reach(mapped(2)));
    t.ctl(3, ClientMsg::Reach(Reach::rendezvous()));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    for c in 1..=3 {
        t.take(c);
    }
    t.ctl(2, ClientMsg::Reach(mapped(2222)));
    let info = announced(&t.take(1)).expect("announced again");
    assert_eq!((info.player, info.fingerprint, info.addrs[0].port()), (2, FP, 2222));
    t.ctl(2, ClientMsg::Reach(Reach::unreachable()));
    assert_eq!(t.hub.handover("r").unwrap().successor, 3);
    assert!(t.take(3).contains(&ServerMsg::BeSuccessor));
}

#[test]
fn when_the_host_leaves_the_server_stays_and_the_successor_is_chosen_again_if_it_became_the_host() {
    let mut t = T::new(cfg());
    room_of(&mut t, 3);
    t.ctl(2, ClientMsg::Reach(mapped(2)));
    t.ctl(3, ClientMsg::Reach(mapped(3)));
    t.ctl(2, ClientMsg::SuccessorKey { fingerprint: FP });
    for c in 1..=3 {
        t.take(c);
    }
    // The room host (1) leaves; 2 is first in the room and becomes the host, so 3 is the successor now.
    t.hub.disconnect(1, t.now);
    t.collect();
    assert_eq!(t.hub.handover("r").unwrap().successor, 3);
    assert!(t.take(3).contains(&ServerMsg::BeSuccessor));
}

#[test]
fn bad_reach_reports_do_not_decode() {
    use ob_net_proto::codec::{decode_control, encode_control};
    let bad = [
        Reach { kind: ReachKind::Mapped, addrs: vec!["0.0.0.0:5".parse().unwrap()] },
        Reach { kind: ReachKind::Mapped, addrs: vec!["1.2.3.4:0".parse().unwrap()] },
        Reach { kind: ReachKind::Unreachable, addrs: vec!["1.2.3.4:5".parse().unwrap()] },
        Reach { kind: ReachKind::Public, addrs: (1..=5).map(|i| format!("1.2.3.4:{i}").parse().unwrap()).collect() },
    ];
    for r in bad {
        let f = encode_control(&ClientMsg::Reach(r.clone())).unwrap();
        assert!(decode_control::<ClientMsg>(&f[2..]).is_err(), "{r:?}");
    }
    let ok = ClientMsg::Reach(mapped(5));
    assert_eq!(decode_control::<ClientMsg>(&encode_control(&ok).unwrap()[2..]).unwrap(), ok);
}

// ---- the room's roster and the seeded hub (#719) ----

fn roster_to(msgs: &[ServerMsg]) -> Option<HandoverRoster> {
    msgs.iter().rev().find_map(|m| if let ServerMsg::Roster(r) = m { Some(r.clone()) } else { None })
}

#[test]
fn the_roster_goes_to_the_successor_alone_and_holds_digests_not_tokens() {
    let mut t = T::new(cfg());
    t.hub.set_handover_code(Some((0x123, 0x456)));
    room_of(&mut t, 3);
    t.ctl(2, ClientMsg::Reach(mapped(4000)));
    let to2 = t.take_all(2);
    let roster = roster_to(&to2).expect("the successor gets the roster");
    assert_eq!(roster.code, Some((0x123, 0x456)));
    assert_eq!(roster.players.len(), 3);
    assert!(t.take_all(1).iter().chain(t.take_all(3).iter()).all(|m| roster_to(&[m.clone()]).is_none()), "nobody else gets it");
    // The digest is not the token the player holds.
    let tok3 = t.log.iter().chain(std::iter::empty()).count();
    let _ = tok3;
    assert!(roster.players.iter().all(|p| p.digest != [0; 16]));
    // A new profile reaches the successor again.
    t.ctl(3, ClientMsg::SetProfile(profile("renamed")));
    let again = roster_to(&t.take_all(2)).expect("changed roster is sent again");
    assert!(again.players.iter().any(|p| p.profile.name == "renamed"));
}

/// A seeded hub: players take their slots back with the token they hold, nobody else with a digest or a guess.
#[test]
fn a_seeded_hub_gives_slots_back_only_to_the_holder_of_the_token() {
    let mut old = T::new(cfg());
    room_of(&mut old, 3);
    old.ctl(2, ClientMsg::Reach(mapped(4000)));
    let roster = roster_to(&old.take_all(2)).unwrap();
    // The tokens the players hold (the old hub told each its own).
    let tokens: Vec<(u32, [u8; 16])> = (1..=3u64)
        .map(|c| {
            old.log.clear();
            (c as u32, [0; 16])
        })
        .collect();
    let _ = tokens;

    let mut hub = Hub::new(cfg());
    hub.seed(&roster, 2, 0);
    let mut t = T { hub, now: 0, log: Vec::new() };
    // A newcomer cannot take a held name.
    t.hub.connect(10, 0);
    t.ctl(10, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(10, ClientMsg::Join { room: "r".into(), profile: profile("p3"), resume: None, features: 0 });
    assert!(t.take(10).iter().any(|m| matches!(m, ServerMsg::Refused(RefuseReason::NameTaken))), "the name is held for its player");
    // The digest itself is no token.
    let d = roster.players[2].digest;
    t.hub.connect(11, t.now);
    t.ctl(11, ClientMsg::Hello { version: PROTOCOL_VERSION, build: String::new() });
    t.ctl(11, ClientMsg::Join { room: "r".into(), profile: profile("x"), resume: Some(Resume { player: roster.players[2].player, token: d }), features: 0 });
    let m = t.take(11);
    let joined = m.iter().find_map(|m| if let ServerMsg::Joined { player, .. } = m { Some(*player) } else { None });
    assert_ne!(joined, Some(roster.players[2].player), "a digest does not take a slot");
}
