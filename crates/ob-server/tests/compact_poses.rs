//! Compact poses (#795) are negotiated, never required: a 0.15 or 0.16 game at this server and this game at a 0.15 or
//! 0.16 server exchange full poses as before, in one room with players that use compact ones. Real QUIC, loopback only.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, quinn};
use ob_net_proto::codec::{decode_control, decode_datagram, encode_control, encode_datagram};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// The bits a 0.16 build knows.
const BITS_016: u32 = 511;

fn start(compact_poses: bool) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    ob_net::set_test_idle(Some(Duration::from_secs(600)));
    s.config = ServerConfig { compact_poses, ..ServerConfig::default() };
    s.max_per_ip = 32;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

fn profile(name: &str) -> Profile {
    Profile { name: name.into(), car: 1, color: 0 }
}

/// A pose with values that are no whole number of the compact steps, so a full one can be told from a compact one.
fn pose(x: f32) -> Pose {
    Pose { position: [x, 0.123_45, 7.000_3], orientation: [0.0, 0.0, 0.0, 1.0], rpm: 3001.0, ..Pose::default() }
}

fn exact(p: &Pose) -> bool {
    p.rpm == 3001.0 && p.position[1] == 0.123_45
}

fn close(p: &Pose) -> bool {
    (p.rpm - 3001.0).abs() <= 1.0 && (p.position[1] - 0.123_45).abs() < 0.0011 && (p.position[2] - 7.0).abs() < 0.0015
}

struct New {
    c: Client,
    me: Option<u32>,
    got: Vec<(u32, Pose)>,
}

impl New {
    fn join(code: &JoinCode, name: &str) -> New {
        let join = JoinRequest { room: "r".into(), profile: profile(name), resume: None };
        let c =
            Client::connect(code, join, ClientOptions { build: "test".into(), ..ClientOptions::default() }).unwrap();
        New { c, me: None, got: Vec::new() }
    }
    fn step(&mut self, x: f32) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.me = Some(player),
                ClientEvent::Pose { player, pose, .. } => self.got.push((player, pose)),
                ClientEvent::Closed(why) => panic!("closed: {why}"),
                _ => {}
            }
        }
        if self.me.is_some() {
            self.c.send_pose(pose(x));
        }
    }
}

/// What the 0.16 game on the wire saw: its number, its datagrams as they came.
#[derive(Default)]
struct Old {
    me: Option<u32>,
    datagrams: Vec<Vec<u8>>,
}

/// A 0.16 game by its bytes: joins with the bits it knows, sends full poses and keeps every datagram.
fn old_game(code: JoinCode, stop: Arc<AtomicBool>) -> (Arc<Mutex<Old>>, std::thread::JoinHandle<()>) {
    let seen: Arc<Mutex<Old>> = Arc::default();
    let out = seen.clone();
    let t = std::thread::spawn(move || {
        let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
        rt.block_on(async move {
            let (_ep, conn): (_, quinn::Connection) =
                ob_net::connect_raw(&code, None, Duration::from_secs(15)).await.expect("connects");
            let (mut send, mut recv) = conn.open_bi().await.unwrap();
            let mut first = encode_control(&ClientMsg::Hello { version: 6, build: "ob 0.16.0".into() }).unwrap();
            let join = ClientMsg::Join { room: "r".into(), profile: profile("Old"), resume: None, features: BITS_016 };
            first.extend(encode_control(&join).unwrap());
            send.write_all(&first).await.unwrap();
            let (mut frames, mut buf) = (FrameReader::new(), vec![0u8; 8192]);
            let mut every = tokio::time::interval(Duration::from_millis(35));
            while !stop.load(Ordering::Relaxed) {
                tokio::select! {
                    _ = every.tick() => {
                        if out.lock().unwrap().me.is_some() {
                            let _ = conn.send_datagram(encode_datagram(&DatagramUp::Pose(pose(300.0))).unwrap().into());
                        }
                    }
                    r = recv.read(&mut buf) => {
                        frames.push(&buf[..r.unwrap().expect("the server keeps the 0.16 game")]);
                        while let Ok(Some(f)) = frames.next_frame() {
                            match decode_control::<ServerMsg>(&f).unwrap() {
                                ServerMsg::Joined { player, .. } => out.lock().unwrap().me = Some(player),
                                ServerMsg::Refused(why) => panic!("the 0.16 game was refused: {why:?}"),
                                _ => {}
                            }
                        }
                    }
                    d = conn.read_datagram() => out.lock().unwrap().datagrams.push(d.unwrap().to_vec()),
                }
            }
        });
    });
    (seen, t)
}

fn until(what: &str, mut step: impl FnMut() -> bool) {
    let mut left = Duration::from_secs(20);
    let mut last = Instant::now();
    while !step() {
        let now = Instant::now();
        left = left.saturating_sub(now.duration_since(last).min(Duration::from_millis(250)));
        last = now;
        assert!(!left.is_zero(), "timed out: {what}");
        std::thread::sleep(Duration::from_millis(5));
    }
}

#[test]
fn a_016_game_and_new_games_share_a_room_on_this_server() {
    let (h, code) = start(true);
    let stop = Arc::new(AtomicBool::new(false));
    let (old, thread) = old_game(code.clone(), stop.clone());
    until("the 0.16 game joins", || old.lock().unwrap().me.is_some());
    let (mut a, mut b) = (New::join(&code, "Ann"), New::join(&code, "Bo"));
    let from = |n: &New, id: Option<u32>| n.got.iter().filter(|g| Some(g.0) == id).count();
    until("everybody sees everybody", || {
        a.step(100.0);
        b.step(200.0);
        let o = old.lock().unwrap();
        from(&a, b.me) > 5 && from(&a, o.me) > 5 && from(&b, a.me) > 5 && from(&b, o.me) > 5 && o.datagrams.len() > 20
    });
    assert_ne!(a.c.features() & features::COMPACT_POSE, 0, "the new games use compact poses");
    assert!(a.got.iter().chain(&b.got).all(|g| close(&g.1) && !exact(&g.1)), "and get everybody's compact");
    // Everything the 0.16 game was sent it can read: the datagrams it knows only, and both players in them.
    let o = old.lock().unwrap();
    let mut players = std::collections::BTreeSet::new();
    for d in &o.datagrams {
        match decode_datagram::<DatagramDown>(d).unwrap() {
            DatagramDown::Pose { player, pose } => {
                assert!(close(&pose));
                players.insert(player);
            }
            DatagramDown::PoseBatch(_) => panic!("a 0.16 game was sent a compact pose"),
            _ => {}
        }
    }
    assert_eq!(players, [a.me.unwrap(), b.me.unwrap()].into());
    drop(o);
    stop.store(true, Ordering::Relaxed);
    thread.join().expect("the 0.16 game ran to its end");
    drop(h);
}

#[test]
fn a_new_game_speaks_full_poses_to_a_server_without_the_bit() {
    let (h, code) = start(false);
    let (mut a, mut b) = (New::join(&code, "Ann"), New::join(&code, "Bo"));
    until("both see each other", || {
        a.step(100.0);
        b.step(200.0);
        a.got.len() > 5 && b.got.len() > 5
    });
    assert_eq!(a.c.server_features() & features::COMPACT_POSE, 0);
    assert_eq!(a.c.features() & features::COMPACT_POSE, 0);
    // To the bit what was sent: neither the way up nor the way down was compact.
    assert!(a.got.iter().chain(&b.got).all(|g| exact(&g.1)));
    drop(h);
}
