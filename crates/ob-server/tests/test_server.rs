//! The test server (#783): version pinning (a build not under test is refused with words naming the build wanted) and
//! the reset notice (a stop shows the connected players the notice a wipe left). Loopback only.
use ob_net::{Client, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::*;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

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

fn join(code: &JoinCode, build: &str) -> Client {
    let opts = ClientOptions { build: build.into(), ..ClientOptions::default() };
    let req = JoinRequest { room: "r".into(), profile: Profile { name: "Tester".into(), car: 2, color: 1 }, resume: None };
    Client::connect(code, req, opts).expect("client starts")
}

/// Polls until `pick` finds something in an event, or 8 s pass.
fn wait<T>(c: &mut Client, mut pick: impl FnMut(&ClientEvent) -> Option<T>) -> Option<T> {
    let end = Instant::now() + Duration::from_secs(8);
    while Instant::now() < end {
        for e in c.poll_events() {
            if let Some(t) = pick(&e) {
                return Some(t);
            }
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    None
}

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("test_server").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
fn only_the_builds_under_test_get_in_and_the_others_are_told_which() {
    let cfg = ServerConfig { accept_builds: vec!["0.14.0-t1".into(), "0.14.0-t2".into()], ..ServerConfig::default() };
    let (h, code) = start(cfg);
    // A build under test joins.
    let mut ok = join(&code, "0.14.0-t2");
    assert!(wait(&mut ok, |e| matches!(e, ClientEvent::Msg(ServerMsg::Joined { .. })).then_some(())).is_some(), "the pinned build joins");
    // Another build is refused, in words that name the builds wanted and its own.
    let mut bad = join(&code, "0.13.9");
    let words = wait(&mut bad, |e| match e {
        ClientEvent::Msg(ServerMsg::Refused(RefuseReason::Other(t))) => Some(t.clone()),
        _ => None,
    })
    .expect("the other build is refused with words");
    assert!(words.contains("0.14.0-t1 or 0.14.0-t2") && words.contains("0.13.9") && words.contains("test server"), "{words}");
    // A build string no game could show is not echoed back, and the words still name the builds wanted.
    let mut odd = join(&code, &"x".repeat(110));
    let words = wait(&mut odd, |e| match e {
        ClientEvent::Msg(ServerMsg::Refused(RefuseReason::Other(t))) => Some(t.clone()),
        _ => None,
    })
    .expect("refused");
    assert!(words.contains("0.14.0-t1") && !words.contains("xxxxx") && words.chars().count() <= limits::TEXT_CHARS, "{words}");
    h.stop();
}

#[test]
fn a_server_with_no_pin_takes_every_build() {
    let (h, code) = start(ServerConfig::default());
    let mut c = join(&code, "whatever");
    assert!(wait(&mut c, |e| matches!(e, ClientEvent::Msg(ServerMsg::Joined { .. })).then_some(())).is_some());
    h.stop();
}

#[test]
fn the_reset_notice_reaches_the_connected_players_when_the_server_stops() {
    let d = dir("notice");
    let note = d.join("reset-notice.txt");
    std::fs::write(&note, "Test server reset: your profile there is gone. Join again.\nsecond line is ignored\n").unwrap();
    let (h, code) = start(ServerConfig { reset_notice_file: Some(note), ..ServerConfig::default() });
    let mut c = join(&code, "t");
    assert!(wait(&mut c, |e| matches!(e, ClientEvent::Msg(ServerMsg::Joined { .. })).then_some(())).is_some());
    h.stop();
    let why = wait(&mut c, |e| match e {
        ClientEvent::Msg(ServerMsg::Kicked(KickReason::Other(t))) => Some(t.clone()),
        _ => None,
    })
    .expect("the player is shown the notice");
    assert_eq!(why, "Test server reset: your profile there is gone. Join again.");
}

#[test]
fn a_missing_or_unshowable_notice_leaves_the_usual_words() {
    let d = dir("nonotice");
    for (name, text) in [("missing", None), ("empty", Some("")), ("control", Some("a\u{7}b")), ("emoji", Some("reset \u{1F600}"))] {
        let cfg = ServerConfig { reset_notice_file: Some(d.join(name)), ..ServerConfig::default() };
        if let Some(t) = text {
            std::fs::write(d.join(name), t).unwrap();
        }
        assert_eq!(cfg.reset_notice(), None, "{name}");
    }
}

#[test]
fn the_smoke_case_passes_on_a_test_server_and_names_the_wanted_build_when_pinned_out() {
    use ob_server::smoke::{self, Outcome};
    let cfg = ServerConfig { countdown_us: 2_000_000, accept_builds: vec!["0.14.0-t1".into()], ..ServerConfig::default() };
    let (h, code) = start(cfg);
    let steps = smoke::run(&code, "0.14.0-t1");
    let lines: Vec<String> = steps.iter().map(|s| s.line()).collect();
    assert!(smoke::passed(&steps), "{lines:#?}");
    let names: Vec<&str> = steps.iter().map(|s| s.name).collect();
    assert_eq!(names, ["connect", "lobby", "lobby-ready", "chat", "race", "challenge", "leave"]);
    // The challenge step is a printed skip, never a pass.
    assert!(matches!(&steps[5].outcome, Outcome::Skip(d) if d.contains("#778")), "{lines:#?}");
    // A build that is not under test stops at the first step with the server's words.
    let steps = smoke::run(&code, "0.13.9");
    assert!(!smoke::passed(&steps));
    assert_eq!(steps.len(), 1);
    assert!(matches!(&steps[0].outcome, Outcome::Fail(d) if d.contains("0.14.0-t1") && d.contains("test server")), "{:?}", steps[0]);
    h.stop();
}
