//! `ob-server admin …` end to end (#1079 L5): a server with players (two with keys, one without) and chat reports on;
//! every command of the command line through the local socket as the real program runs it, its exit codes and words,
//! `--json`, the audit lines each action wrote, `watch`, `record` (a fixture that reads back), `key new`,
//! `audit verify --from-journal`, `state repair` after the server stopped, and the SSH way through a fake `ssh` that
//! forwards a socket as OpenSSH's `-L` does (python3; no real ssh, no network).
#![cfg(unix)]

use ob_net::{Client as NetClient, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::{Profile, ServerMsg};
use ob_server::admin::socket::SocketConfig;
use ob_server::report::ReportConfig;
use ob_server::{Server, ServerConfig, ServerHandle};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::os::unix::fs::PermissionsExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{Duration, Instant};

/// A short folder of the test's own (a socket path must stay under ~100 bytes).
fn scratch(name: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    let leaf = format!("ob-cli-{}-{}-{name}", std::process::id(), N.fetch_add(1, Ordering::Relaxed));
    let bases =
        [std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), Some(PathBuf::from(env!("CARGO_TARGET_TMPDIR")))];
    for b in bases.into_iter().flatten() {
        let p = b.join(&leaf);
        if p.join("s/admin.sock").as_os_str().len() < 80 && std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    panic!("no short folder for a socket");
}

struct Setup {
    dir: PathBuf,
    state: PathBuf,
    audit: PathBuf,
}

fn start(s: &Setup) -> (ServerHandle, JoinCode) {
    // The server's log, shown with a failing test's output.
    let _ = env_logger::builder().is_test(true).filter_level(log::LevelFilter::Info).try_init();
    let mut srv = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    srv.discovery = Some(0);
    srv.config = ServerConfig {
        reports: ReportConfig { log: Some(s.dir.join("reports.jsonl")), url: None, lines: 5 },
        ..ServerConfig::default()
    };
    srv.max_per_ip = 32;
    srv.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    srv.admin_socket = Some(SocketConfig::new(s.dir.join("s").join("admin.sock")));
    let cfg = ob_server::admin::AdminConfig { state: Some(s.state.clone()), ..Default::default() };
    let a = ob_server::admin::Admin::open(cfg)
        .unwrap()
        .with_audit(Box::new(ob_server::admin::audit::AuditLog::open(&s.audit).unwrap()));
    srv.admin = Some(a);
    let h = srv.start().expect("server starts");
    let code = h.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    // One session first: the socket answers before any player joins.
    let sock = h.admin_socket().expect("the socket is open").to_string_lossy().into_owned();
    let (code_, out, err) = cli_env(&["--socket", &sock, "status"], &[], None);
    assert_eq!(code_, 0, "{out}{err}");
    (h, code)
}

/// Every thread of this test process: name, state, kernel wait and syscall (for a failure's message).
fn threads() -> String {
    let mut out = String::new();
    let Ok(dir) = std::fs::read_dir("/proc/self/task") else { return out };
    for t in dir.flatten() {
        let p = t.path();
        let r = |f: &str| std::fs::read_to_string(p.join(f)).unwrap_or_default().trim().to_string();
        let stat = r("stat");
        let state = stat.rsplit(") ").next().and_then(|x| x.split(' ').next()).unwrap_or("?").to_string();
        out += &format!(
            "  {} {} {state} wchan={} syscall={}\n",
            t.file_name().to_string_lossy(),
            r("comm"),
            r("wchan"),
            r("syscall").split(' ').next().unwrap_or("")
        );
    }
    out
}

struct Bot {
    c: NetClient,
    player: Option<u32>,
    msgs: Vec<ServerMsg>,
    closed: Option<String>,
}

impl Bot {
    fn join(code: &JoinCode, name: &str, chat: bool) -> Bot {
        let opts = ClientOptions { build: "test".into(), chat, ..ClientOptions::default() };
        let req =
            JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None };
        Bot { c: NetClient::connect(code, req, opts).expect("client starts"), player: None, msgs: vec![], closed: None }
    }
    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Msg(ServerMsg::Joined { player, .. }) => self.player = Some(player),
                ClientEvent::Msg(m) => self.msgs.push(m),
                ClientEvent::Closed(why) => self.closed = Some(why.to_string()),
                _ => {}
            }
        }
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

/// Runs the real program: `ob-server admin ARGS` with extra environment; (exit code, stdout, stderr).
fn cli_env(args: &[&str], env: &[(&str, &std::ffi::OsStr)], stdin: Option<&str>) -> (i32, String, String) {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ob-server"));
    cmd.arg("admin").args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    cmd.stdin(if stdin.is_some() { Stdio::piped() } else { Stdio::null() });
    for (k, v) in env {
        cmd.env(k, v);
    }
    let mut child = cmd.spawn().expect("ob-server runs");
    if let Some(text) = stdin {
        use std::io::Write;
        child.stdin.take().unwrap().write_all(text.as_bytes()).unwrap();
    }
    let o = child.wait_with_output().unwrap();
    (
        o.status.code().unwrap_or(-1),
        String::from_utf8_lossy(&o.stdout).into_owned(),
        String::from_utf8_lossy(&o.stderr).into_owned(),
    )
}

struct Cli {
    sock: String,
}

impl Cli {
    fn run(&self, args: &[&str]) -> (i32, String, String) {
        let mut a = vec!["--socket", self.sock.as_str()];
        a.extend_from_slice(args);
        cli_env(&a, &[], None)
    }
    /// A command that must succeed: its stdout.
    fn ok(&self, args: &[&str]) -> String {
        let (code, out, err) = self.run(args);
        assert_eq!(code, 0, "ob-server admin {args:?}: {err}{out}");
        out
    }
    fn json(&self, args: &[&str]) -> serde_json::Value {
        let mut a = args.to_vec();
        a.push("--json");
        let out = self.ok(&a);
        assert_eq!(out.lines().count(), 1, "one JSON line: {out}");
        serde_json::from_str(out.trim()).expect("JSON")
    }
    /// An action: its audit seq, from `--json`'s Done.
    fn act(&self, args: &[&str]) -> u64 {
        let v = self.json(args);
        v["Done"]["action"].as_u64().unwrap_or_else(|| panic!("{args:?}: {v}"))
    }
}

fn audit_text(dir: &Path) -> String {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap()
        .map(|e| e.unwrap().path())
        .filter(|p| p.file_name().unwrap().to_string_lossy().starts_with("admin-audit-"))
        .collect();
    files.sort();
    files.iter().map(|p| std::fs::read_to_string(p).unwrap()).collect()
}

fn audit_lines(dir: &Path) -> Vec<serde_json::Value> {
    audit_text(dir).lines().map(|l| serde_json::from_str(l).unwrap()).collect()
}

#[test]
fn every_command_runs_through_the_socket_and_leaves_its_audit_lines() {
    let dir = scratch("all");
    let s = Setup {
        dir: dir.clone(),
        state: dir.join("st").join("moderation.json"),
        audit: dir.join("st").join("admin-audit.jsonl"),
    };
    std::fs::create_dir_all(dir.join("st")).unwrap();
    let (server, code) = start(&s);
    let sock = server.admin_socket().expect("the socket is open").to_string_lossy().into_owned();
    let cli = Cli { sock: sock.clone() };
    let mut ann = Bot::join(&code, "ann", true);
    let mut bob = Bot::join(&code, "bob", true);
    let mut cid = Bot::join(&code, "cid", false);
    assert!(wait(&mut [&mut ann, &mut bob, &mut cid], 20, |x| x.iter().all(|b| b.player.is_some())));

    // Reads: status (words and JSON), sessions, players, one player.
    let t = Instant::now();
    let players = loop {
        let v = cli.json(&["players"]);
        let rows = v["Players"]["rows"].as_array().unwrap().clone();
        if rows.iter().filter(|r| !r["key"].is_null()).count() == 2 || t.elapsed() > Duration::from_secs(15) {
            break rows;
        }
        std::thread::sleep(Duration::from_millis(100));
    };
    assert_eq!(players.len(), 3, "{players:?}");
    let row = |name: &str| players.iter().find(|r| r["name"] == name).unwrap_or_else(|| panic!("{name}")).clone();
    let (a, b, c) = (row("ann"), row("bob"), row("cid"));
    let fp_a = a["fp"].as_str().expect("ann proved a key").to_string();
    let fp_b = b["fp"].as_str().expect("bob proved a key").to_string();
    let key_a = a["key"].as_str().unwrap().to_string();
    assert_eq!(key_a.len(), 64, "a key prints as hex");
    assert!(c["key"].is_null(), "cid has no key: {c}");
    let conn_c = format!("conn:{}", c["conn"]);

    let st = cli.ok(&["status"]);
    assert!(st.contains("players 3 /"), "{st}");
    assert!(st.contains("you are owner"), "{st}");
    let v = cli.json(&["status"]);
    assert_eq!(v["Status"]["health"]["players"], 3);
    assert!(cli.ok(&["sessions"]).contains("1 sessions"));
    let p = cli.ok(&["players"]);
    assert!(p.contains("ann") && p.contains(&fp_a) && p.contains("no key"), "{p}");
    let v = cli.json(&["players", "--find", "bo"]);
    assert_eq!(v["Players"]["rows"].as_array().unwrap().len(), 1);
    let d = cli.ok(&["player", &fp_a]);
    assert!(d.contains(&key_a), "{d}");
    assert!(cli.ok(&["player", &conn_c]).contains("cid"));
    // The room is called what Studio calls it, and the name works as a filter; a player may be given by name.
    assert!(cli.ok(&["sessions"]).contains("Room 1"));
    let p = cli.ok(&["players", "--in", "room 1"]);
    assert!(p.contains("Room 1") && p.contains("3 players"), "{p}");
    let (code_, _, err) = cli.run(&["players", "--in", "Room 9"]);
    assert_eq!(code_, 1, "{err}");
    assert!(cli.ok(&["player", "ANN"]).contains(&key_a));
    let (code_, _, err) = cli.run(&["kick", "Nobody", "--why", "spam", "--reason", "not here"]);
    assert_eq!(code_, 1, "{err}");
    assert!(err.contains("no player named 'Nobody'") && !err.contains("--help"), "{err}");

    // A chat report on bob opens his case and shows in `reports`.
    assert!(wait(&mut [&mut ann, &mut bob], 10, |x| x[0].c.reports_on() && x[1].c.chat_on()));
    // A line goes once the key is proven (a line before that is refused): send until ann has one.
    let t = Instant::now();
    loop {
        assert!(bob.c.chat("rude words"));
        if wait(&mut [&mut ann, &mut bob], 1, |x| x[0].msgs.iter().any(|m| matches!(m, ServerMsg::Chat { .. }))) {
            break;
        }
        let chat = |b: &Bot| -> Vec<String> {
            b.msgs.iter().filter(|m| format!("{m:?}").contains("Chat")).map(|m| format!("{m:?}")).collect()
        };
        if t.elapsed() > Duration::from_secs(15) {
            panic!(
                "bob's line never reached ann: bob {:?} {:?} chat {} features {:#x}, ann {:?} {:?}\n{}\nbob on the server: {}\nann on the server: {}",
                chat(&bob),
                bob.closed,
                bob.c.chat_on(),
                bob.c.features(),
                chat(&ann),
                ann.closed,
                threads(),
                cli.run(&["--json", "player", &fp_b]).1,
                cli.run(&["--json", "player", &fp_a]).1,
            );
        }
    }
    assert!(ann.c.report(bob.player.unwrap()));
    let t = Instant::now();
    while !cli.ok(&["reports"]).contains(&fp_b) {
        assert!(t.elapsed() < Duration::from_secs(15), "the report never showed");
        std::thread::sleep(Duration::from_millis(100));
    }

    // `watch` in the background sees the next action.
    let mut watch = Command::new(env!("CARGO_BIN_EXE_ob-server"))
        .args(["admin", "--socket", &sock, "watch", "--json"])
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let watch_out = watch.stdout.take().unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        use std::io::BufRead;
        for l in std::io::BufReader::new(watch_out).lines().map_while(Result::ok) {
            if tx.send(l).is_err() {
                break;
            }
        }
    });
    std::thread::sleep(Duration::from_millis(500));

    // Actions.
    let mute = cli.act(&["mute", &fp_b, "--for", "10m", "--why", "abuse", "--reason", "insults in chat"]);
    let t = Instant::now();
    let watched = loop {
        let l = rx.recv_timeout(Duration::from_secs(15)).expect("watch prints the action");
        if l.contains("\"Action\"") || t.elapsed() > Duration::from_secs(15) {
            break l;
        }
    };
    assert!(watched.contains("\"Mute\"") && watched.contains(&fp_b), "{watched}");
    let _ = watch.kill();
    let _ = watch.wait();
    let m = cli.ok(&["mutes"]);
    assert!(m.contains(&fp_b) && m.contains("insults in chat"), "{m}");
    let words = cli.ok(&["unmute", &fp_b, "--reason", "said sorry"]);
    assert!(words.starts_with("Done: unmute, audit line #"), "{words}");
    let ban = cli.act(&["ban", &fp_a, "--for", "1d", "--why", "cheating", "--reason", "impossible lap"]);
    assert!(wait(&mut [&mut ann], 10, |x| x[0].closed.is_some()), "ann is taken off at once");
    assert!(cli.ok(&["bans"]).contains(&fp_a));
    let undo = cli.act(&["undo", &ban.to_string(), "--reason", "wrong player"]);
    assert!(cli.ok(&["bans"]).contains("0 bans"));
    let chat_ban = cli.act(&["ban", &key_a, "--permanent", "--scope", "chat", "--why", "spam", "--reason", "spam bot"]);
    let unban = cli.act(&["unban", &fp_a, "--scope", "chat", "--reason", "appeal accepted"]);
    let kick_c = cli.act(&["kick", &conn_c, "--why", "name", "--reason", "an offensive name"]);
    assert!(wait(&mut [&mut cid], 10, |x| x[0].closed.is_some()), "cid is kicked");
    let kick_b = cli.act(&["kick", &fp_b, "--why", "griefing", "--reason", "ramming on purpose"]);
    assert!(wait(&mut [&mut bob], 10, |x| x[0].closed.is_some()), "bob is kicked");

    // Refusals: exit 2, the refusal's words, and with --json the refusal on stdout.
    let (code2, out, err) = cli.run(&[
        "ban", &key_a, "--for", "1d", "--scope", "rankings", "--why", "cheating", "--reason", "bad runs", "--json",
    ]);
    assert_eq!(code2, 2, "{err}");
    assert!(err.contains("keeps no rankings"), "{err}");
    assert!(out.contains("\"NoStore\""), "{out}");
    let (code2, _, err) = cli.run(&["undo", "99999", "--reason", "nothing"]);
    assert_eq!(code2, 2);
    assert!(err.contains("No action of that number"), "{err}");
    let (code2, _, err) = cli.run(&["undo", &ban.to_string(), "--reason", "again"]);
    assert_eq!(code2, 2);
    assert!(err.contains("undone already"), "{err}");
    let (code1, _, err) = cli.run(&["kick", "0000-0000-0000-0000", "--why", "spam", "--reason", "nobody"]);
    assert_eq!(code1, 1);
    assert!(err.contains("no key with fingerprint"), "{err}");

    // Cases: bob's (the report, the mute, the kick), ann's; a note and a close.
    let cs = cli.ok(&["cases", "--all"]);
    assert!(cs.contains(&fp_a) && cs.contains(&fp_b), "{cs}");
    let v = cli.json(&["cases", "--all"]);
    let case_b = v["Cases"]["rows"].as_array().unwrap().iter().find(|r| r["fp"] == fp_b.as_str()).unwrap()["case"]
        .as_u64()
        .unwrap()
        .to_string();
    let detail = cli.ok(&["case", &case_b]);
    assert!(detail.contains("report #") && detail.contains("rude words") && detail.contains("mute"), "{detail}");
    let note = cli.act(&["case", &case_b, "--note", "looked at the clip"]);
    let close = cli.act(&["case", &case_b, "--close"]);
    assert!(!cli.ok(&["cases"]).contains(&fp_b), "closed cases are not in the open list");

    // The audit log, through the socket and on disk.
    // Every command is a session of its own: its open and close lines are in the log too.
    let au = cli.ok(&["audit", "--last", "500"]);
    assert!(au.contains("insults in chat") && au.contains(&format!("(undone by #{undo})")), "{au}");
    let v = cli.json(&["audit", "--target", &fp_a]);
    let rows = v["Audit"]["rows"].as_array().unwrap();
    assert!(rows.iter().all(|r| r["target"]["fp"] == fp_a.as_str()), "{v}");
    assert!(rows.len() >= 4, "{v}");
    let ver = cli.ok(&["audit", "verify"]);
    assert!(ver.contains("chain checked to #"), "{ver}");
    let k = cli.ok(&["keys"]);
    assert!(k.contains("0 operator keys"), "{k}");

    let lines = audit_lines(&dir.join("st"));
    let at = |seq: u64| lines.iter().find(|l| l["seq"] == seq).unwrap_or_else(|| panic!("no line #{seq}")).clone();
    assert_eq!(at(mute)["act"], "mute");
    assert_eq!(at(mute)["for_secs"], 600);
    assert_eq!(at(mute)["category"], "abuse");
    assert_eq!(at(mute)["actor"]["via"], "local");
    assert_eq!(at(ban)["act"], "ban");
    assert_eq!(at(ban)["affected"], 1);
    assert_eq!(at(undo)["undo_of"], ban);
    assert_eq!(at(chat_ban)["scope"], "chat");
    assert!(at(chat_ban).get("for_secs").is_none(), "permanent: no length");
    assert_eq!(at(unban)["act"], "unban");
    assert_eq!(at(kick_c)["act"], "kick");
    assert_eq!(at(kick_c)["target"]["conn"], c["conn"]);
    assert_eq!(at(kick_b)["target"]["fp"], fp_b.as_str());
    assert_eq!(at(note)["act"], "case-note");
    assert_eq!(at(close)["act"], "case-close");
    for act in ["session-open", "session-close"] {
        assert!(lines.iter().any(|l| l["act"] == act), "no {act} line");
    }
    assert!(audit_text(&dir.join("st")).contains(" reads"), "session-close lines count reads");

    // record: a fixture that reads back with what the server had.
    let fx = dir.join("fixture.json");
    let r = cli.ok(&["record", fx.to_str().unwrap()]);
    assert!(r.contains("audit lines"), "{r}");
    let f = ob_admin::fixture::Fixture::load(&fx).expect("the fixture reads back");
    assert_eq!(f.welcome.role, ob_net_proto::admin::Role::Owner);
    assert!(f.audit.rows.iter().any(|r| r.seq == mute));
    assert!(f.cases.len() >= 2 && f.case_details.len() == f.cases.len());
    assert!(!f.reports.is_empty());
    let snap = f.snapshot();
    assert_eq!(snap.link, ob_admin::live::Link::Fixture);

    // key new: a private file and the public line.
    let kf = dir.join("keys").join("lead.key");
    let out = cli.ok(&["key", "new", "--out", kf.to_str().unwrap(), "--note", "lead laptop"]);
    let line = out.lines().last().unwrap();
    assert!(line.starts_with("ed25519:") && line.ends_with(" moderate lead laptop"), "{out}");
    assert_eq!(std::fs::metadata(&kf).unwrap().permissions().mode() & 0o777, 0o600);
    let key = ob_admin::keys::OperatorKey::load(&kf).unwrap();
    assert!(line.contains(&ob_admin::target::hex(&key.public())));
    let (code1, _, err) = cli.run(&["key", "new", "--out", kf.to_str().unwrap()]);
    assert_eq!(code1, 1);
    assert!(err.contains("never overwritten"), "{err}");

    // audit verify --from-journal: anchors from a journal's text; one that does not match breaks the check.
    let base = s.audit.to_str().unwrap();
    let (code0, out, err) =
        cli_env(&["audit", "verify", "--from-journal", "--audit", base], &[], Some("nothing here\n"));
    assert_eq!(code0, 0, "{err}");
    assert!(out.contains("chain checked to #"), "{out}");
    let bad = format!("Dec 21 ob-server[1]: admin audit head {} {}\n", mute, "00".repeat(32));
    let (code1, out, _) = cli_env(&["audit", "verify", "--from-journal", "--audit", base], &[], Some(&bad));
    assert_eq!(code1, 1);
    assert!(out.contains(&format!("breaks at #{mute}")), "{out}");

    // A last ban that stays, then the server stops; the state file is rebuilt from the log alone.
    cli.act(&["ban", &key_a, "--for", "7d", "--why", "cheating", "--reason", "second look: still cheating"]);
    cli.act(&["mute", &fp_b, "--for", "1h", "--why", "spam", "--reason", "flooding the world chat"]);
    drop(server);
    let before: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&s.state).unwrap()).unwrap();
    let (code0, out, err) = cli_env(&["state", "repair", "--state", s.state.to_str().unwrap()], &[], None);
    assert_eq!(code0, 0, "{err}");
    assert!(out.contains("1 bans, 1 mutes") && out.contains("kept as"), "{out}");
    let after: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(&s.state).unwrap()).unwrap();
    assert_eq!(after["bans"], before["bans"], "the same bans");
    assert_eq!(after["mutes"], before["mutes"], "the same mutes");
    let undone =
        |v: &serde_json::Value| v["actions"].as_array().unwrap().iter().filter(|r| !r["undone_by"].is_null()).count();
    assert_eq!(undone(&after), undone(&before));
    assert!(audit_lines(&dir.join("st")).iter().any(|l| l["act"] == "state-repair"));
    // The server starts on the repaired file and lists the same.
    let (server, _) = start(&s);
    let cli = Cli { sock: server.admin_socket().unwrap().to_string_lossy().into_owned() };
    let bans = cli.ok(&["bans"]);
    assert!(bans.contains(&fp_a) && bans.contains("still cheating"), "{bans}");
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

const FAKE_SSH: &str = r#"#!/usr/bin/env python3
# A stand-in for OpenSSH's `ssh -N -L LOCAL:REMOTE -- DEST` (tests only): forwards a local Unix socket to another.
import os, socket, sys, threading
args = sys.argv[1:]
with open(os.environ["FAKE_SSH_LOG"], "a") as f:
    f.write(" ".join(args) + "\n")
dest = args[-1]
if args[-2] != "--":
    sys.exit(2)
if dest.startswith("fail@"):
    sys.stderr.write("ssh: connect to host %s port 22: Connection refused\n" % dest.split("@", 1)[1])
    sys.exit(255)
spec = args[args.index("-L") + 1]
i = spec.rfind(":/")
local, remote = spec[:i], spec[i + 1:]
if os.path.exists(local):
    os.unlink(local)
srv = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
old = os.umask(0o177)
srv.bind(local)
os.umask(old)
srv.listen(8)
def pump(a, b):
    try:
        while True:
            d = a.recv(65536)
            if not d:
                break
            b.sendall(d)
    except OSError:
        pass
    try:
        b.shutdown(socket.SHUT_WR)
    except OSError:
        pass
while True:
    c, _ = srv.accept()
    r = socket.socket(socket.AF_UNIX, socket.SOCK_STREAM)
    r.connect(remote)
    threading.Thread(target=pump, args=(c, r), daemon=True).start()
    threading.Thread(target=pump, args=(r, c), daemon=True).start()
"#;

#[test]
fn the_ssh_way_forwards_a_socket_and_shows_sshs_own_words() {
    let dir = scratch("ssh");
    let s = Setup {
        dir: dir.clone(),
        state: dir.join("st").join("moderation.json"),
        audit: dir.join("st").join("admin-audit.jsonl"),
    };
    std::fs::create_dir_all(dir.join("st")).unwrap();
    let (server, _code) = start(&s);
    let sock = server.admin_socket().unwrap().to_string_lossy().into_owned();
    // The fake `ssh` first on the PATH; the local ends go to the test's own state folder.
    let bin = dir.join("bin");
    std::fs::create_dir_all(&bin).unwrap();
    std::fs::write(bin.join("ssh"), FAKE_SSH).unwrap();
    std::fs::set_permissions(bin.join("ssh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    let path = std::env::join_paths(
        std::iter::once(bin.clone()).chain(std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())),
    )
    .unwrap();
    let state = dir.join("xs");
    let log = dir.join("ssh.log");
    let env: Vec<(&str, &std::ffi::OsStr)> = vec![
        ("PATH", path.as_os_str()),
        ("XDG_STATE_HOME", state.as_os_str()),
        ("XDG_RUNTIME_DIR", dir.as_os_str()),
        ("FAKE_SSH_LOG", log.as_os_str()),
    ];

    let (code, out, err) = cli_env(&["--ssh", "op@lakeside", "--remote-socket", &sock, "status"], &env, None);
    assert_eq!(code, 0, "{err}{out}");
    assert!(out.contains("you are owner"), "{out}");
    let (code, out, err) =
        cli_env(&["--ssh", "op@lakeside", "--remote-socket", &sock, "--json", "sessions"], &env, None);
    assert_eq!(code, 0, "{err}");
    assert!(out.starts_with("{\"Sessions\""), "{out}");
    // What ssh was asked: no remote command, the forward, the destination after `--`.
    let asked = std::fs::read_to_string(&log).unwrap();
    let first = asked.lines().next().unwrap();
    assert!(first.starts_with("-N "), "{first}");
    assert!(first.contains("ExitOnForwardFailure=yes") && first.contains("ServerAliveInterval=15"), "{first}");
    assert!(first.contains(&format!(":{sock} -- op@lakeside")), "{first}");
    // The local ends lived in an owner-only folder of the user's (the state folder, or the runtime folder when the
    // state folder's path is too long for a socket) and are gone.
    for l in asked.lines() {
        let spec = l.split(" -L ").nth(1).unwrap().split(' ').next().unwrap();
        let local = Path::new(&spec[..spec.rfind(":/").unwrap()]);
        let folder = local.parent().unwrap();
        assert!(folder == state.join("overbright").join("live") || folder == dir.join("ob-live"), "{l}");
        assert_eq!(std::fs::metadata(folder).unwrap().permissions().mode() & 0o777, 0o700, "{l}");
        assert!(std::fs::symlink_metadata(local).is_err(), "the local end {} is left", local.display());
    }
    // ssh fails: its own words, exit 1.
    let (code, _, err) = cli_env(&["--ssh", "fail@nowhere", "status"], &env, None);
    assert_eq!(code, 1);
    assert!(err.contains("Connection refused"), "{err}");
    // The session's audit lines name the operator's local account, as any local session's do.
    drop(server);
    let text = audit_text(&dir.join("st"));
    assert!(text.contains("\"act\":\"session-open\"") && text.contains("\"via\":\"local\""), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

/// Studio's way: a session on a background thread keeps a snapshot from the live updates and answers requests on a
/// channel; the window never waits.
#[test]
fn live_keeps_a_snapshot_and_answers_requests_on_a_channel() {
    use ob_admin::live::{Link, Live};
    use ob_net_proto::admin::{Act, AdminDown, AdminUp, Category, Reason, Target};
    let dir = scratch("live");
    let s = Setup {
        dir: dir.clone(),
        state: dir.join("st").join("moderation.json"),
        audit: dir.join("st").join("admin-audit.jsonl"),
    };
    std::fs::create_dir_all(dir.join("st")).unwrap();
    let (server, code) = start(&s);
    let live = Live::start(ob_admin::Way::Socket(server.admin_socket().unwrap().to_path_buf()), "studio test");
    let mut ann = Bot::join(&code, "ann", true);
    assert!(
        wait(&mut [&mut ann], 10, |x| x[0].player.is_some()),
        "ann never joined: {:?} {:?}\n{}",
        ann.msgs,
        ann.closed,
        threads()
    );
    let t = Instant::now();
    let key = loop {
        let snap = live.snapshot();
        if snap.link == Link::Connected {
            if let Some(k) = snap.players.iter().find(|p| p.name == "ann").and_then(|p| p.key) {
                assert!(snap.health.is_some());
                assert_eq!(snap.welcome.as_ref().unwrap().role, ob_net_proto::admin::Role::Owner);
                break k;
            }
        }
        assert!(t.elapsed() < Duration::from_secs(15), "the snapshot never showed ann with her key: {snap:?}");
        std::thread::sleep(Duration::from_millis(50));
    };
    let answer = live.request(AdminUp::Kick {
        id: 0,
        target: Target::Key(key),
        reason: Reason::new(Category::Griefing, "ramming at the start").unwrap(),
    });
    match answer.recv_timeout(Duration::from_secs(15)).expect("an answer") {
        Ok(AdminDown::Done { affected, .. }) => assert_eq!(affected, 1),
        other => panic!("{other:?}"),
    }
    let t = Instant::now();
    loop {
        let snap = live.snapshot();
        if snap.recent.first().is_some_and(|r| r.act == Act::Kick) && snap.players.is_empty() {
            break;
        }
        assert!(t.elapsed() < Duration::from_secs(15), "the kick never reached the snapshot: {snap:?}");
        std::thread::sleep(Duration::from_millis(50));
    }
    // A refusal comes back on the channel too; the session goes on.
    let r = live.request(AdminUp::Undo { id: 0, action: 9999, reason: Reason::default_for(Category::Other) });
    assert!(matches!(r.recv_timeout(Duration::from_secs(15)).unwrap(), Err(ob_admin::Error::Refused(_))));
    assert_eq!(live.snapshot().link, Link::Connected);
    drop(live);
    drop(server);
    let text = audit_text(&dir.join("st"));
    assert!(text.contains("\"act\":\"kick\"") && text.contains("\"act\":\"session-close\""), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}

fn gap_setup(name: &str) -> Setup {
    let dir = scratch(name);
    std::fs::create_dir_all(dir.join("st")).unwrap();
    Setup { dir: dir.clone(), state: dir.join("st").join("moderation.json"), audit: dir.join("st").join("admin-audit.jsonl") }
}

#[test]
fn a_value_the_protocol_rejects_is_refused_in_words_and_the_session_goes_on() {
    use ob_net_proto::admin::{AdminRefusal, BadField, Category, Reason, Target};
    let s = gap_setup("refuse");
    let (server, _code) = start(&s);
    let sock = server.admin_socket().expect("the socket is open").to_string_lossy().into_owned();
    let cli = Cli { sock: sock.clone() };
    let key = "07".repeat(32);
    // The command line: exit 2 and the refusal's words on stderr, nothing written to the audit log.
    let (code, _, err) = cli.run(&["mute", &key, "--for", "40d", "--why", "spam", "--reason", "flooding the chat"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("at most 30 days"), "{err}");
    let (code, _, err) = cli.run(&["mute", &key, "--for", "10s", "--why", "spam", "--reason", "flooding the chat"]);
    assert_eq!(code, 2, "{err}");
    assert!(err.contains("too short"), "{err}");
    let (code, _, err) = cli.run(&["ban", &key, "--for", "400d", "--why", "spam", "--reason", "flooding the chat"]);
    assert_eq!(code, 2, "{err}");
    let (code, out, _) = cli.run(&["mute", &key, "--for", "40d", "--why", "spam", "--reason", "flooding the chat", "--json"]);
    assert_eq!(code, 2);
    assert!(out.contains("Refused") && out.contains("TooLong"), "{out}");
    // One session: a request with a value out of range is answered with its id, and the next request is answered too.
    let mut c = ob_admin::Client::connect(&ob_admin::Way::Socket(sock.clone().into()), "gap test").unwrap();
    let reason = Reason { category: Category::Spam, text: "flooding the chat".into() };
    let bad = ob_net_proto::admin::AdminUp::Mute { id: 0, target: Target::Key([7; 32]), for_secs: 40 * 86_400, reason: reason.clone() };
    assert_eq!(c.request(bad).unwrap_err(), ob_admin::Error::Refused(AdminRefusal::TooLong { max_secs: 30 * 86_400 }));
    let page0 = ob_net_proto::admin::AdminUp::Sessions { id: 0, from: 0, n: 0 };
    assert_eq!(c.request(page0).unwrap_err(), ob_admin::Error::Refused(AdminRefusal::Invalid { field: BadField::Page }));
    let short = ob_net_proto::admin::AdminUp::Kick { id: 0, target: Target::Key([7; 32]), reason: Reason { category: Category::Spam, text: "x".into() } };
    assert_eq!(c.request(short).unwrap_err(), ob_admin::Error::Refused(AdminRefusal::Invalid { field: BadField::Reason }));
    assert!(c.status().is_ok(), "the session is still open");
    drop(c);
    assert!(!audit_text(&s.dir.join("st")).contains("\"act\":\"mute\""), "a refused request writes no action");
    drop(server);
    let _ = std::fs::remove_dir_all(&s.dir);
}

#[test]
fn the_audit_log_has_a_start_and_a_stop_line_and_the_chain_holds() {
    let s = gap_setup("startstop");
    let (server, _code) = start(&s);
    let sock = server.admin_socket().expect("the socket is open").to_string_lossy().into_owned();
    let cli = Cli { sock };
    cli.ok(&["status"]);
    server.stop();
    let lines = audit_lines(&s.dir.join("st"));
    let acts: Vec<&str> = lines.iter().map(|l| l["act"].as_str().unwrap()).collect();
    assert_eq!(acts.first(), Some(&"start"), "{acts:?}");
    assert!(acts.contains(&"stop"), "{acts:?}");
    let stop_at = acts.iter().position(|a| *a == "stop").unwrap();
    assert!(acts[..stop_at].contains(&"session-open"), "{acts:?}");
    assert_eq!(lines[0]["actor"]["via"], "server");
    assert_eq!(lines[stop_at]["actor"]["via"], "server");
    assert!(lines[0].get("target").is_none() && lines[0].get("reason").is_none());
    // The chain, with these two lines in it, verifies.
    let log = ob_server::admin::audit::AuditLog::open_read_only(&s.audit).unwrap();
    let v = ob_server::admin::audit::Audit::verify(&log, &[], 0);
    assert_eq!(v.check.broken_at, None, "{:?}", v.problem);
    assert_eq!(v.check.checked_to, lines.len() as u64);
    let _ = std::fs::remove_dir_all(&s.dir);
}
