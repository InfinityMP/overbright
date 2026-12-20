//! Infinity end to end on this computer: two games, a made-up Infinity (an Identity Provider and Beholder in one, with
//! real signatures) and a real meeting server. One player makes a public lobby from the menus, the other finds it in the
//! list and joins; a stranger without the sign-in is turned away; the lobby outlives its maker.
use super::*;
use crate::infinity::{Infinity, Page, Row, config::Config};
use crate::online_net::{Link, Net, OnlineConfig, Role};
use ob_infinity::service::{self, Service, Status};
use ob_infinity::token::test_issuer::Issuer;
use serde_json::{Value, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// What the made-up service keeps: the listings by key, and what each player told their friends.
#[derive(Default)]
struct Kept {
    listings: Vec<(String, Value)>,
    activity: Vec<(String, Value)>,
}

fn answer(url: &str, kept: &Mutex<Kept>, line: &str, who: &str, body: &Value) -> (u16, Value) {
    let issuer = Issuer::new(url, 9);
    let mut k = kept.lock().unwrap();
    match line.split('?').next().unwrap() {
        "POST /identity/v1/presence" => (200, json!({"token": body["name"], "name": body["name"]})),
        "POST /identity/v1/tokens" => {
            let t = issuer.sign(who, body["aud"].as_str().unwrap(), ob_infinity::unix_now());
            (200, json!({"token": t, "name": who}))
        }
        "GET /identity/v1/keys" => (200, issuer.keys()),
        "GET /identity/v1/friends" => (200, json!({"friends": [], "incoming": []})),
        "GET /identity/v1/invites" => (200, json!({"invites": []})),
        "PUT /identity/v1/presence/activity" => {
            k.activity.push((who.into(), body.clone()));
            (204, Value::Null)
        }
        "POST /v2/overbright/announce" => {
            let key = body["publicKey"].as_str().unwrap().to_string();
            k.listings.retain(|l| l.0 != key);
            let mut item = body.clone();
            item["id"] = json!(key);
            k.listings.push((key, item));
            (200, json!({}))
        }
        "POST /v2/overbright/withdraw" => {
            k.listings.retain(|l| Some(l.0.as_str()) != body["publicKey"].as_str());
            (204, Value::Null)
        }
        "GET /v2/overbright/listings" => (200, json!({"items": k.listings.iter().map(|l| &l.1).collect::<Vec<_>>()})),
        _ => (204, Value::Null),
    }
}

/// One connection of the made-up service, until the game closes it.
fn talk(c: std::net::TcpStream, url: &str, kept: &Mutex<Kept>) -> Option<()> {
    let mut r = BufReader::new(c.try_clone().ok()?);
    let mut c = c;
    loop {
        let mut line = String::new();
        if r.read_line(&mut line).ok()? == 0 {
            return None;
        }
        let (mut len, mut who) = (0, String::new());
        loop {
            let mut h = String::new();
            r.read_line(&mut h).ok()?;
            let Some((k, v)) = h.trim().split_once(':') else { break };
            match k.to_ascii_lowercase().as_str() {
                "content-length" => len = v.trim().parse().ok()?,
                "authorization" => who = v.trim().trim_start_matches("Bearer ").into(),
                _ => {}
            }
        }
        let mut body = vec![0; len];
        r.read_exact(&mut body).ok()?;
        let body = serde_json::from_slice(&body).unwrap_or(Value::Null);
        let (status, json) = answer(url, kept, line.trim().trim_end_matches(" HTTP/1.1"), &who, &body);
        let text = if status == 204 { String::new() } else { json.to_string() };
        write!(c, "HTTP/1.1 {status} X\r\nContent-Length: {}\r\n\r\n{text}", text.len()).ok()?;
    }
}

fn made_up_infinity() -> (String, Arc<Mutex<Kept>>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let kept: Arc<Mutex<Kept>> = Arc::default();
    let (at, k) = (url.clone(), kept.clone());
    std::thread::spawn(move || {
        for c in l.incoming().flatten() {
            let (at, k) = (at.clone(), k.clone());
            std::thread::spawn(move || talk(c, &at, &k));
        }
    });
    (url, kept)
}

/// A real records server over the file `db`, trusting the made-up service.
/// It stops when the sender goes; the receiver says when its file is closed.
fn records_server(identity: &str, db: &std::path::Path) -> (String, Sender<()>, Receiver<()>) {
    let l = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}", l.local_addr().unwrap());
    let app = ob_records::App::new(ob_records::store::Store::open(db).unwrap(), &url, identity);
    app.watch_keys(identity);
    let ((stop, stopped), (closed, done)) = (channel::<()>(), channel());
    std::thread::spawn(move || {
        let waker = Arc::new(Mutex::new((false, None::<std::task::Waker>)));
        let told = waker.clone();
        std::thread::spawn(move || {
            let _ = stopped.recv();
            let mut w = told.lock().unwrap();
            w.0 = true;
            w.1.take().into_iter().for_each(std::task::Waker::wake);
        });
        let stop = std::future::poll_fn(move |cx| {
            let mut w = waker.lock().unwrap();
            w.1 = Some(cx.waker().clone());
            if w.0 { std::task::Poll::Ready(()) } else { std::task::Poll::Pending }
        });
        let _ = ob_records::serve(app, l, stop);
        let _ = closed.send(());
    });
    (url, stop, done)
}

/// This test's own folder for this player: the tests run side by side, each on a thread named after it.
fn home_of(name: &str) -> std::path::PathBuf {
    let thread = std::thread::current();
    let test = thread.name().and_then(|n| n.rsplit("::").next()).unwrap_or("test");
    std::env::temp_dir().join(format!("ob-infinity-{}-{test}-{name}", std::process::id()))
}

fn game_of(name: &str, url: &str, meeting: SocketAddr) -> Game {
    game_with(name, url, meeting, None)
}

fn game_with(name: &str, url: &str, meeting: SocketAddr, records: Option<&str>) -> Game {
    game_on(name, "123456", [url, url], meeting, records)
}

/// `at`: the Identity Provider and Beholder.
fn game_on(name: &str, pin: &str, at: [&str; 2], meeting: SocketAddr, records: Option<&str>) -> Game {
    let mut game = Game::new().unwrap();
    game.profile = None;
    let cfg = Config {
        identity: at[0].into(),
        beholder: at[1].into(),
        meeting: Some(meeting.to_string()),
        relay: true,
        records: records.map(Into::into),
        home: home_of(name),
    };
    let ask = service::Config {
        identity: at[0].into(),
        beholder: at[1].into(),
        version: ob_core::build_info::VERSION.into(),
        records: cfg.records.clone(),
        records_file: Some(cfg.home.join("records.json")),
    };
    let service = Service::start_as(&ask, name, pin).unwrap();
    game.infinity = Some(Infinity::new(cfg, Some(service)));
    game.mode = game.icon_menu(MenuKind::Main);
    game
}

fn pump(games: &mut [&mut Game], what: &str, mut done: impl FnMut(&[&mut Game]) -> bool) {
    let end = Instant::now() + Duration::from_secs(120);
    let mut last = Instant::now();
    while !done(games) {
        let shown: Vec<_> = games
            .iter()
            .map(|g| {
                let n = g
                    .online_play
                    .net
                    .as_ref()
                    .map(|n| (n.link.clone(), n.player_count(), n.room_code(), n.handover_ready()));
                format!("{} {n:?}", shown(g))
            })
            .collect();
        assert!(Instant::now() < end, "timed out waiting for {what}: {shown:?}");
        let dt = last.elapsed().as_secs_f32().min(0.1);
        last = Instant::now();
        for g in games.iter_mut() {
            g.advance(dt).unwrap();
        }
        std::thread::sleep(Duration::from_millis(6));
    }
}

fn shown(g: &Game) -> String {
    match &g.mode {
        Mode::Menu(Menu::Icons(_, MenuKind::Infinity)) => format!("{:?}", g.infinity.as_ref().map(|i| &i.rows)),
        Mode::Menu(Menu::InfinityList(_)) => format!("{:?}", g.infinity.as_ref().map(|i| &i.rows)),
        Mode::Menu(Menu::Icons(_, k)) => format!("{k:?}"),
        Mode::Menu(Menu::Dialog(d, _)) => format!("dialog: {}", d.text),
        Mode::Menu(Menu::CarLot(_)) => "car select".into(),
        Mode::Menu(Menu::LanRoom(_)) => format!("the room: {:?}", g.lan_room_view()),
        Mode::Menu(Menu::LobbyResults(_)) => "the results".into(),
        _ => "something else".into(),
    }
}

fn find(g: &Game, f: impl Fn(&Row) -> bool) -> Option<usize> {
    g.infinity.as_ref()?.rows.iter().position(|r| f(&r.1))
}

/// Back from a list to the home strip.
fn back(g: &mut Game) {
    assert!(matches!(g.mode, Mode::Menu(Menu::InfinityList(_))), "{}", shown(g));
    g.infinity_list_key(ob_core::input::Key::Back).unwrap();
}

/// Chooses the entry `f` names on the strip that is up.
fn choose(g: &mut Game, f: impl Fn(&Row) -> bool) {
    let n = find(g, f).unwrap_or_else(|| panic!("no such entry: {}", shown(g)));
    if let Mode::Menu(Menu::InfinityList(l)) = &mut g.mode {
        l.fill(vec![Default::default(); n + 1], n);
        return g.infinity_list_key(ob_core::input::Key::Accept).unwrap();
    }
    assert!(matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::Infinity))), "{}", shown(g));
    g.act(Action::InfinityRow(n), MenuKind::Infinity).unwrap();
}

fn players(g: &Game) -> usize {
    g.online_play.net.as_ref().map_or(0, Net::player_count)
}

#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_public_lobby_from_the_menus_to_the_hand_over() {
    let _ = env_logger::builder().is_test(true).try_init();
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (url, kept) = made_up_infinity();
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut ann = game_of("Ann", &url, rv.local_addr());
    let mut bob = game_of("Bob", &url, rv.local_addr());
    let online = |g: &Game| g.infinity.as_ref().unwrap().seen.status == Status::Online;
    let in_room = |g: &Game| matches!(g.mode, Mode::Menu(Menu::LanRoom(_)));
    let listed = |n: usize| {
        let k = kept.lock().unwrap();
        k.listings.len() == 1 && k.listings[0].1["players"] == n
    };

    // Online in the main menu is Infinity's home strip, which follows the sign-in.
    ann.act(Action::Online, MenuKind::Main).unwrap();
    pump(&mut [&mut ann, &mut bob], "both online", |g| online(g[0]) && online(g[1]));
    pump(&mut [&mut ann], "the home strip", |g| find(g[0], |r| *r == Row::Create { public: true }).is_some());
    choose(&mut ann, |r| *r == Row::Create { public: true });
    assert!(shown(&ann).starts_with("dialog: Creating"), "{}", shown(&ann));
    pump(&mut [&mut ann], "Ann's lobby", |g| in_room(g[0]));
    pump(&mut [&mut ann], "the listing", |_| listed(1));

    // Bob finds it in the list and joins.
    bob.act(Action::Online, MenuKind::Main).unwrap();
    choose(&mut bob, |r| *r == Row::Go(Page::Lobbies));
    let joinable = |r: &Row| matches!(r, Row::Join { public: true, .. });
    pump(&mut [&mut ann, &mut bob], "the list", |g| find(g[1], joinable).is_some());
    choose(&mut bob, joinable);
    pump(&mut [&mut ann, &mut bob], "Bob in", |g| in_room(g[1]) && players(g[0]) == 2);
    let names: Vec<String> = ann.online_play.net.as_ref().unwrap().others().into_iter().map(|o| o.1).collect();
    assert_eq!(names, ["Bob"]);
    pump(&mut [&mut ann, &mut bob], "the listing of two", |_| listed(2));
    {
        let k = kept.lock().unwrap();
        let of = |who: &str| k.activity.iter().rev().find(|a| a.0 == who).unwrap().1.clone();
        assert_eq!((&of("Ann")["joinable"], &of("Bob")["joinable"]), (&json!(true), &json!(false)));
        // A guest tells no one the code: only the host gives it out.
        let code = ann.online_play.net.as_ref().unwrap().room_code().unwrap().to_lowercase();
        assert!(
            of("Ann")["server"].as_str().unwrap().contains(&code)
                && !of("Bob")["server"].as_str().unwrap().contains(&code)
        );
    }

    // The code alone does not let in a game that is not signed in.
    let code = ann.online_play.net.as_ref().unwrap().room_code().unwrap();
    let stranger = OnlineConfig {
        name: "Eve".into(),
        role: Role::Join(ob_net::JoinTarget::parse(&code).unwrap()),
        rendezvous: Some(rv.local_addr()),
        relay: true,
        connection_file: None,
        pass: None,
    };
    let (mut eve, _rx) = Net::start(&stranger, 0, 0, vec![], None).unwrap();
    let mut why = String::new();
    pump(&mut [&mut ann, &mut bob], "Eve turned away", |_| {
        eve.poll();
        if let Link::Closed(w) = &eve.link {
            why = w.clone();
        }
        !why.is_empty()
    });
    assert!(why.contains("Infinity Launcher"), "{why}");

    pump(&mut [&mut ann, &mut bob], "the hand-over prepared", |g| {
        g[0].online_play.net.as_ref().unwrap().handover_ready()
    });

    // Ann leaves from the menu: Bob has the lobby and keeps it on the list, and Ann can come back to it.
    ann.act(Action::Online, MenuKind::Main).unwrap();
    choose(&mut ann, |r| *r == Row::Leave);
    let hosts =
        |g: &Game| g.online_play.net.as_ref().is_some_and(|n| n.room_code().is_some() && n.link == Link::Online);
    pump(&mut [&mut ann, &mut bob], "Bob hosting", |g| hosts(g[1]) && players(g[1]) == 1);
    pump(&mut [&mut ann, &mut bob], "Bob's listing", |_| {
        listed(1) && kept.lock().unwrap().listings[0].1["name"] == "Bob's lobby"
    });
    choose(&mut ann, |r| *r == Row::Go(Page::Lobbies));
    pump(&mut [&mut ann, &mut bob], "the list again", |g| find(g[0], joinable).is_some());
    choose(&mut ann, joinable);
    pump(&mut [&mut ann, &mut bob], "Ann back", |g| in_room(g[0]) && players(g[1]) == 2);

    // The games end: nothing stays listed.
    ann.infinity_end();
    bob.infinity_end();
    assert!(kept.lock().unwrap().listings.is_empty());
    for name in ["Ann", "Bob"] {
        let _ =
            std::fs::remove_dir_all(home_of(name));
    }
}

/// Started for a lobby of the Launcher's list: straight into it from the main menu, or the reason why not.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_launcher_starts_the_game_into_a_lobby() {
    use crate::infinity::join::Join;
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (url, kept) = made_up_infinity();
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut ann = game_of("Ann", &url, rv.local_addr());
    ann.act(Action::Online, MenuKind::Main).unwrap();
    pump(&mut [&mut ann], "online", |g| find(g[0], |r| *r == Row::Create { public: true }).is_some());
    choose(&mut ann, |r| *r == Row::Create { public: true });
    pump(&mut [&mut ann], "the listing", |_| kept.lock().unwrap().listings.len() == 1);
    let code = ann.online_play.net.as_ref().unwrap().room_code().unwrap();

    let mut bob = game_of("Bob", &url, rv.local_addr());
    bob.infinity.as_mut().unwrap().join = Some(Join::Asked(code));
    pump(&mut [&mut ann, &mut bob], "Bob in", |g| {
        matches!(g[1].mode, Mode::Menu(Menu::LanRoom(_))) && players(g[0]) == 2
    });
    assert_eq!(bob.infinity.as_ref().unwrap().join, None, "once only");
    for (mut g, name) in [(ann, "Ann"), (bob, "Bob")] {
        g.infinity_end();
        let _ =
            std::fs::remove_dir_all(home_of(name));
    }
}

/// Started for a lobby that is gone: the reason, then the list.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn the_launcher_starts_the_game_for_a_lobby_that_is_gone() {
    use crate::infinity::join::Join;
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (url, _kept) = made_up_infinity();
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut cid = game_of("Cid", &url, rv.local_addr());
    let gone = ob_net::RoomCode::generate().to_text();
    cid.infinity.as_mut().unwrap().join = Some(Join::Asked(gone));
    pump(&mut [&mut cid], "the reason", |g| shown(g[0]).contains("not open any more"));
    let Mode::Menu(Menu::Dialog(_, next)) = &cid.mode else { panic!("{}", shown(&cid)) };
    assert!(matches!(next[0], Mode::Menu(Menu::InfinityList(_))), "on to the list");
    assert!(cid.online_play.net.is_none() && cid.infinity.as_ref().unwrap().join.is_none());
    cid.infinity_end();
    let _ = std::fs::remove_dir_all(home_of("Cid"));
}

/// A race between two signed-in games, from the pick to both records and the one database.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_race_in_a_lobby_is_recorded() {
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let db = std::env::temp_dir().join(format!("ob-infinity-{}.db", std::process::id()));
    let (url, _kept) = made_up_infinity();
    let (records, stop, closed) = records_server(&url, &db);
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut ann = game_with("Ann", &url, rv.local_addr(), Some(&records));
    let mut bob = game_with("Bob", &url, rv.local_addr(), Some(&records));
    let joinable = |r: &Row| matches!(r, Row::Join { public: true, .. });
    let members = |g: &[&mut Game], n: usize| g.iter().all(|g| players(g) == n);
    ann.act(Action::Online, MenuKind::Main).unwrap();
    bob.act(Action::Online, MenuKind::Main).unwrap();
    pump(&mut [&mut ann, &mut bob], "online", |g| {
        g.iter().all(|g| find(g, |r| *r == Row::Create { public: true }).is_some())
    });
    choose(&mut ann, |r| *r == Row::Create { public: true });
    pump(&mut [&mut ann, &mut bob], "the lobby", |g| players(g[0]) == 1);
    loop {
        choose(&mut bob, |r| *r == Row::Go(Page::Lobbies));
        pump(&mut [&mut ann, &mut bob], "the list", |g| find(g[1], |r| *r == Row::Refresh).is_some());
        if find(&bob, joinable).is_some() {
            break;
        }
        back(&mut bob);
    }
    choose(&mut bob, joinable);
    pump(&mut [&mut ann, &mut bob], "both in", |g| members(g, 2));
    // Both drive, Ann picks a sprint.
    for g in [&mut ann, &mut bob] {
        g.quick.car = Some("350Z".into());
        g.race_flow.quick_free_run = true;
        g.explore(None).unwrap();
    }
    let track = ann.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    ann.online_play.net.as_ref().unwrap().pick_sprint(u32::from(track));
    use crate::online_race::Stage;
    pump(&mut [&mut ann, &mut bob], "the race", |g| g.iter().all(|g| g.online_play.stage == Stage::Running));
    let setup = ann.online_play.setup.unwrap();
    let least = ann.online_track_table().min_race_ms(&setup).unwrap().max(2_000) + 500;
    let go = ann.online_play.go_at_us.unwrap();
    let late =
        |g: &Game| g.online_play.net.as_ref().unwrap().server_time_us() >= go + u64::from(least) * 1000 + 2_500_000;
    pump(&mut [&mut ann, &mut bob], "a believable time", |g| late(g[0]));
    for (g, ms) in [(&mut ann, least), (&mut bob, least + 1_000)] {
        let Mode::Race(r) = &mut g.mode else { panic!("{}", shown(g)) };
        r.racers.me.lap_times = vec![ms as f32 / 1000.0];
        g.finish_race(ob_world::race::RaceOutcome {
            time: ms as f32 / 1000.0,
            order: vec![0],
            places: vec![1],
            board: None,
        });
    }
    pump(&mut [&mut ann, &mut bob], "the results", |g| g.iter().all(|g| g.online_play.results.is_some()));
    // Each game tells its own race; then the record in the menu has it.
    let read = || ob_records::store::Store::open(&db).unwrap();
    let online =
        |who: &str| read().stats(who, ob_infinity::unix_now()).unwrap().and_then(|s| s.online.first().cloned());
    pump(&mut [&mut ann, &mut bob], "both records", |_| online("Ann").is_some() && online("Bob").is_some());
    assert_eq!((online("Ann").unwrap().wins, online("Bob").unwrap().losses), (1, 1));
    let best = read().board(ob_records::store::Board::Race(1), "sprint", u32::from(track), false, 10).unwrap();
    // Neither car left its grid slot, so Ann's server doubts both times: they are kept, and stand on no board.
    let told = read().export("Bob").unwrap().unwrap()["events"][0].clone();
    assert_eq!(
        (&told["own"]["time_ms"], &told["own"]["car"], &told["lap_times"][0]["ms"]),
        (&json!(least + 1_000), &json!("350Z"), &json!(least + 1_000))
    );
    assert!(told["standings"].as_array().unwrap().iter().all(|s| s["flagged"] == true), "{told}");
    assert!(best.is_empty(), "{best:?}");
    ann.act(Action::Infinity, MenuKind::ExplorePause).unwrap();
    choose(&mut ann, |r| *r == Row::Go(Page::Record));
    let says = |g: &Game, t: &str| g.infinity.as_ref().unwrap().rows.iter().any(|r| r.0.contains(t));
    pump(&mut [&mut ann, &mut bob], "the page", |g| says(g[0], "Sprint: 1 won, 0 lost"));
    assert!(says(&ann, "Place 1 this month\t1 pts"), "{}", shown(&ann));
    // The stay is told when the lobby is left.
    back(&mut ann);
    choose(&mut ann, |r| *r == Row::Leave);
    let stayed = |who: &str| {
        read().export(who).unwrap().unwrap()["events"]
            .as_array()
            .unwrap()
            .iter()
            .any(|e| e["kind"] == "visit" && e["hosted"] == true)
    };
    pump(&mut [&mut ann, &mut bob], "the stay", |_| stayed("Ann"));
    ann.infinity_end();
    bob.infinity_end();
    drop((ann, bob, stop));
    closed.recv_timeout(Duration::from_secs(10)).expect("the server stops");
    std::thread::sleep(Duration::from_millis(100));
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", db.display()));
    }
    for name in ["Ann", "Bob"] {
        let _ =
            std::fs::remove_dir_all(home_of(name));
    }
}

/// The Game Room of an Infinity lobby: both in it, talking, the race from it, its record, and both in it again.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_is_a_game_room_with_chat_and_races() {
    use crate::online_race::Stage;
    use ob_core::input::Key;
    use ob_net_proto::{Access, LobbyState};
    let _ = env_logger::builder().is_test(true).try_init();
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let db = std::env::temp_dir().join(format!("ob-infinity-room-{}.db", std::process::id()));
    let (url, kept) = made_up_infinity();
    let (records, stop, closed) = records_server(&url, &db);
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut ann = game_with("Ann", &url, rv.local_addr(), Some(&records));
    let mut bob = game_with("Bob", &url, rv.local_addr(), Some(&records));
    let in_room = |g: &Game| matches!(g.mode, Mode::Menu(Menu::LanRoom(_)));
    let joinable = |r: &Row| matches!(r, Row::Join { public: true, .. });
    for g in [&mut ann, &mut bob] {
        g.act(Action::Online, MenuKind::Main).unwrap();
    }
    pump(&mut [&mut ann, &mut bob], "online", |g| {
        g.iter().all(|g| find(g, |r| *r == Row::Create { public: true }).is_some())
    });
    choose(&mut ann, |r| *r == Row::Create { public: true });
    let game_set = |g: &Game| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some());
    pump(&mut [&mut ann, &mut bob], "Ann's room with a game", |g| in_room(g[0]) && game_set(g[0]));
    pump(&mut [&mut ann, &mut bob], "the listing", |_| kept.lock().unwrap().listings.len() == 1);
    choose(&mut bob, |r| *r == Row::Go(Page::Lobbies));
    pump(&mut [&mut ann, &mut bob], "the list", |g| find(g[1], joinable).is_some());
    choose(&mut bob, joinable);
    pump(&mut [&mut ann, &mut bob], "both in the room", |g| g.iter().all(|g| in_room(g) && players(g) == 2));

    // They talk.
    pump(&mut [&mut ann, &mut bob], "chat", |g| g.iter().all(|g| g.lan_room_chat_on()));
    let heard = |g: &Game, who: &str, text: &str| {
        g.online_play.chat.chat.lines.iter().any(|l| l.who == who && l.text == text)
    };
    let mut said = Instant::now() - Duration::from_secs(9);
    pump(&mut [&mut ann, &mut bob], "both lines", |g| {
        let missing = [(0, 1, "Ann", "hi Bob"), (1, 0, "Bob", "hi Ann")].map(|(a, b, n, t)| (a, t, heard(g[b], n, t)));
        if said.elapsed() > Duration::from_secs(5) {
            said = Instant::now();
            for (from, text, _) in missing.iter().filter(|m| !m.2) {
                g[*from].online_play.net.as_ref().unwrap().chat_send(text);
            }
        }
        missing.iter().all(|m| m.2)
    });

    // Back is Infinity's menu with the lobby going on; the room is one entry away.
    bob.lan_room_key(Key::Back, 0.0).unwrap();
    assert!(find(&bob, |r| *r == Row::Drive).is_some() && players(&bob) == 2, "{}", shown(&bob));
    choose(&mut bob, |r| *r == Row::Room);
    assert!(in_room(&bob));

    // The host makes it a friends' lobby of four in the room's options, then public again: the list follows.
    let setup = ann.online_play.net.as_ref().unwrap().lobby().unwrap().setup.clone();
    assert_eq!((setup.name.as_str(), setup.access, setup.max_players), ("Ann's lobby", Access::Open, 8));
    ann.online_lobby_stage(ob_net_proto::LobbySetup { access: Access::Code, max_players: 4, ..setup.clone() });
    pump(&mut [&mut ann, &mut bob], "off the list", |_| kept.lock().unwrap().listings.is_empty());
    let track = ann.quick_track_select(screens::QrMode::Sprint, 0.0).unwrap().tracks[0].number;
    let race = ob_net_proto::RaceSetup {
        mode: ob_net_proto::RaceMode::Sprint,
        track: u32::from(track),
        laps: 1,
        options: 0,
    };
    ann.online_lobby_stage(ob_net_proto::LobbySetup { race, max_players: 4, ..setup });
    pump(&mut [&mut ann, &mut bob], "on the list, for four", |_| {
        kept.lock().unwrap().listings.first().is_some_and(|l| l.1["capacity"] == 4)
    });

    // Ready, start, race.
    let start = |ann: &mut Game, bob: &mut Game| {
        let state = |g: &Game, id: Option<u32>| {
            let room = g.online_play.net.as_ref()?.room.as_ref()?;
            room.players.iter().find(|p| Some(p.id) == id).map(|p| p.state)
        };
        bob.online_lobby_ready(true);
        let id = bob.online_play.net.as_ref().unwrap().me;
        pump(&mut [ann, bob], "Bob ready", |g| state(g[0], id) == Some(LobbyState::Ready));
        assert!(ann.lan_room_view().can_start);
        ann.online_lobby_start();
        pump(&mut [ann, bob], "the race", |g| g.iter().all(|g| g.online_play.stage == Stage::Running));
    };
    start(&mut ann, &mut bob);
    assert!(ann.online_play.from_lobby && bob.online_play.from_lobby);
    // Ann's own race display names her as Bob sees her, not by her career's name.
    let career = ann.profile.replace(Profile::new("Rayo"));
    assert_eq!(ann.racer_name(), "Ann");
    ann.profile = career;
    let least = ann.online_track_table().min_race_ms(&race).unwrap().max(2_000) + 500;
    let go = ann.online_play.go_at_us.unwrap();
    pump(&mut [&mut ann, &mut bob], "a believable time", |g| {
        g[0].online_play.net.as_ref().unwrap().server_time_us() >= go + u64::from(least) * 1000 + 2_500_000
    });
    for (g, ms) in [(&mut ann, least), (&mut bob, least + 1_000)] {
        let Mode::Race(r) = &mut g.mode else { panic!("{}", shown(g)) };
        r.racers.me.lap_times = vec![ms as f32 / 1000.0];
        let time = ms as f32 / 1000.0;
        g.finish_race(ob_world::race::RaceOutcome { time, order: vec![0], places: vec![1], board: None });
    }
    let results = |g: &Game| matches!(g.mode, Mode::Menu(Menu::LobbyResults(_)));
    pump(&mut [&mut ann, &mut bob], "Event Results", |g| g.iter().all(|g| results(g)));
    let read = || ob_records::store::Store::open(&db).unwrap();
    let online =
        |who: &str| read().stats(who, ob_infinity::unix_now()).unwrap().and_then(|s| s.online.first().cloned());
    pump(&mut [&mut ann, &mut bob], "both records", |_| online("Ann").is_some() && online("Bob").is_some());
    assert_eq!((online("Ann").unwrap().wins, online("Bob").unwrap().losses), (1, 1));

    // Continue is the room again, still the same lobby, and the next race starts as the first did.
    for g in [&mut ann, &mut bob] {
        g.lobby_results_key(Key::Accept, 0.0).unwrap();
        assert!(in_room(g) && players(g) == 2, "{}", shown(g));
    }
    start(&mut ann, &mut bob);

    // The host cancels it: the room, with the reason over it.
    ann.online_play.net.as_ref().unwrap().client().send(ob_net_proto::ClientMsg::AbortRace);
    pump(&mut [&mut ann, &mut bob], "cancelled", |g| {
        g.iter().all(|g| shown(g).contains("cancelled") && players(g) == 2)
    });
    for g in [&mut ann, &mut bob] {
        let Mode::Menu(Menu::Dialog(_, next)) = &mut g.mode else { panic!("{}", shown(g)) };
        g.mode = next.remove(0);
        assert!(in_room(g), "{}", shown(g));
    }

    // A race that started without Ann's game: she is told so over the room, still in the lobby.
    start(&mut ann, &mut bob);
    ann.online_lobby_failed(crate::menus::lan_failure::LanFailure::LoadTimeout);
    assert!(shown(&ann).contains("started without you") && players(&ann) == 2, "{}", shown(&ann));
    let Mode::Menu(Menu::Dialog(_, next)) = &mut ann.mode else { panic!() };
    ann.mode = next.remove(0);
    assert!(in_room(&ann), "{}", shown(&ann));
    ann.online_play.net.as_ref().unwrap().client().send(ob_net_proto::ClientMsg::AbortRace);
    pump(&mut [&mut ann, &mut bob], "cancelled again", |g| shown(g[1]).contains("cancelled"));
    let Mode::Menu(Menu::Dialog(_, next)) = &mut bob.mode else { panic!("{}", shown(&bob)) };
    bob.mode = next.remove(0);
    assert!(in_room(&bob), "{}", shown(&bob));

    // Kicked: out, in the original's words, and back at Infinity's menu.
    let id = bob.online_play.net.as_ref().unwrap().me.unwrap();
    ann.online_play.net.as_ref().unwrap().kick(id);
    pump(&mut [&mut ann, &mut bob], "Bob out", |g| shown(g[1]).contains("removed you") && players(g[0]) == 1);
    assert!(bob.online_play.net.is_none() && bob.infinity.as_ref().unwrap().lobby.is_none());

    // A connection lost in a race ends the lobby at Infinity's menu, never at the LAN Lobby.
    ann.online_play.net.as_mut().unwrap().link = Link::Closed("test".into());
    ann.online_lobby_lost();
    assert!(shown(&ann).contains("connection"), "{}", shown(&ann));
    let Mode::Menu(Menu::Dialog(_, next)) = &mut ann.mode else { panic!() };
    ann.mode = next.remove(0);
    assert!(matches!(ann.mode, Mode::Menu(Menu::Icons(_, MenuKind::Infinity))), "{}", shown(&ann));
    assert!(ann.online_play.net.is_none() && ann.infinity.as_ref().unwrap().lobby.is_none());

    ann.infinity_end();
    bob.infinity_end();
    drop((ann, bob, stop));
    closed.recv_timeout(Duration::from_secs(10)).expect("the server stops");
    std::thread::sleep(Duration::from_millis(100));
    for end in ["", "-wal", "-shm"] {
        let _ = std::fs::remove_file(format!("{}{end}", db.display()));
    }
    for name in ["Ann", "Bob"] {
        let _ =
            std::fs::remove_dir_all(home_of(name));
    }
}

/// Back, Cancel and a lobby that is gone lead back to the home strip, in words.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn a_lobby_that_cannot_be_joined_says_why() {
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let (url, _kept) = made_up_infinity();
    let rv = ob_server::Rendezvous::new(SocketAddr::new(IpAddr::V4(Ipv4Addr::LOCALHOST), 0)).start().unwrap();
    let mut ann = game_of("Ann", &url, rv.local_addr());
    ann.act(Action::Online, MenuKind::Main).unwrap();
    pump(&mut [&mut ann], "online", |g| find(g[0], |r| *r == Row::Go(Page::Invitations)).is_some());
    choose(&mut ann, |r| *r == Row::Go(Page::Invitations));
    back(&mut ann);
    assert!(find(&ann, |r| *r == Row::Go(Page::Friends)).is_some(), "home again");
    let gone = ob_net::RoomCode::generate().to_text();
    ann.infinity.as_mut().unwrap().rows.push(("gone".into(), Row::Join { code: gone, public: true }));
    choose(&mut ann, |r| matches!(r, Row::Join { .. }));
    pump(
        &mut [&mut ann],
        "the reason",
        |g| matches!(&g[0].mode, Mode::Menu(Menu::Dialog(d, _)) if !d.text.starts_with("Joining")),
    );
    assert!(ann.online_play.net.is_none() && ann.infinity.as_ref().unwrap().lobby.is_none());
    ann.icons_back(MenuKind::Infinity, 0).unwrap();
    assert!(matches!(ann.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))), "{}", shown(&ann));
    ann.infinity_end();
}

/// Two whole games on the services' own programs, run on this computer (docs/developing/infinity.md, "Tests").
#[test]
#[ignore = "needs OB_LIVE_IDENTITY, OB_LIVE_BEHOLDER, OB_LIVE_RECORDS and OB_LIVE_MEETING: the programs, run locally"]
fn a_lobby_on_the_services_themselves() {
    use ob_infinity::http::{Http, Method, is_local};
    let _ = env_logger::builder().is_test(true).try_init();
    let _one = online_e2e::SERIAL.lock().unwrap_or_else(|e| e.into_inner());
    let var = |k: &str| std::env::var(k).unwrap_or_else(|_| panic!("{k} is not set"));
    let [identity, beholder, records] = ["OB_LIVE_IDENTITY", "OB_LIVE_BEHOLDER", "OB_LIVE_RECORDS"].map(var);
    assert!([&identity, &beholder, &records].iter().all(|u| is_local(u)), "local services only");
    let meeting: SocketAddr = var("OB_LIVE_MEETING").parse().unwrap();
    let start = |name: &str| {
        let (url, body) = (format!("{identity}/identity/v1/profiles"), json!({ "name": name }).to_string());
        let r = Http::default().send(Method::Post, &url, &[], Some(body.as_bytes()), Duration::from_secs(5)).unwrap();
        assert!(r.ok(), "{}", r.body);
        game_on(name, r.body["pin"].as_str().unwrap(), [&identity, &beholder], meeting, Some(&records))
    };
    let (mut ann, mut bob) = (start("GameAnn"), start("GameBob"));
    let in_room = |g: &Game| matches!(g.mode, Mode::Menu(Menu::LanRoom(_)));
    let joinable = |r: &Row| matches!(r, Row::Join { public: true, .. });
    let seen = |g: &Game| g.infinity.as_ref().unwrap().service.as_ref().unwrap().snapshot();
    ann.act(Action::Online, MenuKind::Main).unwrap();
    bob.act(Action::Online, MenuKind::Main).unwrap();
    pump(&mut [&mut ann, &mut bob], "both signed in", |g| {
        find(g[0], |r| *r == Row::Create { public: true }).is_some()
            && find(g[1], |r| *r == Row::Go(Page::Lobbies)).is_some()
    });
    choose(&mut ann, |r| *r == Row::Create { public: true });
    pump(&mut [&mut ann, &mut bob], "the lobby", |g| in_room(g[0]));
    pump(&mut [&mut ann, &mut bob], "Beholder's yes", |g| seen(g[0]).listed.is_some());
    assert_eq!(seen(&ann).listed, Some(Ok(())));
    choose(&mut bob, |r| *r == Row::Go(Page::Lobbies));
    pump(&mut [&mut ann, &mut bob], "the list", |g| find(g[1], joinable).is_some());
    choose(&mut bob, joinable);
    pump(&mut [&mut ann, &mut bob], "Bob in", |g| in_room(g[1]) && players(g[0]) == 2);
    let names: Vec<String> = ann.online_play.net.as_ref().unwrap().others().into_iter().map(|o| o.1).collect();
    assert_eq!(names, ["GameBob"]);
    // Both stay a moment, so that the stay is one to record, and leave.
    let end = Instant::now() + Duration::from_secs(3);
    pump(&mut [&mut ann, &mut bob], "a moment", |_| Instant::now() > end);
    bob.act(Action::Online, MenuKind::Main).unwrap();
    choose(&mut bob, |r| *r == Row::Leave);
    pump(&mut [&mut ann, &mut bob], "Bob out", |g| players(g[0]) == 1);
    let mut asked = Instant::now();
    pump(&mut [&mut ann, &mut bob], "the stay in Bob's record", |g| {
        if asked.elapsed() > Duration::from_secs(2) {
            asked = Instant::now();
            g[1].infinity.as_ref().unwrap().service.as_ref().unwrap().refresh_stats();
        }
        matches!(seen(g[1]).stats, Some(Ok(s)) if s.lobby_seconds >= 3)
    });
    ann.infinity_end();
    bob.infinity_end();
    for name in ["GameAnn", "GameBob"] {
        let _ =
            std::fs::remove_dir_all(home_of(name));
    }
}
