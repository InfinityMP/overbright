//! #748: Create Game in the LAN lobby (online play on). The notice first, then the name box (UI_PC_LAN, "Game name"),
//! Race Mode Select, Track Select and Race Mode Options (the Quick Race screens with the original's LAN titles and a
//! lobby game's rows); a lobby game is created with each mode a lobby races; settings the game cannot run are refused
//! with a message; every control answers the keyboard, the pad and the mouse; with online play off the Quick Race
//! screens are as before.
use super::Wait;
use super::online_e2e::SERIAL;
use crate::menus::lan_create::{RACE_MODE_SELECT, TRACK_SELECT};
use ob_online::lan::TEST_DISCOVERY;
use crate::menus::lan_online::LanPage;
use crate::online_session::TEST_PORT;
use crate::*;
use ob_launcher::launcher::online::{OnlinePrefs, identity_file};
use ob_menus::frontend::options::RowId;
use ob_menus::frontend::screens::qr_options::LobbyRows;
use ob_net_proto::{Access, RaceMode};
use ob_pad::pad::host::Btn;
use std::path::PathBuf;
use std::time::{Duration, Instant};

pub(super) fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-lan-create-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A game with Online on (no room), going by `name` online, its lobby open on a port nobody answers.
pub(super) fn in_lobby(dir: &std::path::Path, name: &str) -> Game {
    let mut game = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: name.into(), address: "127.0.0.1".into(), ..Default::default() };
    game.online_play.settings = Some(p.settings(&identity_file(dir)));
    TEST_DISCOVERY.with(|c| c.set(Some(quiet_port())));
    game.act(Action::Lan, MenuKind::Main).unwrap();
    until(&mut game, "the search", |g| g.online_play.lan_search.is_none());
    game
}

pub(super) fn quiet_port() -> u16 {
    std::net::UdpSocket::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port()
}

pub(super) fn until(game: &mut Game, what: &str, mut done: impl FnMut(&Game) -> bool) {
    let mut end = Wait::secs(8);
    while !done(game) {
        assert!(!end.out(), "timed out waiting for {what}");
        game.step_for(1.0 / 60.0).unwrap();
        std::thread::sleep(Duration::from_millis(5));
    }
}

pub(super) fn key(game: &mut Game, k: Key) {
    game.menu_key(k).unwrap();
}

/// Hosting or joining opens the Game Room (#749).
fn in_room(game: &Game) -> bool {
    matches!(game.mode, Mode::Menu(Menu::LanRoom(_)))
}

/// The room's Back, OK on its question: the session ends and the lobby is back.
fn leave_room(game: &mut Game) {
    key(game, Key::Back);
    key(game, Key::Left);
    key(game, Key::Accept);
    game.step_for(1.0 / 60.0).unwrap();
}

pub(super) fn page(game: &Game) -> Option<LanPage> {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => Some(o.page),
        _ => None,
    }
}

fn name_text(game: &Game) -> String {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o.field.text.clone(),
        _ => panic!("not the name box"),
    }
}

fn strip(game: &Game) -> (Option<String>, Vec<Action>) {
    match &game.mode {
        Mode::Menu(Menu::Icons(m, MenuKind::QrMode)) => (m.title.clone(), m.options.iter().map(|o| o.action).collect()),
        _ => panic!("not the mode strip"),
    }
}

fn options(game: &Game) -> ob_menus::frontend::quick_race::QrOptions {
    match &game.mode {
        Mode::Menu(Menu::QrOptions(o)) => o.clone(),
        _ => panic!("not Race Mode Options"),
    }
}

fn option_rows(game: &Game) -> Vec<RowId> {
    let o = options(game);
    let r = game.settings.qr[ob_menus::frontend::quick_race::race_type(o.mode)];
    o.rows(&game.game_data.career, &r, true).iter().map(|r| r.id).collect()
}

/// Accept on the mode strip plays its FORWARD first: steps until the track list is up.
fn pick_mode(game: &mut Game, mode: screens::QrMode) {
    let (_, actions) = strip(game);
    let at = actions.iter().position(|a| *a == Action::QrMode(mode)).expect("the mode is offered");
    let now = match &game.mode {
        Mode::Menu(Menu::Icons(m, _)) => m.selected,
        _ => 0,
    };
    for _ in now..at {
        key(game, Key::Right);
    }
    for _ in at..now {
        key(game, Key::Left);
    }
    key(game, Key::Accept);
    until(game, "Track Select", |g| matches!(g.mode, Mode::Menu(Menu::QuickRace(_))));
}

/// From the lobby (Create Game focused) through every screen by keys: the notice when it shows, the name typed over
/// (None: the online name kept), the mode, the track Quick Race has for it, Access and Maximum Players, Continue.
pub(super) fn create(game: &mut Game, name: Option<&str>, mode: screens::QrMode, by_code: bool, players: u8) {
    create_with(game, name, mode, by_code, false, players);
}

/// [`create`], with "Play On: Server" chosen when `on_server` (a lobby server must be set up: the row is there then).
pub(super) fn create_with(
    game: &mut Game,
    name: Option<&str>,
    mode: screens::QrMode,
    by_code: bool,
    on_server: bool,
    players: u8,
) {
    key(game, Key::Accept);
    create_from_name(game, name, mode, by_code, on_server, players);
}

/// [`create_with`] from where Create Game's first screen (the notice, or the name box) is up already.
pub(super) fn create_from_name(
    game: &mut Game,
    name: Option<&str>,
    mode: screens::QrMode,
    by_code: bool,
    on_server: bool,
    players: u8,
) {
    if page(game) == Some(LanPage::Notice) {
        key(game, Key::Accept);
    }
    assert_eq!(page(game), Some(LanPage::Name), "the name box");
    if let Some(n) = name {
        for _ in 0..30 {
            game.key_down(KeyCode::Backspace, None, false);
        }
        game.key_down(KeyCode::KeyA, Some(n), false);
    }
    key(game, Key::Accept);
    pick_mode(game, mode);
    key(game, Key::Accept);
    assert!(options(game).lobby.is_some(), "Race Mode Options");
    if by_code {
        key(game, Key::Right); // Access is the first row
    }
    if on_server {
        key(game, Key::Down);
        assert_eq!(option_rows(game)[options(game).selected], RowId::LobbyWhere);
        key(game, Key::Right);
    }
    for _ in 0..8 {
        key(game, Key::Down);
    }
    assert_eq!(option_rows(game)[options(game).selected], RowId::LobbyMaxPlayers);
    while options(game).lobby.unwrap().max_players != players {
        key(game, Key::Right);
    }
    key(game, Key::Accept);
}

/// The walk through Create Game's screens: the notice first, the name box with the online name, Race Mode Select with
/// the lobby's modes only, Track Select, Race Mode Options with Access, the race's rows and Maximum Players; Back goes
/// one screen back on each; Continue hosts the room with the lobby game chosen, which the room then holds.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn create_game_walks_the_originals_screens_and_hosts_the_game_chosen() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("walk");
    TEST_PORT.with(|c| c.set(Some(0)));
    let mut game = in_lobby(&d, "Ann");
    key(&mut game, Key::Accept); // Create Game
    assert_eq!(page(&game), Some(LanPage::Notice), "the first-use notice comes first");
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))) && game.online_play.net.is_none());
    key(&mut game, Key::Accept);
    key(&mut game, Key::Accept); // Continue on the notice
    assert_eq!(page(&game), Some(LanPage::Name));
    assert_eq!(name_text(&game), "Ann", "the name box starts with the online name");
    assert!(game.online_play.net.is_none(), "nothing hosts before the screens are through");
    // The name box: typing edits, Back returns to the lobby, Create Game comes back to it without the notice.
    game.key_down(KeyCode::KeyA, Some("'s Sprint"), false);
    assert_eq!(name_text(&game), "Ann's Sprint");
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))));
    key(&mut game, Key::Accept);
    assert_eq!(page(&game), Some(LanPage::Name));
    game.key_down(KeyCode::KeyA, Some("'s Sprint"), false);
    key(&mut game, Key::Accept);
    // Race Mode Select: the original's LAN title and the six modes that race online, in the original's order (#753).
    let (title, actions) = strip(&game);
    let want = game.label(RACE_MODE_SELECT, "Race Mode Select");
    assert_eq!(title.as_deref(), Some(want.as_str()));
    assert_eq!(want, "Race Mode Select");
    let mut modes: Vec<_> =
        actions.iter().filter_map(|a| if let Action::QrMode(m) = a { Some(*m) } else { None }).collect();
    modes.sort_by_key(|m| *m as u8);
    let mut lobby_modes = vec![
        screens::QrMode::Circuit,
        screens::QrMode::Sprint,
        screens::QrMode::Drag,
        screens::QrMode::Drift,
        screens::QrMode::Url,
        screens::QrMode::StreetX,
    ];
    lobby_modes.sort_by_key(|m| *m as u8);
    assert_eq!(modes, lobby_modes);
    assert_eq!(actions.len(), 6, "no Free Run, saved races or time trials in Create Game");
    assert_eq!(
        actions.iter().filter_map(|a| if let Action::QrMode(m) = a { Some(*m) } else { None }).collect::<Vec<_>>(),
        [
            screens::QrMode::Circuit,
            screens::QrMode::Sprint,
            screens::QrMode::Drag,
            screens::QrMode::Drift,
            screens::QrMode::StreetX,
            screens::QrMode::Url,
        ],
        "the original's strip order"
    );
    // Back: the name box with the name typed.
    key(&mut game, Key::Back);
    until(&mut game, "the name box", |g| page(g) == Some(LanPage::Name));
    assert_eq!(name_text(&game), "Ann's Sprint");
    key(&mut game, Key::Accept);
    pick_mode(&mut game, screens::QrMode::Sprint);
    match &game.mode {
        Mode::Menu(Menu::QuickRace(qr)) => {
            assert_eq!(qr.title.as_deref(), Some(game.label(TRACK_SELECT, "Track Select").as_str()));
            assert_eq!(qr.mode, screens::QrMode::Sprint);
        }
        _ => unreachable!(),
    }
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::QrMode))), "Track Select's Back: the strip");
    pick_mode(&mut game, screens::QrMode::Sprint);
    key(&mut game, Key::Accept);
    // Race Mode Options: Access first, Maximum Players last, the race's own rows between (a sprint has no laps).
    let rows = option_rows(&game);
    assert_eq!(rows.first(), Some(&RowId::LobbyAccess));
    assert_eq!(rows.last(), Some(&RowId::LobbyMaxPlayers));
    assert!(!rows.contains(&RowId::QrLaps) && !rows.contains(&RowId::QrOpponents));
    assert_eq!(options(&game).lobby, Some(LobbyRows { by_code: false, max_players: 4, code_asked: true, ..Default::default() }));
    key(&mut game, Key::Back);
    assert!(matches!(game.mode, Mode::Menu(Menu::QuickRace(_))), "Options' Back: the track list");
    key(&mut game, Key::Accept);
    key(&mut game, Key::Right); // Access: Join Code
    for _ in 0..8 {
        key(&mut game, Key::Down);
    }
    key(&mut game, Key::Right);
    key(&mut game, Key::Right); // 6 players
    assert_eq!(options(&game).lobby, Some(LobbyRows { by_code: true, max_players: 6, code_asked: true, ..Default::default() }));
    let track = game.settings.qr[ob_menus::frontend::quick_race::race_type(screens::QrMode::Sprint)].track;
    key(&mut game, Key::Accept);
    assert!(in_room(&game), "Continue hosts: {:?}", game.online_play.notice_text());
    assert!(game.online_play.create.is_none() && !game.online_play.picking);
    until(&mut game, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()));
    let staged = game.online_play.net.as_ref().unwrap().lobby().unwrap().setup.clone();
    assert_eq!(
        (staged.name.as_str(), staged.race.mode, staged.race.track, staged.max_players, staged.access),
        ("Ann's Sprint", RaceMode::Sprint, u32::from(track), 6, Access::Code)
    );
    // Back from the room, OK: the lobby.
    leave_room(&mut game);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))));
    assert!(game.online_play.net.is_none());
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// A lobby game is created with each mode a lobby races (Circuit, Sprint, URL, Street X, Drag and Drift): the room holds the mode,
/// the track Quick Race chose for it and, for the lapped modes, the laps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_game_is_created_with_each_mode() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let d = dir("modes");
    TEST_PORT.with(|c| c.set(Some(0)));
    let mut game = in_lobby(&d, "Ann");
    for (mode, want) in [
        (screens::QrMode::Circuit, RaceMode::Circuit),
        (screens::QrMode::Sprint, RaceMode::Sprint),
        (screens::QrMode::Url, RaceMode::Url),
        (screens::QrMode::StreetX, RaceMode::StreetX),
        (screens::QrMode::Drag, RaceMode::Drag),
        (screens::QrMode::Drift, RaceMode::Drift),
    ] {
        let players = 2 + want as u8 % 6;
        create(&mut game, Some(&format!("{want:?} game")), mode, false, players);
        assert!(in_room(&game), "{want:?}: {:?}", game.online_play.notice_text());
        until(&mut game, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()));
        let s = game.online_play.net.as_ref().unwrap().lobby().unwrap().setup.clone();
        let r = game.settings.qr[ob_menus::frontend::quick_race::race_type(mode)];
        assert_eq!(
            (s.name, s.race.mode, s.race.track, s.max_players),
            (format!("{want:?} game"), want, u32::from(r.track), players)
        );
        assert_eq!(s.race.laps, if want.lapped() { r.laps as u8 } else { 1 });
        // Leave, back to the lobby, Create Game focused again.
        leave_room(&mut game);
        assert!(game.online_play.net.is_none());
        assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))));
    }
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

fn dialog_text(game: &Game) -> String {
    match &game.mode {
        Mode::Menu(Menu::Dialog(d, _)) => d.text.clone(),
        _ => panic!("no dialog"),
    }
}

/// What the game cannot run is refused with a dialog saying why, over the screen it came from (OK returns there), and
/// nothing hosts: an empty name, a track this game lacks, a track that does not run the mode, a mode a lobby does not
/// race, more players than a room takes.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn settings_the_game_cannot_run_are_refused_with_a_message() {
    let d = dir("refused");
    let mut game = in_lobby(&d, "Ann");
    game.online_play.notice_seen = true;
    key(&mut game, Key::Accept);
    for _ in 0..10 {
        game.key_down(KeyCode::Backspace, None, false);
    }
    key(&mut game, Key::Accept);
    assert!(dialog_text(&game).contains("Type a name"), "{}", dialog_text(&game));
    key(&mut game, Key::Accept); // OK
    assert_eq!(page(&game), Some(LanPage::Name), "OK: back in the name box");
    game.key_down(KeyCode::KeyA, Some("Night"), false);
    key(&mut game, Key::Accept);
    pick_mode(&mut game, screens::QrMode::Circuit);
    key(&mut game, Key::Accept);
    let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Circuit);
    // A track this game does not have (a record from another game's data).
    let kept = game.settings.qr[ty].track;
    game.settings.qr[ty].track = 9999;
    key(&mut game, Key::Accept);
    assert!(dialog_text(&game).contains("does not have this track"), "{}", dialog_text(&game));
    key(&mut game, Key::Accept);
    assert!(options(&game).lobby.is_some(), "OK: back on Race Mode Options");
    // A track that does not run Circuit: a drag track.
    let drag = game
        .game_data
        .career
        .tracks
        .values()
        .find(|t| !t.hidden && t.runs_race_type(2) && !t.runs_race_type(0))
        .map(|t| t.number)
        .expect("a drag-only track");
    game.settings.qr[ty].track = drag;
    key(&mut game, Key::Accept);
    assert!(dialog_text(&game).contains("does not run that race mode"), "{}", dialog_text(&game));
    key(&mut game, Key::Accept);
    game.settings.qr[ty].track = kept;
    assert!(game.online_play.net.is_none(), "nothing hosted");
    // The checks themselves: a mode a lobby does not race, too many players, too many laps.
    let rows = LobbyRows { by_code: false, max_players: 4, ..Default::default() };
    assert!(game.lan_create_setup(screens::QrMode::FreeRun, rows).unwrap_err().contains("not raced in a lobby"));
    // Drag and Drift are raced in a lobby too (#753), on a track that runs them (Track Select's pick).
    for mode in [screens::QrMode::Drag, screens::QrMode::Drift] {
        let t = game.quick_track_select(mode, 0.0).unwrap().tracks[0].number;
        game.settings.qr[ob_menus::frontend::quick_race::race_type(mode)].track = t;
        assert!(game.lan_create_setup(mode, rows).is_ok(), "{mode:?}: {:?}", game.lan_create_setup(mode, rows));
    }
    let nine = LobbyRows { by_code: false, max_players: 9, ..Default::default() };
    assert!(game.lan_create_setup(screens::QrMode::Circuit, nine).unwrap_err().contains("2 to 8 players"));
    game.settings.qr[ty].laps = 11;
    assert!(game.lan_create_setup(screens::QrMode::Circuit, rows).unwrap_err().contains("laps"));
    game.settings.qr[ty].laps = 3;
    assert!(game.lan_create_setup(screens::QrMode::Circuit, rows).is_ok());
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

fn ticks(game: &mut Game, n: usize) {
    for _ in 0..n {
        game.advance(1.0 / 60.0).unwrap();
    }
}

fn press(game: &mut Game, b: Btn) {
    game.platform.pads.devices[0].inputs.buttons[b as usize] = true;
    ticks(game, 1);
    game.platform.pads.devices[0].inputs.buttons[b as usize] = false;
    ticks(game, 2);
}

fn mouse(game: &mut Game, at: glam::Vec2, click: bool) {
    let f = game.ui_frame().expect("a frame");
    let p = glam::Vec2::new(f.origin.0 + at.x * f.scale.0, f.origin.1 + at.y * f.scale.1);
    game.mouse_frame(p, click, 0.0).unwrap();
    ticks(game, 1);
}

fn keys_up(game: &Game) -> bool {
    matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.field.keys.is_some())
}

/// The name box answers the keyboard (typing, Backspace, Tab for the keys, paste's rules), the pad (Select shows the
/// keys, the d-pad moves, Select types, Done goes on) and the mouse (a click shows the keys, a click on a key types
/// it), with On-Screen Keys and Paste on; off, it is typing only. The other screens are Quick Race's (their keyboard,
/// pad and mouse are the ones Quick Race has); their Race Mode Options rows step with Left / Right.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_name_box_answers_keyboard_pad_and_mouse() {
    let d = dir("inputs");
    let mut game = in_lobby(&d, "Ann");
    game.online_play.notice_seen = true;
    game.explore(None).unwrap();
    game.platform.pads = ob_pad::pad::host::Host::scripted("0 connect 1 045e 0b12\n");
    let open = |game: &mut Game| {
        let lobby = Box::new(screens::LanLobby::new(game.now()));
        game.online_play.create = None;
        game.lan_create_name(lobby, game.now());
        ticks(game, 2);
    };
    // Setting off: typing only; Tab and a click do not show keys; Enter goes on.
    game.settings.enh.pad.text_entry = false;
    open(&mut game);
    game.key_down(KeyCode::KeyB, Some("b!"), false);
    assert_eq!(name_text(&game), "Annb", "the box takes the game name's characters only");
    game.key_down(KeyCode::Backspace, None, false);
    assert_eq!(name_text(&game), "Ann");
    game.key_down(KeyCode::Tab, None, false);
    assert!(!keys_up(&game));
    mouse(&mut game, glam::Vec2::new(320.0, 220.0), true);
    assert!(!keys_up(&game));
    game.key(KeyCode::Enter, &mut || {}).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::QrMode))), "Enter: Race Mode Select");
    // Setting on, keyboard: Tab shows the keys, Escape hides them, the box stays.
    game.settings.enh.pad.text_entry = true;
    open(&mut game);
    game.key_down(KeyCode::Tab, None, false);
    assert!(keys_up(&game));
    game.key(KeyCode::Escape, &mut || {}).unwrap();
    assert!(!keys_up(&game) && page(&game) == Some(LanPage::Name));
    // Pad: Select shows the keys, Select types the focused key ("a"), the d-pad moves to Done, Select goes on.
    press(&mut game, Btn::South);
    assert!(keys_up(&game), "the pad's Select: the keys");
    press(&mut game, Btn::South);
    assert_eq!(name_text(&game), "Anna");
    use ob_menus::frontend::text_entry::KeyAction;
    let focused = |game: &Game| match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o.field.keys.as_ref().unwrap().focused(),
        _ => unreachable!(),
    };
    // The d-pad: down to the bottom row (Shift, Space, Erase, Done), then right to Done.
    for _ in 0..12 {
        if matches!(focused(&game), KeyAction::Shift | KeyAction::Space | KeyAction::Erase | KeyAction::Done) {
            break;
        }
        press(&mut game, Btn::Down);
    }
    for _ in 0..6 {
        if focused(&game) == KeyAction::Done {
            break;
        }
        press(&mut game, Btn::Right);
    }
    assert_eq!(focused(&game), KeyAction::Done);
    press(&mut game, Btn::South);
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::QrMode))), "Done: Race Mode Select");
    // The pad's Back on the strip: the name box with "Anna"; Back again: the lobby.
    press(&mut game, Btn::East);
    until(&mut game, "the name box", |g| page(g) == Some(LanPage::Name));
    assert_eq!(name_text(&game), "Anna");
    press(&mut game, Btn::East);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanLobby(_))), "the pad's Back: the lobby");
    // Mouse: a click on the box shows the keys; a click on a key types it.
    open(&mut game);
    mouse(&mut game, glam::Vec2::new(320.0, 220.0), true);
    assert!(keys_up(&game), "a click: the keys");
    let b = match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o.field.keys.as_ref().unwrap().rows()[0][1].clone(),
        _ => unreachable!(),
    };
    assert_eq!(b.action, ob_menus::frontend::text_entry::KeyAction::Char('b'));
    let centre = b.lo + b.size * 0.5;
    mouse(&mut game, centre, true);
    assert_eq!(name_text(&game), "Annb", "a click on the key b");
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&d);
}

/// Online off (the default): the Quick Race screens are as before: the mode strip has no title of its own and every
/// mode, the track list its package's title, the options the Quick Race rows; Create Game's state is never set.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_quick_race_is_unchanged() {
    let mut game = Game::new().unwrap();
    assert!(!game.online_on());
    let Mode::Menu(Menu::Icons(m, _)) = game.icon_menu(MenuKind::QrMode) else { panic!() };
    assert!(m.title.is_none());
    assert!(m.options.iter().any(|o| o.action == Action::QrMode(screens::QrMode::Drag)));
    assert!(m.options.iter().any(|o| o.action == Action::QrMode(screens::QrMode::FreeRun)));
    game.act(Action::QrMode(screens::QrMode::Circuit), MenuKind::QrMode).unwrap();
    let Mode::Menu(Menu::QuickRace(qr)) = &game.mode else { panic!() };
    assert!(qr.title.is_none());
    key(&mut game, Key::Accept);
    assert!(options(&game).lobby.is_none() && !options(&game).online);
    assert!(game.online_play.create.is_none() && !game.lan_creating());
}

/// A game created through the screens is listed in another game's lobby with what was chosen: its name, mode, six
/// places and the lock of a join-code game (the real lobby query over loopback).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_created_game_is_listed_elsewhere_as_chosen() {
    let _one = SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (dh, dg) = (dir("listed-host"), dir("listed-guest"));
    TEST_PORT.with(|c| c.set(Some(0)));
    let mut host = in_lobby(&dh, "Ann");
    TEST_DISCOVERY.with(|c| c.set(Some(0)));
    create(&mut host, Some("Friday Sprint"), screens::QrMode::Sprint, true, 6);
    assert!(in_room(&host), "{:?}", host.online_play.notice_text());
    until(&mut host, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()));
    let port =
        host.online_play.net.as_ref().and_then(|n| n.server()).and_then(|h| h.discovery_port()).expect("answers");
    let t = Instant::now();
    until(&mut host, "a moment", |_| t.elapsed() > Duration::from_millis(300));
    TEST_DISCOVERY.with(|c| c.set(Some(port)));
    let mut guest = Game::new().unwrap();
    let p = OnlinePrefs { on: true, name: "Bob".into(), address: "127.0.0.1".into(), ..Default::default() };
    guest.online_play.settings = Some(p.settings(&identity_file(&dg)));
    guest.act(Action::Lan, MenuKind::Main).unwrap();
    until(&mut guest, "the search", |g| g.online_play.lan_search.is_none());
    let rows = match &guest.mode {
        Mode::Menu(Menu::LanLobby(l)) => l.rows.clone(),
        _ => panic!("not the lobby"),
    };
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(
        (r.name.as_str(), r.mode, r.racers, r.max_players, r.locked),
        ("Friday Sprint", ob_menus::frontend::screens::LobbyMode::Sprint, 1, 6, true)
    );
    host.online_session_leave();
    TEST_PORT.with(|c| c.set(None));
    TEST_DISCOVERY.with(|c| c.set(None));
    let _ = std::fs::remove_dir_all(&dh);
    let _ = std::fs::remove_dir_all(&dg);
}
