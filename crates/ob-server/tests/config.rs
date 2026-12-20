//! `ob-server --config` (#782): the sample file starts a real server whose answers show the settings, a mistake is a
//! plain error with its line, and `--check-config` says what would run. Loopback only.
use ob_net_proto::features;
use std::io::{BufRead, BufReader};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::time::Duration;

fn dir(name: &str) -> PathBuf {
    let d = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("config").join(name);
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ob-server"));
    c.env("RUST_LOG", "warn");
    c
}

#[test]
fn the_sample_file_is_accepted_as_it_is() {
    let sample = concat!(env!("CARGO_MANIFEST_DIR"), "/../../deploy/server/ob-server-lobby.conf");
    let out = bin().args(["--config", sample, "--check-config"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let t = String::from_utf8_lossy(&out.stdout);
    assert!(t.contains("config: ok") && t.contains("game rooms: off") && t.contains("3 per address (10 minute lockout)"), "{t}");
}

#[test]
fn every_setting_is_read_and_the_command_line_wins() {
    let d = dir("all");
    let bans = d.join("bans.txt");
    std::fs::write(&bans, "# bans\n0123-4567-89ab-cdef spam\n").unwrap();
    let conf = d.join("a.conf");
    std::fs::write(
        &conf,
        format!(
            "port = 0\nbind = 127.0.0.1\nname = Night Run\ngame-rooms\nworld\nworld-capacity = 12\nworld-instances = 2\nmax-games = 5\n\
             rooms-per-address = 1\nmax-players = 20\nroom-capacity = 6\ncountdown = 15\nno-query = off\nchat-burst = 3\nchat-window-secs = 6\n\
             chat-ban-file = {}\nchat-ban = fedc-ba98-7654-3210\ntries-per-address = 4\nlockout-minutes = 7\nconnections-per-address = 5\n\
             handshake-burst = 9\nhandshakes-per-minute = 20\ngame-code-misses = 6\ngame-lockout-minutes = 3\n",
            bans.display()
        ),
    )
    .unwrap();
    let out = bin().args(["--config", conf.to_str().unwrap(), "--check-config", "--max-players", "30"]).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let t = String::from_utf8_lossy(&out.stdout);
    for want in [
        "players: at most 30 at once, 6 in a room",
        "chat: 3 lines per 6 s per player; 2 key(s) banned from chat",
        "join code tries: 4 per address (7 minute lockout), 5 connections open per address, 9 handshakes in a burst then 20 a minute",
        "game rooms: on, 5 at most, 1 per address; 6 wrong game codes lock an address out for 3 minutes",
        "shared world: on, 12 players per instance, 2 instances at most",
    ] {
        assert!(t.contains(want), "missing {want:?} in\n{t}");
    }
}

#[test]
fn mistakes_are_plain_errors() {
    let d = dir("bad");
    let conf = d.join("bad.conf");
    std::fs::write(&conf, "port = 27020\nwrold\n").unwrap();
    let out = bin().args(["--config", conf.to_str().unwrap(), "--check-config"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 2: unknown setting 'wrold'"));
    std::fs::write(d.join("bans.txt"), "not-a-key\n").unwrap();
    std::fs::write(&conf, format!("chat-ban-file = {}\n", d.join("bans.txt").display())).unwrap();
    let out = bin().args(["--config", conf.to_str().unwrap(), "--check-config"]).output().unwrap();
    assert_eq!(out.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&out.stderr).contains("line 1: 'not-a-key' is not a key fingerprint"));
}

/// The smoke case: a server started from a config file answers the server-info query with what the file says.
#[test]
fn a_server_started_from_a_file_answers_with_its_settings() {
    let d = dir("smoke");
    let conf = d.join("s.conf");
    std::fs::write(&conf, "port = 0\nbind = 127.0.0.1\nname = Night Run\ngame-rooms\nworld\nmax-players = 20\nidentity = ".to_string() + d.join("server.id").to_str().unwrap() + "\n").unwrap();
    let mut child = bin().args(["--config", conf.to_str().unwrap()]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    let mut addr = None;
    for l in lines.by_ref().take(10) {
        let l = l.unwrap();
        if let Some(a) = l.strip_prefix("ob-server listening on ") {
            addr = Some(a.trim().parse::<std::net::SocketAddr>().unwrap());
            break;
        }
    }
    let result = addr.map(|a| ob_net::query::ask(a, Duration::from_secs(3)));
    let _ = child.kill();
    let _ = child.wait();
    let (answer, _) = result.expect("the server printed its address").expect("answered");
    assert_eq!(answer.info.name.as_deref(), Some("Night Run"));
    assert_eq!(answer.info.max_players, 20);
    assert!(answer.info.features & features::GAME_ROOMS != 0 && answer.info.features & features::WORLD != 0);
    assert!(d.join("server.id.secret").exists());
}

#[test]
fn the_command_line_comes_after_the_file() {
    let d = dir("expand");
    let f = d.join("a.conf");
    std::fs::write(&f, "port = 1\nworld\n").unwrap();
    let out = ob_server::config::expand(vec!["--config".into(), f.display().to_string(), "--port".into(), "2".into()]).unwrap();
    assert_eq!(out, ["--port", "1", "--world", "--port", "2"]);
    assert!(ob_server::config::expand(vec!["--config".into(), d.join("missing").display().to_string()]).unwrap_err().contains("cannot read"));
}
