//! One server for lobby, world, challenges and rankings (#991): a lobby server with verified play beside it answers
//! both on one address. Two players join the lobby, each takes a challenge (a time trial's attempt, a run, its
//! verdict), and both read the same board from the same address. A lobby server without it says "no challenges"
//! (the handshake's own answer, not a timeout); the stand-alone verified-play server keeps working as before.
//! Over real QUIC on loopback; the verify worker is a stand-in that takes the run's finish time.

use ob_net::player_key::PlayerKey;
use ob_net::verified::{VpConnection, VpError, connect};
use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest, ServerIdentity};
use ob_net_proto::verified::{CarClass, Mark, RunState, attempt_word};
use ob_net_proto::{Profile, ServerMsg};
use ob_server::run_store::RunStore;
use ob_server::trials::Catalog;
use ob_server::verified::{Trials, VerifiedDoor, VerifiedHandle, VerifiedServer, Verifier, VpConfig};
use ob_server::{Server, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;
use std::time::{Duration, Instant};

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);
const WAIT: Duration = Duration::from_secs(5);
/// 2026-12-16, an hour in.
const NOW: i64 = 20_803 * 86_400 + 3600;
const TRIAL: &str = "tt-4701-f.c3";

/// The verify worker's stand-in: a run is re-driven to the time on its `T` line (identical, finished).
struct Takes;

impl Verifier for Takes {
    fn queue(&self, run: Vec<u8>, _settings: String, done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool {
        let text = String::from_utf8_lossy(&run).into_owned();
        let ms = text.lines().find_map(|l| l.strip_prefix("T ")).and_then(|v| v.parse::<u32>().ok());
        std::thread::spawn(move || {
            done(ob_verify::Report {
                verdict: ob_verify::Verdict::Identical,
                ticks: 100,
                outcome: Some(ob_verify::Outcome {
                    finished: ms.is_some(),
                    time: ms.map(|m| m as f32 / 1000.0),
                    place: 1,
                    best: None,
                    laps: vec![],
                }),
                root: Some(42),
            })
        });
        true
    }
}

fn catalog() -> Catalog {
    Catalog {
        routes: vec![(4701, true), (4001, true)],
        classes: vec![
            CarClass { class: 2, cars: vec!["RX8".into()] },
            CarClass { class: 3, cars: vec!["240SX".into()] },
        ],
        seed: [7; 32],
        laps: 1,
        settings: String::new(),
    }
}

fn relaxed() -> VpConfig {
    VpConfig { connect_burst: 1000, connects_per_minute: 60_000, ..VpConfig::default() }
}

/// Verified play started beside a lobby server with `identity`.
fn beside(identity: &ServerIdentity, cfg: VpConfig) -> (VerifiedHandle, VerifiedDoor) {
    let mut v = VerifiedServer::new(SocketAddr::new(LO, 0));
    v.identity = Some(identity.clone());
    v.config = cfg;
    v.trials = Some(Trials { catalog: catalog(), config: Default::default(), verifier: Arc::new(Takes) });
    v.clock = Some(Arc::new(|| NOW));
    v.start_beside(RunStore::in_memory(cfg.store).unwrap()).expect("verified play starts")
}

/// A lobby server on loopback; with `door`, verified play on its socket too.
fn lobby(identity: ServerIdentity, door: Option<VerifiedDoor>, limits: ob_net::Limits) -> ServerHandle {
    let mut s = Server::new(SocketAddr::new(LO, 0));
    s.identity = Some(identity);
    s.discovery = Some(0);
    s.max_per_ip = 32;
    s.limits = limits;
    s.verified = door;
    s.start().expect("server starts")
}

fn loopback_limits() -> ob_net::Limits {
    ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() }
}

fn rt() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap()
}

/// A player in the lobby: joined until the server's room state names it.
fn join(code: &JoinCode, name: &str) -> Client {
    let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
    let req = JoinRequest { room: "Lobby".into(), profile: Profile { name: name.into(), car: 2, color: 0x336699 }, resume: None };
    let c = Client::connect(code, req, opts).expect("client starts");
    let end = Instant::now() + Duration::from_secs(20);
    while Instant::now() < end {
        for e in c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Room(r)) if r.players.iter().any(|p| p.profile.name == name) => {
                    return c;
                }
                ClientEvent::Closed(why) => panic!("{name} could not join: {why}"),
                _ => {}
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    panic!("{name} did not join the lobby");
}

fn run(token: &[u8; 32], seed: u32, ms: u32) -> Vec<u8> {
    let mut t = format!(
        "OBSIM 1 schema=ob.run/1.2 mode=race seed=5 race=tt-4701-f track=4701 laps=1 car=240SX math=1 build=0.12.0 inputs=1 {}\n",
        attempt_word(token)
    );
    for i in 0..50u32 {
        t.push_str(&format!("I {i} 0.016666668 1 0 0 {}\n", (i * seed) % 7));
    }
    t.push_str(&format!("T {ms}\nEND finish\n"));
    t.into_bytes()
}

async fn open(addr: SocketAddr, h: &ServerHandle) -> VpConnection {
    connect(addr, Some(h.fingerprint()), None, WAIT).await.expect("verified play answers on the lobby's address")
}

/// One player's challenge: the trial is listed, an attempt taken, the run submitted and verified.
async fn challenge(addr: SocketAddr, h: &ServerHandle, key: &PlayerKey, name: &str, seed: u32, ms: u32) {
    let mut c = open(addr, h).await;
    c.sign_in(key, name).await.unwrap();
    let (_, trials) = c.trials().await.unwrap();
    assert!(trials.iter().any(|t| t.id == TRIAL), "{trials:?}");
    let (token, _) = c.start_attempt(TRIAL).await.unwrap();
    let receipt = c.submit_run(key, &run(&token, seed, ms)).await.unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    loop {
        match c.run_status(&receipt.hash).await.unwrap() {
            RunState::Verified { ms: got, .. } => {
                assert_eq!(got, u64::from(ms));
                break;
            }
            RunState::Queued if Instant::now() < end => tokio::time::sleep(Duration::from_millis(20)).await,
            other => panic!("{name}'s run: {other:?}"),
        }
    }
    c.close().await;
}

#[test]
fn one_server_two_players_lobby_then_a_challenge_then_the_same_board() {
    let identity = ServerIdentity::generate().unwrap();
    let (v, door) = beside(&identity, relaxed());
    let h = lobby(identity, Some(door), loopback_limits());
    let addr = h.local_addr();
    let code = h.join_code(LO);
    // The lobby: both players in the same room.
    let ann = join(&code, "Ann");
    let bob = join(&code, "Bob");
    assert_eq!(h.players(), 2);
    let (ka, kb) = (PlayerKey::generate().unwrap(), PlayerKey::generate().unwrap());
    rt().block_on(async {
        challenge(addr, &h, &ka, "Ann", 1, 61_500).await;
        challenge(addr, &h, &kb, "Bob", 2, 59_250).await;
        // Both read the board from the same address and see the same rows.
        let mut boards = Vec::new();
        for (k, n) in [(&ka, "Ann"), (&kb, "Bob")] {
            let mut c = open(addr, &h).await;
            c.sign_in(k, n).await.unwrap();
            boards.push(c.board(TRIAL).await.unwrap());
            c.close().await;
        }
        assert_eq!(boards[0], boards[1], "both players see the same board");
        let rows: Vec<(u32, &str, u64)> = boards[0].iter().map(|r| (r.place, r.name.as_str(), r.ms)).collect();
        assert_eq!(rows, vec![(1, "Bob", 59_250), (2, "Ann", 61_500)]);
        assert!(boards[0].iter().all(|r| r.mark == Mark::Verified));
    });
    // Verified play never reached the room: the lobby still holds its two players and nobody else.
    assert_eq!(h.players(), 2);
    assert_eq!(v.shared().store().players().unwrap(), 2);
    drop((ann, bob));
    h.stop();
    v.stop();
}

#[test]
fn a_lobby_server_without_it_says_it_has_no_challenges() {
    let h = lobby(ServerIdentity::generate().unwrap(), None, loopback_limits());
    let t = Instant::now();
    let got = rt().block_on(connect(h.local_addr(), Some(h.fingerprint()), None, WAIT));
    assert!(matches!(got, Err(VpError::NotOffered)), "{:?}", got.err());
    assert!(t.elapsed() < Duration::from_secs(3), "the handshake says so at once, it does not time out");
    assert_eq!(VpError::NotOffered.to_string(), "This server has no challenges.");
    // The game's own protocol on that server is unchanged.
    let c = join(&h.join_code(LO), "Ann");
    drop(c);
    h.stop();
}

#[test]
fn the_stand_alone_verified_server_is_unchanged_and_answers_no_lobby() {
    let mut v = VerifiedServer::new(SocketAddr::new(LO, 0));
    v.config = relaxed();
    let h = v.start(RunStore::in_memory(relaxed().store).unwrap()).unwrap();
    let key = PlayerKey::generate().unwrap();
    rt().block_on(async {
        let mut c = connect(h.local_addr(), Some(h.fingerprint()), None, WAIT).await.unwrap();
        assert!(c.sign_in(&key, "Ann").await.unwrap());
        c.close().await;
    });
    // A game's join there is refused by the handshake, as before.
    let code = JoinCode { addr: h.local_addr(), auth: ob_net::Auth::Fingerprint(h.fingerprint()) };
    let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
    let req = JoinRequest { room: "Lobby".into(), profile: Profile { name: "Ann".into(), car: 2, color: 0 }, resume: None };
    let c = Client::connect(&code, req, opts).unwrap();
    let end = Instant::now() + Duration::from_secs(20);
    let mut closed = false;
    while Instant::now() < end && !closed {
        closed = c.poll_events().into_iter().any(|e| matches!(e, ClientEvent::Closed(_)));
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(closed, "a verified-play server does not take a game's join");
    h.stop();
}

/// The limits stay both services' own: verified play's per-address rate refuses on the shared socket as on its own,
/// and a player's challenges do not use up the lobby's handshakes (an admitted one is given back), so the lobby
/// still takes that player after more challenge connections than its burst.
#[test]
fn each_service_keeps_its_own_limits_on_the_shared_socket() {
    let identity = ServerIdentity::generate().unwrap();
    let vp = VpConfig { connect_burst: 3, connects_per_minute: 1, ..VpConfig::default() };
    let (v, door) = beside(&identity, vp);
    let lobby_limits = ob_net::Limits { handshake_burst: 4, handshakes_per_minute: 1, ..ob_net::Limits::default() };
    let h = lobby(identity, Some(door), lobby_limits);
    let addr = h.local_addr();
    rt().block_on(async {
        // Verified play's burst of three, then its own refusal.
        for _ in 0..3 {
            open(addr, &h).await.close().await;
        }
        let fourth = connect(addr, Some(h.fingerprint()), None, Duration::from_secs(3)).await;
        assert!(fourth.is_err(), "verified play's rate holds on the shared socket");
    });
    // Three admitted challenge connections were given back; the refused one is charged: the lobby's burst of four
    // still has three handshakes for the game's own joins.
    let code = h.join_code(LO);
    let a = join(&code, "Ann");
    drop(a);
    h.stop();
    v.stop();
}
