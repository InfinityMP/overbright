//! The Game Room's chat (#757): what is typed and shown is clean, chat off means no chat UI, the pad and keyboard and
//! mouse reach it, Mute, and the log is written only when the setting is on.

use crate::menus::room_chat::ChatMouse;
use crate::online_net::clean_remote_chat;
use crate::*;
use glam::Vec2;
use ob_menus::frontend::screens::{CHAT_AREA, ChatKind, ChatMode, GameRoom, LanLobby, RoomFocus};
use ob_menus::frontend::text_entry::TextRules;
use ob_net_proto::{Access, Lobby, LobbySetup, LobbyState, PlayerInfo, Profile, RaceMode, RaceSetup, RoomState};

fn room(game: &Game) -> RoomState {
    let player = |id: u32, name: &str, slot: u8| PlayerInfo {
        id,
        profile: Profile { name: name.into(), car: 0, color: 0 },
        slot,
        state: LobbyState::NotReady,
        activity: Default::default(),
    };
    let track = *game.game_data.career.tracks.keys().min().unwrap();
    RoomState {
        room: "lan".into(),
        host: 1,
        players: vec![player(1, "Host", 0), player(2, "Guest", 1), player(3, "Third", 2)],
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

/// A room as the guest (player 2) sees it, with or without chat from the server.
fn in_room(chat: bool) -> Game {
    let mut game = Game::new().unwrap();
    game.online_play.room_shot = Some((room(&game), 2));
    game.online_play.chat.shot = chat;
    game.mode = Mode::Menu(Menu::LanRoom(Box::new(GameRoom::new(Box::new(LanLobby::new(0.0)), 0.0))));
    game
}

fn lines(game: &Game) -> Vec<(ChatKind, String, String)> {
    game.online_play.chat.chat.lines.iter().map(|l| (l.kind, l.who.clone(), l.text.clone())).collect()
}

/// The game's glyph test and the protocol's are one set, and the chat box's rules take exactly it: nothing the protocol
/// refuses is ever shown or typed, and the front end's `^` and every control character are out.
#[test]
fn what_the_box_draws_is_what_the_protocol_allows() {
    for c in (0..0x3000u32).filter_map(char::from_u32) {
        assert_eq!(ob_menus::frontend::screens::chat_glyph(c), ob_net_proto::remote_glyph(c), "{c:?}");
        assert_eq!(TextRules::CHAT.accepts(c), c.is_ascii_alphanumeric() || ob_net_proto::remote_glyph(c), "{c:?}");
    }
    assert!(!ob_menus::frontend::screens::chat_glyph('^') && !TextRules::CHAT.accepts('^'));
}

#[test]
fn a_line_from_the_connection_is_cleaned_again() {
    assert_eq!(clean_remote_chat("a^b\u{1b}[31mc\u{7}\nd"), "ab[31mcd");
    assert_eq!(clean_remote_chat(&"x".repeat(500)).chars().count(), 120);
    assert_eq!(clean_remote_chat("é€\u{202e}ÿ"), "éÿ");
}

/// Chat off (the server runs --no-chat, or the bit is missing): no chat area, no key does anything for chat, the
/// package's "Chat Here" line is hidden.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn without_chat_the_room_has_no_chat_ui() {
    let mut game = in_room(false);
    assert!(!game.lan_room_chat_on());
    assert_eq!(game.lan_room_view().chat, ChatMode::Off);
    game.key_down(KeyCode::Tab, None, false);
    game.key_down(KeyCode::KeyA, Some("hello"), false);
    game.menu_key(Key::Button1).unwrap();
    assert!(!game.online_play.chat.chat.focused && game.online_play.chat.chat.field.text.is_empty());
    assert!(game.lan_room_chat_quads(0.0).is_empty());
    assert_eq!(game.lan_room_chat_mouse(Vec2::new(300.0, 360.0), true, 0.0), ChatMouse::Free);
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))));
}

/// Keyboard: Tab focuses, typed letters (every key is text while focused, so the C key's Button1 does not open the
/// keys), controls and `^` never enter the line, Enter sends, Back lets go (Back again asks to leave the room).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_keyboard_types_and_sends_a_clean_line() {
    let mut game = in_room(true);
    assert_eq!(game.lan_room_view().chat, ChatMode::Idle);
    game.key_down(KeyCode::Tab, None, false);
    assert!(game.lan_room_chat_focused());
    assert_eq!(game.lan_room_view().chat, ChatMode::Typing);
    game.key_down(KeyCode::KeyC, Some("c"), false);
    assert!(!game.online_play.chat.chat.keys_open(), "a typed c is a letter, not the pad's button");
    game.key_down(KeyCode::KeyA, Some("ar^ \u{7}race"), false);
    assert_eq!(game.online_play.chat.chat.field.text, "car race");
    game.key_down(KeyCode::Backspace, None, false);
    game.menu_key(Key::Accept).unwrap();
    assert_eq!(lines(&game), vec![(ChatKind::Mine, "You".into(), "car rac".into())]);
    assert!(game.online_play.chat.chat.field.text.is_empty() && game.lan_room_chat_focused());
    game.menu_key(Key::Back).unwrap();
    assert!(!game.lan_room_chat_focused());
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))));
    game.menu_key(Key::Back).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::Dialog(..))), "Back from the room asks to leave");
}

/// A pad: Button1 opens the on-screen keys (no setting needed), the d-pad moves, Select types, the top button erases,
/// Done sends and returns the focus, Back closes the keys and keeps the text.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_pad_chats_with_the_on_screen_keys() {
    let mut game = in_room(true);
    assert!(!game.settings.enh.pad.text_entry);
    game.menu_key(Key::Button1).unwrap();
    assert!(game.online_play.chat.chat.keys_open() && game.lan_room_chat_focused());
    game.menu_key(Key::Accept).unwrap(); // the first key
    game.menu_key(Key::Right).unwrap();
    game.menu_key(Key::Accept).unwrap();
    let typed = game.online_play.chat.chat.field.text.clone();
    assert_eq!(typed.chars().count(), 2);
    game.lan_room_chat_erase();
    assert_eq!(game.online_play.chat.chat.field.text.chars().count(), 1);
    // Down to the action row, along it to Done.
    let k = game.online_play.chat.chat.field.keys.as_mut().unwrap();
    k.row = k.rows().len() - 1;
    for _ in 0..8 {
        if k.focused() == ob_menus::frontend::text_entry::KeyAction::Done {
            break;
        }
        k.step(3);
    }
    assert_eq!(k.focused(), ob_menus::frontend::text_entry::KeyAction::Done);
    game.menu_key(Key::Accept).unwrap();
    assert_eq!(lines(&game).len(), 1, "Done sent the line");
    assert!(!game.online_play.chat.chat.keys_open() && !game.lan_room_chat_focused());
    // Back closes the keys and keeps the text.
    game.menu_key(Key::Button1).unwrap();
    game.menu_key(Key::Accept).unwrap();
    game.menu_key(Key::Back).unwrap();
    assert!(!game.online_play.chat.chat.keys_open() && !game.online_play.chat.chat.field.text.is_empty());
    assert!(matches!(game.mode, Mode::Menu(Menu::LanRoom(_))));
}

/// The mouse: the wheel scrolls the history, a click on the area focuses it, a second shows the keys, a click on a key
/// types it, a click away closes them.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_mouse_reaches_the_chat_box() {
    let mut game = in_room(true);
    for i in 0..30 {
        game.online_play.chat.chat.push(ChatKind::Say, "Third", &format!("line number {i}"));
    }
    let inside = Vec2::new((CHAT_AREA[0] + CHAT_AREA[2]) * 0.5, (CHAT_AREA[1] + CHAT_AREA[3]) * 0.5);
    assert_eq!(game.lan_room_chat_mouse(inside, false, 1.0), ChatMouse::Taken);
    assert_eq!(game.online_play.chat.chat.scroll, 1);
    assert_eq!(
        game.lan_room_chat_mouse(Vec2::new(300.0, 100.0), false, 1.0),
        ChatMouse::Free,
        "the wheel elsewhere is the room's"
    );
    assert_eq!(game.lan_room_chat_mouse(inside, true, 0.0), ChatMouse::Taken);
    assert!(game.lan_room_chat_focused() && !game.online_play.chat.chat.keys_open());
    assert_eq!(game.lan_room_chat_mouse(inside, true, 0.0), ChatMouse::Taken);
    assert!(game.online_play.chat.chat.keys_open());
    let keys = game.online_play.chat.chat.field.keys.clone().unwrap();
    let k = &keys.rows()[0][2];
    assert_eq!(game.lan_room_chat_mouse(k.lo + k.size * 0.5, true, 0.0), ChatMouse::Press);
    game.menu_key(Key::Accept).unwrap();
    assert_eq!(game.online_play.chat.chat.field.text.chars().count(), 1);
    assert_eq!(game.lan_room_chat_mouse(Vec2::new(10.0, 10.0), true, 0.0), ChatMouse::Taken);
    assert!(!game.online_play.chat.chat.keys_open() && !game.lan_room_chat_focused());
}

/// Mute on another player's row (Button3): the row says "(muted)", its lines are not shown, a second press undoes it;
/// the own row mutes nobody.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn mute_hides_a_player_and_marks_the_row() {
    let mut game = in_room(true);
    let name = |g: &Game, row: usize| g.lan_room_view().slots[row].as_ref().unwrap().name.clone();
    if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode {
        r.focus = RoomFocus::Row(1); // the guest's own row (this game is player 2)
    }
    game.menu_key(Key::Button3).unwrap();
    assert!(game.online_play.chat.hidden.is_empty(), "the own row mutes nobody");
    if let Mode::Menu(Menu::LanRoom(r)) = &mut game.mode {
        r.focus = RoomFocus::Row(2);
    }
    game.menu_key(Key::Button3).unwrap();
    assert_eq!(name(&game, 2), "Third (muted)");
    assert_eq!(name(&game, 1), "Guest");
    assert!(game.online_play.chat.hidden.contains(&3));
    game.menu_key(Key::Button3).unwrap();
    assert_eq!(name(&game, 2), "Third");
    assert!(game.online_play.chat.hidden.is_empty());
}

/// Keep chat log: with the setting on each line is appended to this session's file, with it off nothing is written and no
/// folder is made.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_log_is_written_only_when_the_setting_is_on() {
    let dir = std::env::temp_dir().join(format!("ob-roomchat-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    let settings = |on: bool| ob_net::session::Settings {
        name: "Ann".into(),
        rendezvous: String::new(),
        relay: true,
        portmap: false,
        address: String::new(),
        chat_log: on,
        chat_filter: false,
        lobby_server: String::new(),
        career_counts: false,
        identity: dir.join("online-host.id"),
        session: dir.join("s"),
        connection: dir.join("c"),
    };
    let mut game = in_room(true);
    game.online_play.settings = Some(settings(false));
    game.lan_room_chat_line(ChatKind::Say, "Third", "not kept");
    assert!(!dir.exists(), "off: no folder");
    game.online_play.settings = Some(settings(true));
    game.lan_room_chat_line(ChatKind::Say, "Third", "kept ^ line");
    game.lan_room_chat_line(ChatKind::Join, "", "Kenji joined");
    game.lan_room_chat_line(ChatKind::Note, "", "Third is muted");
    let files: Vec<_> = std::fs::read_dir(dir.join("chat-logs")).unwrap().collect();
    assert_eq!(files.len(), 1);
    let text = std::fs::read_to_string(files[0].as_ref().unwrap().path()).unwrap();
    assert!(text.contains("Third: kept line") && text.contains("Kenji joined"), "{text}");
    assert!(!text.contains("not kept") && !text.contains("muted") && !text.contains('^'));
    game.lan_room_chat_reset();
    assert!(game.online_play.chat.chat.lines.is_empty());
    let _ = std::fs::remove_dir_all(&dir);
}

/// Filter chat words (#761): off by default nothing changes; on, the words of the player's own list are drawn as `*` in
/// the box and in the log (which keeps what the box shows); a missing list hides nothing. Notes are never filtered.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_word_filter_hides_the_players_own_words_only_when_on() {
    let dir = std::env::temp_dir().join(format!("ob-chatfilter-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let settings = |filter: bool| ob_net::session::Settings {
        name: "Ann".into(),
        rendezvous: String::new(),
        relay: true,
        portmap: false,
        address: String::new(),
        chat_log: true,
        chat_filter: filter,
        career_counts: false,
        lobby_server: String::new(),
        identity: dir.join("online-host.id"),
        session: dir.join("s"),
        connection: dir.join("c"),
    };
    let last = |g: &Game| g.online_play.chat.chat.lines.back().unwrap().text.clone();
    let mut game = in_room(true);
    game.online_play.settings = Some(settings(true));
    game.lan_room_chat_line(ChatKind::Say, "Third", "no list b4d");
    assert_eq!(last(&game), "no list b4d", "no list file: nothing hidden");
    game.lan_room_chat_reset();
    std::fs::write(ob_net::chat_filter::list_path(&dir.join("online-host.id")), "# mine\nbad\n").unwrap();
    game.online_play.settings = Some(settings(false));
    game.lan_room_chat_line(ChatKind::Say, "Third", "you are bad");
    assert_eq!(last(&game), "you are bad", "off by default: nothing hidden");
    game.lan_room_chat_reset();
    game.online_play.settings = Some(settings(true));
    game.lan_room_chat_line(ChatKind::Say, "Third", "you are b.a.d");
    assert_eq!(last(&game), "you are *****");
    game.lan_room_chat_line(ChatKind::Mine, "Ann", "B A D");
    assert_eq!(last(&game), "* * *");
    game.lan_room_chat_line(ChatKind::Note, "", "bad note");
    assert_eq!(last(&game), "bad note", "the game's own notes are not filtered");
    let logs: Vec<_> = std::fs::read_dir(dir.join("chat-logs")).unwrap().flatten().collect();
    let text: String = logs.iter().map(|f| std::fs::read_to_string(f.path()).unwrap()).collect();
    assert!(text.contains("Third: you are *****") && !text.contains("b.a.d"), "{text}");
    let _ = std::fs::remove_dir_all(&dir);
}
