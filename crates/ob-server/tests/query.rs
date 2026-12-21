//! The server-info query (#758) against a real server on loopback: the answer's content, the size rule on the wire,
//! silence for everything that is not a padded question, the rate limit per address, the operator's switches, and
//! that QUIC joins on the same port are not disturbed. Loopback only.

use ob_net::{Client, ClientEvent, ClientOptions, JoinRequest};
use ob_net_proto::query::*;
use ob_net_proto::codec::{decode_control, encode_control};
use ob_net_proto::*;
use ob_server::{QueryLimits, Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

fn start(config: ServerConfig, limits: QueryLimits) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = config;
    s.discovery = None;
    s.query_limits = limits;
    s.start().expect("server starts")
}

fn sock() -> UdpSocket {
    let s = UdpSocket::bind("127.0.0.1:0").unwrap();
    s.set_read_timeout(Some(Duration::from_millis(400))).unwrap();
    s
}

/// Sends `d`, waits a moment, returns what came back (if anything).
fn ask_raw(s: &UdpSocket, to: SocketAddr, d: &[u8]) -> Option<Vec<u8>> {
    s.send_to(d, to).unwrap();
    let mut buf = [0u8; 2048];
    s.recv_from(&mut buf).ok().map(|(n, _)| buf[..n].to_vec())
}

fn question(nonce: u8) -> Vec<u8> {
    encode_question(&Question { version: PROTOCOL_VERSION, nonce: [nonce; 8] })
}

#[test]
fn a_question_gets_the_servers_protocol_values() {
    let cfg = ServerConfig { max_players: 12, name: Some("Night Run".into()), ..ServerConfig::default() };
    let h = start(cfg, QueryLimits::default());
    let s = sock();
    let r = ask_raw(&s, h.local_addr(), &question(7)).expect("answered");
    let a = decode_answer(&r).unwrap();
    assert_eq!(a.nonce, [7; 8]);
    assert_eq!(
        a.info,
        ServerInfo { version: PROTOCOL_VERSION, features: features::THIS_BUILD & !features::GAME_ROOMS & !features::WORLD & !features::HUB & !features::REPORT, players: 0, max_players: 12, name: Some("Night Run".into()) }
    );
    // The answer says the features this server offers: game rooms (#762), the shared world (#759) and the Server Lobby (#772) only when it runs
    // them, chat reports (#761) only when its operator named a place for them.
    let reports = ob_server::report::ReportConfig { log: Some(std::env::temp_dir().join("never-written.jsonl")), ..Default::default() };
    let h2 = start(ServerConfig { game_rooms: true, world: true, hub: true, reports, ..ServerConfig::default() }, QueryLimits::default());
    let r2 = ask_raw(&s, h2.local_addr(), &question(8)).expect("answered");
    assert_eq!(decode_answer(&r2).unwrap().info.features, features::THIS_BUILD);
    h2.stop();
    assert_ne!(a.info.features & features::SERVER_QUERY, 0);
    assert!(r.len() <= question(7).len());
    h.stop();
}

/// The answer says the features the server offers, as its hello does: a server run with `--no-chat` does not claim
/// chat (#758).
#[test]
fn the_answer_says_only_the_features_the_server_offers() {
    let h = start(ServerConfig { chat: false, ..ServerConfig::default() }, QueryLimits::default());
    let s = sock();
    let a = decode_answer(&ask_raw(&s, h.local_addr(), &question(9)).expect("answered")).unwrap();
    assert_eq!(a.info.features & features::CHAT, 0, "a server without chat does not claim it");
    assert_ne!(a.info.features & features::SERVER_QUERY, 0);
    assert_eq!(a.info.features, ServerConfig { chat: false, ..ServerConfig::default() }.offered_features());
    h.stop();
}

#[test]
fn the_asking_side_finds_a_server_and_reports_it_unreachable_when_it_is_not() {
    let h = start(ServerConfig::default(), QueryLimits::default());
    let (a, rtt) = ob_net::query::ask(h.local_addr(), Duration::from_secs(2)).expect("answered");
    assert_eq!(a.info.version, PROTOCOL_VERSION);
    assert_eq!(a.info.name, None);
    assert!(rtt < Duration::from_secs(1));
    let gone = h.local_addr();
    h.stop();
    let t = Instant::now();
    assert!(matches!(ob_net::query::ask(gone, Duration::from_millis(600)), Err(ob_net::query::QueryFailure::NoAnswer)));
    assert!(t.elapsed() < Duration::from_secs(3));
}

#[test]
fn the_answer_is_never_larger_than_the_question_on_the_wire() {
    let cfg = ServerConfig { name: Some("\u{ff}".repeat(limits::ROOM_CHARS)), ..ServerConfig::default() };
    // Every size asks one question: the limit must not be what makes this pass.
    let h = start(cfg, QueryLimits { burst: 1000.0, per_sec: 1000.0, ..QueryLimits::default() });
    let s = sock();
    for len in [QUERY_MIN_LEN, QUERY_MIN_LEN + 1, 200, QUERY_MAX_LEN] {
        let mut q = question(1);
        q.resize(len, 0);
        let r = ask_raw(&s, h.local_addr(), &q).expect("answered");
        assert!(r.len() <= q.len(), "{} > {}", r.len(), q.len());
        assert!(decode_answer(&r).is_ok());
    }
    // Under the padded length: no answer, however the bytes are cut.
    let q = question(2);
    for len in [0, 1, 7, 15, 40, QUERY_MIN_LEN - 1] {
        assert_eq!(ask_raw(&s, h.local_addr(), &q[..len]), None, "a question of {len} bytes was answered");
    }
    h.stop();
}

#[test]
fn what_is_not_a_question_gets_no_answer_and_does_not_hurt() {
    let h = start(ServerConfig::default(), QueryLimits::default());
    let s = sock();
    let good = question(3);
    let mut bad: Vec<Vec<u8>> = Vec::new();
    let mut m = good.clone();
    m[1] = b'X';
    bad.push(m); // magic
    let mut m = good.clone();
    m[6] = 9;
    bad.push(m); // kind
    let mut m = good.clone();
    m[50] = 1;
    bad.push(m); // padding
    let mut m = good.clone();
    m[0] = REPLY_BYTE;
    bad.push(m); // an answer is not a question
    let mut m = good.clone();
    m.resize(QUERY_MAX_LEN + 1, 0);
    bad.push(m); // too long
    bad.push(vec![0x30; 96]);
    bad.push(vec![0xC0; 200]); // not ours: QUIC's to refuse
    for b in &bad {
        assert_eq!(ask_raw(&s, h.local_addr(), b), None);
    }
    // None of it used the allowance: the good question still gets through.
    assert!(ask_raw(&s, h.local_addr(), &good).is_some());
    h.stop();
}

#[test]
fn an_address_is_rate_limited_and_others_are_not() {
    let h = start(ServerConfig::default(), QueryLimits { burst: 3.0, per_sec: 0.2, ..QueryLimits::default() });
    let s = sock();
    s.set_read_timeout(Some(Duration::from_millis(150))).unwrap();
    let answered = (0..8u8).filter(|i| ask_raw(&s, h.local_addr(), &question(*i)).is_some()).count();
    assert_eq!(answered, 3);
    // Another source address (the local network has more than one loopback address on Linux) is not held back.
    if let Ok(other) = UdpSocket::bind("127.0.0.2:0") {
        other.set_read_timeout(Some(Duration::from_millis(400))).unwrap();
        assert!(ask_raw(&other, h.local_addr(), &question(9)).is_some());
    }
    h.stop();
}

#[test]
fn the_operator_can_turn_the_query_off_and_the_bit_goes_with_it() {
    let h = start(ServerConfig { server_query: false, ..ServerConfig::default() }, QueryLimits::default());
    let s = sock();
    assert_eq!(ask_raw(&s, h.local_addr(), &question(1)), None);
    // The server's hello does not offer the bit either.
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let hello = rt.block_on(async {
        let (_ep, conn) = ob_net::connect_raw(&code, None, Duration::from_secs(5)).await.unwrap();
        let (mut send, mut recv) = conn.open_bi().await.unwrap();
        let hello = ClientMsg::Hello { version: PROTOCOL_VERSION, build: "test".into() };
        send.write_all(&encode_control(&hello).unwrap()).await.unwrap();
        let mut fr = FrameReader::new();
        let mut buf = [0u8; 512];
        loop {
            let n = recv.read(&mut buf).await.unwrap().unwrap();
            fr.push(&buf[..n]);
            if let Some(p) = fr.next_frame().unwrap() {
                return decode_control::<ServerMsg>(&p).unwrap();
            }
        }
    });
    match hello {
        ServerMsg::Hello { features, .. } => assert_eq!(features & features::SERVER_QUERY, 0),
        other => panic!("{other:?}"),
    }
    h.stop();
}

#[test]
fn the_player_count_follows_the_room_and_joining_still_works_beside_queries() {
    let h = start(ServerConfig::default(), QueryLimits { burst: 1000.0, per_sec: 1000.0, ..QueryLimits::default() });
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let c = Client::connect(
        &code,
        JoinRequest { room: "r".into(), profile: Profile { name: "ann".into(), car: 2, color: 0x336699 }, resume: None },
        ClientOptions { build: "test".into(), ..ClientOptions::default() },
    )
    .expect("client starts");
    let s = sock();
    let end = Instant::now() + Duration::from_secs(10);
    let mut joined = false;
    let mut seen = 0;
    while Instant::now() < end && !(joined && seen == 1) {
        for e in c.poll_events() {
            if matches!(e, ClientEvent::Msg(ServerMsg::Room(_))) {
                joined = true;
            }
        }
        if let Some(r) = ask_raw(&s, h.local_addr(), &question(4)) {
            seen = decode_answer(&r).unwrap().info.players;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    assert!(joined, "the client did not join while queries were being answered");
    assert_eq!(seen, 1);
    h.stop();
}
