//! The host's handover over real QUIC on loopback with a meeting server (#718): the successor is the first player
//! that can be reached, every player holds its key's fingerprint before the host could leave, and only the
//! successor holds the meeting server's token, so the meeting server refuses everybody else's takeover.

use ob_net::rendezvous::{self, Mode, Refusal, RegisterRequest, RvError};
use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest, RoomId, ServerIdentity};
use ob_net_proto::*;
use ob_server::{Rendezvous, RvConfig, RvStatus, Server, ServerConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn join(code: &ob_net::JoinCode, name: &str, reach: Option<Reach>) -> Client {
    let opts = ClientOptions {
        build: "test".into(),
        reach,
        connect_timeout: Duration::from_secs(10),
        ..ClientOptions::default()
    };
    let req = JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 1, color: 0 }, resume: None };
    Client::connect(code, req, opts).expect("client starts")
}

fn until(what: &str, mut ok: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(15);
    while !ok() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

struct Seen {
    c: Client,
    joined: bool,
    refused_msgs: usize,
    got_token_msgs: usize,
}

impl Seen {
    fn pump(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { .. }) => self.joined = true,
                ClientEvent::Msg(ServerMsg::HandoverToken { .. }) => self.got_token_msgs += 1,
                ClientEvent::Msg(ServerMsg::Error(_)) => self.refused_msgs += 1,
                _ => {}
            }
        }
    }
}

#[test]
fn the_handover_is_prepared_over_real_connections_and_only_the_successor_can_take_the_room_part_over() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let mut rv = Rendezvous::new(SocketAddr::new(LO, 0));
    rv.config = RvConfig {
        register_burst: 100,
        registers_per_minute: 6000,
        max_per_ip: 100,
        connect_burst: 1000,
        connects_per_minute: 60000,
        lookup_burst: 1000,
        lookups_per_minute: 60000,
        ..RvConfig::default()
    };
    let rv = rv.start().expect("meeting server");

    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.rendezvous = vec![rv.local_addr()];
    s.accept_long_codes = false;
    s.max_per_ip = 16;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    s.config = ServerConfig { prepare_handover: true, ..ServerConfig::default() };
    let h = s.start().expect("host");
    let (room, token) = {
        let end = Instant::now() + Duration::from_secs(10);
        loop {
            if let RvStatus::Registered { room, token, .. } = h.rendezvous_status() {
                break (room, token);
            }
            assert!(Instant::now() < end, "never registered");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let code = h.join_code(LO);

    // The host's own player, then one that cannot be reached (it joined first of the two), then one that can.
    let mut host_player =
        Seen { c: join(&code, "host", Some(Reach::unreachable())), joined: false, refused_msgs: 0, got_token_msgs: 0 };
    until("host joined", || {
        host_player.pump();
        host_player.joined
    });
    let mut stuck =
        Seen { c: join(&code, "stuck", Some(Reach::unreachable())), joined: false, refused_msgs: 0, got_token_msgs: 0 };
    until("stuck joined", || {
        stuck.pump();
        stuck.joined
    });
    let mapped = Reach { kind: ReachKind::Mapped, addrs: vec!["127.0.0.1:40000".parse().unwrap()] };
    let mut open = Seen { c: join(&code, "open", Some(mapped)), joined: false, refused_msgs: 0, got_token_msgs: 0 };

    // Everybody holds the successor's fingerprint, and the server says so.
    until("everybody holds the fingerprint and the server says ready", || {
        host_player.pump();
        stuck.pump();
        open.pump();
        [&host_player, &stuck, &open].iter().all(|p| p.c.handover_ready() && p.c.successor().is_some())
    });
    let made = open.c.successor_identity().expect("the successor made its key in advance");
    for p in [&host_player, &stuck, &open] {
        let info = p.c.successor().unwrap();
        assert_eq!(info.fingerprint, made.fingerprint(), "every player holds the successor's fingerprint");
        assert_eq!(info.kind, ReachKind::Mapped);
        assert_eq!(info.addrs, vec!["127.0.0.1:40000".parse::<SocketAddr>().unwrap()]);
    }
    // The unreachable first joiner was passed over.
    assert!(host_player.c.successor_identity().is_none() && stuck.c.successor_identity().is_none());

    // The token reached the successor alone.
    until("token", || {
        open.pump();
        open.c.handover_token().is_some()
    });
    host_player.pump();
    stuck.pump();
    assert_eq!(open.c.handover_token(), Some((room.bits(), token)));
    assert!(host_player.c.handover_token().is_none() && stuck.c.handover_token().is_none());
    assert_eq!((host_player.got_token_msgs, stuck.got_token_msgs), (0, 0));

    // The meeting server refuses a takeover without the token (a player that was not the successor, a stranger).
    let ep = |id: &ServerIdentity| {
        let _g = rt.enter();
        ob_net::listen(SocketAddr::new(LO, 0), id, None).unwrap()
    };
    let t = Duration::from_secs(5);
    let req = |token: [u8; 16], fp: [u8; 16]| RegisterRequest { mode: Mode::Takeover, room, fingerprint: fp, token };
    let stranger_id = ServerIdentity::generate().unwrap();
    let stranger = ep(&stranger_id);
    for wrong in [[0u8; 16], [0x5A; 16], token.map(|b| b ^ 1)] {
        let r = rt.block_on(rendezvous::register(&stranger, rv.local_addr(), req(wrong, stranger_id.fingerprint()), t));
        assert!(
            matches!(r, Err(RvError::Refused(Refusal::BadToken))),
            "takeover without the token: {:?}",
            r.map(|r| r.granted)
        );
    }
    let found = rendezvous::lookup_blocking(rv.local_addr(), room, t).unwrap().unwrap();
    assert_eq!(found.candidates, vec![h.local_addr()], "the host still holds the room part");
    assert_eq!(found.fingerprint, h.fingerprint());

    // The successor, with the token and the key announced to everybody, takes the room part over.
    let (room_bits, tok) = open.c.handover_token().unwrap();
    let successor_ep = ep(&made);
    let r = rt
        .block_on(rendezvous::register(
            &successor_ep,
            rv.local_addr(),
            RegisterRequest {
                mode: Mode::Takeover,
                room: RoomId::from_bits(room_bits),
                fingerprint: made.fingerprint(),
                token: tok,
            },
            t,
        ))
        .expect("the successor takes the room part over");
    assert_ne!(r.granted.token, token, "the token is renewed");
    let found = rendezvous::lookup_blocking(rv.local_addr(), room, t).unwrap().unwrap();
    assert_eq!(found.candidates, vec![successor_ep.local_addr().unwrap()]);
    assert_eq!(
        found.fingerprint,
        host_player.c.successor().unwrap().fingerprint,
        "the meeting server names the key everybody holds"
    );
    // The old token is worth nothing now.
    let r = rt.block_on(rendezvous::register(&stranger, rv.local_addr(), req(token, stranger_id.fingerprint()), t));
    assert!(matches!(r, Err(RvError::Refused(Refusal::BadToken))));

    drop((host_player, stuck, open));
    h.stop();
    rv.stop();
}

#[test]
fn a_server_without_handover_sends_no_successor_messages() {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    let h = s.start().unwrap();
    let code = h.join_code(LO);
    let mut a = Seen { c: join(&code, "a", None), joined: false, refused_msgs: 0, got_token_msgs: 0 };
    let mut b = Seen {
        c: join(&code, "b", Some(Reach { kind: ReachKind::Public, addrs: vec![] })),
        joined: false,
        refused_msgs: 0,
        got_token_msgs: 0,
    };
    until("joined", || {
        a.pump();
        b.pump();
        a.joined && b.joined
    });
    std::thread::sleep(Duration::from_millis(700));
    a.pump();
    b.pump();
    assert!(a.c.successor().is_none() && b.c.successor().is_none() && !a.c.handover_ready());
    assert!(b.c.successor_identity().is_none());
    drop((a, b));
    h.stop();
}
