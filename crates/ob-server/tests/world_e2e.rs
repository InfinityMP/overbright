//! The shared world room (#759) over real QUIC on loopback: three games enter a world whose instances take two, the
//! third overflows into instance 2, poses flow inside an instance only, the lobby's list shows both instances, and the
//! world goes on when its first player leaves. Loopback only.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, WorldJoin};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::collections::BTreeSet;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn start(config: ServerConfig) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    // Client and server share this process: a stall of it stops both, and the server's 500 ms wait for a closing
    // connection would end "closed by the server". Patience for the test; the product's defaults are not touched.
    ob_net::set_test_idle(Some(Duration::from_secs(600)));
    s.config = ServerConfig { close_wait_us: 10_000_000, close_linger_us: 300_000, ..config };
    s.max_per_ip = 32;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

struct Bot {
    c: Client,
    me: Option<u32>,
    instance: u16,
    count: u16,
    known: BTreeSet<u32>,
    posed: BTreeSet<u32>,
    msgs: Vec<ServerMsg>,
}

impl Bot {
    fn enter(code: &JoinCode, name: &str) -> Bot {
        let opts = ClientOptions { build: "test".into(), ..ClientOptions::default() };
        let join = WorldJoin { profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None, instance: None };
        let c = Client::connect_world(code, join, opts).expect("client starts");
        Bot { c, me: None, instance: 0, count: 0, known: BTreeSet::new(), posed: BTreeSet::new(), msgs: Vec::new() }
    }
    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.me = Some(player),
                ClientEvent::Msg(ServerMsg::World(u)) => {
                    self.instance = u.instance;
                    self.count = u.count;
                    self.known.extend(u.players.iter().map(|p| p.id));
                    for l in &u.left {
                        self.known.remove(l);
                    }
                }
                ClientEvent::Msg(m) => self.msgs.push(m),
                ClientEvent::Pose { player, .. } => {
                    self.posed.insert(player);
                }
                ClientEvent::Closed(why) => panic!("closed: {why}"),
                _ => {}
            }
        }
        if self.me.is_some() {
            self.c.send_pose(Pose { orientation: [0.0, 0.0, 0.0, 1.0], ..Pose::default() });
        }
    }
}

fn wait(bots: &mut [Bot], secs: u64, pred: impl Fn(&[Bot]) -> bool) -> bool {
    // A budget of steps, not of wall time: a gap over 250 ms between two looks (the process was not run) counts as that.
    let mut left = Duration::from_secs(secs);
    let mut last = Instant::now();
    while !left.is_zero() {
        let now = Instant::now();
        left = left.saturating_sub(now.duration_since(last).min(Duration::from_millis(250)));
        last = now;
        for b in bots.iter_mut() {
            b.poll();
        }
        if pred(bots) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    false
}

#[test]
fn games_enter_the_world_overflow_and_see_only_their_instance() {
    let cfg = ServerConfig { world: true, world_capacity: 2, world_instances: 4, ..ServerConfig::default() };
    let (h, code) = start(cfg);
    let mut bots = vec![Bot::enter(&code, "Ann")];
    assert!(wait(&mut bots, 15, |b| b[0].me.is_some()), "Ann entered");
    bots.push(Bot::enter(&code, "Bo"));
    assert!(wait(&mut bots, 15, |b| b[1].me.is_some()), "Bo entered");
    bots.push(Bot::enter(&code, "Cy"));
    assert!(wait(&mut bots, 15, |b| b[2].me.is_some()), "Cy entered");
    assert_eq!([bots[0].instance, bots[1].instance, bots[2].instance], [1, 1, 2], "Cy overflowed into instance 2");
    // Ann and Bo see each other's poses; Cy, alone in instance 2, sees nobody's.
    let (a, b) = (bots[0].me.unwrap(), bots[1].me.unwrap());
    assert!(wait(&mut bots, 10, |x| x[0].posed.contains(&b) && x[1].posed.contains(&a)), "poses inside instance 1");
    assert!(bots[2].posed.is_empty(), "no pose crosses instances: {:?}", bots[2].posed);
    assert_eq!((bots[0].count, bots[2].count), (2, 1));
    // The lobby's list, asked from inside the world.
    bots[2].c.send(ClientMsg::WorldList);
    let list = ServerMsg::Worlds {
        capacity: 2,
        instances: vec![WorldInstance { instance: 1, players: 2 }, WorldInstance { instance: 2, players: 1 }],
    };
    assert!(wait(&mut bots, 10, |x| x[2].msgs.contains(&list)), "the list: {:?}", bots[2].msgs);
    // Ann (the first) leaves: Bo stays in the world, told she left; no room state ever came.
    let ann = bots.remove(0);
    ann.c.close();
    assert!(wait(&mut bots, 10, |x| x[0].count == 1 && !x[0].known.contains(&a)), "Bo heard Ann leave");
    assert!(bots.iter().all(|b| b.msgs.iter().all(|m| !matches!(m, ServerMsg::Room(_)))));
    drop(h);
}

#[test]
fn a_game_server_runs_no_world() {
    let (_h, code) = start(ServerConfig::default());
    let mut bots = vec![Bot::enter(&code, "Ann")];
    let refused = |b: &[Bot]| b[0].msgs.contains(&ServerMsg::Refused(RefuseReason::NoWorld));
    let mut left = Duration::from_secs(15);
    let mut last = Instant::now();
    // The refusal closes the connection: poll until the refusal arrived, then stop before the close panics the bot.
    while !left.is_zero() && !refused(&bots) {
        let now = Instant::now();
        left = left.saturating_sub(now.duration_since(last).min(Duration::from_millis(250)));
        last = now;
        for e in bots[0].c.poll_events() {
            if let ClientEvent::Msg(m) = e {
                bots[0].msgs.push(m);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    assert!(refused(&bots), "{:?}", bots[0].msgs);
}
