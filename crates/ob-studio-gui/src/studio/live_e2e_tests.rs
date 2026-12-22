//! The Live page against a real server in this process (#1079 L8): a ban and its undo, and a kick and its undo, made
//! by the page's own rows and chips through `ob-admin`'s session thread, and a refusal in the server's words. Players
//! come in with the online client (a key made for each, proven once chat is on).
#![cfg(unix)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;
use std::time::{Duration, Instant};

use ob_admin::client::{Client, Way};
use ob_net::{Client as NetClient, ClientEvent, ClientOptions, JoinCode, JoinRequest};
use ob_net_proto::admin::*;
use ob_net_proto::{Profile, ServerMsg};
use ob_server::Server;

use super::live::{Act, Id, PlayerId, State, Tab};
use super::live_servers::{How, Server as Saved};

fn scratch() -> PathBuf {
    let leaf = format!("ob-ui-{}", std::process::id());
    for b in [std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from), Some(std::env::temp_dir())].into_iter().flatten()
    {
        let p = b.join(&leaf);
        if p.join("s/admin.sock").as_os_str().len() < 90 && std::fs::create_dir_all(&p).is_ok() {
            return p;
        }
    }
    panic!("no short folder for a socket");
}

struct Bot {
    c: NetClient,
    closed: Option<String>,
}

impl Bot {
    fn join(code: &JoinCode, name: &str) -> Bot {
        let opts = ClientOptions { build: "test".into(), chat: true, ..ClientOptions::default() };
        let req =
            JoinRequest { room: "r".into(), profile: Profile { name: name.into(), car: 2, color: 1 }, resume: None };
        Bot { c: NetClient::connect(code, req, opts).expect("client starts"), closed: None }
    }
    fn poll(&mut self) {
        for e in self.c.poll_events() {
            match e {
                ClientEvent::Closed(why) => self.closed = Some(why.to_string()),
                ClientEvent::Msg(ServerMsg::Kicked(_)) => {
                    self.closed.get_or_insert_with(|| "kicked".into());
                }
                _ => {}
            }
        }
    }
}

/// Polls the page (and the bots) until `f` holds. The limit only ends a run that hangs: an action is answered when its
/// audit line is on disk, which a busy disk holds up for tens of seconds.
fn until(s: &mut State, bots: &mut [&mut Bot], what: &str, f: impl Fn(&State) -> bool) {
    let end = Instant::now() + Duration::from_secs(600);
    while Instant::now() < end {
        s.poll();
        for b in bots.iter_mut() {
            b.poll();
        }
        if f(s) {
            return;
        }
        std::thread::sleep(Duration::from_millis(30));
    }
    panic!("never: {what}; said {:?}, done {:?}", s.said, s.done);
}

fn player_row(s: &State, name: &str) -> Id {
    let ids = s.lines();
    let id = Id::Player(PlayerId::of(s.snapshot().unwrap().players.iter().find(|p| p.name == name).expect(name)));
    assert!(ids.contains(&id));
    id
}

#[test]
fn the_page_bans_kicks_and_undoes_through_a_real_server() {
    let dir = scratch();
    std::fs::create_dir_all(dir.join("st")).unwrap();
    let mut srv = Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    srv.discovery = Some(0);
    srv.max_per_ip = 32;
    srv.limits = ob_net::Limits { handshake_burst: 1000, handshakes_per_minute: 60_000, ..ob_net::Limits::default() };
    srv.admin_socket = Some(ob_server::admin::socket::SocketConfig::new(dir.join("s").join("admin.sock")));
    let cfg = ob_server::admin::AdminConfig {
        state: Some(dir.join("st").join("moderation.json")),
        // Another window than the default ten minutes: the page counts the server's.
        undo_secs: 1200,
        ..Default::default()
    };
    srv.admin = Some(ob_server::admin::Admin::open(cfg).unwrap().with_audit(Box::new(
        ob_server::admin::audit::AuditLog::open(&dir.join("st").join("admin-audit.jsonl")).unwrap(),
    )));
    let server = srv.start().expect("server starts");
    let code = server.join_code(IpAddr::V4(Ipv4Addr::LOCALHOST));
    let sock = server.admin_socket().expect("the socket is open").to_path_buf();

    let mut ann = Bot::join(&code, "ann");
    let mut bob = Bot::join(&code, "bob");

    // The page connects through its saved list, as a click on Connect does.
    let mut s = State::new();
    s.set_file(dir.join("servers.toml"));
    let note = s.add(Saved { name: "Test".into(), how: How::Socket(sock.display().to_string()) }, true).unwrap();
    assert_eq!(note.0, ob_look::lamp::Mark::Ok, "{note:?}");
    s.wide = true;
    until(&mut s, &mut [&mut ann, &mut bob], "both players are listed with their keys", |s| {
        s.snapshot().is_some_and(|x| x.players.iter().filter(|p| p.key.is_some()).count() == 2 && x.cases.is_empty())
    });
    assert_eq!(s.snapshot().unwrap().welcome.as_ref().unwrap().role, Role::Owner, "the server's own user");
    s.tab = Tab::ALL.iter().position(|t| *t == Tab::Players).unwrap();

    // Ban ann: the Ban chip, a short reason is held back, the default one goes; 1 day is the first duration chip.
    let row = player_row(&s, "ann");
    assert_eq!(s.chip_labels(row), vec!["Kick", "Mute", "Ban", "Case"]);
    let _ = s.activate(row, 2);
    let Act::Note(Some((_, held))) = s.activate(Id::PanelGo, 0) else { panic!() };
    assert_eq!(held, "Pick why first.", "nothing is said for the operator");
    let _ = s.activate(Id::PanelWhy, 0);
    s.commit_text(Id::PanelReason, "no");
    let Act::Note(Some((_, held))) = s.activate(Id::PanelGo, 0) else { panic!() };
    assert!(held.contains("reason is needed"), "{held}");
    s.commit_text(Id::PanelReason, "impossible lap on the Docks sprint");
    let _ = s.activate(Id::PanelWhy, 0);
    let _ = s.activate(Id::PanelFor, 0);
    let _ = s.activate(Id::PanelGo, 0);
    until(&mut s, &mut [&mut ann, &mut bob], "the ban is done", |s| !s.done.is_empty());
    assert_eq!(s.done[0].result, "Banned for 1 day");
    assert!(s.panel.is_none(), "the panel closed with the answer");
    assert_eq!(s.said.take().unwrap().0, ob_look::lamp::Mark::Ok);
    // The server really holds it: through a second session of the client library.
    let mut c = Client::connect(&Way::Socket(sock.clone()), "check").unwrap();
    let bans = c.bans(None).unwrap();
    assert_eq!(bans.len(), 1, "{bans:?}");
    assert_eq!(bans[0].scope, Scope::Server);
    let audit = c.audit(10, None).unwrap().rows;
    let ban = audit.iter().find(|r| r.act == Act_::Ban).expect("the ban is in the audit log");
    assert_eq!(ban.reason.as_ref().unwrap().text, "impossible lap on the Docks sprint");
    assert_eq!(ban.reason.as_ref().unwrap().category, Category::Cheating);
    until(&mut s, &mut [&mut ann, &mut bob], "ann is gone from the list", |s| {
        s.snapshot().is_some_and(|x| x.players.iter().all(|p| p.name != "ann"))
    });
    // The Undo chip on the Overview's newest action (Id::Action) takes the ban back.
    s.tab = 0;
    until(&mut s, &mut [&mut ann, &mut bob], "the ban is the newest action, inside its window", |s| {
        s.chip_labels(Id::Action(s.snapshot().unwrap().recent[0].seq)).len() == 1
    });
    let newest = Id::Action(s.snapshot().unwrap().recent[0].seq);
    assert!(s.chip_labels(newest)[0].starts_with("Undo "));
    assert!(s.undo_status().unwrap().starts_with("Undo: Banned for 1 day, ann"), "{:?}", s.undo_status());
    let _ = s.activate(newest, 0);
    until(&mut s, &mut [&mut ann, &mut bob], "the ban is undone", |s| {
        // Not the note that the page is still waiting.
        s.said.as_ref().is_some_and(|(mark, _)| *mark != ob_look::lamp::Mark::Busy)
    });
    assert!(s.said.take().unwrap().1.starts_with("Undone"));
    assert!(c.bans(None).unwrap().is_empty(), "the ban is lifted");
    assert!(c.audit(10, None).unwrap().rows.iter().any(|r| r.act == Act_::Undo));
    assert!(s.done.is_empty());

    // Mute bob; another operator takes it back: this window no longer offers to undo it, anywhere.
    s.tab = Tab::ALL.iter().position(|t| *t == Tab::Players).unwrap();
    let row = player_row(&s, "bob");
    let _ = s.activate(row, 1);
    let _ = s.activate(Id::PanelWhy, 3);
    let _ = s.activate(Id::PanelGo, 0);
    until(&mut s, &mut [&mut ann, &mut bob], "the mute is done", |s| !s.done.is_empty());
    let mute = s.done[0].action;
    assert!(
        s.done_left(mute).is_some_and(|ms| ms > 600_000 && ms <= 1_200_000),
        "the server's window: {:?}",
        s.done_left(mute)
    );
    assert!(s.undo_status().unwrap().starts_with("Undo: Muted"), "{:?}", s.undo_status());
    let why = Reason::new(Category::Other, "not needed").unwrap();
    c.act(AdminUp::Undo { id: 0, action: mute, reason: why }).unwrap();
    until(&mut s, &mut [&mut ann, &mut bob], "the other operator's undo is seen", |s| s.undo_status().is_none());
    assert!(!s.lines().contains(&Id::Done(mute)));
    assert!(s.undo_newest().is_none());
    s.done.clear();

    // Kick bob, then take it back from the Just done row.
    let row = player_row(&s, "bob");
    let _ = s.activate(row, 0);
    let _ = s.activate(Id::PanelWhy, 2);
    let _ = s.activate(Id::PanelGo, 0);
    until(&mut s, &mut [&mut ann, &mut bob], "the kick is done", |s| !s.done.is_empty());
    assert_eq!(s.done[0].result, "Kicked");
    assert_eq!(s.lines().iter().filter(|i| matches!(i, Id::Done(_))).count(), 1);
    let done = Id::Done(s.done[0].action);
    assert!(s.chip_labels(done)[0].starts_with("Undo "));
    let end = Instant::now() + Duration::from_secs(600);
    while bob.closed.is_none() && Instant::now() < end {
        s.poll();
        bob.poll();
        ann.poll();
        std::thread::sleep(Duration::from_millis(30));
    }
    assert!(bob.closed.is_some(), "bob was removed");
    let _ = s.activate(done, 0);
    until(&mut s, &mut [&mut ann, &mut bob], "the kick is undone", |s| s.done.is_empty());

    // A refusal comes in the server's words and leaves the panel to try again: kick someone who has left.
    let _ = c.bans(None);
    let mut c2 = Client::connect(&Way::Socket(sock.clone()), "check2").unwrap();
    let r =
        c2.act(AdminUp::Undo { id: 0, action: 9999, reason: Reason::new(Category::Other, "nothing there").unwrap() });
    assert_eq!(r.unwrap_err().words(), AdminRefusal::NoSuchAction.words());
    s.disconnect();
    drop(server);
    let _ = std::fs::remove_dir_all(&dir);
}

use ob_net_proto::admin::Act as Act_;
