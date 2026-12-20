//! #754 (from #752): the lobby session's failure cases, driven through the screens a player uses, each ending at the LAN
//! Lobby with a dialog of its own: a version mismatch, the server lost (in the room and mid-race), a disconnect while the
//! race loads and a load timeout; and the host that leaves mid-race while the room carries on (no dialog: the race goes on,
//! the results list the host as left). The guest is a real game on the lobby's screens (Join code, the Game Room's Ready,
//! the race, Event Results); the host is a bot with a server of the test's own configuration, over loopback (the lobby's
//! query port is the test's own, never 27020/27021).
use super::lan_create::{dir, in_lobby, key, until};
use super::lan_lobby_checks::join_by_code;
use super::online_e2e::{Bot, SERIAL, car_at, play_until};
use crate::menus::lan_failure::{LOAD_TIMEOUT_WORDS, LOST_LOADING_WORDS, LOST_WORDS};
use crate::menus::lan_lobby::TEST_DISCOVERY;
use crate::online_net::{Link, Net, NetEvent};
use crate::online_race::Stage;
use crate::online_session::TEST_PORT;
use crate::*;
use ob_net::{JoinCode, Secret};
use ob_net_proto::{Access, LobbySetup, LobbyState, RaceMode, RaceSetup};
use ob_menus::frontend::screens::RoomFocus;
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::time::Duration;

const LO: IpAddr = IpAddr::V4(Ipv4Addr::LOCALHOST);

/// A bot hosting a room with its server inside, answering the LAN lobby's query on a port of its own. With `handover` the
/// room can go on without its host; `load_timeout_us` is the server's wait for the racers' loads.
fn bot_host(handover: bool, load_timeout_us: Option<u64>) -> (Bot, String, u16, JoinCode) {
    let mut s = ob_server::Server::new(SocketAddr::new(LO, 0));
    s.discovery = Some(0);
    s.max_per_ip = 16;
    s.config.prepare_handover = handover;
    s.config.countdown_us = 600_000;
    if let Some(t) = load_timeout_us {
        s.config.load_timeout_us = t;
    }
    let h = s.start().unwrap();
    let port = h.discovery_port().expect("the host answers the local network");
    let code = h.join_code(LO);
    let text = code.to_text();
    let (net, rx) = Net::connect("Host", code, 0, 0, vec!["350Z".into(), "COROLLA".into()], Some((h, LO)), Some(text)).unwrap();
    let mut players = ob_presence::RemotePlayers::default();
    players.attach(rx);
    let mut host = Bot::from_net(net, players);
    let end = std::time::Instant::now() + Duration::from_secs(10);
    while host.net.link != Link::Online {
        assert!(std::time::Instant::now() < end, "the bot hosts");
        host.pump(Some(&car_at(1.0)));
        std::thread::sleep(Duration::from_millis(8));
    }
    let room = host.net.room_code().expect("a room code");
    (host, room, port, code)
}

/// A bot player of the room: ready as soon as it is in, loaded when the race loads, out of the race at the green.
struct Extra {
    bot: Bot,
    ready: bool,
    asked: Option<std::time::Instant>,
    loaded: bool,
    out: bool,
}

impl Extra {
    fn play(&mut self) {
        self.bot.pump(Some(&car_at(2.0)));
        let me = self.bot.net.me;
        self.ready = self.bot.net.room.as_ref().is_some_and(|r| r.players.iter().any(|p| Some(p.id) == me && p.state == LobbyState::Ready));
        // Ready once the host has staged the race (staging takes every ready mark back); asked again now and then.
        if !self.ready && self.bot.net.link == Link::Online && self.bot.net.lobby().is_some() && self.asked.is_none_or(|t| t.elapsed() > Duration::from_millis(300)) {
            self.bot.net.set_ready(true);
            self.asked = Some(std::time::Instant::now());
        }
        if !self.loaded && self.bot.events.iter().any(|e| matches!(e, NetEvent::Load { .. })) {
            self.bot.net.race_ready();
            self.loaded = true;
        }
        if !self.out && self.bot.events.iter().any(|e| matches!(e, NetEvent::Go { .. })) {
            self.bot.net.did_not_finish();
            self.out = true;
        }
    }
}

fn in_room(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::LanRoom(_)))
}

fn dialog_text(g: &Game) -> Option<String> {
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, outcomes)) if matches!(outcomes.first(), Some(Mode::Menu(Menu::LanLobby(_)))) => {
            Some(d.text.clone())
        }
        _ => None,
    }
}

/// The dialog is a one-button OK over the LAN Lobby: it names the failure, the session is gone, and OK shows the lobby.
fn expect_dialog_then_lobby(g: &mut Game, words: &str) {
    assert_eq!(dialog_text(g).as_deref(), Some(words), "the dialog, on {}", g.input_tag());
    assert!(g.online_play.net.is_none() && g.online_play.stage == Stage::None && !g.online_play.from_lobby, "the session is left");
    assert!(g.sim.drive.is_none(), "the race's world is gone");
    key(g, Key::Accept);
    assert!(matches!(g.mode, Mode::Menu(Menu::LanLobby(_))), "OK: the LAN Lobby, not {}", g.input_tag());
}

/// A guest game joins the bot's room by its code through the lobby's screens and is in the Game Room with it.
fn guest_in_room(tag: &str, host: &mut Bot, code: &str, port: u16) -> (Game, std::path::PathBuf) {
    let d = dir(tag);
    let mut guest = in_lobby(&d, "Ann");
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    join_by_code(&mut guest, code);
    assert!(
        play_until(&mut guest, host, 15.0, |g, _| in_room(g) && g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)),
        "the guest is in the Game Room: {}",
        guest.input_tag()
    );
    (guest, d)
}

fn sprint(game: &mut Game) -> RaceSetup {
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    RaceSetup { mode: RaceMode::Sprint, track: u32::from(track), laps: 1, options: 0 }
}

/// The host stages a sprint, the guest presses Ready in the room, the host starts: until the guest's game holds the loaded
/// race on the grid (the Waiting panel).
fn start_the_race(guest: &mut Game, host: &mut Bot, mut extra: Option<&mut Extra>) {
    let setup = sprint(guest);
    assert!(host.net.stage_lobby(LobbySetup { name: "Failures".into(), race: setup, max_players: 4, access: Access::Open }));
    assert!(
        play_until(guest, host, 10.0, |g, _| {
            if let Some(e) = extra.as_deref_mut() {
                e.play();
            }
            g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some())
        }),
        "staged"
    );
    let Mode::Menu(Menu::LanRoom(r)) = &mut guest.mode else { panic!("in the room") };
    r.focus = RoomFocus::Button;
    key(guest, Key::Accept); // Ready
    let me = guest.online_play.net.as_ref().unwrap().me.unwrap();
    assert!(
        play_until(guest, host, 10.0, |_, h| {
            if let Some(e) = extra.as_deref_mut() {
                e.play();
            }
            let ready = |id: u32| h.net.room.as_ref().is_some_and(|r| r.players.iter().any(|p| p.id == id && p.state == LobbyState::Ready));
            ready(me) && extra.as_deref().is_none_or(|e| e.ready)
        }),
        "everybody is ready"
    );
    host.net.lobby_start();
}

/// Steps the guest alone (the host is gone) until `done` or `secs` pass.
fn alone(game: &mut Game, secs: f32, mut done: impl FnMut(&mut Game) -> bool) -> bool {
    let end = std::time::Instant::now() + Duration::from_secs_f32(secs);
    while std::time::Instant::now() < end {
        game.step_for(1.0 / 60.0).unwrap();
        if done(game) {
            return true;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    false
}

fn held(g: &Game) -> bool {
    matches!(g.mode, Mode::Race(_)) && matches!(g.online_play.stage, Stage::Ready { .. } | Stage::Armed { .. })
}

fn finish(guest: &mut Game) {
    guest.online_session_leave();
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
}

/// The host speaks another online version: the joiner's Join ends at the lobby with the version's own words.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_version_mismatch_is_a_dialog_over_the_lobby_with_the_words() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    // A host whose online version is one newer: it answers the joiner's first message with its refusal, as a real host of
    // another version does (`ob_net::pake`), carrying its own version.
    let id = ob_net::ServerIdentity::generate().unwrap();
    let rt = tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap();
    let ep = {
        let _g = rt.enter();
        ob_net::listen("127.0.0.1:0".parse().unwrap(), &id, None).unwrap()
    };
    let addr = ep.local_addr().unwrap();
    let theirs = ob_net_proto::PROTOCOL_VERSION + 1;
    let host = std::thread::spawn(move || {
        rt.block_on(async move {
            let Some(inc) = ep.accept().await else { return };
            let conn = inc.await.unwrap();
            let (mut send, mut recv) = conn.accept_bi().await.unwrap();
            let mut first = [0u8; 2];
            recv.read_exact(&mut first).await.unwrap();
            let mut out = vec![1u8];
            out.extend_from_slice(&theirs.to_le_bytes());
            send.write_all(&out).await.unwrap();
            let _ = send.finish();
            let _ = tokio::time::timeout(Duration::from_secs(2), send.stopped()).await;
        });
    });
    let code = JoinCode::with_secret(addr, Secret::from_bits(12_345)).to_text();
    let d = dir("version");
    let mut guest = in_lobby(&d, "Ann");
    join_by_code(&mut guest, &code);
    assert!(
        alone(&mut guest, 20.0, |g| dialog_text(g).is_some()),
        "the version dialog, on {} (net {:?}, notice {:?}, list notice {:?})",
        guest.input_tag(),
        guest.online_play.net.as_ref().map(|n| n.link.clone()),
        guest.online_play.notice(),
        match &guest.mode {
            Mode::Menu(Menu::LanLobby(l)) => l.notice.clone(),
            _ => None,
        }
    );
    let words = ob_net_proto::version_words("the host", theirs);
    assert_eq!(dialog_text(&guest).as_deref(), Some(words.as_str()));
    assert!(words.starts_with("This game is older than the host"), "{words}");
    expect_dialog_then_lobby(&mut guest, &words);
    finish(&mut guest);
    let _ = host.join();
    let _ = std::fs::remove_dir_all(&d);
}

/// The server is gone while the player is in the Game Room and nobody carries the room on.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_server_lost_in_the_room_is_a_dialog_over_the_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port, _) = bot_host(false, None);
    let (mut guest, d) = guest_in_room("lost-room", &mut host, &code, port);
    drop(host);
    until(&mut guest, "the lost connection's dialog", |g| dialog_text(g).is_some());
    expect_dialog_then_lobby(&mut guest, LOST_WORDS);
    finish(&mut guest);
    let _ = std::fs::remove_dir_all(&d);
}

/// The server is gone while the race runs and nobody carries the room on: the race and its world end at the lobby.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_server_lost_mid_race_is_a_dialog_over_the_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port, _) = bot_host(false, None);
    let (mut guest, d) = guest_in_room("lost-race", &mut host, &code, port);
    start_the_race(&mut guest, &mut host, None);
    assert!(play_until(&mut guest, &mut host, 40.0, |g, _| held(g)), "the race is loaded and held: {}", guest.input_tag());
    host.net.race_ready();
    assert!(play_until(&mut guest, &mut host, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    drop(host);
    until(&mut guest, "the lost connection's dialog", |g| dialog_text(g).is_some());
    expect_dialog_then_lobby(&mut guest, LOST_WORDS);
    finish(&mut guest);
    let _ = std::fs::remove_dir_all(&d);
}

/// The connection ends while the race loads or waits on the grid for the others (the host's game has not said it is ready,
/// so the guest holds the grid): the loading words.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_disconnect_while_loading_is_a_dialog_over_the_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port, _) = bot_host(false, Some(60_000_000));
    let (mut guest, d) = guest_in_room("lost-loading", &mut host, &code, port);
    start_the_race(&mut guest, &mut host, None);
    assert!(play_until(&mut guest, &mut host, 40.0, |g, _| held(g)), "the race is loaded and held: {}", guest.input_tag());
    assert!(matches!(guest.online_play.stage, Stage::Ready { .. }), "still waiting for the host's load");
    drop(host);
    until(&mut guest, "the loading dialog", |g| dialog_text(g).is_some());
    expect_dialog_then_lobby(&mut guest, LOST_LOADING_WORDS);
    finish(&mut guest);
    let _ = std::fs::remove_dir_all(&d);
}

/// The server's wait for the loads is over before this game has loaded: the race starts without it, and the game says so
/// and leaves for the lobby instead of holding a grid the room has gone from. The guest is not stepped while the host's
/// bot loads, readies and the server gives up on the guest (a slow load is a game that does not answer in time).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_load_timeout_is_a_dialog_over_the_lobby() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port, _) = bot_host(false, Some(1_500_000));
    let (mut guest, d) = guest_in_room("load-timeout", &mut host, &code, port);
    start_the_race(&mut guest, &mut host, None);
    // The guest game stands still: the host's bot answers the load, and the server counts the guest out after its wait.
    let end = std::time::Instant::now() + Duration::from_secs(30);
    let mut ready_sent = false;
    loop {
        assert!(std::time::Instant::now() < end, "the server did not start the race without the guest");
        host.pump(Some(&car_at(1.0)));
        if !ready_sent && host.events.iter().any(|e| matches!(e, NetEvent::Load { .. })) {
            host.net.race_ready();
            ready_sent = true;
        }
        if host.events.iter().any(|e| matches!(e, NetEvent::Go { .. })) {
            break;
        }
        std::thread::sleep(Duration::from_millis(8));
    }
    assert!(
        alone(&mut guest, 60.0, |g| dialog_text(g).is_some()),
        "the load timeout's dialog, on {}",
        guest.input_tag()
    );
    expect_dialog_then_lobby(&mut guest, LOAD_TIMEOUT_WORDS);
    finish(&mut guest);
    let _ = std::fs::remove_dir_all(&d);
}

/// The host's game dies mid-race while the room can go on without it (the successor is named and every player holds its
/// key): no dialog, the race goes on and the player finishes it; the results list the host as disconnected and Continue
/// leaves for the lobby.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_host_that_leaves_mid_race_leaves_the_race_going_and_the_results_name_it() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    TEST_PORT.with(|c| c.set(Some(0)));
    let (mut host, code, port, join) = bot_host(true, None);
    let (mut guest, d) = guest_in_room("host-left", &mut host, &code, port);
    // A game on a local network is dialled at the address it reported for itself (a test knows no such address).
    guest.online_play.net.as_mut().unwrap().test_standby(ob_net::reserve_port().unwrap());
    // A third player in the room (a bot that readies, loads and drops out of the race at the green): the successor's key goes to every
    // player, and the host's death leaves a player to take the room on besides the one that hosts now.
    let mut bob = Extra { bot: Bot::join("Bob", &join, 2), ready: false, asked: None, loaded: false, out: false };
    start_the_race(&mut guest, &mut host, Some(&mut bob));
    assert!(play_until(&mut guest, &mut host, 40.0, |g, _| { bob.play(); held(g) }), "the race is loaded and held: {}", guest.input_tag());
    host.net.race_ready();
    assert!(play_until(&mut guest, &mut host, 30.0, |g, _| { bob.play(); g.online_play.stage == Stage::Running }), "released");
    // The guest's own race ends without a finish (a believable time needs the whole route driven): it waits on the
    // race for the results, as a player who crossed the line does; the host's race goes on.
    guest.online_report_did_not_finish();
    assert!(guest.online_lobby_waits_for_results() && matches!(guest.mode, Mode::Race(_)));
    assert!(
        play_until(&mut guest, &mut host, 30.0, |g, _| { bob.play(); g.online_play.net.as_ref().is_some_and(|n| n.handover_ready()) }),
        "the successor's key is held: {:?}",
        guest.online_play.net.as_ref().map(|n| (n.link.clone(), n.handover_ready(), n.me))
    );
    drop(host);
    // The host is gone and the race goes on: no dialog at any moment, the guest takes the room over, and the results (the
    // host's line "left") open Event Results.
    let mut dialog = None;
    assert!(
        alone(&mut guest, 60.0, |g| {
            bob.play();
            dialog = dialog.take().or_else(|| dialog_text(g));
            matches!(g.mode, Mode::Menu(Menu::LobbyResults(_)))
        }),
        "Event Results opens: {} (stage {:?}, from lobby {}, room {:?})",
        guest.input_tag(),
        guest.online_play.stage,
        guest.online_play.from_lobby,
        guest.online_play.net.as_ref().and_then(|n| n.room.as_ref()).map(|r| (r.race, r.players.iter().map(|p| (p.profile.name.clone(), p.state)).collect::<Vec<_>>()))
    );
    assert_eq!(dialog, None, "no dialog while the room carries on");
    assert!(guest.online_play.net.as_ref().is_some_and(|n| n.is_host()), "the guest hosts the room now");
    let Mode::Menu(Menu::LobbyResults(r)) = &guest.mode else { unreachable!() };
    let disconnected = ob_menus::frontend::screens::OnlineTime::Label(ob_menus::frontend::screens::DISCONNECTED);
    assert!(r.rows.iter().any(|row| row.name == "Host" && row.time == disconnected), "the host reads Disconnected");
    key(&mut guest, Key::Accept);
    assert!(matches!(guest.mode, Mode::Menu(Menu::LanLobby(_))), "Continue: the LAN Lobby");
    finish(&mut guest);
    let _ = std::fs::remove_dir_all(&d);
}
