//! Joining by room code through a meeting server on loopback (#714): the joiner's one socket looks the room up, the
//! host is told to punch towards it from its listening socket, and the connection takes the first path that works.
//! Routers that need the punch are in the router test network (scripts/checks/online_two_hosts.sh, `nat-cone-punch`,
//! `relay-symmetric`); here every path is open, so a join is direct and the relay carries nothing.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, Meet, PathKind, RoomId};
use ob_net_proto::{Profile, ServerMsg};
use ob_server::{RelayConfig, Rendezvous, RendezvousHandle, RvConfig, RvStatus, Server, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn rv_start() -> RendezvousHandle {
    let mut r = Rendezvous::new(SocketAddr::new(LO, 0));
    r.config = RvConfig { lookup_burst: 100, lookups_per_minute: 6000, ..RvConfig::default() };
    r.relay = Some(RelayConfig::default());
    r.start().expect("meeting server starts")
}

fn host(rv: SocketAddr) -> (ServerHandle, RoomId) {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.rendezvous = vec![rv];
    s.relay = Some(rv);
    s.accept_long_codes = false;
    let h = s.start().expect("host starts");
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let RvStatus::Registered { room, .. } = h.rendezvous_status() {
            return (h, room);
        }
        assert!(Instant::now() < end, "the host did not register");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[test]
fn a_room_code_through_the_meeting_server_joins_directly_and_the_relay_carries_nothing() {
    let rv = rv_start();
    let (h, _) = host(rv.local_addr());
    let code = h.room_code();
    let opts = ClientOptions {
        build: "test".into(),
        connect_timeout: Duration::from_secs(8),
        meet: Some(Meet { rendezvous: rv.local_addr(), code, relay: true }),
        ..ClientOptions::default()
    };
    let req =
        JoinRequest { room: "lobby".into(), profile: Profile { name: "J".into(), car: 1, color: 0 }, resume: None };
    let unused = JoinCode::with_secret("192.0.2.1:1".parse().unwrap(), code.secret);
    let c = Client::connect(&unused, req, opts).expect("client");
    let end = Instant::now() + Duration::from_secs(15);
    'wait: loop {
        for e in c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { .. }) => break 'wait,
                ClientEvent::Closed(why) => panic!("closed: {why}"),
                _ => {}
            }
        }
        assert!(Instant::now() < end, "not joined");
        std::thread::sleep(Duration::from_millis(20));
    }
    assert_eq!(c.path(), Some(PathKind::Direct));
    assert_eq!(rv.relay_state().0.forwarded, 0, "the relay carried a packet of a direct join");
    assert_eq!(h.relay_channels(), Some(0));
}

#[test]
fn a_wrong_secret_ends_the_join_without_trying_the_relay() {
    let rv = rv_start();
    let (h, _) = host(rv.local_addr());
    let mut code = h.room_code();
    code.secret = ob_net::Secret::from_bits(code.secret.bits() ^ 1);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let r = rt.block_on(ob_net::connect_room(code, rv.local_addr(), true, None, Duration::from_secs(5)));
    assert!(r.is_err(), "a wrong secret joined");
    assert_eq!(rv.relay_state().0.opened, 0, "a refused host was retried through the relay");
}

/// The host is told about a joiner that asks for a punch, and punches it from its listening socket: the joiner's
/// punching layer hears the host's port and answers; the host's layer hears the answer. Nothing of it reaches QUIC
/// (the joiner's endpoint still connects to the host afterwards).
#[test]
fn a_meeting_makes_the_host_punch_from_its_listening_socket() {
    let rv = rv_start();
    let (h, room) = host(rv.local_addr());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(async {
        let (ep, punch, _relay) = ob_net::joiner_endpoint(rv.local_addr(), None).unwrap();
        let (found, id) =
            ob_net::rendezvous::meet(&ep, rv.local_addr(), room, true, Duration::from_secs(5)).await.unwrap().unwrap();
        let id = id.expect("a meeting hands out a punch id");
        assert_eq!(found.candidates, vec![h.local_addr()]);
        // Only expect it (do not punch): whatever arrives came from the host on its own.
        punch.expect(id, &found.candidates);
        let from = punch.wait_answer(&id, Duration::from_secs(5)).await;
        assert_eq!(from, Some(h.local_addr()), "no punch came from the host's listening socket");
        assert!(punch.filtered() >= 1);
        let ok = ob_net::rendezvous::meet(&ep, rv.local_addr(), room, false, Duration::from_secs(5)).await.unwrap();
        assert!(matches!(ok, Some((_, None))), "a plain lookup hands out no punch id");
    });
}
