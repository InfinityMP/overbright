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
/// A wrong value names the setting, the value and what it takes, in one line; it used to print the whole help.
#[test]
fn a_wrong_value_is_named_in_one_line() {
    let f = dir("value").join("lobby.conf");
    for (line, want) in [
        ("max-players = abc", "line 2: max-players: 'abc' is not a value it takes: a whole number"),
        ("admin-undo-minutes = 0", "line 2: admin-undo-minutes: '0' is not a value it takes: minutes, 1 to 1440"),
        ("traffic = \"some\"", "line 2: traffic: 'some' is not a value it takes: shared, ghost or local"),
    ] {
        std::fs::write(&f, format!("# a server\n{line}\n")).unwrap();
        let out = bin().args(["--config", f.to_str().unwrap(), "--check-config"]).output().unwrap();
        let e = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{e}");
        assert!(e.contains(want) && e.contains(f.to_str().unwrap()) && e.lines().count() == 1, "{line}: {e}");
    }
    for (args, want) in [
        (&["--port", "x"][..], "ob-server: port: 'x' is not a value it takes: a port number"),
        (&["--max-channels"][..], "--max-channels needs a value"),
        (&["--bogus"][..], "unknown option --bogus"),
    ] {
        let out = bin().args(args).output().unwrap();
        let e = String::from_utf8_lossy(&out.stderr);
        assert_eq!(out.status.code(), Some(2), "{e}");
        assert!(e.contains(want) && e.lines().count() == 1, "{args:?}: {e}");
    }
    let help = bin().arg("--help").output().unwrap();
    assert!(String::from_utf8_lossy(&help.stderr).contains("--max-players"));
}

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

/// One server for lobby, world, challenges and rankings (#991): `store` in a lobby server's config turns verified
/// play on at the lobby's own address; without it that address says it has no challenges.
#[test]
fn a_store_turns_challenges_and_rankings_on_at_the_lobbys_address() {
    for with in [true, false] {
        let d = dir(if with { "one-server" } else { "lobby-only" });
        let conf = d.join("s.conf");
        let mut text = format!("port = 0\nbind = 127.0.0.1\nworld\nidentity = {}\n", d.join("server.id").display());
        if with {
            text += &format!("store = {}\n", d.join("runs.sqlite").display());
        }
        std::fs::write(&conf, &text).unwrap();
        let check = bin().args(["--config", conf.to_str().unwrap(), "--check-config"]).output().unwrap();
        let t = String::from_utf8_lossy(&check.stdout);
        let want = if with { "challenges and rankings: on" } else { "challenges and rankings: off" };
        assert!(t.contains(want), "{t}");
        assert!(!d.join("runs.sqlite").exists(), "--check-config opens nothing");
        let mut child = bin().args(["--config", conf.to_str().unwrap()]).stdout(Stdio::piped()).stderr(Stdio::null()).spawn().unwrap();
        let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
        let (mut addr, mut said_on) = (None, false);
        for l in lines.by_ref().take(40) {
            let l = l.unwrap();
            said_on |= l.starts_with("challenges and rankings: on, on this address");
            if let Some(a) = l.strip_prefix("ob-server listening on ") {
                addr = Some(a.trim().parse::<std::net::SocketAddr>().unwrap());
                break;
            }
        }
        let a = addr.expect("the server printed its address");
        let vp = ob_net::verified::probe(a, None, None, Duration::from_secs(3));
        let game = ob_net::verified::probe_game(a, None, Duration::from_secs(3));
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(said_on, with);
        assert!(matches!(game, Ok(ob_net::verified::Probe::Reached { .. })), "the lobby answers: {game:?}");
        if with {
            let Ok(ob_net::verified::Probe::Reached { cert }) = vp else { panic!("verified play answers: {vp:?}") };
            let Ok(ob_net::verified::Probe::Reached { cert: lobby }) = game else { unreachable!() };
            assert_eq!(cert, lobby, "the same certificate");
            assert!(d.join("runs.sqlite").exists());
        } else {
            assert!(matches!(vp, Err(ob_net::verified::VpError::NotOffered)), "{vp:?}");
        }
    }
}
