//! The Game Room (#749): what the room shows from the room's state, its car select, and a race from it that writes no
//! career save.

use super::online_e2e::{Bot, SERIAL, lobby_start, play_until};
use crate::online_net::{Link, OnlineConfig, Role};
use crate::online_race::Stage;
use crate::*;
use ob_menus::frontend::screens::{GameRoom, LanLobby, RoomFocus};
use ob_net::JoinCode;
use ob_net_proto::{Access, Lobby, LobbySetup, LobbyState, PlayerInfo, Profile, RaceMode, RaceSetup, RoomState};
use std::net::{IpAddr, Ipv4Addr};
use std::time::Duration;

fn car(game: &Game, name: &str) -> u16 {
    game.game_data.car_types.iter().position(|t| t.name == name).expect("car") as u16
}

fn room(game: &Game, guest_state: LobbyState) -> RoomState {
    let player = |id: u32, name: &str, c: &str, slot: u8, state| PlayerInfo {
        id,
        profile: Profile { name: name.into(), car: car(game, c), color: 0 },
        slot,
        state,
        activity: Default::default(),
    };
    let track = *game.game_data.career.tracks.keys().min().unwrap();
    RoomState {
        room: "lan".into(),
        host: 1,
        players: vec![player(1, "Host", "RX8", 0, LobbyState::NotReady), player(2, "Guest", "350Z", 1, guest_state)],
        race: Default::default(),
        lobby: Some(Lobby {
            setup: LobbySetup {
                name: "Game".into(),
                race: RaceSetup { mode: RaceMode::Sprint, track: u32::from(track), laps: 1, options: 0 },
                max_players: 4,
                access: Access::Open,
            },
            countdown: None,
        }),
    }
}

/// Every player's row shows its own car, the same for the host and the joiner; the host is marked; Start Race opens
/// only with every other player ready; a sprint's laps read N/A.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_joiners_car_shows_in_its_slot_for_everybody() {
    let game = Game::new().unwrap();
    let r = room(&game, LobbyState::NotReady);
    let name = |c: &str| game.game_data.assets.strings.label(&format!("CAR_NAME_{c}"));
    let (host, guest) = (game.lan_room_view_of(&r, Some(1)), game.lan_room_view_of(&r, Some(2)));
    for v in [&host, &guest] {
        let rows: Vec<_> = v.slots.iter().flatten().collect();
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].name.as_str(), rows[0].car.clone(), rows[0].host), ("Host", name("RX8"), true));
        assert_eq!((rows[1].name.as_str(), rows[1].car.clone(), rows[1].host), ("Guest", name("350Z"), false));
        assert!(!name("350Z").is_empty());
        assert_eq!(v.max_players, 4);
        assert_eq!(v.laps, game.label(0x7F2F_7AD6, "N/A"));
    }
    assert!(host.host && !guest.host);
    assert!(guest.slots[1].as_ref().unwrap().me && !host.slots[1].as_ref().unwrap().me);
    assert!(!host.can_start, "the guest is not ready");
    let ready = game.lan_room_view_of(&room(&game, LobbyState::Ready), Some(1));
    assert!(ready.can_start && ready.slots[1].as_ref().unwrap().ready);
    assert!(game.lan_room_view_of(&room(&game, LobbyState::Ready), Some(2)).ready, "the guest's own mark");
    // A car number this game lacks shows no name (never another car's).
    let mut odd = room(&game, LobbyState::NotReady);
    odd.players[1].profile.car = u16::MAX;
    assert_eq!(game.lan_room_view_of(&odd, Some(1)).slots[1].as_ref().unwrap().car, "");
}

/// The own row opens Quick Race's car select with the stock cars only; the triggers do not switch to another list; a
/// pick returns to the room with that car (no parts), Back returns with the car kept.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_rooms_car_select_lists_stock_cars_and_returns() {
    let mut game = Game::new().unwrap();
    game.online_play.room_shot = Some((room(&game, LobbyState::NotReady), 2));
    let mut r = GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0);
    r.focus = RoomFocus::Row(1);
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(r)));
    game.quick.parts = Some(Default::default());
    game.menu_key(Key::Accept).unwrap();
    let stock: Vec<String> = game.qr_cars(1).into_iter().map(|c| c.name).collect();
    let listed = |g: &Game| match &g.mode {
        Mode::Menu(Menu::CarLot(l)) => l.cars.iter().map(|c| c.name.clone()).collect::<Vec<_>>(),
        _ => panic!("the car select is up"),
    };
    assert_eq!(listed(&game), stock);
    game.menu_key(Key::RTrigger).unwrap();
    assert_eq!(listed(&game), stock, "the triggers keep the stock list");
    game.menu_key(Key::Right).unwrap();
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "back in the room");
    assert_eq!(game.quick.car.as_deref(), Some(stock[1].as_str()));
    assert!(game.quick.parts.is_none(), "a stock car races without parts");
    game.menu_key(Key::Accept).unwrap();
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "{}", mode_name(&game));
    assert_eq!(game.quick.car.as_deref(), Some(stock[1].as_str()), "Back keeps the car");
}

/// A guest's Back while ready does nothing; otherwise Back asks first (Cancel focused) and OK leaves to the lobby.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn leaving_the_room_asks_first() {
    let mut game = Game::new().unwrap();
    game.online_play.room_shot = Some((room(&game, LobbyState::Ready), 2));
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0))));
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))), "a ready guest stays");
    game.online_play.room_shot = Some((room(&game, LobbyState::NotReady), 2));
    game.menu_key(Key::Back).unwrap();
    let Mode::Menu(Menu::Dialog(d, _)) = &game.mode else { panic!("the question") };
    assert_eq!(d.selected, 1, "Cancel focused");
    game.menu_key(Key::Accept).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(ref r)) if !r.leaving), "Cancel stays");
    game.menu_key(Key::Back).unwrap();
    game.menu_key(Key::Left).unwrap();
    game.menu_key(Key::Accept).unwrap();
    game.step_for(1.0 / 60.0).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "OK leaves to the lobby");
}

fn mode_name(game: &Game) -> String {
    game.input_tag()
}

/// Every file under the profiles' folder: path, length, modified time.
fn saves() -> Vec<(std::path::PathBuf, u64, Option<std::time::SystemTime>)> {
    fn walk(d: &std::path::Path, out: &mut Vec<(std::path::PathBuf, u64, Option<std::time::SystemTime>)>) {
        let Ok(rd) = std::fs::read_dir(d) else { return };
        for e in rd.flatten() {
            let p = e.path();
            match e.metadata() {
                Ok(m) if m.is_dir() => walk(&p, out),
                Ok(m) => out.push((p, m.len(), m.modified().ok())),
                Err(_) => {}
            }
        }
    }
    let mut out = Vec::new();
    walk(&ob_menus::frontend::profiles::root(), &mut out);
    out.sort();
    out
}

/// A race started from the Game Room and ended writes no career save: nothing under the
/// profiles' folder changes and no save point comes up. The loaded profile's career is the same; only the race totals
/// and records move, as for any race the original loads (0x541A60 / 0x515990, held in memory).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_race_never_writes_a_career_save() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let dir = std::env::temp_dir().join(format!("ob-online-room-save-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let mut game = Game::new().unwrap();
    game.drop_drive();
    let mut p = ob_menus::frontend::career::Profile::new("ROOMSAVE");
    p.scratch = false;
    game.profile = Some(p);
    game.settings.autosave = true;
    let career = |g: &Game| {
        let mut p = g.profile.clone().unwrap();
        p.totals = ob_menus::frontend::career::RaceTotals([0; 0x50]);
        p.records.clear();
        p.best.clear();
        format!("{p:?}")
    };
    let before = (saves(), career(&game));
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
    assert!(game.quick.car.is_some(), "the room sets a stock car");
    let mut bot = Bot::join("Guest", &code, 2);
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g
        .online_play
        .net
        .as_ref()
        .is_some_and(|n| n.player_count() == 2)));
    let track = game.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    let setup = RaceSetup { mode: RaceMode::Sprint, track: u32::from(track), laps: 1, options: 0 };
    lobby_start(&mut game, &mut bot, setup, &mut |g, b, secs, done| play_until(g, b, secs, |g, b| done(g, b)));
    bot.net.race_ready();
    assert!(play_until(&mut game, &mut bot, 30.0, |g, _| g.online_play.stage == Stage::Running), "released");
    game.online_report_did_not_finish();
    bot.net.did_not_finish();
    assert!(play_until(&mut game, &mut bot, 20.0, |g, _| g.online_play.results.is_some()
        && g.online_play.stage == Stage::None));
    // The race's end goes where the lobby race's end leads (#751 / #752: the original leaves the room for the LAN
    // Lobby); never a save point.
    assert!(!matches!(game.mode, Mode::Race(_)));
    play_until(&mut game, &mut bot, 1.0, |_, _| false);
    assert!(!matches!(game.mode, Mode::Menu(Menu::McMain(_) | Menu::McMessage(..))), "no save point");
    assert_eq!((saves(), career(&game)), before, "no career save written");
    assert_eq!(game.profile.as_ref().unwrap().totals.started(), 1, "the race counts as loaded");
    drop(bot);
    let _ = std::fs::remove_dir_all(&dir);
}
