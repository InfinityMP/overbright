//! The Online Main Menu's Challenges and Rankings (#780) against a real verified-play server on loopback: the strip
//! offers them only with a server link, Challenges opens the server's trials (the Time Trials screens, Back to the
//! Online Main Menu), Rankings lists the same trials and opens a board in the original's rankings screen with the
//! label that says it is this server's only. With online off none of it exists.
use super::*;
use crate::menus::online_main::{OnlineMainState, ServerLink};
use crate::trials::config::Config;
use crate::trials::{Entry, Trials};
use ob_menus::frontend::online_text as tx;
use ob_menus::frontend::screens::BoardLook;
use ob_net_proto::verified::{BoardRow, Mark};
use ob_server::run_store::RunStore;
use ob_server::trials::Catalog;
use ob_server::verified::{VerifiedServer, Verifier, VpConfig};
use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::sync::Arc;

/// The server's catalog is all these tests need: nothing is verified.
struct Never;

impl Verifier for Never {
    fn queue(&self, _run: Vec<u8>, _settings: String, _done: Box<dyn FnOnce(ob_verify::Report) + Send>) -> bool {
        false
    }
}

fn server() -> ob_server::verified::VerifiedHandle {
    let data = Arc::new(
        ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(&ob_core::game_root()).unwrap()).unwrap(),
    );
    let cfg = VpConfig { connect_burst: 1000, connects_per_minute: 60_000, ..patient_server() };
    let mut s = VerifiedServer::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.config = cfg;
    s.trials = Some(ob_server::verified::Trials {
        catalog: Catalog::from_operator(&data, [0x33; 32]),
        config: Default::default(),
        verifier: Arc::new(Never),
    });
    s.start(RunStore::in_memory(cfg.store).unwrap()).expect("server starts")
}

fn link_for(h: &ob_server::verified::VerifiedHandle, keys: &std::path::Path) -> ServerLink {
    // The pin is the certificate's first bytes; the key is the Online tab's, made for this server key.
    let mut cert = [0u8; 32];
    cert[..ob_net::FINGERPRINT_LEN].copy_from_slice(&h.fingerprint());
    let key = ob_net::player_key::KeyStore::new(keys.to_path_buf()).key_for(&cert).unwrap();
    ServerLink { addr: h.local_addr(), cert, key: Some(Arc::new(key)) }
}

fn online_main(game: &mut Game, link: Option<ServerLink>) {
    let state =
        OnlineMainState { server: "Test".into(), players: Some(3), profile: "ANN".into(), connected: true, link };
    game.mode = game.online_main_enter(state);
}

fn strip_actions(game: &Game) -> Vec<Action> {
    let Mode::Menu(Menu::Icons(m, _)) = &game.mode else { panic!("a strip") };
    m.options.iter().map(|o| o.action).collect()
}

fn in_strip(game: &Game, kind: MenuKind) -> bool {
    matches!(&game.mode, Mode::Menu(Menu::Icons(_, k)) if *k == kind)
}

fn pump_until(game: &mut Game, what: &str, mut done: impl FnMut(&Game) -> bool) {
    for _ in 0..20_000 {
        if done(game) {
            return;
        }
        game.advance(1.0 / 60.0).unwrap();
        std::thread::sleep(std::time::Duration::from_millis(1));
    }
    let dialog = match &game.mode {
        Mode::Menu(Menu::Dialog(d, _)) => Some(d.text.clone()),
        _ => None,
    };
    panic!("timed out waiting for {what}; dialog: {dialog:?}");
}

fn tmp(tag: &str) -> std::path::PathBuf {
    let d = std::env::temp_dir().join(format!("ob-server-boards-{tag}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_strip_offers_challenges_and_rankings_only_with_a_server() {
    let mut game = Game::new().unwrap();
    game.profile = None;
    online_main(&mut game, None);
    let bare = strip_actions(&game);
    assert!(!bare.contains(&Action::OnlineChallenges) && !bare.contains(&Action::OnlineRankings), "{bare:?}");
    let h = ServerLink { addr: "203.0.113.5:27040".parse().unwrap(), cert: [0; 32], key: None };
    online_main(&mut game, Some(h));
    let with = strip_actions(&game);
    let at = |a: Action| with.iter().position(|x| *x == a).unwrap_or_else(|| panic!("{a:?} in {with:?}"));
    assert!(at(Action::OnlineChallenges) < at(Action::OnlineRankings));
    assert!(at(Action::OnlineRankings) < at(Action::Options), "Options stays last");
    // Nothing opened a connection or made the trials' client by showing the strip.
    assert!(game.trials.is_none());
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn challenges_and_rankings_open_the_servers_trials_and_boards() {
    let h = server();
    let keys = tmp("keys");
    let link = link_for(&h, &keys);
    let mut game = Game::new().unwrap();
    game.profile = None;
    online_main(&mut game, Some(link.clone()));
    // The trials' client is made for this server by the action; the notice is its own test's.
    let want = Config::for_link(link.addr, link.cert, "ANN", link.key.clone());
    let mut t = Trials::new(patient(want));
    t.from_online = true;
    t.notice = crate::trials::notice::Notice::Agreed;
    game.trials = Some(t);

    // Challenges: the server's trials as the Time Trials strip, Back to the Online Main Menu.
    game.act(Action::OnlineChallenges, MenuKind::OnlineMain).unwrap();
    pump_until(&mut game, "the list", |g| in_strip(g, MenuKind::Trials));
    assert_eq!(game.trials.as_ref().unwrap().entry, Entry::Challenges);
    // The bar of the server's strips: Back and Continue, no Quit Game (the original's online bar has none there).
    let (mask, _) = game.help_screen().expect("a help bar");
    assert_eq!((mask & 0x1, mask & 0x400 != 0), (0, true), "mask {mask:#x}");
    let daily = game.trials.as_ref().unwrap().listing.as_ref().unwrap().trials.iter().any(|t| t.daily);
    assert!(daily, "the daily run is listed");
    game.menu_key(Key::Back).unwrap();
    assert!(in_strip(&game, MenuKind::OnlineMain));
    // Quick Race does not offer Time Trials for the Online tab's server.
    game.mode = game.icon_menu(MenuKind::QrMode);
    assert!(!strip_actions(&game).contains(&Action::TimeTrials));
    online_main(&mut game, Some(link));

    // Rankings: the same trials, each opening its board; nobody is on it yet.
    game.act(Action::OnlineRankings, MenuKind::OnlineMain).unwrap();
    // The list is held already: the strip comes at once.
    assert!(in_strip(&game, MenuKind::RankTrials), "the listing was kept");
    assert_eq!(game.trials.as_ref().unwrap().entry, Entry::Rankings);
    game.act(Action::RankTrial(1), MenuKind::RankTrials).unwrap();
    pump_until(
        &mut game,
        "the empty board's dialog",
        |g| matches!(&g.mode, Mode::Menu(Menu::Dialog(d, _)) if d.text.contains("Nobody")),
    );
    h.stop();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_server_board_is_the_rankings_screen_with_the_label() {
    let mut game = Game::new().unwrap();
    game.profile = None;
    let link = ServerLink { addr: "203.0.113.5:27040".parse().unwrap(), cert: [0; 32], key: None };
    online_main(&mut game, Some(link.clone()));
    let mut t = Trials::new(patient(Config::for_link(link.addr, link.cert, "ANN", None)));
    t.from_online = true;
    t.entry = Entry::Rankings;
    let row = |i: u32| BoardRow {
        place: i + 1,
        name: format!("Racer{}", i + 1),
        key: [i as u8; 8],
        ms: 47_000 + 700 * u64::from(i),
        mark: if i % 2 == 0 { Mark::Witnessed } else { Mark::Verified },
        run: [i as u8; 32],
    };
    let trial = ob_net_proto::verified::TrialInfo {
        id: "tt-4701-f.c3".into(),
        route: ob_operator::trial_id(4701, false),
        track: 4701,
        backward: false,
        laps: 1,
        class: 3,
        clock: None,
        settings: String::new(),
        opens: 0,
        closes: 0,
        daily: false,
    };
    t.listing = Some(crate::trials::Listing { trials: vec![trial], classes: vec![] });
    t.picked = Some(0);
    t.board = Some(crate::trials::Board { trial: "x".into(), rows: (0..14).map(row).collect(), me: [12; 8] });
    game.trials = Some(t);
    let Mode::Menu(Menu::TrialBoard(b)) = game.trial_board_mode() else { panic!("a board") };
    assert_eq!(b.look, BoardLook::Rankings);
    assert_eq!(b.label, tx::get("boards.label"));
    assert_eq!(b.label, "This server only, not verified worldwide");
    // Ten rows are in the window, the player's own (13th) selected: the window moved just enough to hold it.
    assert_eq!((b.window(), b.selected, b.top), (10, 12, 3));
    assert!(!b.quads(&game.game_data.assets, 1000.0).is_empty());
    assert!(b.title.contains("class 3"), "the mode line names the trial: {}", b.title);
    assert_eq!(b.heading(), format!("{}  (4-13 of 14)", b.title));
    // Accept on a row asks for no ghost here (the Challenges' board does).
    let mut b = b;
    assert!(b.key(Key::Accept).is_none());
    // Back goes to the Rankings strip; Back there, to the Online Main Menu.
    game.mode = Mode::Menu(Menu::TrialBoard(b));
    game.menu_key(Key::Back).unwrap();
    assert!(in_strip(&game, MenuKind::RankTrials));
    game.menu_key(Key::Back).unwrap();
    assert!(in_strip(&game, MenuKind::OnlineMain));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn online_off_has_no_server_boards() {
    let mut game = Game::new().unwrap();
    game.profile = None;
    assert!(game.trials.is_none() && game.fe.online_main.is_none());
    // The actions do nothing without a server link, and make no client.
    assert!(game.trials_action(Action::OnlineChallenges).unwrap());
    assert!(game.trials.is_none());
    game.mode = game.icon_menu(MenuKind::Main);
    assert!(!strip_actions(&game).iter().any(|a| matches!(a, Action::OnlineChallenges | Action::OnlineRankings)));
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_trial_started_here_ends_here() {
    let mut game = Game::new().unwrap();
    game.profile = None;
    let link = ServerLink { addr: "203.0.113.5:27040".parse().unwrap(), cert: [0; 32], key: None };
    online_main(&mut game, Some(link.clone()));
    let mut t = Trials::new(patient(Config::for_link(link.addr, link.cert, "ANN", None)));
    t.from_online = true;
    t.entry = Entry::Challenges;
    t.last = Some((
        ob_net_proto::verified::TrialInfo {
            id: "tt-4701-f.c3".into(),
            route: ob_operator::trial_id(4701, false),
            track: 4701,
            backward: false,
            laps: 1,
            class: 3,
            clock: None,
            settings: String::new(),
            opens: 0,
            closes: 0,
            daily: false,
        },
        "240SX".into(),
    ));
    game.trials = Some(t);
    // Quit to Main Menu from the trial's pause lands on the main menu; the next tick puts the player back on the
    // Online Main Menu of the same server (game mode 8 again), the trial's rules gone.
    game.mode = game.icon_menu(MenuKind::Main);
    game.trials_after_tick();
    assert!(in_strip(&game, MenuKind::OnlineMain));
    assert_eq!(game.race_flow.game_mode, 8);
    assert!(game.trials.as_ref().unwrap().last.is_none());
}

/// A trial started from Challenges, quit from the race's pause menu: the player lands on the Online Main Menu of the
/// same server on the first tick after the question's Yes (never on the main menu), in game mode 8, with the trial's
/// rules and recording gone.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_trial_quit_from_the_pause_menu_lands_on_the_online_main_menu() {
    let h = server();
    let keys = tmp("quit");
    let link = link_for(&h, &keys);
    let mut game = Game::new().unwrap();
    game.profile = None;
    online_main(&mut game, Some(link.clone()));
    let mut t = Trials::new(patient(Config::for_link(link.addr, link.cert, "ANN", link.key.clone())));
    t.from_online = true;
    t.notice = crate::trials::notice::Notice::Agreed;
    t.seed = Some(0x5EED_0780);
    game.trials = Some(t);
    game.act(Action::OnlineChallenges, MenuKind::OnlineMain).unwrap();
    pump_until(&mut game, "the list", |g| in_strip(g, MenuKind::Trials));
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
    pump_until(&mut game, "the race", |g| matches!(g.mode, Mode::Race(_)));
    assert!(game.session_rules.is_on() && game.recorder.is_some());
    assert_eq!(game.race_flow.game_mode, 2, "set up as Quick Race's attempt");
    for _ in 0..60 {
        game.advance(1.0 / 60.0).unwrap();
    }
    // Quit to Main Menu from the pause menu: the question, then its Yes.
    game.act(Action::QuitToMainMenu, MenuKind::RacePause).unwrap();
    let Mode::Menu(Menu::Dialog(d, _)) = &mut game.mode else { panic!("the quit question") };
    d.selected = 0;
    game.menu_key(Key::Accept).unwrap();
    // The very next tick puts the player back on the Online Main Menu: the main menu is never the screen a frame is
    // drawn or its music chosen for (its own tick would set game mode 2 and start its scene).
    game.advance(1.0 / 60.0).unwrap();
    let at = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Icons(_, k)) => format!("{k:?}"),
        Mode::Menu(_) => "another menu".to_string(),
        Mode::Race(_) => "the race".to_string(),
        _ => "another mode".to_string(),
    };
    let first = at(&game);
    for n in 1..=20 {
        if in_strip(&game, MenuKind::OnlineMain) {
            assert_eq!(n, 1, "the Online Main Menu came on tick {n} (first: {first})");
            break;
        }
        game.advance(1.0 / 60.0).unwrap();
    }
    assert!(in_strip(&game, MenuKind::OnlineMain), "not on the Online Main Menu: {first}, now {}; online_main {} last {} run {} rules {}", at(&game), game.fe.online_main.is_some(), game.trials.as_ref().unwrap().last.is_some(), game.trials.as_ref().unwrap().run.is_some(), game.session_rules.is_on());
    assert_eq!(game.race_flow.game_mode, 8);
    assert!(game.fe.online_main.is_some(), "the server is the same");
    assert!(!game.session_rules.is_on() && game.recorder.is_none() && game.ghost.is_none());
    assert!(game.trials.as_ref().unwrap().last.is_none());
    h.stop();
}

/// Two players on one server (#781): each time a player posted is on the server's board, and each player's game, with
/// its own key and name, reads the very same rows through the Rankings screen. Only the "(you)" mark differs. The times
/// are put in the server's store as a verified run leaves them (the verify worker has its own end-to-end test).
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn two_players_posting_times_see_the_same_board() {
    let h = server();
    let trial = h.shared().trials().unwrap().catalog.time_trials()[0].id.clone();
    let keys = [tmp("keys-ann"), tmp("keys-bob")];
    let links: Vec<ServerLink> = keys.iter().map(|k| link_for(&h, k)).collect();
    let names = ["ANN", "BOB"];
    // Ann drove 61.500 s, Bob 59.250 s (witnessed), a third player 61.500 s too, who is not one of the two.
    let third = [0x77u8; 32];
    let posted: [([u8; 32], &str, u32, bool); 3] = [
        (links[0].key.as_ref().unwrap().public(), "ANN", 61_500, false),
        (links[1].key.as_ref().unwrap().public(), "BOB", 59_250, true),
        (third, "CY", 61_500, false),
    ];
    {
        let mut st = h.shared().store();
        for (i, (key, name, ms, witnessed)) in posted.iter().enumerate() {
            let (token, hash) = ([i as u8 + 1; 32], [i as u8 + 0x41; 32]);
            st.sign_in(key, name, 1000).unwrap();
            st.add_attempt(&token, key, &trial, 1000, 100_000, 10).unwrap();
            st.put_attempt_run(&token, key, &hash, &[0; 64], b"run", &[i as u8 + 9; 32], 1001).unwrap();
            st.put_result(
                &hash,
                &ob_server::run_store::RunResult {
                    verified: true,
                    value: Some(u64::from(*ms)),
                    root_hash: [0; 32],
                    note: String::new(),
                },
                1002,
            )
            .unwrap();
            if *witnessed {
                st.set_witnessed(&token).unwrap();
            }
        }
    }
    let mut seen: Vec<Vec<(u32, String, u64, Mark)>> = Vec::new();
    let mut mine: Vec<[u8; 8]> = Vec::new();
    for (i, link) in links.iter().enumerate() {
        let mut game = Game::new().unwrap();
        game.profile = None;
        let state = OnlineMainState {
            server: "Test".into(),
            players: Some(3),
            profile: names[i].into(),
            connected: true,
            link: Some(link.clone()),
        };
        game.mode = game.online_main_enter(state);
        let mut t = Trials::new(Config::for_link(link.addr, link.cert, names[i], link.key.clone()));
        t.from_online = true;
        t.notice = crate::trials::notice::Notice::Agreed;
        game.trials = Some(t);
        game.act(Action::OnlineRankings, MenuKind::OnlineMain).unwrap();
        pump_until(&mut game, "the Rankings strip", |g| in_strip(g, MenuKind::RankTrials));
        let at =
            game.trials.as_ref().unwrap().listing.as_ref().unwrap().trials.iter().position(|t| t.id == trial).unwrap();
        game.act(Action::RankTrial(at), MenuKind::RankTrials).unwrap();
        pump_until(&mut game, "the board", |g| matches!(&g.mode, Mode::Menu(Menu::TrialBoard(_))));
        let Mode::Menu(Menu::TrialBoard(b)) = &game.mode else { unreachable!() };
        assert_eq!(b.label, "This server only, not verified worldwide");
        let board = game.trials.as_ref().unwrap().board.as_ref().unwrap();
        seen.push(board.rows.iter().map(|r| (r.place, r.name.clone(), r.ms, r.mark)).collect());
        mine.push(board.me);
    }
    assert_eq!(
        seen[0],
        vec![
            (1, "BOB".to_string(), 59_250, Mark::Witnessed),
            (2, "ANN".to_string(), 61_500, Mark::Verified),
            (2, "CY".to_string(), 61_500, Mark::Verified),
        ],
        "best time first, equal times share a place, the marks as the server checked them"
    );
    assert_eq!(seen[0], seen[1], "both players read the same board");
    assert_eq!(mine[0], posted[0].0[..8], "Ann's own row is hers");
    assert_eq!(mine[1], posted[1].0[..8], "Bob's own row is his");
    assert_ne!(mine[0], mine[1]);
    h.stop();
}

/// One server for lobby, world, challenges and rankings (#991): the Online tab's server is a lobby server with verified
/// play on the same address; Challenges lists its trials from that address with the lobby's own certificate.
fn one_server(trials: bool) -> (ob_server::ServerHandle, Option<ob_server::verified::VerifiedHandle>) {
    let identity = ob_net::ServerIdentity::generate().unwrap();
    let mut s = ob_server::Server::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
    s.discovery = None;
    s.identity = Some(identity.clone());
    let v = trials.then(|| {
        let data = Arc::new(
            ob_operator::OperatorData::load(ob_operator::OperatorCopy::open(&ob_core::game_root()).unwrap()).unwrap(),
        );
        let cfg = VpConfig { connect_burst: 1000, connects_per_minute: 60_000, ..VpConfig::default() };
        let mut v = VerifiedServer::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0));
        v.identity = Some(identity);
        v.config = cfg;
        v.trials = Some(ob_server::verified::Trials {
            catalog: Catalog::from_operator(&data, [0x33; 32]),
            config: Default::default(),
            verifier: Arc::new(Never),
        });
        let (h, door) = v.start_beside(RunStore::in_memory(cfg.store).unwrap()).expect("verified play starts");
        s.verified = Some(door);
        h
    });
    (s.start().expect("server starts"), v)
}

fn lobby_link(h: &ob_server::ServerHandle, keys: &std::path::Path) -> ServerLink {
    let mut cert = [0u8; 32];
    cert[..ob_net::FINGERPRINT_LEN].copy_from_slice(&h.fingerprint());
    let key = ob_net::player_key::KeyStore::new(keys.to_path_buf()).key_for(&cert).unwrap();
    ServerLink { addr: h.local_addr(), cert, key: Some(Arc::new(key)) }
}

fn challenges_on(game: &mut Game, link: &ServerLink) {
    online_main(game, Some(link.clone()));
    let mut t = Trials::new(Config::for_link(link.addr, link.cert, "ANN", link.key.clone()));
    t.from_online = true;
    t.notice = crate::trials::notice::Notice::Agreed;
    game.trials = Some(t);
    game.act(Action::OnlineChallenges, MenuKind::OnlineMain).unwrap();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn challenges_work_against_the_lobby_servers_own_address() {
    let (h, v) = one_server(true);
    let keys = tmp("one");
    let link = lobby_link(&h, &keys);
    let mut game = Game::new().unwrap();
    game.profile = None;
    challenges_on(&mut game, &link);
    pump_until(&mut game, "the list", |g| in_strip(g, MenuKind::Trials));
    assert!(game.trials.as_ref().unwrap().listing.as_ref().unwrap().trials.iter().any(|t| t.daily));
    game.menu_key(Key::Back).unwrap();
    // Rankings: the same server's boards.
    game.act(Action::OnlineRankings, MenuKind::OnlineMain).unwrap();
    assert!(in_strip(&game, MenuKind::RankTrials));
    game.act(Action::RankTrial(1), MenuKind::RankTrials).unwrap();
    pump_until(&mut game, "the empty board", |g| matches!(&g.mode, Mode::Menu(Menu::Dialog(d, _)) if d.text.contains("Nobody")));
    h.stop();
    v.unwrap().stop();
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_server_without_challenges_says_so_in_the_dialog() {
    let (h, _) = one_server(false);
    let keys = tmp("none");
    let link = lobby_link(&h, &keys);
    let mut game = Game::new().unwrap();
    game.profile = None;
    challenges_on(&mut game, &link);
    let started = std::time::Instant::now();
    pump_until(&mut game, "the no-challenges dialog", |g| matches!(&g.mode, Mode::Menu(Menu::Dialog(d, _)) if d.text == tx::get("boards.none")));
    assert!(started.elapsed() < std::time::Duration::from_secs(5), "said at once, not after a connection timeout");
    assert_eq!(tx::get("boards.none"), "This server has no challenges.");
    // OK goes back to the Online Main Menu.
    game.menu_key(Key::Accept).unwrap();
    for _ in 0..30 {
        game.advance(1.0 / 60.0).unwrap();
    }
    assert!(in_strip(&game, MenuKind::OnlineMain));
    h.stop();
}

/// From the Online Main Menu the privacy notice comes only when there is something to agree to: a server without
/// challenges says so at once, one with challenges asks once, and nothing is signed in before the yes.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_notice_comes_only_where_there_are_challenges() {
    use crate::trials::notice::{Notice, SENT, seen_path};
    for with_trials in [false, true] {
        let (h, v) = one_server(with_trials);
        let keys = tmp(if with_trials { "ask-some" } else { "ask-none" });
        let link = lobby_link(&h, &keys);
        let mut game = Game::new().unwrap();
        game.profile = None;
        online_main(&mut game, Some(link.clone()));
        let mut cfg = Config::for_link(link.addr, link.cert, "ANN", link.key.clone());
        cfg.keys = keys.join("trial-keys");
        let kept = seen_path(&cfg.keys);
        let mut t = Trials::new(cfg);
        // The entry makes its own client for the server; this one is taken for the launcher's, so it stays.
        t.from_online = false;
        t.notice = Notice::Unchecked;
        game.trials = Some(t);
        game.act(Action::OnlineChallenges, MenuKind::OnlineMain).unwrap();
        let text = |g: &Game| match &g.mode {
            Mode::Menu(Menu::Dialog(d, _)) => d.text.clone(),
            _ => String::new(),
        };
        let want = if with_trials { SENT.to_string() } else { tx::get("boards.none").to_string() };
        pump_until(&mut game, "the answer", |g| {
            let t = text(g);
            assert!(with_trials || t != SENT, "asked for nothing");
            t == want
        });
        assert!(!kept.exists(), "nothing is agreed to yet");
        assert_eq!(game.trials.as_ref().unwrap().notice, if with_trials { Notice::Asking } else { Notice::Unchecked });
        h.stop();
        if let Some(v) = v {
            v.stop();
        }
    }
}
