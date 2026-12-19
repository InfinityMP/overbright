//! Chat (#756) over real QUIC on loopback: two games that take chat prove their keys for their own connections (the
//! TLS exporter's binding), talk, and a third game that does not take chat hears nothing. Loopback only.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::{Duration, Instant};

fn start(config: ServerConfig) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    // Any free port for the LAN discovery answers: a fixed 27021 would meet other test runs here.
    s.discovery = Some(0);
    s.config = config;
    s.max_per_ip = 32;
    s.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    let h = s.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    (h, code)
}

struct Bot {
    c: Client,
    player: Option<u32>,
    msgs: Vec<ServerMsg>,
}

impl Bot {
    fn join(code: &JoinCode, name: &str, chat: bool) -> Bot {
        let opts = ClientOptions { build: "test".into(), chat, ..ClientOptions::default() };
        let req =
            JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None };
        Bot { c: Client::connect(code, req, opts).expect("client starts"), player: None, msgs: Vec::new() }
    }
    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.player = Some(player),
                ClientEvent::Msg(m) => self.msgs.push(m),
                ClientEvent::Closed(why) => panic!("closed: {why}"),
                _ => {}
            }
        }
    }
    fn lines(&self) -> Vec<(u32, String)> {
        self.msgs
            .iter()
            .filter_map(|m| if let ServerMsg::Chat { player, text } = m { Some((*player, text.clone())) } else { None })
            .collect()
    }
}

fn wait(bots: &mut [&mut Bot], secs: u64, pred: impl Fn(&[&mut Bot]) -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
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
fn two_chat_games_talk_and_a_game_without_chat_hears_nothing() {
    let (h, code) = start(ServerConfig::default());
    // ann first: the room's first player is its host.
    let mut a = Bot::join(&code, "ann", true);
    assert!(wait(&mut [&mut a], 20, |x| x[0].player.is_some()), "ann joined");
    let (mut b, mut c) = (Bot::join(&code, "bob", true), Bot::join(&code, "cy", false));
    assert!(wait(&mut [&mut a, &mut b, &mut c], 20, |x| x.iter().all(|b| b.player.is_some())), "all joined");
    assert!(a.c.chat_on() && b.c.chat_on(), "both sides have the bit");
    assert!(!c.c.chat_on() && c.c.server_features() & features::CHAT != 0, "c keeps the server's bits, takes no chat");
    assert!(!c.c.chat("hello?"), "a client without chat sends nothing");
    // The key proof goes out right after the join; a line sent at once still finds it proven (one ordered stream).
    assert!(a.c.chat("  hi\tthere \u{202E}bob\n"));
    let pa = a.player.unwrap();
    assert!(wait(&mut [&mut a, &mut b], 10, |x| x.iter().all(|b| !b.lines().is_empty())), "the line arrived");
    assert_eq!(b.lines(), vec![(pa, "hi there bob".to_string())], "cleaned by the sender, relayed by the server");
    assert_eq!(a.lines(), b.lines());
    std::thread::sleep(Duration::from_millis(300));
    c.poll();
    assert!(c.lines().is_empty(), "the game without chat heard nothing");
    // The host mutes bob: everybody with chat sees it, bob's next line is refused.
    let pb = b.player.unwrap();
    assert!(a.c.chat_mute(pb, true));
    assert!(wait(&mut [&mut a, &mut b], 10, |x| x
        .iter()
        .all(|b| b.msgs.contains(&ServerMsg::ChatMuted { players: vec![pb] }))));
    assert!(b.c.chat("let me talk"));
    assert!(wait(&mut [&mut b], 10, |x| x[0].msgs.contains(&ServerMsg::ChatRefused(ChatRefusal::Muted))));
    std::thread::sleep(Duration::from_millis(300));
    a.poll();
    assert_eq!(a.lines().len(), 1, "the muted line reached nobody");
    a.c.close();
    b.c.close();
    c.c.close();
    h.stop();
}
