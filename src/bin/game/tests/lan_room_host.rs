//! The Game Room, part 2 (#750): the host's controls (Kick Player, the game's settings, Start Race with its
//! countdown), a local Mute per player, a Start from a non-host, and a restarted countdown released on the
//! simulation's 1/60 s ticks at 30, 60, 120 and 200 fps.

use super::online_e2e::{Bot, SERIAL, check_starts, play_until, race_start_with};
use crate::online_net::{Link, NetEvent, OnlineConfig, Role};
use crate::*;
use ob_menus::frontend::screens::{GameRoom, LanLobby, RoomFocus, RoomOption};
use ob_net::JoinCode;
use ob_net_proto::{Access, LobbySetup, RaceMode, RaceSetup};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

/// A host in the Game Room with a guest bot in the room, the game staged (a sprint, four players).
fn room_host(tag: &str) -> (Game, Bot, std::path::PathBuf, JoinCode) {
    let dir = std::env::temp_dir().join(format!("ob-online-room2-{tag}-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.drop_drive();
    let cfg = OnlineConfig {
        name: "Host".into(),
        role: Role::Host {
            identity: dir.join("id"),
            advertise: Some(IpAddr::V4(Ipv4Addr::LOCALHOST)),
            port: 0,
            portmap: None,
            status_file: None,
        },
        rendezvous: None,
        relay: true,
        connection_file: None,
        pass: None,
    };
    game.online_net_begin(cfg);
    let code = JoinCode::parse(game.online_play.net.as_ref().expect("online").code.as_deref().unwrap()).unwrap();
    for _ in 0..1000 {
        game.step_for(1.0 / 60.0).unwrap();
        if game.online_play.net.as_ref().is_some_and(|n| n.link == Link::Online) {
            break;
        }
        std::thread::sleep(Duration::from_millis(10));
    }
    let now = game.now();
    game.lan_room_open(Box::new(LanLobby::new(now)), now);
    let mut bot = Bot::join("Guest", &code, 2);
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.net.as_ref().is_some_and(|n| n.player_count() == 2)));
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    let race = RaceSetup { mode: RaceMode::Sprint, track: u32::from(track), laps: 1, options: 0 };
    game.online_lobby_stage(LobbySetup { name: "Room".into(), race, max_players: 4, access: Access::Open });
    assert!(play_until(&mut game, &mut bot, 10.0, |g, b| g.online_play.net.as_ref().unwrap().lobby().is_some()
        && b.net.lobby().is_some()));
    (game, bot, dir, code)
}

/// The room's focus on the row of `player` (its slot).
fn focus_row_of(game: &mut Game, player: u32) {
    let view = game.lan_room_view();
    let row = view.slots.iter().position(|s| s.as_ref().is_some_and(|p| p.id == player)).expect("on a row");
    let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode else { panic!("in the Game Room") };
    r.focus = RoomFocus::Row(row);
}

fn options(game: &Game) -> Option<Vec<RoomOption>> {
    match &game.mode {
        Mode::Menu(Menu::LanRoom(r)) => r.options.as_ref().map(|o| o.items.clone()),
        _ => None,
    }
}

/// A Start from a guest (the room's button is its Ready, and a Start message sent anyway) is refused by the server and
/// starts nothing: no countdown, no race, and the guest is told.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_start_from_a_guest_starts_nothing() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, _) = room_host("guest-start");
    // The guest's view of the room: its button is Ready, never Start Race.
    let room = bot.net.room.clone().unwrap();
    let view = game.lan_room_view_of(&room, bot.net.me);
    assert!(!view.host && !view.can_start);
    let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
    assert_eq!(r.key(&view, Key::Accept, 0.0), Some(ob_menus::frontend::screens::RoomAction::Ready(true)));
    // The Start message itself, from the guest, with the host ready: refused.
    bot.net.set_ready(true);
    bot.net.lobby_start();
    assert!(play_until(&mut game, &mut bot, 10.0, |_, b| b.events.iter().any(|e| matches!(e, NetEvent::Notice(t) if t.contains("Only the host")))));
    play_until(&mut game, &mut bot, 1.5, |_, _| false);
    assert!(game.online_lobby_countdown().is_none(), "no countdown");
    assert!(bot.net.lobby().is_some_and(|l| l.countdown.is_none()));
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))) && !bot.events.iter().any(|e| matches!(e, NetEvent::Load { .. })));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host's Kick Player, from the guest's row: the guest is told and its session ends; the room shows the host
/// alone; the same name cannot come back (also on a new connection) for the room's life.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_host_kicks_a_player_for_the_rooms_life() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, code) = room_host("kick");
    let guest = bot.net.me.unwrap();
    focus_row_of(&mut game, guest);
    game.menu_key(Key::Accept).unwrap();
    assert_eq!(options(&game), Some(vec![RoomOption::Kick, RoomOption::Mute(false)]), "the host's options");
    game.menu_key(Key::Accept).unwrap();
    assert!(play_until(&mut game, &mut bot, 10.0, |_, b| b.events.iter().any(|e| matches!(e, NetEvent::Kicked))));
    assert!(matches!(bot.net.link, Link::Closed(_)), "the kicked game's session is over");
    assert!(play_until(&mut game, &mut bot, 10.0, |g, _| g.online_play.net.as_ref().unwrap().player_count() == 1));
    assert!(game.lan_room_view().slots.iter().flatten().all(|p| p.me), "the host alone");
    assert_eq!(game.online_play.net.as_ref().unwrap().barred(), ["guest".to_string()]);
    drop(bot);
    // Back on a new connection, the same name: refused.
    let mut again = Bot::join("GUEST", &code, 2);
    assert!(play_until(&mut game, &mut again, 10.0, |_, b| matches!(b.net.link, Link::Closed(_))), "refused");
    assert_eq!(game.online_play.net.as_ref().unwrap().player_count(), 1);
    drop(again);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The kicked game: its session is gone, and the room leaves for the lobby with the original's words in a one-button
/// dialog over it (0x4D2984).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_kicked_game_says_so_over_the_lobby() {
    let mut game = Game::new().unwrap();
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0))));
    game.online_event(NetEvent::Kicked);
    game.lan_room_tick();
    let Mode::Menu(Menu::Dialog(d, outcomes)) = &game.mode else { panic!("a dialog, not {}", game.input_tag()) };
    assert_eq!(d.text, game.label(0x7D16_2708, crate::online_net::KICKED_WORDS));
    assert!(d.text.contains("removed you"));
    assert!(matches!(outcomes.as_slice(), [Mode::Menu(Menu::LanLobby(_))]), "OK goes to the lobby");
    assert!(!game.online_play.kicked, "said once");
}

/// Mute Chat on a player's row is the chat's one mute (#757): the host's mutes the player for the whole room through
/// the server, and the row then reads Unmute Chat; nobody is kicked. (A guest's Mute is local to its game: the chat's
/// own tests.)
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_rows_mute_is_the_chats_mute() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, _) = room_host("mute");
    let guest = bot.net.me.unwrap();
    focus_row_of(&mut game, guest);
    game.menu_key(Key::Accept).unwrap();
    game.menu_key(Key::Down).unwrap();
    game.menu_key(Key::Accept).unwrap();
    assert!(game.lan_room_chat_muted(guest), "muted in the chat's list");
    assert!(game.lan_room_view().slots.iter().flatten().any(|p| p.id == guest && p.muted));
    game.menu_key(Key::Accept).unwrap();
    assert_eq!(options(&game), Some(vec![RoomOption::Kick, RoomOption::Mute(true)]), "the row reads Unmute Chat");
    game.menu_key(Key::Back).unwrap();
    assert!(options(&game).is_none() && matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "Back closes the options");
    play_until(&mut game, &mut bot, 1.0, |_, _| false);
    assert!(game.online_play.chat.muted.contains(&guest), "the server's list (room-wide) has the player");
    assert_eq!(game.online_play.net.as_ref().unwrap().player_count(), 2, "nobody was kicked");
    assert!(!bot.events.iter().any(|e| matches!(e, NetEvent::Kicked)));
    // Unmute through the same row.
    game.menu_key(Key::Accept).unwrap();
    game.menu_key(Key::Down).unwrap();
    game.menu_key(Key::Accept).unwrap();
    assert!(!game.lan_room_chat_muted(guest));
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// The host's Online Race Mode Options: Create Game's screens from the name box with the game's name; Back returns to
/// the room unchanged; a finished edit is staged (a new size and access) and the room comes back.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_host_edits_the_game_from_the_room() {
    use crate::menus::lan_online::LanPage;
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (mut game, mut bot, dir, _) = room_host("edit");
    let me = game.online_play.net.as_ref().unwrap().me.unwrap();
    let open_settings = |game: &mut Game| {
        focus_row_of(game, me);
        game.menu_key(Key::Accept).unwrap();
        assert_eq!(options(game), Some(vec![RoomOption::Car, RoomOption::Settings]), "the host's own row");
        game.menu_key(Key::Down).unwrap();
        game.menu_key(Key::Accept).unwrap();
    };
    open_settings(&mut game);
    let Mode::Menu(Menu::LanOnline(l)) = &game.mode else { panic!("the name box, not {}", game.input_tag()) };
    assert_eq!((l.page, l.field.text.as_str()), (LanPage::Name, "Room"), "the game's name");
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "Back returns to the room");
    assert!(game.online_play.create.is_none() && !game.lan_creating());
    // Again, through to the options: six players, by join code.
    open_settings(&mut game);
    game.menu_key(Key::Accept).unwrap();
    assert!(game.lan_creating(), "Race Mode Select");
    let mut o = match game.lan_create_options(screens::QrMode::Sprint, 0.0) {
        Mode::Menu(Menu::QrOptions(o)) => o,
        _ => panic!("the options"),
    };
    o.lobby = Some(ob_menus::frontend::screens::qr_options::LobbyRows { by_code: true, max_players: 6, ..Default::default() });
    game.lan_create_finish(screens::QrMode::Sprint, o);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "back in the room, not {}", game.input_tag());
    assert!(play_until(&mut game, &mut bot, 10.0, |_, b| b
        .net
        .lobby()
        .is_some_and(|l| l.setup.max_players == 6 && l.setup.access == Access::Code)), "the room has the edit");
    assert_eq!(game.online_play.net.as_ref().unwrap().player_count(), 2, "the session went on");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}

/// Done when (#750): Start Race from the room, a countdown the guest stops, a restarted one with a new number; the
/// race released on the go time's tick and the results taken on a tick, the same at 30, 60, 120 and 200 fps: only
/// the restarted countdown is released, on the first 1/60 s tick at or after its end.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_restarted_countdown_runs_on_ticks_at_30_60_120_and_200_fps() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let mode = screens::QrMode::Sprint;
    let runs: Vec<_> = [30, 60, 120, 200].into_iter().map(|fps| race_start_with(mode, fps, 0, true, true)).collect();
    check_starts(mode, &runs);
    for r in &runs {
        assert_eq!(r.countdowns.len(), 2, "{} fps: two countdowns followed: {:?}", r.fps, r.countdowns);
        assert_eq!(r.released, r.countdowns.last().copied(), "{} fps: only the restarted one is released", r.fps);
        let late = r.countdown_late_us.expect("released");
        assert!((-2_000..=16_667 + 2_000).contains(&late), "{} fps: countdown released {late} us after its end", r.fps);
        assert!(r.results_tick.is_some(), "{} fps: the results", r.fps);
    }
}
