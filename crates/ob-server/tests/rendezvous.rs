//! The meeting server over real QUIC on loopback: hosts register from the socket they listen on, joiners look the room
//! part up, the secret never goes there, and a planted meeting server cannot get anybody into a room.

use ob_net::rendezvous::{self, Mode, Refusal, RegisterRequest, RvError};
use ob_net::{JoinCode, RoomCode, RoomId, Secret, ServerIdentity};
use ob_server::{Rendezvous, RendezvousHandle, RvConfig, RvStatus, Server, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

fn relaxed() -> RvConfig {
    RvConfig {
        register_burst: 100,
        registers_per_minute: 6000,
        max_per_ip: 100,
        connect_burst: 1000,
        connects_per_minute: 60000,
        lookup_burst: 1000,
        lookups_per_minute: 60000,
        ..RvConfig::default()
    }
}

fn rv_start(cfg: RvConfig) -> RendezvousHandle {
    let mut r = Rendezvous::new(SocketAddr::new(LO, 0));
    r.config = cfg;
    r.start().expect("meeting server starts")
}

fn host(rv: &[SocketAddr], code: Option<RoomCode>) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.discovery = None;
    s.rendezvous = rv.to_vec();
    s.code = code;
    s.accept_long_codes = false;
    s.limits = ob_net::Limits {
        handshake_burst: 1000,
        handshakes_per_minute: 60_000,
        failures_per_address: 100,
        ..ob_net::Limits::default()
    };
    s.start().expect("host starts")
}

fn registered(h: &ServerHandle) -> (RoomId, Vec<SocketAddr>) {
    let end = Instant::now() + Duration::from_secs(10);
    loop {
        if let RvStatus::Registered { room, seen_as, .. } = h.rendezvous_status() {
            return (room, seen_as);
        }
        assert!(Instant::now() < end, "never registered: {:?}", h.rendezvous_status());
        std::thread::sleep(Duration::from_millis(20));
    }
}

fn look(rv: SocketAddr, room: RoomId) -> Result<Option<rendezvous::Found>, RvError> {
    rendezvous::lookup_blocking(rv, room, Duration::from_secs(5))
}

fn gone(rv: SocketAddr, room: RoomId, secs: u64) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if look(rv, room).unwrap().is_none() {
            return true;
        }
        if Instant::now() > end {
            return false;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn prove(addr: SocketAddr, secret: Secret) -> Result<(), ob_net::NetError> {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    rt.block_on(ob_net::connect_raw(&JoinCode::with_secret(addr, secret), None, Duration::from_secs(5))).map(|_| ())
}

#[test]
fn a_host_registers_from_its_listening_socket_and_a_joiner_finds_it_and_proves_the_secret() {
    let rv = rv_start(relaxed());
    let h = host(&[rv.local_addr()], None);
    let (room, seen) = registered(&h);
    assert_eq!(room, h.room_code().room);
    // The address the meeting server saw is the host's own listening socket.
    assert_eq!(seen, vec![h.local_addr()]);
    assert_eq!(rv.registrations(), 1);
    let found = look(rv.local_addr(), room).unwrap().expect("found");
    assert_eq!(found.candidates, vec![h.local_addr()]);
    assert_eq!(found.fingerprint, h.fingerprint());
    // The joiner proves the room code's secret to that address; a wrong one is refused.
    let code = h.room_code();
    prove(found.candidates[0], code.secret).expect("the right secret joins");
    assert!(prove(found.candidates[0], Secret::from_bits(code.secret.bits() ^ 1)).is_err());
    // The host leaves: the room part is gone at once.
    h.stop();
    assert!(gone(rv.local_addr(), room, 5), "still listed after the host left");
    assert_eq!(rv.registrations(), 0);
    rv.stop();
}

#[test]
fn a_room_part_that_is_taken_is_replaced_by_a_free_one_and_the_code_follows() {
    let rv = rv_start(relaxed());
    let code = RoomCode::generate();
    let a = host(&[rv.local_addr()], Some(code));
    let (ra, _) = registered(&a);
    assert_eq!(ra, code.room);
    // A second host with the same wished room part gets another; its code's secret is untouched.
    let b = host(&[rv.local_addr()], Some(RoomCode { room: code.room, secret: Secret::generate() }));
    let (rb, _) = registered(&b);
    assert_ne!(rb, code.room);
    assert_eq!(b.room_code().room, rb);
    assert_eq!(look(rv.local_addr(), ra).unwrap().unwrap().candidates, vec![a.local_addr()]);
    assert_eq!(look(rv.local_addr(), rb).unwrap().unwrap().candidates, vec![b.local_addr()]);
    a.stop();
    b.stop();
    rv.stop();
}

#[test]
fn a_renewed_code_is_registered_again_under_its_new_room_part() {
    let rv = rv_start(relaxed());
    let h = host(&[rv.local_addr()], None);
    let (old, _) = registered(&h);
    let code = h.room_code();
    // Five wrong tries renew the code.
    for i in 0..5u32 {
        let _ = prove(h.local_addr(), Secret::from_bits(code.secret.bits() ^ (i + 1)));
    }
    let end = Instant::now() + Duration::from_secs(15);
    let new = loop {
        if let RvStatus::Registered { room, .. } = h.rendezvous_status() {
            if room != old {
                break room;
            }
        }
        assert!(
            Instant::now() < end,
            "not registered under a new room part: {:?} {:?}",
            h.rendezvous_status(),
            h.code_status()
        );
        std::thread::sleep(Duration::from_millis(50));
    };
    assert_eq!(new, h.room_code().room);
    assert!(gone(rv.local_addr(), old, 5), "the old room part is still listed");
    assert!(look(rv.local_addr(), new).unwrap().is_some());
    h.stop();
    rv.stop();
}

#[test]
fn a_planted_meeting_server_that_names_its_own_address_gets_nobody_into_the_room() {
    // The real host, registered with the real meeting server.
    let real = rv_start(relaxed());
    let h = host(&[real.local_addr()], None);
    let (room, _) = registered(&h);
    let code = h.room_code();
    // A planted meeting server answers the same room part with an address of the attacker's, who runs a game's
    // server of its own with a secret it made up (it cannot know the real one).
    let rogue = rv_start(relaxed());
    let attacker = host(&[rogue.local_addr()], Some(RoomCode { room, secret: Secret::generate() }));
    assert_eq!(registered(&attacker).0, room);
    let named = look(rogue.local_addr(), room).unwrap().unwrap().candidates[0];
    assert_eq!(named, attacker.local_addr());
    assert_ne!(named, h.local_addr());
    // Through the planted answer the joiner cannot pass; through the real one it can.
    assert!(prove(named, code.secret).is_err(), "the attacker took the joiner in");
    let right = look(real.local_addr(), room).unwrap().unwrap().candidates[0];
    prove(right, code.secret).expect("the real host");
    // The attacker's own server never learnt the secret either: it sees only wrong tries.
    assert_eq!(attacker.room_code().secret == code.secret, false);
    h.stop();
    attacker.stop();
    real.stop();
    rogue.stop();
}

#[test]
fn lookups_are_rate_limited_per_address_over_the_wire() {
    let rv = rv_start(RvConfig { lookup_burst: 3, lookups_per_minute: 6, ..relaxed() });
    for _ in 0..3 {
        assert!(look(rv.local_addr(), RoomId::from_bits(5)).is_ok());
    }
    match look(rv.local_addr(), RoomId::from_bits(5)) {
        Err(RvError::Refused(Refusal::RateLimited)) => {}
        other => panic!("expected a rate limit, got {other:?}"),
    }
    rv.stop();
}

#[test]
fn a_registration_ends_after_its_time_limit_and_the_host_registers_again() {
    let rv = rv_start(RvConfig { ttl: Duration::from_secs(2), ..relaxed() });
    let h = host(&[rv.local_addr()], None);
    let (room, _) = registered(&h);
    assert!(look(rv.local_addr(), room).unwrap().is_some());
    std::thread::sleep(Duration::from_millis(1500));
    assert!(look(rv.local_addr(), room).unwrap().is_some(), "listed before the limit");
    // After the limit the entry is gone; the host's connection was ended and it registers again.
    let end = Instant::now() + Duration::from_secs(10);
    let mut was_gone = false;
    loop {
        let f = look(rv.local_addr(), room).unwrap();
        if f.is_none() {
            was_gone = true;
        } else if was_gone {
            break;
        }
        assert!(Instant::now() < end, "never expired and came back (gone: {was_gone})");
        std::thread::sleep(Duration::from_millis(100));
    }
    h.stop();
    rv.stop();
}

/// A game's endpoint (the one a host listens on) to register from by hand.
fn endpoint(rt: &tokio::runtime::Runtime) -> ob_net::quinn::Endpoint {
    let _g = rt.enter();
    ob_net::listen(SocketAddr::new(LO, 0), &ServerIdentity::generate().unwrap(), None).unwrap()
}

#[test]
fn the_handover_token_adds_an_address_or_lets_a_successor_take_the_room_part_over() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let rv = rv_start(relaxed());
    let (e1, e2, e3) = (endpoint(&rt), endpoint(&rt), endpoint(&rt));
    let t = Duration::from_secs(5);
    let req = |mode, room, token| RegisterRequest { mode, room, fingerprint: [1; 16], token };
    rt.block_on(async {
        let first = rendezvous::register(&e1, rv.local_addr(), req(Mode::New, RoomId::from_bits(42), [0; 16]), t)
            .await
            .unwrap();
        assert_eq!(first.granted.room.bits(), 42);
        assert_eq!(
            first.granted.observed,
            e1.local_addr().unwrap(),
            "the address seen is the socket it registered from"
        );
        // Without the token nobody adds or takes over.
        for mode in [Mode::Add, Mode::Takeover] {
            match rendezvous::register(&e2, rv.local_addr(), req(mode, RoomId::from_bits(42), [9; 16]), t).await {
                Err(RvError::Refused(Refusal::BadToken)) => {}
                other => panic!("{mode:?} without the token: {:?}", other.map(|r| r.granted)),
            }
        }
        // With it the same host adds a second address (both are returned).
        let add =
            rendezvous::register(&e2, rv.local_addr(), req(Mode::Add, RoomId::from_bits(42), first.granted.token), t)
                .await
                .unwrap();
        let found = rendezvous::lookup(rv.local_addr(), RoomId::from_bits(42), None, t).await.unwrap().unwrap();
        assert_eq!(found.candidates, vec![e1.local_addr().unwrap(), e2.local_addr().unwrap()]);
        // A successor takes over: its address alone is listed, both old connections end, the token is new.
        let take = rendezvous::register(
            &e3,
            rv.local_addr(),
            req(Mode::Takeover, RoomId::from_bits(42), first.granted.token),
            t,
        )
        .await
        .unwrap();
        assert_ne!(take.granted.token, first.granted.token);
        let found = rendezvous::lookup(rv.local_addr(), RoomId::from_bits(42), None, t).await.unwrap().unwrap();
        assert_eq!(found.candidates, vec![e3.local_addr().unwrap()]);
        let _ = tokio::time::timeout(Duration::from_secs(3), first.conn.closed())
            .await
            .expect("the old holder was cut off");
        let _ = tokio::time::timeout(Duration::from_secs(3), add.conn.closed()).await.expect("its second address too");
        assert!(take.conn.close_reason().is_none());
    });
    rv.stop();
}

#[test]
fn a_game_server_does_not_answer_the_meeting_protocol_and_a_meeting_server_no_game() {
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let h = host(&[], None);
    assert_eq!(h.rendezvous_status(), RvStatus::Off);
    let rv = rv_start(relaxed());
    let ep = endpoint(&rt);
    // A lookup sent to a game's server fails (no common protocol), and a join code pointing at a meeting server fails.
    assert!(look(h.local_addr(), RoomId::from_bits(1)).is_err());
    assert!(prove(rv.local_addr(), Secret::generate()).is_err());
    drop(ep);
    h.stop();
    rv.stop();
}

/// A rule outside the meeting server (`ob-records`' flood rule) that puts everybody out when told to.
#[derive(Default)]
struct Toy {
    out: std::sync::atomic::AtomicBool,
    seen: std::sync::Mutex<Vec<&'static str>>,
}

impl ob_server::RvGate for Toy {
    fn request(&self, _: IpAddr, kind: &'static str) -> ob_server::RvGateSays {
        self.seen.lock().unwrap().push(kind);
        match self.out(LO) {
            Some(why) => ob_server::RvGateSays::Out(why),
            None => ob_server::RvGateSays::Pass,
        }
    }
    fn out(&self, _: IpAddr) -> Option<String> {
        self.out.load(std::sync::atomic::Ordering::Relaxed).then(|| "Removed for flooding: back in 10 minutes.".into())
    }
}

#[test]
fn the_gate_counts_every_request_and_ends_the_connections_of_a_player_who_is_out() {
    let toy = std::sync::Arc::new(Toy::default());
    let mut r = Rendezvous::new(SocketAddr::new(LO, 0));
    r.config = relaxed();
    r.gate = Some(toy.clone());
    let rv = r.start().unwrap();
    let h = host(&[rv.local_addr()], None);
    let (room, _) = registered(&h);
    assert!(look(rv.local_addr(), room).unwrap().is_some());
    assert_eq!(*toy.seen.lock().unwrap(), ["register", "lookup"]);
    toy.out.store(true, std::sync::atomic::Ordering::Relaxed);
    // The host's registration ends; a lookup is ended with the words.
    let end = Instant::now() + Duration::from_secs(5);
    while matches!(h.rendezvous_status(), RvStatus::Registered { .. }) && rv.registrations() > 0 {
        assert!(Instant::now() < end, "the host stays registered");
        std::thread::sleep(Duration::from_millis(20));
    }
    let e = look(rv.local_addr(), room).unwrap_err().to_string();
    assert!(e.contains("Removed for flooding"), "{e}");
}
