//! Time trials in the game against a real verified-play server on loopback (#734): the menus list the server's trials,
//! the attempt is driven, uploaded and verified, the verdict is said in plain words, the board lists the run and its
//! ghost is raced. The server's verifier runs in this process on the operator's world source (the same library the
//! locked-down worker uses); with Online or verified play off nothing appears and no socket opens.
use super::*;
use crate::trials::config::{Config, Server};
use crate::trials::{Trials, fmt_ms};
use ob_net_proto::verified::TrialInfo;
use ob_server::run_store::RunStore;
use ob_server::trials::Catalog;
use ob_server::verified::{VerifiedServer, Verifier, VpConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

struct Local(Arc<ob_operator::OperatorData>);

impl Verifier for Local {
    fn queue(&self, run: Vec<u8>, settings: String, done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool {
        let data = self.0.clone();
        std::thread::spawn(move || {
            let mut src = ob_operator::OperatorSource { data: &data };
            let here = ob_verify::Here::this_build(ob_operator::OWN_DATA, &settings);
            done(ob_verify::verify(&run, &here, &mut src, &ob_verify::Limits::default()));
        });
        true
    }
}

fn server() -> ob_server::verified::VerifiedHandle {
    server_with(ob_server::witness::Rules::default())
}

/// The server with its own witness allowance: the test drives the game as fast as it can, not at the wall clock's pace,
/// so a test that wants the mark gives an allowance that takes any pace, and one that wants it refused gives none.
fn server_with(witness: ob_server::witness::Rules) -> ob_server::verified::VerifiedHandle {
    let data = Arc::new(
        ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(&ob_core::game_root()).unwrap()).unwrap(),
    );
    let cfg = VpConfig { connect_burst: 1000, connects_per_minute: 60_000, witness, ..patient_server() };
    let mut s = VerifiedServer::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = cfg;
    s.trials = Some(ob_server::verified::Trials {
        catalog: Catalog::from_operator(&data, [0x33; 32]),
        config: Default::default(),
        verifier: Arc::new(Local(data)),
    });
    s.start(RunStore::in_memory(cfg.store).unwrap()).expect("server starts")
}

fn pump_until(game: &mut Game, what: &str, fps: u32, mut done: impl FnMut(&Game) -> bool) {
    for _ in 0..60_000 {
        if done(game) {
            return;
        }
        game.advance(1.0 / fps as f32).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    panic!("timed out waiting for {what}; dialog: {:?}", dialog_text(game));
}

fn strip_actions(game: &Game) -> Vec<Action> {
    let Mode::Menu(Menu::Icons(m, _)) = &game.mode else { panic!("a strip") };
    m.options.iter().map(|o| o.action).collect()
}

fn in_strip(game: &Game, kind: MenuKind) -> bool {
    matches!(&game.mode, Mode::Menu(Menu::Icons(_, k)) if *k == kind)
}

fn dialog_text(game: &Game) -> Option<String> {
    match &game.mode {
        Mode::Menu(Menu::Dialog(d, _)) => Some(d.text.clone()),
        _ => None,
    }
}

/// Drives the race the game is in to the finish, the bot's controls each frame.
/// The last tick the ghost showed, when one is up.
fn drive(game: &mut Game, fps: u32, idle_s: u32) -> Option<u64> {
    let mut seen = None;
    for frame in 0..(fps * 400) {
        if game.trials.as_ref().is_some_and(|t| t.run.is_none()) {
            break;
        }
        let mut c = super::trial_parity::bot(game);
        if frame < fps * idle_s {
            c = Controls::default();
        }
        game.dev.replay_controls = Some(c);
        game.advance(1.0 / fps as f32).unwrap();
        seen = game.ghost.as_ref().and_then(|g| g.ghost.tick()).or(seen);
    }
    game.dev.replay_controls = None;
    seen
}

/// `witnessed`: the server takes any pace, so the run's inputs, streamed live by the game as it records them, are
/// witnessed when they are exactly the run's (else it allows nothing, and the verdict says why it is not witnessed).
fn play(fps: u32, witnessed: bool) {
    let rules = if witnessed {
        ob_server::witness::Rules { slack: std::time::Duration::from_secs(86_400), drift: 0.0 }
    } else {
        ob_server::witness::Rules { slack: std::time::Duration::ZERO, drift: 0.0 }
    };
    let h = server_with(rules);
    let keys = std::env::temp_dir().join(format!("ob-trials-keys-{}-{fps}", std::process::id()));
    let mut game = Game::new().unwrap();
    game.profile = None;
    game.trials = Some(Trials::new(Config {
        servers: vec![Server { addr: h.local_addr(), cert: None }],
        keys: keys.clone(),
        name: "Ann".into(),
        key: None,
        patience: Some(PATIENCE),
    }));
    game.trials.as_mut().unwrap().seed = Some(0x5EED_0734);
    // The privacy notice has its own test (`notice_is_shown_once_before_anything_talks_to_a_server`).
    game.trials.as_mut().unwrap().notice = crate::trials::notice::Notice::Agreed;
    // The Quick Race strip lists Time Trials last.
    game.mode = game.icon_menu(MenuKind::QrMode);
    assert_eq!(strip_actions(&game).last(), Some(&Action::TimeTrials));
    game.act(Action::TimeTrials, MenuKind::QrMode).unwrap();
    pump_until(&mut game, "the list", fps, |g| in_strip(g, MenuKind::Trials));
    // Quick Race's own Time Trials keep the strip's Quit Game (only the Online tab's server strips drop it, #781).
    assert_eq!(game.help_screen().expect("a help bar").0 & 1, 1);
    let (i, trial): (usize, TrialInfo) = {
        let l = game.trials.as_ref().unwrap().listing.as_ref().unwrap();
        l.trials
            .iter()
            .enumerate()
            .find(|(_, t)| t.id == "tt-4701-f.c3")
            .map(|(i, t)| (i, t.clone()))
            .expect("the trial")
    };
    // Its board is empty before the first run.
    game.act(Action::Trial(i), MenuKind::Trials).unwrap();
    assert!(in_strip(&game, MenuKind::TrialActions));
    game.act(Action::TrialBoard, MenuKind::TrialActions).unwrap();
    pump_until(&mut game, "the empty board", fps, |g| dialog_text(g).is_some_and(|t| t.contains("Nobody")));
    // Race it.
    game.mode = game.icon_menu(MenuKind::TrialActions);
    game.act(Action::TrialRace, MenuKind::TrialActions).unwrap();
    let cars = strip_actions(&game);
    let j = (0..cars.len())
        .find(|&j| matches!(&game.mode, Mode::Menu(Menu::Icons(m, _)) if m.extra[j][0].1 == "240SX"))
        .expect("a class 3 car");
    game.act(Action::TrialCar(j), MenuKind::TrialCars).unwrap();
    pump_until(&mut game, "the race", fps, |g| matches!(g.mode, Mode::Race(_)));
    assert!(game.session_rules.is_on() && game.recorder.is_some());
    drive(&mut game, fps, 0);
    pump_until(&mut game, "the verdict", fps, |g| {
        dialog_text(g).is_some_and(|t| t.contains("on the board") || t.contains("not accept"))
    });
    let said = dialog_text(&game).unwrap();
    eprintln!("verdict at {fps} fps: {said}");
    assert!(said.contains("is on the board") && said.contains("verified"), "{said}");
    let mark = if witnessed { "witnessed" } else { "verified" };
    assert_eq!(said.contains("witnessed and verified: your inputs reached the server live"), witnessed, "{said}");
    assert_eq!(said.contains("Not witnessed: "), !witnessed, "{said}");
    // The board lists the run; its ghost is raced.
    game.mode = game.icon_menu(MenuKind::TrialActions);
    game.act(Action::TrialBoard, MenuKind::TrialActions).unwrap();
    pump_until(&mut game, "the board", fps, |g| matches!(g.mode, Mode::Menu(Menu::TrialBoard(_))));
    let (ms, cells) = {
        let b = game.trials.as_ref().unwrap().board.as_ref().unwrap();
        (b.rows[0].ms, crate::trials::board_cells(&b.rows[0], &b.me))
    };
    assert!(said.contains(&fmt_ms(ms)), "{said} vs {ms}");
    assert!(cells.name.contains("(you)") && cells.checked == mark && cells.time == fmt_ms(ms), "{cells:?}");
    // The board opens on the player's own row; Accept fetches its ghost.
    let Mode::Menu(Menu::TrialBoard(b)) = &game.mode else { unreachable!() };
    assert_eq!((b.selected, &b.rows[b.selected]), (0, &cells));
    game.menu_key(Key::Accept).unwrap();
    pump_until(&mut game, "the ghost", fps, |g| in_strip(g, MenuKind::TrialCars));
    let j = (0..strip_actions(&game).len())
        .find(|&j| matches!(&game.mode, Mode::Menu(Menu::Icons(m, _)) if m.extra[j][0].1 == "240SX"))
        .unwrap();
    game.act(Action::TrialCar(j), MenuKind::TrialCars).unwrap();
    pump_until(&mut game, "the second race", fps, |g| matches!(g.mode, Mode::Race(_)));
    assert!(game.ghost.is_some(), "the ghost is up");
    let _ = trial;
    // A drive that waits six seconds, slower than the ghost's, so the ghost finishes first whatever the frames' phase against the ticks.
    let seen = drive(&mut game, fps, 6);
    // The ghost came to the end of its recorded run on its recorded tick.
    // The race clock freezes at the finish, so the ghost's last recorded ticks share one time: it showed every tick
    // up to its finish (a frame holds two ticks at 30 fps, so one may fall between two frames), then it was done.
    let poses = &game.ghost.as_ref().unwrap().ghost.run.poses;
    let end = poses.last().unwrap().time;
    let finish = poses.iter().find(|p| p.time == end).unwrap().tick;
    assert!(seen.is_some_and(|t| t + 2 >= finish), "the ghost ran to its finish tick {finish}, last shown {seen:?}");
    pump_until(&mut game, "the second verdict", fps, |g| dialog_text(g).is_some());
    // Leaving the trial puts the rules away.
    game.mode = game.icon_menu(MenuKind::Main);
    for _ in 0..8 {
        game.advance(1.0 / fps as f32).unwrap();
    }
    assert!(!game.session_rules.is_on() && game.ghost.is_none());
    let _ = std::fs::remove_dir_all(keys);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_trial_is_listed_driven_verified_and_raced_as_a_ghost_at_30_fps() {
    play(30, true);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_trial_is_listed_driven_verified_and_raced_as_a_ghost_at_200_fps() {
    play(200, false);
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn with_verified_play_off_nothing_appears_and_nothing_connects() {
    let before = ob_net::network_attempts_here();
    let keys = ob_net::player_key::key_store_uses_here();
    let mut game = Game::new().unwrap();
    assert!(game.trials.is_none());
    game.trials_start();
    assert!(game.trials.is_none(), "no variable, no trials");
    let Mode::Menu(Menu::Icons(m, _)) = game.icon_menu(MenuKind::QrMode) else { panic!("the strip") };
    let native: Vec<_> = screens::QR_MODE_MENU.iter().map(|o| (o.icon, o.label, o.action)).collect();
    let got: Vec<_> = m.options.iter().map(|o| (o.icon, o.label, o.action)).collect();
    assert_eq!(got, native, "the original's seven, nothing else");
    for _ in 0..30 {
        game.advance(1.0 / 60.0).unwrap();
    }
    assert!(!game.session_rules.is_on());
    assert_eq!(ob_net::network_attempts_here(), before, "no socket");
    assert_eq!(ob_net::player_key::key_store_uses_here(), keys, "no key read or made");
}

/// Restart in the pause menu of a trial: a new attempt on the same trial and car is asked for, the old token is not
/// used again, the old recording goes and the new one starts fresh (its header carries the new token); the new run
/// is then accepted by the server.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn restart_in_a_trial_asks_for_a_new_attempt_and_records_afresh() {
    let fps = 60;
    let h = server();
    let keys = std::env::temp_dir().join(format!("ob-trials-keys-{}-restart", std::process::id()));
    let mut game = Game::new().unwrap();
    game.profile = None;
    game.trials = Some(Trials::new(Config {
        servers: vec![Server { addr: h.local_addr(), cert: None }],
        keys: keys.clone(),
        name: "Ann".into(),
        key: None,
        patience: Some(PATIENCE),
    }));
    game.trials.as_mut().unwrap().seed = Some(0x5EED_0735);
    // The privacy notice has its own test (`notice_is_shown_once_before_anything_talks_to_a_server`).
    game.trials.as_mut().unwrap().notice = crate::trials::notice::Notice::Agreed;
    game.mode = game.icon_menu(MenuKind::QrMode);
    game.act(Action::TimeTrials, MenuKind::QrMode).unwrap();
    pump_until(&mut game, "the list", fps, |g| in_strip(g, MenuKind::Trials));
    let i = {
        let l = game.trials.as_ref().unwrap().listing.as_ref().unwrap();
        l.trials.iter().position(|t| t.id == "tt-4701-f.c3").expect("the trial")
    };
    game.act(Action::Trial(i), MenuKind::Trials).unwrap();
    game.act(Action::TrialRace, MenuKind::TrialActions).unwrap();
    let j = (0..strip_actions(&game).len())
        .find(|&j| matches!(&game.mode, Mode::Menu(Menu::Icons(m, _)) if m.extra[j][0].1 == "240SX"))
        .expect("a class 3 car");
    game.act(Action::TrialCar(j), MenuKind::TrialCars).unwrap();
    pump_until(&mut game, "the race", fps, |g| matches!(g.mode, Mode::Race(_)));
    let (token1, trial1, car1, path1) = {
        let t = game.trials.as_ref().unwrap();
        let r = t.run.as_ref().expect("a recording");
        (r.attempt.token, r.attempt.trial.id.clone(), r.attempt.car.clone(), r.path.clone())
    };
    for _ in 0..120 {
        game.advance(1.0 / fps as f32).unwrap();
    }
    assert!(path1.exists(), "the first attempt is being recorded");
    // The race's pause, as its key opens it, and Restart in it.
    let Mode::Race(r) = std::mem::replace(&mut game.mode, Mode::Explore) else { panic!("not racing") };
    game.sim.paused_race = Some(r);
    game.mode = game.icon_menu(MenuKind::RacePause);
    game.act(Action::Restart, MenuKind::RacePause).unwrap();
    // A new attempt is asked for while the old recording is closed and its file dropped.
    assert!(game.recorder.is_none() && !path1.exists(), "the old recording is closed and not kept");
    assert!(dialog_text(&game).is_some_and(|t| t.contains("attempt")), "asks the server for an attempt");
    pump_until(&mut game, "the restarted race", fps, |g| matches!(g.mode, Mode::Race(_)));
    let (token2, trial2, car2, path2) = {
        let t = game.trials.as_ref().unwrap();
        let r = t.run.as_ref().expect("a new recording");
        (r.attempt.token, r.attempt.trial.id.clone(), r.attempt.car.clone(), r.path.clone())
    };
    assert_eq!((trial2, car2), (trial1, car1), "the same trial and car");
    assert_ne!(token2, token1, "the old token is not used again");
    assert_ne!(path2, path1);
    assert!(game.recorder.is_some() && game.session_rules.is_on());
    // The new recording starts fresh: its header names the new attempt only, and it holds no tick of the old run.
    for _ in 0..4 {
        game.advance(1.0 / fps as f32).unwrap();
    }
    let head = std::fs::read_to_string(&path2).unwrap_or_default();
    let first = head.lines().next().unwrap_or_default().to_string();
    assert!(first.contains(&ob_net_proto::verified::attempt_word(&token2)), "{first}");
    assert!(!head.contains(&ob_net_proto::verified::attempt_word(&token1)));
    let ticks = head.lines().filter(|l| l.starts_with("I ")).count();
    assert!(ticks > 0 && ticks < 60, "the recording began at the restart, not at the old run's tick 120: {ticks} inputs");
    // The restarted run is accepted.
    drive(&mut game, fps, 0);
    pump_until(&mut game, "the verdict", fps, |g| {
        dialog_text(g).is_some_and(|t| t.contains("on the board") || t.contains("not accept"))
    });
    let said = dialog_text(&game).unwrap();
    assert!(said.contains("is on the board"), "{said}");
    let _ = std::fs::remove_dir_all(keys);
}

/// The privacy notice (#735): the first time the player opens Time Trials, two dialogs say what is sent and what is kept;
/// nothing talks to a server or touches the keys until "I agree"; "Not now" asks nothing and shows it again; the yes is
/// kept, so the next session goes straight to the list; with verified play off no notice, no file, no socket.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn notice_is_shown_once_before_anything_talks_to_a_server() {
    // Three games in one test: more stack than a test thread has.
    std::thread::Builder::new()
        .stack_size(256 << 20)
        .spawn(notice_once)
        .unwrap()
        .join()
        .unwrap_or_else(|e| std::panic::resume_unwind(e));
}

fn notice_once() {
    use crate::trials::notice::{KEPT, SENT, seen_path};
    let h = server();
    let root = std::env::temp_dir().join(format!("ob-trials-notice-{}", std::process::id()));
    let keys = root.join("online-keys");
    let new_game = |keys: &std::path::Path| {
        let mut game = Game::new().unwrap();
        game.profile = None;
        game.trials = Some(Trials::new(Config {
            servers: vec![Server { addr: h.local_addr(), cert: None }],
            keys: keys.to_path_buf(),
            name: "Ann".into(),
            key: None,
            patience: Some(PATIENCE),
        }));
        game.mode = game.icon_menu(MenuKind::QrMode);
        game
    };
    let press = |game: &mut Game, i: usize| {
        let placeholder = game.icon_menu(MenuKind::QrMode);
        let Mode::Menu(Menu::Dialog(_, mut results)) = std::mem::replace(&mut game.mode, placeholder) else {
            panic!("a dialog")
        };
        game.mode = results.swap_remove(i);
    };
    let mut game = new_game(&keys);
    game.act(Action::TimeTrials, MenuKind::QrMode).unwrap();
    assert_eq!(dialog_text(&game).as_deref(), Some(SENT), "the first dialog says what is sent");
    assert!(game.trials.as_ref().unwrap().worker.is_none(), "no thread, no socket before the yes");
    // Continue shows what is kept; Not now there goes back to the strip, asks nothing, writes nothing.
    press(&mut game, 0);
    assert_eq!(dialog_text(&game).as_deref(), Some(KEPT));
    press(&mut game, 1);
    game.advance(1.0 / 60.0).unwrap();
    assert!(in_strip(&game, MenuKind::QrMode));
    assert!(game.trials.as_ref().unwrap().worker.is_none() && !seen_path(&keys).exists());
    // Again, and agree: the list is asked for and the yes is kept.
    game.act(Action::TimeTrials, MenuKind::QrMode).unwrap();
    assert_eq!(dialog_text(&game).as_deref(), Some(SENT));
    press(&mut game, 0);
    press(&mut game, 0);
    pump_until(&mut game, "the list", 60, |g| in_strip(g, MenuKind::Trials));
    assert!(seen_path(&keys).is_file());
    // The next session (a new game) does not ask again.
    let mut again = new_game(&keys);
    again.act(Action::TimeTrials, MenuKind::QrMode).unwrap();
    assert!(dialog_text(&again).is_some_and(|t| t != SENT), "straight to the wait for the list");
    pump_until(&mut again, "the list", 60, |g| in_strip(g, MenuKind::Trials));
    // Verified play off: nothing at all.
    let mut off = Game::new().unwrap();
    off.profile = None;
    off.mode = off.icon_menu(MenuKind::QrMode);
    assert!(off.trials.is_none());
    assert!(!off.trials_action(Action::TimeTrials).unwrap());
    assert!(in_strip(&off, MenuKind::QrMode));
    let _ = std::fs::remove_dir_all(&root);
}
