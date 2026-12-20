//! #768: connecting to a listed server from the Online tab: the server's key check (a changed key is a blocking
//! question, Connect anyway or Back, never a status line), Choose profile and the remembered server and profile.
//! The server's answer is handed in as the worker would hand it (`online_server_answer`): no socket opens here.
use crate::menus::online_server::{OnlineServer, ServerEntry, ServerPage};
use crate::*;
use ob_net::server_choice::{KEYS_DIR, Remembered, choice_file_uses_here};
use ob_net::verified::Probe;
use std::path::{Path, PathBuf};

const ADDR: &str = "203.0.113.5:27040";
const OLD: [u8; 32] = [0x3F; 32];
const NEW: [u8; 32] = [0xC4; 32];

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ob-online-server-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn profile_on_disk(name: &str) {
    profiles::write(name, &ob_menus::frontend::career::fresh_save(name)).unwrap();
}

/// Connect on the server with the launcher's pin `cert`; the server answers `answer`.
fn connect(game: &mut Game, dir: &Path, cert: Option<[u8; 32]>, answer: Result<Probe, String>) {
    let server = ServerEntry { addr: ADDR.parse().unwrap(), cert };
    let now = game.now();
    game.mode = Mode::Menu(Menu::OnlineServer(Box::new(OnlineServer::new(server, dir.to_path_buf(), now))));
    game.online_server_answer(answer);
}

fn flow(game: &Game) -> &OnlineServer {
    match &game.mode {
        Mode::Menu(Menu::OnlineServer(s)) => s,
        _ => panic!("not the server connect"),
    }
}

fn key(game: &mut Game, k: Key) {
    game.menu_key(k).unwrap();
}

fn said(game: &Game) -> String {
    match &flow(game).page {
        ServerPage::Said(t) => t.clone(),
        _ => panic!("no message"),
    }
}

/// The connect went through: the Online Main Menu for `ADDR` with `profile` brought.
fn entered(game: &Game, profile: &str) {
    entered_on(game, ADDR, profile)
}

fn entered_on(game: &Game, addr: &str, profile: &str) {
    assert!(matches!(game.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain))), "the Online Main Menu");
    let s = game.fe.online_main.as_ref().expect("the shell's state");
    assert_eq!((s.server.as_str(), s.profile.as_str(), s.connected), (addr, profile, true));
}

fn at_main(game: &Game) -> bool {
    matches!(game.mode, Mode::Menu(Menu::Servers(_)))
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_changed_key_stops_at_a_blocking_question_and_back_keeps_nothing() {
    let d = dir("changed");
    let mut game = Game::new().unwrap();
    profile_on_disk("ANN");
    // The pinned key answers: no question, on to the profile (one profile: skipped) and the lobby's hand-over.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: OLD }));
    entered(&game, "ANN");
    // Another key: the question, Back focused; the dialog names both fingerprints and both answers.
    for back in [Key::Back, Key::Accept] {
        connect(&mut game, &d, Some(OLD), Ok(Probe::CertChanged { seen: NEW }));
        let s = flow(&game);
        assert!(matches!(s.page, ServerPage::KeyChanged { pinned: OLD, seen: NEW }));
        assert_eq!(s.selected, 1, "Back is focused");
        let dlg = game.online_server_dialog(s).expect("a dialog");
        assert_eq!(dlg.buttons, vec!["Connect anyway".to_string(), "Back".to_string()]);
        assert!(dlg.text.contains("3f3f-3f3f") && dlg.text.contains("c4c4-c4c4"), "{}", dlg.text);
        // Up and down move only between the two buttons; nothing else answers it.
        key(&mut game, Key::Up);
        key(&mut game, Key::Down);
        assert!(matches!(flow(&game).page, ServerPage::KeyChanged { .. }));
        key(&mut game, back);
        assert!(at_main(&game), "Back returns to the Servers screen");
        let r = Remembered::load(&d);
        assert_eq!(r.pin_for(ADDR, Some(OLD)), Some(OLD), "Back pins nothing");
        assert!(!d.join(KEYS_DIR).read_dir().unwrap().any(|f| f.unwrap().file_name().to_string_lossy().starts_with("c4c4")));
    }
    // Connect anyway: the new key is pinned in place of the launcher's and the connect goes on.
    connect(&mut game, &d, Some(OLD), Ok(Probe::CertChanged { seen: NEW }));
    key(&mut game, Key::Left);
    key(&mut game, Key::Accept);
    entered(&game, "ANN");
    let r = Remembered::load(&d);
    assert_eq!(r.pin_for(ADDR, Some(OLD)), Some(NEW));
    // Next time the launcher still passes the old pin: the new key is the one in force, so no question.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: NEW }));
    entered(&game, "ANN");
    // The player's key is per server key: the new one has a key of its own.
    let store = ob_net::player_key::KeyStore::new(d.join(KEYS_DIR));
    let (old_fp, new_fp) = (store.existing(&OLD).unwrap().unwrap().fingerprint(), store.existing(&NEW).unwrap().unwrap().fingerprint());
    assert_ne!(old_fp, new_fp);
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_first_answer_is_pinned_and_a_failure_is_said() {
    let d = dir("first");
    let mut game = Game::new().unwrap();
    profile_on_disk("ANN");
    connect(&mut game, &d, None, Ok(Probe::Reached { cert: OLD }));
    entered(&game, "ANN");
    assert_eq!(Remembered::load(&d).pin_for(ADDR, None), Some(OLD));
    // From then on another key is the question even though the launcher passes no pin.
    connect(&mut game, &d, None, Ok(Probe::Reached { cert: NEW }));
    assert!(matches!(flow(&game).page, ServerPage::KeyChanged { pinned: OLD, seen: NEW }));
    connect(&mut game, &d, None, Err("No answer from 203.0.113.5:27040.".into()));
    assert_eq!(said(&game), "No answer from 203.0.113.5:27040.");
    key(&mut game, Key::Accept);
    assert!(at_main(&game));
    let _ = std::fs::remove_dir_all(&d);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_profile_is_chosen_once_per_server_and_remembered() {
    let d = dir("profile");
    let mut game = Game::new().unwrap();
    // No profile: nothing to bring.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: OLD }));
    assert!(said(&game).contains("Profile Manager"));
    for n in ["ANN", "BOB", "CY"] {
        profile_on_disk(n);
    }
    // Three profiles, none used here: Choose profile, headed so, the first selected; Back returns to the servers.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: OLD }));
    let ServerPage::Choose(l) = &flow(&game).page else { panic!("no list") };
    assert_eq!(l.heading.as_deref(), Some("Choose profile"));
    assert_eq!((l.names.len(), l.selected), (3, 0));
    key(&mut game, Key::Back);
    assert!(at_main(&game));
    assert_eq!(Remembered::load(&d).profile_for(ADDR), None, "Back remembers nothing");
    // Pick BOB (no profile loaded: no question): loaded, remembered with the server.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: OLD }));
    key(&mut game, Key::Down);
    key(&mut game, Key::Accept);
    entered(&game, "BOB");
    assert_eq!(profiles::current_name().as_deref(), Some("BOB"));
    let r = Remembered::load(&d);
    assert_eq!((r.last_server.as_deref(), r.profile_for(ADDR)), (Some(ADDR), Some("BOB")));
    // Next connect: skipped, BOB again.
    connect(&mut game, &d, Some(OLD), Ok(Probe::Reached { cert: OLD }));
    entered(&game, "BOB");
    // Another server: the list, at the loaded profile; picking another profile asks the original's load question
    // (No focused); No goes back to the list, Yes loads it.
    let other = ServerEntry { addr: "198.51.100.7:27040".parse().unwrap(), cert: Some(NEW) };
    let now = game.now();
    game.mode = Mode::Menu(Menu::OnlineServer(Box::new(OnlineServer::new(other, d.clone(), now))));
    game.online_server_answer(Ok(Probe::Reached { cert: NEW }));
    let ServerPage::Choose(l) = &flow(&game).page else { panic!("no list") };
    assert_eq!(l.selected, 1, "the loaded profile is selected");
    key(&mut game, Key::Down);
    key(&mut game, Key::Accept);
    assert!(matches!(&flow(&game).page, ServerPage::LoadAsk(n, _) if n == "CY"));
    assert_eq!(flow(&game).selected, 1, "No is focused");
    key(&mut game, Key::Accept);
    assert!(matches!(flow(&game).page, ServerPage::Choose(_)));
    key(&mut game, Key::Accept);
    key(&mut game, Key::Left);
    key(&mut game, Key::Accept);
    entered_on(&game, "198.51.100.7:27040", "CY");
    assert_eq!(profiles::current_name().as_deref(), Some("CY"));
    let r = Remembered::load(&d);
    assert_eq!(r.last_server.as_deref(), Some("198.51.100.7:27040"));
    assert_eq!((r.profile_for(ADDR), r.profile_for("198.51.100.7:27040")), (Some("BOB"), Some("CY")));
    let _ = std::fs::remove_dir_all(&d);
}

/// Online off (the default): the Online tab is the original's and the server connect reads and writes nothing.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_reads_and_writes_no_choice_and_no_key() {
    let mut game = Game::new().unwrap();
    let (files, keys) = (choice_file_uses_here(), ob_net::player_key::key_store_uses_here());
    game.act(Action::Online, MenuKind::Main).unwrap();
    assert!(matches!(game.mode, Mode::Menu(Menu::IspConnect(_))));
    for k in [Key::Accept, Key::Back, Key::Down, Key::Accept] {
        let _ = game.menu_key(k);
    }
    assert_eq!((choice_file_uses_here(), ob_net::player_key::key_store_uses_here()), (files, keys));
}
