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
//!
//! Game rooms on `ob-server --game-rooms` (#763, case `room-relay`): a player of a game room through the server, which
//! relays the lobby and every pose. JOIN_CODE is the server's join code; FPS the frame rate the player's poses are paced
//! at (as the game's client does: at most the server's pose rate, whatever the frame rate).
//!   ob-rv-probe room-host JOIN_CODE SECONDS FPS            creates a game (prints `GAME code=TEXT`), races SECONDS
//!   ob-rv-probe room-join JOIN_CODE GAME_CODE SECONDS FPS  joins it by its code, races SECONDS
//!   ob-rv-probe room-flood JOIN_CODE GAME_CODE SECONDS     joins and sends everything the message limits let through
//!   ob-rv-probe room-silent JOIN_CODE GAME_CODE SECONDS    joins and then sends nothing (not even clock pings)
//!   ob-rv-probe room-create JOIN_CODE                      tries to create one more game (prints `CREATE-REFUSED why`)
//! LAN discovery on a machine with several adapters (#754, case `lan-discovery`):
//!   ob-rv-probe lan-host PORT SECONDS      answers the local network's lobby question on UDP PORT as a lobby game does
//!                                          ("Probe Sprint", one racer of four); prints `LAN-HOST ready`
//!   ob-rv-probe lan-find PORT SECONDS      asks as the LAN Lobby's Refresh does, once a second for SECONDS; prints
//!                                          `LAN-FOUND ADDRESS NAME` for each game found and `LAN-FOUND-COUNT n` (the most
//!                                          one asking found)
//! A board for the one-server check (#781, #991, case `server-challenge`): times in the server's own store, as a verified
//! run leaves them (the verify worker has its own end-to-end test; the check needs rows to read, not another re-drive):
//!   ob-rv-probe seed-board STORE TRIAL NAME:MS[:w] ...   one signed-in key per name (derived from the name, no game
//!                                          key), one attempt, run and verified result each; `:w` marks it witnessed.
//!                                          Run before the server starts (the store is the server's file); prints
//!                                          `SEEDED n`
//! Each prints `ROOM-STATS` at the end: poses sent, poses received from each other player, its bytes on the wire up and
//! down (QUIC's count), and how it ended (`end=stayed`, or the server's `Kicked` reason).
//!   ob-rv-probe world JOIN_CODE N SECONDS [PREFIX [SPACING_M]]  N simulated players enter the server's shared
//!                                             world (#759), each driving its own 400 m lane (lanes SPACING_M apart,
//!                                             default 10) and sending its pose at the server's rate; after a
//!                                             3 s warm-up (from the last entry) the traffic of SECONDS is measured; prints one `WORLD` line
//!                                             (instances, counts seen, per-player bandwidth and poses, mean and
//!                                             most) and
//!                                             `WORLD-OK` when every player saw every other one
//!   ob-rv-probe world-local N SECONDS SPACING_M POSE_CAP [CAPACITY [INSTANCES]]  the same against a world server
//!                                             of its own on loopback (instances of CAPACITY, default N, at most
//!                                             INSTANCES, default 1; `--world-pose-cap POSE_CAP`; the per-address limits
//!                                             opened for one address): the interest management measure (#770) and the
//!                                             256-player measure (#793). It also prints a `WORLD-CPU` line: the server
//!                                             thread's CPU time over the measure (Linux), per player, and the load

use ob_net::{JoinCode, JoinTarget};
use ob_server::{RvStatus, Server};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn die(m: &str) -> ! {
    eprintln!("ob-rv-probe: {m}");
    std::process::exit(2)
}

fn main() {
    // Logs only when asked (RUST_LOG): the in-process server of `world-local` says why it closed a connection.
    env_logger::init();
    raise_open_files();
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
        ["room-host", jc, secs, fps] => room(jc, None, secs, Some(fps), Role::Race),
        ["room-join", jc, game, secs, fps] => room(jc, Some(game), secs, Some(fps), Role::Race),
        ["room-flood", jc, game, secs] => room(jc, Some(game), secs, None, Role::Flood),
        ["room-silent", jc, game, secs] => room(jc, Some(game), secs, None, Role::Silent),
        ["room-create", jc] => room(jc, None, "0", None, Role::CreateOnly),
        ["hold", jc, build, secs] => hold(jc, build, secs),
        ["smoke", jc] => smoke(jc, "rv-probe"),
        ["smoke", jc, build] => smoke(jc, build),
        ["world", code, n, secs] => world(code, n, secs, "sim", "10", &|| None),
        ["world", code, n, secs, prefix] => world(code, n, secs, prefix, "10", &|| None),
        ["world", code, n, secs, prefix, spacing] => world(code, n, secs, prefix, spacing, &|| None),
        ["world-local", n, secs, spacing, cap] => world_local(n, secs, spacing, cap, None, "1"),
        ["world-local", n, secs, spacing, cap, capacity] => world_local(n, secs, spacing, cap, Some(capacity), "1"),
        ["world-local", n, secs, spacing, cap, capacity, inst] => world_local(n, secs, spacing, cap, Some(capacity), inst),
        #[cfg(feature = "store")]
        ["seed-board", store, trial, rows @ ..] if !rows.is_empty() => seed_board(store, trial, rows),
        ["lan-host", port, secs] => lan_host(port, secs),
        ["lan-find", port, secs] => lan_find(port, secs),
        _ => die("usage: ob-rv-probe host RV_ADDR PORT SECONDS | join RV_ADDR ROOM_CODE | look RV_ADDR ROOM_CODE"),
    }
}

#[cfg(feature = "store")]
/// `seed-board`: the rows of one trial's board, put in the store the way a verified run leaves them.
fn seed_board(store: &str, trial: &str, rows: &[&str]) {
    use ob_server::run_store::{RunResult, RunStore, StoreLimits};
    use sha2::{Digest, Sha256};
    let mut db = RunStore::open(std::path::Path::new(store), StoreLimits::default()).unwrap_or_else(|e| die(&format!("store: {e:?}")));
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64);
    for (i, row) in rows.iter().enumerate() {
        let mut f = row.split(':');
        let (Some(name), Some(ms)) = (f.next(), f.next().and_then(|m| m.parse::<u64>().ok())) else { die("a row is NAME:MS[:w]") };
        let witnessed = f.next() == Some("w");
        let key: [u8; 32] = Sha256::digest(format!("seed-board key {name}")).into();
        let token: [u8; 32] = Sha256::digest(format!("seed-board token {name} {i}")).into();
        let hash: [u8; 32] = Sha256::digest(format!("seed-board run {name} {i}")).into();
        let inputs: [u8; 32] = Sha256::digest(format!("seed-board inputs {name} {i}")).into();
        fn fail<E: std::fmt::Debug>(name: &str, e: E) -> ! {
            die(&format!("{name}: {e:?}"))
        }
        db.sign_in(&key, name, now).unwrap_or_else(|e| fail(name, e));
        db.add_attempt(&token, &key, trial, now, now + 3600, 10).unwrap_or_else(|e| fail(name, e));
        db.put_attempt_run(&token, &key, &hash, &[0; 64], b"run", &inputs, now + 1).unwrap_or_else(|e| fail(name, e));
        db.put_result(&hash, &RunResult { verified: true, value: Some(ms), root_hash: [0; 32], note: String::new() }, now + 2)
            .unwrap_or_else(|e| fail(name, e));
        if witnessed {
            db.set_witnessed(&token).unwrap_or_else(|e| fail(name, e));
        }
    }
    println!("SEEDED {}", rows.len());
}

fn host(rv: &str, port: &str, secs: &str, wish: Option<&str>, relay: bool) {
    let rv: SocketAddr = ob_net::parse_server_addr(&rv).unwrap_or_else(|_| die("bad meeting server address (an IP address, the port optional)"));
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

/// The test server's smoke case (#783, `ob_server::smoke`): prints one `SMOKE step ok|SKIP|FAIL ...` line per step and
/// `SMOKE-OK` or `SMOKE-FAIL`; exits 1 on a failure.
fn smoke(jc: &str, build: &str) {
    let JoinTarget::Direct(code) = parse_room(jc) else { die("not the server's join code") };
    let steps = ob_server::smoke::run(&code, build);
    for s in &steps {
        println!("{}", s.line());
    }
    if ob_server::smoke::passed(&steps) {
        println!("SMOKE-OK");
    } else {
        println!("SMOKE-FAIL");
        std::process::exit(1);
    }
}

/// One game that joins a room and stays (#783): prints `JOINED`, then `CLOSED <what the game would show>` when the server
/// ends the connection (a reset notice arrives as `KICKED <text>`), or `STAYED` when `secs` pass first.
fn hold(jc: &str, build: &str, secs: &str) {
    use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest};
    use ob_net_proto::{KickReason, Profile, ServerMsg};
    let JoinTarget::Direct(code) = parse_room(jc) else { die("not the server's join code") };
    let secs: u64 = secs.parse().unwrap_or_else(|_| die("bad seconds"));
    let req = JoinRequest { room: "hold".into(), profile: Profile { name: "Holder".into(), car: 2, color: 0x336699 }, resume: None };
    let c = Client::connect(&code, req, ClientOptions { build: build.into(), ..ClientOptions::default() }).unwrap_or_else(|e| die(&format!("connect: {e}")));
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        for e in c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { .. }) => println!("JOINED"),
                ClientEvent::Msg(ServerMsg::Kicked(KickReason::Other(t))) => println!("KICKED {t}"),
                ClientEvent::Msg(ServerMsg::Kicked(k)) => println!("KICKED {k:?}"),
                ClientEvent::Msg(ServerMsg::Refused(why)) => println!("REFUSED {why:?}"),
                ClientEvent::Closed(why) => {
                    println!("CLOSED {why}");
                    return;
                }
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    println!("STAYED");
}

fn lookup(rv: &str, room: ob_net::RoomId) -> Option<ob_net::rendezvous::Found> {
    let rv: SocketAddr = ob_net::parse_server_addr(&rv).unwrap_or_else(|_| die("bad meeting server address (an IP address, the port optional)"));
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
    let rv: SocketAddr = ob_net::parse_server_addr(&rv).unwrap_or_else(|_| die("bad meeting server address (an IP address, the port optional)"));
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

#[derive(Clone, Copy, PartialEq)]
enum Role {
    Race,
    Flood,
    Silent,
    CreateOnly,
}

fn room(jc: &str, game: Option<&str>, secs: &str, fps: Option<&str>, role: Role) {
    use ob_net_proto::codec::{FrameReader, decode_control, decode_datagram, encode_control, encode_datagram};
    use ob_net_proto::*;
    let JoinTarget::Direct(code) = parse_room(jc) else { die("not the server's join code") };
    let secs: u64 = secs.parse().unwrap_or_else(|_| die("bad seconds"));
    let fps: u64 = fps.map_or(60, |f| f.parse().unwrap_or_else(|_| die("bad fps")));
    let game = game.map(|g| ob_net_proto::game_code::GameCode::parse(g).unwrap_or_else(|_| die("bad game code")).bits());
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().expect("runtime");
    rt.block_on(async move {
        let (ep, conn) = match ob_net::connect_raw(&code, None, Duration::from_secs(15)).await {
            Ok(c) => c,
            Err(e) => die(&format!("connect: {e}")),
        };
        let (mut send, mut recv) = conn.open_bi().await.unwrap_or_else(|e| die(&format!("stream: {e}")));
        let frame = |m: &ClientMsg| encode_control(m).unwrap_or_else(|_| die("encode"));
        // Every probe runs as process 1 in its container: a random name, so the room takes them all.
        let mut r = [0u8; 2];
        getrandom::fill(&mut r).unwrap_or_else(|_| die("no randomness"));
        let profile = Profile { name: format!("probe{}", u16::from_le_bytes(r)), car: 2, color: 0x336699 };
        let mut first = frame(&ClientMsg::Hello { version: PROTOCOL_VERSION, build: "rv-probe".into() });
        first.extend(frame(&match game {
            None => ClientMsg::CreateGame {
                profile,
                setup: LobbySetup {
                    name: "Relay case".into(),
                    race: RaceSetup { mode: RaceMode::Sprint, track: 4001, laps: 1, options: 0 },
                    max_players: 8,
                    access: Access::Code,
                },
                features: features::THIS_BUILD,
            },
            Some(code) => ClientMsg::JoinGame { target: GameTarget::Code { code }, profile, features: features::THIS_BUILD },
        }));
        send.write_all(&first).await.unwrap_or_else(|e| die(&format!("write: {e}")));
        let mut frames = FrameReader::new();
        let mut buf = vec![0u8; 8192];
        let start = Instant::now();
        let end = start + Duration::from_secs(secs);
        let mut pose_hz = 30u64;
        let mut compact = false;
        let mut joined = false;
        let mut ended = String::from("stayed");
        let mut got: std::collections::BTreeMap<u32, u64> = Default::default();
        let (mut sent, mut seq) = (0u64, 0u16);
        let frame_dt = Duration::from_micros(1_000_000 / fps.max(1));
        let mut next_frame = Instant::now();
        let mut last_pose: Option<Instant> = None;
        let mut next_ping = Instant::now();
        // The longest chat line (two-byte characters): the largest message a game sends in a room.
        let big = ClientMsg::Chat { text: "é".repeat(limits::CHAT_CHARS) };
        'outer: loop {
            let now = Instant::now();
            if now >= end && joined {
                break;
            }
            if now >= start + Duration::from_secs(secs + 20) {
                ended = "no-join".into();
                break;
            }
            if joined && role != Role::Silent && now >= next_ping {
                let b = encode_datagram(&DatagramUp::ClockPing { id: sent as u16, client_us: 0 }).expect("ping");
                let _ = conn.send_datagram(b.into());
                next_ping = now + Duration::from_millis(if role == Role::Flood { 100 } else { 500 });
            }
            if joined && role == Role::Race && now >= next_frame {
                next_frame += frame_dt;
                let gap = Duration::from_secs_f64(0.95 / pose_hz as f64);
                if last_pose.is_none_or(|l| now.duration_since(l) >= gap) {
                    last_pose = Some(now);
                    let t = start.elapsed().as_secs_f32();
                    let p = Pose { seq, sent_us: start.elapsed().as_micros() as u32, position: [60.0 * t, 0.0, 0.0], velocity: [60.0, 0.0, 0.0], orientation: [0.0, 0.0, 0.0, 1.0], speed: 60.0, ..Pose::default() };
                    seq = seq.wrapping_add(1);
                    let up = if compact { DatagramUp::PoseQ(PackedPose::pack(&p)) } else { DatagramUp::Pose(p) };
                    if let Ok(b) = encode_datagram(&up) {
                        let _ = conn.send_datagram(b.into());
                        sent += 1;
                    }
                }
            }
            if joined && role == Role::Flood && now >= next_frame {
                // Every 5 ms a valid pose with every field filled (the server takes 37 a second), every 70 ms the longest
                // chat line (within the control rate): about 6.5 kB/s that the message limits let through.
                next_frame += Duration::from_millis(5);
                let v = 999.25f32;
                let p = Pose {
                    seq,
                    sent_us: u32::MAX - u32::from(seq),
                    epoch: 200,
                    position: [v, -v, v],
                    velocity: [512.5, -400.25, 300.75],
                    orientation: [0.5, 0.5, 0.5, 0.5],
                    spin: [1.25, -1.5, 0.75],
                    steer: 0.3,
                    throttle: 0.9,
                    brake: 0.1,
                    rpm: 7000.5,
                    speed: 61.5,
                    gear: 4,
                    ..Pose::default()
                };
                seq = seq.wrapping_add(1);
                let _ = conn.send_datagram(encode_datagram(&DatagramUp::Pose(p)).expect("pose").into());
                sent += 1;
                if seq % 14 == 0 && send.write_all(&frame(&big)).await.is_err() {
                    ended = "closed".into();
                    break;
                }
            }
            let wait = tokio::time::sleep(Duration::from_millis(2));
            tokio::select! {
                _ = wait => {}
                r = recv.read(&mut buf) => match r {
                    Ok(Some(n)) => {
                        frames.push(&buf[..n]);
                        while let Ok(Some(f)) = frames.next_frame() {
                            match decode_control::<ServerMsg>(&f) {
                                Ok(ServerMsg::Hello { pose_hz: hz, features: offered, .. }) => {
                                    pose_hz = u64::from(hz.max(1));
                                    compact = offered & features::COMPACT_POSE != 0;
                                }
                                Ok(ServerMsg::Joined { player, .. }) => {
                                    joined = true;
                                    println!("JOINED player={player}");
                                }
                                Ok(ServerMsg::GameCreated { code, .. }) => {
                                    let text = ob_net_proto::game_code::GameCode::new(code).map(|c| c.text()).unwrap_or_default();
                                    println!("GAME code={text}");
                                }
                                Ok(ServerMsg::GameRefused(why)) => {
                                    println!("CREATE-REFUSED {why:?}");
                                    ended = format!("refused-{why:?}");
                                    break 'outer;
                                }
                                Ok(ServerMsg::Refused(why)) => {
                                    ended = format!("refused-{why:?}");
                                    break 'outer;
                                }
                                Ok(ServerMsg::Kicked(why)) => {
                                    ended = format!("kicked-{why:?}");
                                    println!("KICKED {why:?} after {} ms", start.elapsed().as_millis());
                                }
                                _ => {}
                            }
                        }
                    }
                    _ => {
                        if ended == "stayed" {
                            ended = "closed".into();
                        }
                        break;
                    }
                },
                d = conn.read_datagram() => match d {
                    Ok(b) => {
                        match decode_datagram::<DatagramDown>(&b) {
                            Ok(DatagramDown::Pose { player, .. }) => *got.entry(player).or_default() += 1,
                            Ok(DatagramDown::PoseBatch(batch)) => {
                                for c in batch.0 {
                                    *got.entry(c.player).or_default() += 1;
                                }
                            }
                            _ => {}
                        }
                    }
                    Err(_) => {
                        if ended == "stayed" {
                            ended = "closed".into();
                        }
                        break;
                    }
                },
            }
        }
        let st = conn.stats();
        let secs_run = start.elapsed().as_secs_f64();
        println!(
            "ROOM-STATS sent={sent} got={} up_bytes={} down_bytes={} secs={secs_run:.1} end={ended}",
            got.iter().map(|(p, n)| format!("{p}:{n}")).collect::<Vec<_>>().join(","),
            st.udp_tx.bytes,
            st.udp_rx.bytes,
        );
        let _ = send.write_all(&frame(&ClientMsg::Leave)).await;
        conn.close(0u32.into(), b"");
        let _ = tokio::time::timeout(Duration::from_millis(500), ep.wait_idle()).await;
    });
}

/// Each simulated player is a client with its own socket and runtime, a few open files each: 256 of them pass the
/// 1024 a shell usually allows. The soft limit is raised to the hard one (unix; nothing else changes).
fn raise_open_files() {
    #[cfg(unix)]
    // SAFETY: getrlimit and setrlimit with a valid pointer to a local rlimit.
    unsafe {
        let mut r = libc::rlimit { rlim_cur: 0, rlim_max: 0 };
        if libc::getrlimit(libc::RLIMIT_NOFILE, &mut r) == 0 && r.rlim_cur < r.rlim_max {
            r.rlim_cur = r.rlim_max;
            libc::setrlimit(libc::RLIMIT_NOFILE, &r);
        }
    }
}

/// The CPU seconds (user and system) the server's own thread has used so far, from `/proc` (Linux only; `None`
/// elsewhere). The server runs its rooms and worlds on one thread named `ob-server` (`Server::start`).
fn server_thread_cpu_s() -> Option<f64> {
    let ticks = std::process::Command::new("getconf")
        .arg("CLK_TCK")
        .output()
        .ok()
        .and_then(|o| String::from_utf8_lossy(&o.stdout).trim().parse::<f64>().ok())
        .unwrap_or(100.0);
    for t in std::fs::read_dir("/proc/self/task").ok()?.flatten() {
        if std::fs::read_to_string(t.path().join("comm")).ok()?.trim() != "ob-server" {
            continue;
        }
        let stat = std::fs::read_to_string(t.path().join("stat")).ok()?;
        // After the name's closing parenthesis: state is field 3, utime 14 and stime 15.
        let rest: Vec<&str> = stat.rsplit_once(')')?.1.split_whitespace().collect();
        let (u, k): (f64, f64) = (rest.get(11)?.parse().ok()?, rest.get(12)?.parse().ok()?);
        return Some((u + k) / ticks);
    }
    None
}

/// A world server of its own on loopback, then [`world`] against it (#770's measure, #793's 256 players and
/// instances: one machine, real QUIC).
fn world_local(n: &str, secs: &str, spacing: &str, cap: &str, capacity: Option<&str>, instances: &str) {
    let players: usize = n.parse().ok().filter(|n| *n > 0).unwrap_or_else(|| die("bad count"));
    let cap: u32 = cap.parse().unwrap_or_else(|_| die("bad cap"));
    let capacity: usize = capacity.map_or(Some(players), |c| c.parse().ok().filter(|c| *c > 0)).unwrap_or_else(|| die("bad capacity"));
    let instances: usize = instances.parse().ok().filter(|n| *n > 0).unwrap_or_else(|| die("bad instances"));
    if capacity.saturating_mul(instances) < players {
        die("CAPACITY x INSTANCES must hold N players");
    }
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config.world = true;
    s.config.world_capacity = capacity;
    s.config.world_instances = instances;
    s.config.fit_world_players(false);
    s.config.interest.max_per_s = cap;
    // Every player comes from 127.0.0.1: the per-address limits would stop the run.
    s.max_per_ip = players + 8;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    s.discovery = None;
    let h = s.start().unwrap_or_else(|e| die(&format!("could not start: {e}")));
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST)).to_text();
    println!(
        "WORLD-LOCAL n={players} pose_cap={cap} spacing={spacing} capacity={capacity} instances={instances} server={}",
        h.local_addr()
    );
    world(&code, n, secs, "p", spacing, &server_thread_cpu_s);
    h.stop();
}

/// The simulated players of the shared-world measure (#759): real QUIC clients, one thread each (the client's own),
/// sending poses as a game in free roam does (the server's pose rate) and counting what they receive.
/// `server_cpu`: the server's CPU seconds so far, when the server runs in this process (`world-local`).
fn world(code: &str, n: &str, secs: &str, prefix: &str, spacing: &str, server_cpu: &dyn Fn() -> Option<f64>) {
    use ob_net::{Client, ClientEvent, ClientOptions, WorldJoin};
    use ob_net_proto::{Pose, ServerMsg};
    use std::collections::{BTreeMap, BTreeSet};
    let jc = JoinCode::parse(code).unwrap_or_else(|e| die(&format!("bad join code: {e}")));
    let n: usize = n.parse().ok().filter(|n| *n > 0).unwrap_or_else(|| die("bad count"));
    let secs: u64 = secs.parse().ok().filter(|s| *s > 0).unwrap_or_else(|| die("bad seconds"));
    let spacing: f32 = spacing.parse().ok().filter(|s: &f32| s.is_finite() && *s >= 0.0).unwrap_or_else(|| die("bad spacing"));
    struct Bot {
        c: Client,
        me: Option<u32>,
        instance: u16,
        count: u16,
        capacity: u16,
        known: BTreeSet<u32>,
        posed: BTreeSet<u32>,
        poses: u64,
    }
    // One after another: a server counts every try of its code's secret per address while it runs (three under way
    // from one address lock it out, ob_net::pake), and these players share one router's address.
    let enter = |i: usize| -> Bot {
            let opts = ClientOptions { build: "world-probe".into(), connect_timeout: Duration::from_secs(20), ..ClientOptions::default() };
            let join = WorldJoin {
                profile: ob_net_proto::Profile { name: format!("{prefix}{i}"), car: 2, color: 0x3366AA },
                resume: None,
                instance: None,
            };
            let c = Client::connect_world(&jc, join, opts).unwrap_or_else(|e| die(&format!("client {i}: {e}")));
            Bot { c, me: None, instance: 0, count: 0, capacity: 0, known: BTreeSet::new(), posed: BTreeSet::new(), poses: 0 }
    };
    let mut bots: Vec<Bot> = vec![enter(0)];
    let start = Instant::now();
    let warm = Duration::from_secs(3);
    let mut base: Option<(Instant, Vec<ob_net::NetStats>)> = None;
    let mut cpu0: Option<f64> = None;
    // Entering is one player after another: give big worlds the time it takes (a quarter second each).
    let enter_limit = Duration::from_secs(60) + Duration::from_millis(250 * n as u64);
    let mut all_in: Option<Instant> = None;
    let mut reported: Option<Instant> = None;
    let mut base_poses = vec![0u64; n];
    loop {
        let t = start.elapsed();
        if bots.len() < n && bots.last().is_some_and(|b| b.me.is_some()) {
            bots.push(enter(bots.len()));
        }
        for (i, b) in bots.iter_mut().enumerate() {
            for e in b.c.poll_events() {
                match e {
                    ClientEvent::Msg(ServerMsg::Joined { player, .. }) => b.me = Some(player),
                    ClientEvent::Msg(ServerMsg::World(u)) => {
                        b.instance = u.instance;
                        b.count = u.count;
                        b.capacity = u.capacity;
                        b.known.extend(u.players.iter().map(|p| p.id));
                        for l in &u.left {
                            b.known.remove(l);
                        }
                    }
                    ClientEvent::Msg(ServerMsg::Refused(r)) => die(&format!("player {i} refused: {r:?}")),
                    ClientEvent::Pose { player, .. } => {
                        b.posed.insert(player);
                        b.poses += 1;
                    }
                    ClientEvent::Closed(why) => die(&format!("player {i} closed: {why}")),
                    _ => {}
                }
            }
            if b.me.is_some() {
                // Up and down a 400 m lane at 20 m/s, each player in its own lane (no trigonometry: the checks keep
                // standard math out of the code, ob_core::detmath). The game's world is Z up: the lanes lie in X and Y.
                let d = (t.as_secs_f32() * 20.0 + i as f32 * 37.0) % 800.0;
                let (y, v) = if d < 400.0 { (d, 20.0) } else { (800.0 - d, -20.0) };
                let pose = Pose {
                    activity: ob_net_proto::Activity::FreeRoam,
                    position: [i as f32 * spacing, y, 0.0],
                    velocity: [0.0, v, 0.0],
                    orientation: [0.0, 0.0, 0.0, 1.0],
                    throttle: 0.6,
                    rpm: 4000.0,
                    speed: 20.0,
                    gear: 3,
                    ..Pose::default()
                };
                b.c.send_pose(pose);
            }
        }
        if base.is_none() {
            if bots.len() < n || bots.iter().any(|b| b.me.is_none()) {
                if t > enter_limit {
                    die(&format!("not every player entered the world in {} s", enter_limit.as_secs()));
                }
            } else if all_in.get_or_insert_with(Instant::now).elapsed() >= warm {
                // The warm-up runs from the last player's entry: everybody has heard of everybody by then.
                base = Some((Instant::now(), bots.iter().map(|b| b.c.stats()).collect()));
                base_poses = bots.iter().map(|b| b.poses).collect();
                cpu0 = server_cpu();
            }
        }
        if let Some(at) = reported {
            // Stay a few seconds after the report, so a probe beside this one measures a full world to its end.
            if at.elapsed() >= Duration::from_secs(5) {
                for b in &bots {
                    b.c.close();
                }
                std::thread::sleep(Duration::from_millis(300));
                return;
            }
        } else if let Some((at, b0)) = &base {
            if at.elapsed() >= Duration::from_secs(secs) {
                let span = at.elapsed().as_secs_f64();
                let (mut down, mut up, mut poses, mut down_max, mut poses_max) = (0f64, 0f64, 0f64, 0f64, 0f64);
                for (i, b) in bots.iter().enumerate() {
                    let s = b.c.stats();
                    let (d, p) = ((s.bytes_received - b0[i].bytes_received) as f64, (b.poses - base_poses[i]) as f64);
                    down += d;
                    up += (s.bytes_sent - b0[i].bytes_sent) as f64;
                    poses += p;
                    down_max = down_max.max(d);
                    poses_max = poses_max.max(p);
                }
                let per = |x: f64| x / n as f64 / span;
                let mut inst: BTreeMap<u16, usize> = BTreeMap::new();
                for b in &bots {
                    *inst.entry(b.instance).or_default() += 1;
                }
                // Every player knows as many as its instance holds, and has had poses from each of the others.
                let full = bots.iter().all(|b| {
                    b.known.len() == usize::from(b.count) && b.known.iter().all(|k| Some(*k) == b.me || b.posed.contains(k))
                });
                println!(
                    "WORLD n={n} secs={span:.1} instances={:?} capacity={} count_seen={}..{} down_bytes_per_player_s={:.0} up_bytes_per_player_s={:.0} poses_in_per_player_s={:.1} down_bytes_most_s={:.0} poses_in_most_s={:.1}",
                    inst,
                    bots[0].capacity,
                    bots.iter().map(|b| b.count).min().unwrap_or(0),
                    bots.iter().map(|b| b.count).max().unwrap_or(0),
                    per(down),
                    per(up),
                    per(poses),
                    down_max / span,
                    poses_max / span
                );
                if let (Some(c0), Some(c1)) = (cpu0, server_cpu()) {
                    let load = std::fs::read_to_string("/proc/loadavg").unwrap_or_default();
                    let pct = (c1 - c0) / span * 100.0;
                    println!(
                        "WORLD-CPU server_thread_pct_of_one_core={pct:.1} per_player_pct={:.3} cpu_ms_per_player_s={:.3} cores_online={} loadavg={}",
                        pct / n as f64,
                        (c1 - c0) * 1000.0 / span / n as f64,
                        std::thread::available_parallelism().map_or(0, |p| p.get()),
                        load.split_whitespace().take(3).collect::<Vec<_>>().join(",")
                    );
                }
                if full {
                    println!("WORLD-OK every player saw the others of its instance and their poses");
                } else {
                    let seen: Vec<(usize, usize, u16)> = bots.iter().map(|b| (b.known.len(), b.posed.len(), b.count)).collect();
                    println!("WORLD-MISSING (known, posed, count) per player: {seen:?}");
                }
                reported = Some(Instant::now());
            }
        }
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// A lobby game that answers the local network's question on `port` for `secs` seconds (as the game's host does: the same
/// answer function, the same limiter).
fn lan_host(port: &str, secs: &str) {
    use ob_net::discovery::{self, AnswerLimiter, LanGame, LanPhase};
    let port: u16 = port.parse().unwrap_or_else(|_| die("PORT"));
    let secs: u64 = secs.parse().unwrap_or_else(|_| die("SECONDS"));
    let sock = discovery::bind_answering(port).unwrap_or_else(|e| die(&format!("cannot answer on {port}: {e}")));
    sock.set_read_timeout(Some(Duration::from_millis(200))).ok();
    let game = LanGame {
        name: "Probe Sprint".into(),
        mode: ob_net_proto::RaceMode::Sprint,
        track: 1,
        racers: 1,
        max_players: 4,
        phase: LanPhase::Waiting,
        access: ob_net_proto::Access::Open,
    };
    let room = ob_net::RoomId::from_bits(7);
    let mut limiter = AnswerLimiter::new(Instant::now());
    println!("LAN-HOST ready on {}", sock.local_addr().map(|a| a.to_string()).unwrap_or_default());
    let end = Instant::now() + Duration::from_secs(secs);
    let mut buf = [0u8; discovery::READ_LEN];
    let mut answered = 0u32;
    while Instant::now() < end {
        let Ok((n, from)) = sock.recv_from(&mut buf) else { continue };
        if let Some(a) = discovery::answer(&buf[..n], from, room, Some(&game), port, &mut limiter, Instant::now()) {
            let _ = sock.send_to(&a, from);
            answered += 1;
            println!("LAN-ASKED {from}");
        }
    }
    println!("LAN-HOST answered {answered}");
}

/// Asks like the LAN Lobby's Refresh, once a second for `secs` seconds, and says what it found.
fn lan_find(port: &str, secs: &str) {
    let port: u16 = port.parse().unwrap_or_else(|_| die("PORT"));
    let secs: u64 = secs.parse().unwrap_or_else(|_| die("SECONDS"));
    let end = Instant::now() + Duration::from_secs(secs);
    let mut best = 0usize;
    loop {
        match ob_net::discovery::find_games(port, Duration::from_millis(1_000)) {
            Ok(found) => {
                for g in &found {
                    println!("LAN-FOUND {} {}", g.addr, g.game.name);
                }
                best = best.max(found.len());
            }
            Err(e) => println!("LAN-FIND-ERROR {e}"),
        }
        if Instant::now() >= end || best > 0 {
            break;
        }
    }
    println!("LAN-FOUND-COUNT {best}");
}
