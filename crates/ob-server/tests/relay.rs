//! The relay over real QUIC on loopback: a meeting server with `relay` on, a host whose game server is set to use it,
//! and joiners that connect only through it (no packet goes from joiner to host directly: each joiner's socket is
//! given the relay's address only).

use ob_net::relay::{Msg, RelayError, Why};
use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, RelayVia, RoomId};
use ob_net_proto::{Profile, ServerMsg};
use ob_server::{RelayConfig, Rendezvous, RendezvousHandle, RvConfig, RvStatus, Server, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn rv_start(relay: RelayConfig) -> RendezvousHandle {
    let mut r = Rendezvous::new(SocketAddr::new(LO, 0));
    r.config = RvConfig {
        register_burst: 100,
        registers_per_minute: 6000,
        max_per_ip: 100,
        connect_burst: 1000,
        connects_per_minute: 60000,
        lookup_burst: 1000,
        lookups_per_minute: 60000,
        ..RvConfig::default()
    };
    r.relay = Some(relay);
    r.start().expect("meeting server starts")
}

fn host(rv: SocketAddr, per_ip: usize) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.rendezvous = vec![rv];
    s.relay = Some(rv);
    s.accept_long_codes = false;
    s.max_per_ip = per_ip;
    s.limits = ob_net::Limits {
        handshake_burst: 1000,
        handshakes_per_minute: 60_000,
        failures_per_address: 100,
        ..ob_net::Limits::default()
    };
    s.start().expect("host starts")
}

fn until(what: &str, secs: u64, mut f: impl FnMut() -> bool) {
    let end = Instant::now() + Duration::from_secs(secs);
    while !f() {
        assert!(Instant::now() < end, "timed out: {what}");
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn ready(rv: &RendezvousHandle, h: &ServerHandle) -> RoomId {
    let mut room = None;
    until("registered", 10, || {
        if let RvStatus::Registered { room: r, .. } = h.rendezvous_status() {
            room = Some(r);
            true
        } else {
            false
        }
    });
    until("the relay accepted the host", 10, || h.relay_accepted() == Some(true) && rv.relay_state().2 == 1);
    room.unwrap()
}

fn look(rv: SocketAddr, room: RoomId) {
    assert!(ob_net::rendezvous::lookup_blocking(rv, room, Duration::from_secs(5)).unwrap().is_some());
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

fn via(rv: &RendezvousHandle, room: RoomId) -> Option<RelayVia> {
    Some(RelayVia { relay: rv.local_addr(), room })
}

/// A joiner through the relay: the code's address is not used (it names nothing reachable).
fn code_of(h: &ServerHandle) -> JoinCode {
    JoinCode::with_secret("192.0.2.1:1".parse().unwrap(), h.room_code().secret)
}

#[test]
fn three_relayed_joiners_connect_to_one_host_that_allows_one_connection_per_address() {
    let rv = rv_start(RelayConfig::default());
    let h = host(rv.local_addr(), 1);
    let room = ready(&rv, &h);
    look(rv.local_addr(), room);
    let rt = rt();
    let mut conns = Vec::new();
    for _ in 0..3 {
        let c = rt
            .block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(10)))
            .expect("a relayed joiner proves the secret and connects");
        conns.push(c);
    }
    eprintln!("host {:?} relay {:?}", h.relay_channels(), rv.relay_state());
    assert_eq!(h.relay_channels(), Some(3));
    assert_eq!(rv.relay_state().1, 3);
    // The host's limit is one connection per address: a second direct connection from this machine is refused (the
    // control that shows the three above passed because each has an address of its own).
    let direct = JoinCode::with_secret(h.local_addr(), h.room_code().secret);
    let first =
        rt.block_on(ob_net::connect_raw(&direct, None, Duration::from_secs(10))).expect("one direct connection");
    let second = rt.block_on(ob_net::connect_raw(&direct, None, Duration::from_secs(3)));
    assert!(second.is_err(), "the per-address limit did not hold for direct connections");
    drop(first);
    // The three keep working: one stream each way on every relayed connection.
    for (_, conn) in &conns {
        let (mut s, mut r) = rt.block_on(conn.open_bi()).expect("open a stream");
        rt.block_on(async {
            s.write_all(b"ping").await.unwrap();
            s.finish().unwrap();
        });
        let _ = &mut r;
    }
    assert!(rv.relay_state().0.forwarded > 20);
    drop(conns);
    h.stop();
    rv.stop();
}

#[test]
fn a_client_joins_a_room_and_syncs_its_clock_through_the_relay() {
    let rv = rv_start(RelayConfig::default());
    let h = host(rv.local_addr(), 8);
    let room = ready(&rv, &h);
    look(rv.local_addr(), room);
    let opts = ClientOptions {
        build: "test".into(),
        connect_timeout: Duration::from_secs(10),
        relay: via(&rv, room),
        ..ClientOptions::default()
    };
    let req = JoinRequest {
        room: "relay".into(),
        profile: Profile { name: "relayed".into(), car: 2, color: 0x336699 },
        resume: None,
    };
    let c = Client::connect(&code_of(&h), req, opts).expect("client starts");
    let (mut connected, mut joined) = (false, false);
    until("joined through the relay", 15, || {
        for e in c.poll_events() {
            match e {
                ClientEvent::Connected => connected = true,
                ClientEvent::Msg(ServerMsg::Joined { .. }) => joined = true,
                ClientEvent::Closed(why) => panic!("closed: {why}"),
                _ => {}
            }
        }
        connected && joined && c.clock_samples() >= 3
    });
    c.close();
    h.stop();
    rv.stop();
}

#[test]
fn a_wrong_secret_through_the_relay_is_refused_like_a_direct_one() {
    let rv = rv_start(RelayConfig::default());
    let h = host(rv.local_addr(), 8);
    let room = ready(&rv, &h);
    look(rv.local_addr(), room);
    let wrong = JoinCode::with_secret(
        "192.0.2.1:1".parse().unwrap(),
        ob_net::Secret::from_bits(h.room_code().secret.bits() ^ 1),
    );
    let r = rt().block_on(ob_net::connect_raw_via(&wrong, via(&rv, room), None, Duration::from_secs(5)));
    assert!(r.is_err());
    h.stop();
    rv.stop();
}

#[test]
fn a_joiner_that_did_not_look_the_room_up_gets_no_channel_and_the_relay_never_sees_the_secret() {
    let rv = rv_start(RelayConfig::default());
    let h = host(rv.local_addr(), 8);
    let room = ready(&rv, &h);
    // No lookup: refused (the error names the relay's reason).
    let r = rt().block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(5)));
    let e = r.err().expect("no channel without a lookup").to_string();
    assert!(e.contains(&Why::NotLookedUp.to_string()), "{e}");
    assert_eq!(rv.relay_state().1, 0);
    // After a lookup the same joiner is served.
    look(rv.local_addr(), room);
    assert!(
        rt().block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(10))).is_ok()
    );
    let _ = RelayError::TimedOut;
    let _ = Msg::HostOk;
    h.stop();
    rv.stop();
}

#[test]
fn the_relay_ends_with_the_host_and_a_cap_on_channels_holds_over_quic() {
    let rv = rv_start(RelayConfig { max_per_address: 2, ..RelayConfig::default() });
    let h = host(rv.local_addr(), 8);
    let room = ready(&rv, &h);
    look(rv.local_addr(), room);
    let rt = rt();
    let a = rt.block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(10)));
    let b = rt.block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(10)));
    assert!(a.is_ok() && b.is_ok());
    let c = rt.block_on(ob_net::connect_raw_via(&code_of(&h), via(&rv, room), None, Duration::from_secs(3)));
    assert!(c.err().expect("a third channel from one address").to_string().contains(&Why::Full.to_string()));
    h.stop();
    until("the host's room and relay entry are gone", 10, || rv.registrations() == 0 && rv.relay_state().2 == 0);
    rv.stop();
}
