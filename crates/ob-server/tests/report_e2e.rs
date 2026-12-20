//! The report hook sends nothing unless a Report is pressed (#761), traced at the socket: a real server over QUIC on
//! loopback with reports on (a file and a relay address, both watched), games that chat, flood and send hostile text.
//! The relay's listening socket records every connection made to it; the report file is watched for being made. Only
//! a report handed to the sink (what a pressed Report queues) reaches either, once, with the reported key and its
//! lines only.

use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::*;
use ob_server::report::{ChatReport, ReportConfig, ReportSink, ReportUrl, ReportedLine};
use ob_server::{Server, ServerConfig, ServerHandle};
use std::io::Read;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// A relay that records every connection and the bytes it got, and answers 204.
struct Relay {
    addr: SocketAddr,
    seen: Arc<Mutex<Vec<String>>>,
}

impl Relay {
    fn start() -> Relay {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = l.local_addr().unwrap();
        let seen: Arc<Mutex<Vec<String>>> = Arc::default();
        let s = seen.clone();
        std::thread::spawn(move || {
            for c in l.incoming() {
                let Ok(mut c) = c else { continue };
                c.set_read_timeout(Some(Duration::from_secs(2))).ok();
                let mut buf = Vec::new();
                let mut b = [0u8; 4096];
                // Read the head and the body the Content-Length names.
                loop {
                    match c.read(&mut b) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => buf.extend_from_slice(&b[..n]),
                    }
                    let t = String::from_utf8_lossy(&buf);
                    if let Some(i) = t.find("\r\n\r\n") {
                        let len = t[..i]
                            .lines()
                            .find_map(|l| l.strip_prefix("Content-Length: "))
                            .and_then(|v| v.trim().parse::<usize>().ok())
                            .unwrap_or(0);
                        if buf.len() >= i + 4 + len {
                            break;
                        }
                    }
                }
                use std::io::Write;
                let _ = c.write_all(b"HTTP/1.1 204 No Content\r\nContent-Length: 0\r\n\r\n");
                s.lock().unwrap().push(String::from_utf8_lossy(&buf).into_owned());
            }
        });
        Relay { addr, seen }
    }
    fn url(&self) -> ReportUrl {
        ReportUrl::parse(&format!("http://{}/ob-report", self.addr)).unwrap()
    }
    fn connections(&self) -> Vec<String> {
        self.seen.lock().unwrap().clone()
    }
}

fn dir(name: &str) -> std::path::PathBuf {
    let d = std::path::PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("report_e2e-{name}-{}", std::process::id()));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start(config: ServerConfig) -> (ServerHandle, JoinCode) {
    let mut s = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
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
    fn join(code: &JoinCode, name: &str) -> Bot {
        let opts = ClientOptions { build: "test".into(), chat: true, ..ClientOptions::default() };
        let req = JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None };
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
    fn lines(&self) -> usize {
        self.msgs.iter().filter(|m| matches!(m, ServerMsg::Chat { .. })).count()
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
fn chat_with_reports_on_sends_nothing_until_a_report_is_pressed() {
    let relay = Relay::start();
    let d = dir("nothing");
    let log = d.join("reports.jsonl");
    let reports = ReportConfig { log: Some(log.clone()), url: Some(relay.url()), lines: 5 };
    let (h, code) = start(ServerConfig { reports: reports.clone(), ..ServerConfig::default() });
    let mut a = Bot::join(&code, "ann");
    assert!(wait(&mut [&mut a], 20, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob");
    assert!(wait(&mut [&mut a, &mut b], 20, |x| x.iter().all(|b| b.player.is_some())));
    // Ordinary lines, a flood past the allowance, and text the client cleans (control characters, wrong glyphs).
    assert!(a.c.chat("hello"));
    assert!(b.c.chat("hi ann"));
    for i in 0..20 {
        a.c.chat(&format!("flood {i}"));
    }
    b.c.chat("bell\u{7} \u{202E}rtl \u{1F600} ^caret");
    b.c.chat(&"long ".repeat(100));
    assert!(wait(&mut [&mut a, &mut b], 10, |x| x[1].lines() >= 5 && x[0].msgs.iter().any(|m| matches!(m, ServerMsg::ChatRefused(ChatRefusal::TooFast)))));
    std::thread::sleep(Duration::from_millis(800));
    assert!(relay.connections().is_empty(), "no connection was made to the relay: {:?}", relay.connections());
    assert!(!log.exists(), "the report file was not made");
    a.c.close();
    b.c.close();
    h.stop();
    assert!(relay.connections().is_empty() && !log.exists(), "nor at the server's stop");
}

#[test]
fn a_pressed_report_reaches_the_file_and_the_relay_once_with_the_key_and_lines_only() {
    let relay = Relay::start();
    let d = dir("pressed");
    let log = d.join("reports.jsonl");
    let cfg = ReportConfig { log: Some(log.clone()), url: Some(relay.url()), lines: 5 };
    assert!(ReportSink::start(&ReportConfig::default()).is_none(), "reports off: no sink, nothing can be written");
    let sink = ReportSink::start(&cfg).unwrap();
    std::thread::sleep(Duration::from_millis(300));
    assert!(relay.connections().is_empty() && !log.exists(), "starting the sink sends nothing");
    let r = ChatReport { key: [7; 32], lines: vec![ReportedLine { secs_before: 4, text: "rude words".into() }] };
    sink.push(r.clone());
    let end = Instant::now() + Duration::from_secs(10);
    while relay.connections().is_empty() && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(300));
    let seen = relay.connections();
    assert_eq!(seen.len(), 1, "one connection for one report");
    assert!(seen[0].starts_with("POST /ob-report HTTP/1.1\r\n"), "{}", seen[0]);
    let body = seen[0].split("\r\n\r\n").nth(1).unwrap();
    let file = std::fs::read_to_string(&log).unwrap();
    assert_eq!(file.lines().count(), 1);
    assert_eq!(file.trim_end(), body, "the same report in both");
    // Only the report's own fields (the time is when it was written).
    let expect_tail = format!(
        ",\"key\":\"{}\",\"fingerprint\":\"{}\",\"lines\":[{{\"secs_before\":4,\"text\":\"rude words\"}}]}}",
        "07".repeat(32),
        ob_net::player_key::fingerprint_of(&[7; 32])
    );
    assert!(body.starts_with("{\"chat_report\":1,\"time\":") && body.ends_with(&expect_tail), "{body}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(&log).unwrap().permissions().mode() & 0o777, 0o600, "readable by the server's user only");
    }
}

/// The game's Report (`ClientMsg::ChatReport`, version 6) over QUIC: a server with reports on offers `REPORT`; chat alone
/// writes nothing; one Report writes exactly one report (the reported key's lines only, never the reporter's), a second
/// Report of the same key writes nothing more; a reporter that reports itself writes nothing. A server with reports off
/// offers no `REPORT` and its games cannot send one.
#[test]
fn the_report_message_writes_exactly_one_report_and_only_when_pressed() {
    let relay = Relay::start();
    let d = dir("message");
    let log = d.join("reports.jsonl");
    let reports = ReportConfig { log: Some(log.clone()), url: Some(relay.url()), lines: 5 };
    let (h, code) = start(ServerConfig { reports, ..ServerConfig::default() });
    let mut a = Bot::join(&code, "ann");
    assert!(wait(&mut [&mut a], 20, |x| x[0].player.is_some()));
    let mut b = Bot::join(&code, "bob");
    assert!(wait(&mut [&mut a, &mut b], 20, |x| x.iter().all(|b| b.player.is_some())));
    assert_ne!(a.c.server_features() & features::REPORT, 0, "the server offers REPORT");
    assert!(a.c.reports_on() && b.c.reports_on(), "both games took it");
    let bob = b.player.unwrap();
    let ann = a.player.unwrap();
    // The chat keys are proven after the join; lines go out once they are.
    let said = |bot: &mut Bot, text: &str| {
        let end = Instant::now() + Duration::from_secs(10);
        while Instant::now() < end {
            bot.c.chat(text);
            std::thread::sleep(Duration::from_millis(300));
            bot.poll();
            if bot.msgs.iter().any(|m| matches!(m, ServerMsg::Chat { text: t, .. } if t == text)) {
                return;
            }
        }
        panic!("the line {text:?} never came back");
    };
    said(&mut a, "hello bob");
    said(&mut b, "rude words");
    said(&mut b, "more rude words");
    // No press: nothing written, no connection to the relay.
    std::thread::sleep(Duration::from_millis(600));
    assert!(relay.connections().is_empty() && !log.exists(), "chat alone sends nothing");
    // Reporting itself writes nothing either.
    assert!(a.c.report(ann));
    std::thread::sleep(Duration::from_millis(600));
    assert!(relay.connections().is_empty() && !log.exists(), "a report of oneself is dropped");
    // The press: one report.
    assert!(a.c.report(bob));
    let end = Instant::now() + Duration::from_secs(10);
    while (relay.connections().is_empty() || !log.exists()) && Instant::now() < end {
        std::thread::sleep(Duration::from_millis(20));
    }
    std::thread::sleep(Duration::from_millis(600));
    let file = std::fs::read_to_string(&log).expect("the report was written");
    assert_eq!(file.lines().count(), 1, "exactly one report: {file}");
    assert_eq!(relay.connections().len(), 1, "posted once");
    assert!(file.contains("\"text\":\"rude words\"") && file.contains("\"text\":\"more rude words\""), "{file}");
    assert!(!file.contains("hello bob") && !file.contains("ann") && !file.contains("bob\""), "only the reported key's lines: {file}");
    // The same key again within ten minutes: nothing more.
    assert!(a.c.report(bob));
    std::thread::sleep(Duration::from_millis(800));
    assert_eq!(std::fs::read_to_string(&log).unwrap().lines().count(), 1, "a key is reported once");
    assert_eq!(relay.connections().len(), 1);
    // Never answered: no message came back to the reporter for any of the three.
    a.poll();
    assert!(!a.msgs.iter().any(|m| matches!(m, ServerMsg::Error(_) | ServerMsg::ChatRefused(_))), "{:?}", a.msgs);
    a.c.close();
    b.c.close();
    h.stop();

    // Reports off: no REPORT offered, the game's Report sends nothing.
    let (h, code) = start(ServerConfig::default());
    let mut c = Bot::join(&code, "cy");
    assert!(wait(&mut [&mut c], 20, |x| x[0].player.is_some()));
    assert_eq!(c.c.server_features() & features::REPORT, 0, "reports off: the bit is not offered");
    assert!(!c.c.reports_on() && !c.c.report(1), "nothing to send");
    c.c.close();
    h.stop();
}
