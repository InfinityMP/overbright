//! `ob-rv-probe`: a test tool for the meeting server (`ob-server --rendezvous`), run by the router test network
//! (scripts/checks/online_two_hosts.sh, case `rendezvous`). It is not part of the game.
//!
//!   ob-rv-probe host RV_ADDR PORT SECONDS     a game's server on UDP PORT registers with the meeting server from that
//!                                             port, prints its room code, and leaves after SECONDS
//!   ob-rv-probe host RV_ADDR PORT SECONDS ROOM_CODE   the same, wishing the room part of ROOM_CODE and a secret of its own
//!                                             (a planted host that wants to be found under somebody else's room part)
//!   ob-rv-probe flood RV_ADDR ROOM_CODE N     N lookups in a row; prints how many were answered and how many refused
//!   ob-rv-probe join RV_ADDR ROOM_CODE        looks the code's room part up, then proves the code's secret to the
//!                                             first address found
//!   ob-rv-probe look RV_ADDR ROOM_PART_TEXT   only the lookup (a room code's text is also accepted)
//!   ob-rv-probe host RV_ADDR PORT SECONDS relay   a host that also keeps itself known to the relay at RV_ADDR
//!   ob-rv-probe relay-join RV_ADDR ROOM_CODE N    looks the room part up, then N players join through the relay only
//!                                             (the code's address is not used) and sync their clocks with the host
//!   ob-rv-probe relay-nolookup RV_ADDR ROOM_CODE  asks the relay for a channel without a lookup (must be refused)

use ob_net::{JoinCode, JoinTarget};
use ob_server::{RvStatus, Server};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn die(m: &str) -> ! {
    eprintln!("ob-rv-probe: {m}");
    std::process::exit(2)
}

fn main() {
    let mut a: Vec<String> = std::env::args().skip(1).collect();
    let relay = a.first().is_some_and(|c| c == "host") && a.last().is_some_and(|l| l == "relay");
    if relay {
        a.pop();
    }
    match a.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["host", rv, port, secs] => host(rv, port, secs, None, relay),
        ["host", rv, port, secs, code] => host(rv, port, secs, Some(code), relay),
        ["relay-join", rv, code, n] => relay_join(rv, code, n),
        ["relay-nolookup", rv, code] => relay_nolookup(rv, code),
        ["flood", rv, code, n] => flood(rv, code, n),
        ["join", rv, code] => join(rv, code),
        ["look", rv, code] => look(rv, code),
        _ => die("usage: ob-rv-probe host RV_ADDR PORT SECONDS | join RV_ADDR ROOM_CODE | look RV_ADDR ROOM_CODE"),
    }
}

fn host(rv: &str, port: &str, secs: &str, wish: Option<&str>, relay: bool) {
    let rv: SocketAddr = rv.parse().unwrap_or_else(|_| die("bad meeting server address"));
    let port: u16 = port.parse().unwrap_or_else(|_| die("bad port"));
    let secs: u64 = secs.parse().unwrap_or_else(|_| die("bad seconds"));
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::UNSPECIFIED), port));
    s.discovery = None;
    s.rendezvous = vec![rv];
    if relay {
        s.relay = Some(rv);
    }
    if let Some(w) = wish {
        let JoinTarget::Room(c) = parse_room(w) else { die("not a room code") };
        s.code = Some(ob_net::RoomCode { room: c.room, secret: ob_net::Secret::generate() });
    }
    let h = s.start().unwrap_or_else(|e| die(&format!("could not start: {e}")));
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match h.rendezvous_status() {
            RvStatus::Registered { room, seen_as, .. } => {
                let code = h.room_code();
                println!(
                    "REGISTERED room={} seen_as={} code={}",
                    room.bits(),
                    seen_as.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(","),
                    code.to_text()
                );
                break;
            }
            RvStatus::Failed(why) if Instant::now() > end => die(&format!("registration failed: {why}")),
            _ if Instant::now() > end => die("registration timed out"),
            _ => std::thread::sleep(Duration::from_millis(100)),
        }
    }
    std::thread::sleep(Duration::from_secs(secs));
    println!("LEAVING");
    h.stop();
}

fn parse_room(code: &str) -> JoinTarget {
    JoinTarget::parse(code).unwrap_or_else(|e| die(&format!("bad code: {e}")))
}

fn lookup(rv: &str, room: ob_net::RoomId) -> Option<ob_net::rendezvous::Found> {
    let rv: SocketAddr = rv.parse().unwrap_or_else(|_| die("bad meeting server address"));
    match ob_net::rendezvous::lookup_blocking(rv, room, Duration::from_secs(8)) {
        Ok(f) => f,
        Err(e) => {
            println!("LOOKUP-ERROR {e}");
            std::process::exit(1)
        }
    }
}

fn look(rv: &str, code: &str) {
    let JoinTarget::Room(c) = parse_room(code) else { die("not a room code") };
    match lookup(rv, c.room) {
        Some(f) => println!("FOUND {}", f.candidates.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(",")),
        None => println!("NOT-FOUND"),
    }
}

fn join(rv: &str, code: &str) {
    let JoinTarget::Room(c) = parse_room(code) else { die("not a room code") };
    let Some(f) = lookup(rv, c.room) else {
        println!("NOT-FOUND");
        std::process::exit(1)
    };
    println!("FOUND {}", f.candidates.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(","));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    for addr in &f.candidates {
        let jc = JoinCode::with_secret(*addr, c.secret);
        match rt.block_on(ob_net::connect_raw(&jc, None, Duration::from_secs(10))) {
            Ok(_) => {
                println!("PROVEN {addr}");
                return;
            }
            Err(e) => println!("REFUSED {addr}: {e}"),
        }
    }
    std::process::exit(1)
}

fn flood(rv: &str, code: &str, n: &str) {
    let JoinTarget::Room(c) = parse_room(code) else { die("not a room code") };
    let rv: SocketAddr = rv.parse().unwrap_or_else(|_| die("bad meeting server address"));
    let n: u32 = n.parse().unwrap_or_else(|_| die("bad count"));
    let (mut answered, mut limited, mut other) = (0, 0, 0);
    for _ in 0..n {
        match ob_net::rendezvous::lookup_blocking(rv, c.room, Duration::from_secs(8)) {
            Ok(_) => answered += 1,
            Err(ob_net::rendezvous::RvError::Refused(ob_net::rendezvous::Refusal::RateLimited)) => limited += 1,
            Err(_) => other += 1,
        }
    }
    println!("FLOOD answered={answered} rate_limited={limited} other={other}");
}

fn relay_join(rv: &str, code: &str, n: &str) {
    use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest, RelayVia};
    let JoinTarget::Room(c) = parse_room(code) else { die("not a room code") };
    let rvaddr: SocketAddr = rv.parse().unwrap_or_else(|_| die("bad meeting server address"));
    let n: usize = n.parse().unwrap_or_else(|_| die("bad count"));
    let Some(f) = lookup(rv, c.room) else {
        println!("NOT-FOUND");
        std::process::exit(1)
    };
    println!("FOUND {}", f.candidates.iter().map(|a| a.to_string()).collect::<Vec<_>>().join(","));
    // The code's address is a documentation address nobody answers on: only the relay can bring these players in.
    let jc = JoinCode::with_secret("192.0.2.1:1".parse().expect("address"), c.secret);
    let mut clients = Vec::new();
    for i in 0..n {
        let opts = ClientOptions {
            build: "rv-probe".into(),
            connect_timeout: Duration::from_secs(15),
            relay: Some(RelayVia { relay: rvaddr, room: c.room }),
            ..ClientOptions::default()
        };
        let req = JoinRequest {
            room: "relay".into(),
            profile: ob_net_proto::Profile { name: format!("relayed{i}"), car: 2, color: 0x336699 },
            resume: None,
        };
        match Client::connect(&jc, req, opts) {
            Ok(c) => clients.push((c, false, false)),
            Err(e) => die(&format!("client {i}: {e}")),
        }
    }
    let end = Instant::now() + Duration::from_secs(30);
    loop {
        for (c, joined, _) in clients.iter_mut() {
            for e in c.poll_events() {
                match e {
                    ClientEvent::Msg(ob_net_proto::ServerMsg::Joined { .. }) => *joined = true,
                    ClientEvent::Closed(why) => {
                        println!("RELAY-CLOSED {why}");
                        std::process::exit(1)
                    }
                    _ => {}
                }
            }
        }
        if clients.iter().all(|(c, j, _)| *j && c.clock_samples() >= 3) {
            let samples: Vec<usize> = clients.iter().map(|(c, ..)| c.clock_samples()).collect();
            println!("RELAY-JOINED n={n} clock_samples={samples:?}");
            for (c, ..) in &clients {
                c.close();
            }
            return;
        }
        if Instant::now() > end {
            println!("RELAY-TIMEOUT joined={:?}", clients.iter().map(|c| c.1).collect::<Vec<_>>());
            std::process::exit(1);
        }
        std::thread::sleep(Duration::from_millis(50));
    }
}

fn relay_nolookup(rv: &str, code: &str) {
    let JoinTarget::Room(c) = parse_room(code) else { die("not a room code") };
    let rvaddr: SocketAddr = rv.parse().unwrap_or_else(|_| die("bad meeting server address"));
    let jc = JoinCode::with_secret("192.0.2.1:1".parse().expect("address"), c.secret);
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    let via = ob_net::RelayVia { relay: rvaddr, room: c.room };
    match rt.block_on(ob_net::connect_raw_via(&jc, Some(via), None, Duration::from_secs(8))) {
        Ok(_) => {
            println!("RELAY-OPENED");
            std::process::exit(1)
        }
        Err(e) => println!("RELAY-REFUSED {e}"),
    }
}
