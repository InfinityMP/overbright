//! `--flow server-world` (#775): one game of the Online tab check (`scripts/checks/online_two_hosts.sh`, case
//! `server-world`), headless, keyed as a player keys it. The game starts with online play on (`OVERBRIGHT_ONLINE_*`, as a
//! launcher start without a room does) and a server's address in `OB_SW_SERVER` (never a real one: the test network's):
//!
//! 1. UI_Main's Online, "Initializing network ...", the Servers screen (#766): Add server, the address typed, Connect;
//! 2. the key question (#768, first sight of the server's key), Choose profile (the one profile this game wrote into its
//!    own data folder: `OB_SW_PROFILE`), and the Online Main Menu (#769) with the server's name;
//! 3. the shared world (#771): the strip's Career (with `OB_SW_CAREER=1`, a profile past the intro) or Free Run; the
//!    entering dialog, free roam on the server's yes, the other players' cars (`OB_SW_PLAYERS` games in all) in the
//!    feed, driven for `OB_SW_HOLD` seconds with the throttle held;
//! 4. Quit to Main Menu (pause), its question: back on the Online Main Menu of the same server, the session ended;
//!    then Logoff: the main menu, the Online state dropped.
//!
//! With `OB_SW_ROLE=lose` the game stays in the world after the hold until the server is gone (the check stops it) and
//! reports the note it shows and that it keeps driving offline from the same place (#771).
//!
//! With `OB_SW_TRAFFIC=scenario|steady` the world's part is the shared traffic's check (#864, case `server-traffic`): the
//! game records the traffic cars it sends and receives (`dev::traffic_tap`, written to `OB_SW_TRACE`) and plays its part
//! of the scenario (`traffic_phase`); see there.
//!
//! With `OB_SW_CHALLENGE=1` (#781, case `server-challenge`, one server for lobby, world, challenges and boards, #991) the
//! game reads the server's Challenges and Rankings from the Online Main Menu (`boards_phase`: the trial list with its
//! daily run, one trial's board in the Rankings screen with its label, an empty board's dialog) and, in the shared
//! world, plays its part of a player challenge with its partner game (`challenge_phase`: the challenger's first one is
//! declined, its second accepted, both drive the race, the server's verdict reaches both).
//!
//! The report (`OB_SW_REPORT`, key=value lines) holds each step's outcome; `OB_SW_TIMEOUT` (seconds, default 120) bounds
//! the run and `OB_SW_FPS` (default 60) paces the frames like the window's loop.

use super::lan_lobby as ll;
use crate::online_race::Stage;
use crate::*;
use ob_world::ai::autopilot::Autopilot;
use ob_menus::frontend::screens::{HubState, HubWhere, ServerLobby};
use std::fmt::Write as _;
use std::time::{Duration, Instant};

struct Run {
    began: Instant,
    timeout: Duration,
    fps: u32,
    out: String,
}

impl Run {
    fn say(&mut self, line: String) {
        println!("server-world: {line}");
        let _ = writeln!(self.out, "{line}");
    }
}

fn var<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

/// One frame at the run's rate, then the wall time it stands for.
fn frame(game: &mut Game, run: &Run) -> Result<()> {
    let t = Instant::now();
    game.step_for(1.0 / run.fps as f32)?;
    // The drawn frame's share of the other players' cars (the flow draws nothing): their states and names.
    game.online_frame();
    let slot = Duration::from_secs_f32(1.0 / run.fps as f32);
    if let Some(left) = slot.checked_sub(t.elapsed()) {
        std::thread::sleep(left);
    }
    Ok(())
}

fn wait(game: &mut Game, run: &Run, what: &str, mut done: impl FnMut(&mut Game) -> bool) -> Result<()> {
    while !done(game) {
        anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out waiting for {what}");
        frame(game, run)?;
    }
    Ok(())
}

fn on_online_main(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain)))
}

fn on_main(g: &Game) -> bool {
    matches!(g.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main)))
}

fn dialog_text(g: &Game) -> String {
    match &g.mode {
        Mode::Menu(Menu::Dialog(d, _)) => d.text.clone(),
        _ => String::new(),
    }
}

fn others(g: &Game) -> Vec<String> {
    let mut v: Vec<String> = g.online.cars.values().map(|c| c.name.clone()).collect();
    v.sort();
    v
}

/// Runs a step of the lobby flow's helpers (`lan_lobby.rs`) with this run's clock; what it reports joins this run's report.
fn via<T>(run: &mut Run, f: impl FnOnce(&mut ll::Run) -> Result<T>) -> Result<T> {
    let mut lr = ll::Run { began: run.began, timeout: run.timeout, out: String::new() };
    let r = f(&mut lr);
    run.out.push_str(&lr.out);
    r
}

fn traffic_mode() -> Option<String> {
    std::env::var("OB_SW_TRAFFIC").ok().filter(|v| !v.is_empty() && v != "0")
}

/// This process's CPU time (user + system) in milliseconds, from `/proc/self/stat`.
fn cpu_ms() -> u64 {
    let stat = std::fs::read_to_string("/proc/self/stat").unwrap_or_default();
    // The fields after the command's closing bracket; utime and stime are the 12th and 13th of them.
    let rest = stat.rsplit_once(')').map_or("", |x| x.1);
    let f: Vec<u64> = rest.split_whitespace().skip(11).take(2).filter_map(|x| x.parse().ok()).collect();
    (f.iter().sum::<u64>()) * 1000 / 100
}

/// Bytes received and sent on the container's network interfaces (not the loopback), from `/proc/net/dev`.
fn net_bytes() -> (u64, u64) {
    let dev = std::fs::read_to_string("/proc/net/dev").unwrap_or_default();
    let (mut rx, mut tx) = (0, 0);
    for line in dev.lines().skip(2) {
        let Some((name, rest)) = line.split_once(':') else { continue };
        if name.trim() == "lo" {
            continue;
        }
        let f: Vec<u64> = rest.split_whitespace().filter_map(|x| x.parse().ok()).collect();
        if f.len() >= 9 {
            rx += f[0];
            tx += f[8];
        }
    }
    (rx, tx)
}

/// What the traffic scenario watches in the game each frame: the traffic's role (an event line when it changes) and
/// the cars as drawn on a 100 ms grid of the server's clock, 0.6 s behind the drawing time, so the same grid times of
/// every game can be set side by side.
#[derive(Default)]
struct Watch {
    role: Option<Option<(u32, u16, bool)>>,
    grid: Option<i64>,
    /// The server second of the last `cars` line.
    cars_at: u64,
    /// The server second of the last `pos` line, and the place it gave.
    pos_at: Option<(u64, glam::Vec2)>,
}

impl Watch {
    fn observe(&mut self, game: &Game) {
        use ob_world::traffic::shared::{DRAW_DELAY_S, sample_car};
        let Some(net) = game.online_play.net.as_ref() else { return };
        let st = net.server_time_us();
        let shared = game.sim.traffic.as_ref().and_then(|t| t.shared.as_ref());
        let role = shared.map(|s| (s.group, s.epoch, s.owner));
        if self.role != Some(role) {
            let text = match role {
                None => "role alone".to_string(),
                Some((g, e, o)) => format!("role group {g} epoch {e} {}", if o { "owner" } else { "member" }),
            };
            crate::dev::traffic_tap::event(st, &text);
            self.role = Some(role);
            self.cars_at = 0;
        }
        // What the game's own traffic holds: every second after a role change and then every 2 s, as an event line.
        if let Some(t) = game.sim.traffic.as_ref()
            && st / 1_000_000 >= self.cars_at + if self.cars_at == 0 { 0 } else { 2 }
        {
            self.cars_at = st / 1_000_000;
            let lane = t.cars.iter().filter(|c| c.lane.is_some()).count();
            let remote = t.cars.iter().filter(|c| c.remote).count();
            let own: Vec<u32> = t.cars.iter().filter(|c| !c.remote && c.lane.is_some() && c.shared_id != 0).map(|c| c.shared_id).collect();
            crate::dev::traffic_tap::event(st, &format!("cars {} lane {lane} remote {remote} own_ids {own:?}", t.cars.len()));
        }
        // Where this game's player is: every second, and at once when it was put elsewhere (the check measures the cars
        // sent from the group's players).
        if let Some(d) = game.sim.drive.as_ref() {
            let p = d.state.position.truncate();
            if self.pos_at.is_none_or(|(at, q)| st / 1_000_000 > at || q.distance(p) > 50.0) {
                self.pos_at = Some((st / 1_000_000, p));
                crate::dev::traffic_tap::event(st, &format!("pos {:.1} {:.1}", p.x, p.y));
            }
        }
        let (Some(s), Some(d)) = (shared, game.sim.drive.as_ref()) else { return };
        if s.owner {
            return;
        }
        let latest = ((s.clock_s - DRAW_DELAY_S - 0.6) / 0.1).floor() as i64;
        let from = self.grid.map_or(latest, |g| (g + 1).max(latest - 20));
        for g in from..=latest {
            for q in s.feed.values() {
                if let Some(c) = sample_car(q, g as f64 * 0.1)
                    && c.position.distance(d.state.position) < 140.0
                {
                    crate::dev::traffic_tap::drawn((g * 100_000) as u32, &c);
                }
            }
        }
        self.grid = Some(latest);
    }

    fn event(game: &Game, text: &str) {
        if let Some(n) = game.online_play.net.as_ref() {
            crate::dev::traffic_tap::event(n.server_time_us(), text);
        }
    }

    /// Frames for `secs` seconds of wall time.
    fn secs(&mut self, game: &mut Game, run: &Run, secs: f64) -> Result<()> {
        let until = Instant::now() + Duration::from_secs_f64(secs);
        while Instant::now() < until {
            anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out in the traffic scenario");
            frame(game, run)?;
            anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: left free roam on its own");
            anyhow::ensure!(game.online_play.net.is_some(), "server-world: the server connection was lost in the traffic scenario");
            self.observe(game);
        }
        Ok(())
    }

    fn until(&mut self, game: &mut Game, run: &Run, what: &str, mut done: impl FnMut(&Game) -> bool) -> Result<()> {
        while !done(game) {
            anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out waiting for {what}");
            frame(game, run)?;
            anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: left free roam on its own");
            anyhow::ensure!(game.online_play.net.is_some(), "server-world: the server connection was lost in the traffic scenario");
            self.observe(game);
        }
        Ok(())
    }
}

/// The shop trigger farthest from the car (at least 700 m: beyond the traffic group's 600 m margin), its place.
fn far_place(game: &Game) -> Option<glam::Vec3> {
    let here = game.sim.drive.as_ref()?.state.position;
    game.game_data
        .career
        .shops
        .iter()
        .filter_map(|s| game.sim.route_triggers.find(s.trigger))
        .map(|t| ((t.min + t.max) * 0.5).extend(t.position.z))
        .filter(|p| p.truncate().distance(here.truncate()) >= 700.0)
        .max_by(|a, b| a.truncate().distance(here.truncate()).total_cmp(&b.truncate().distance(here.truncate())))
}

/// The shared traffic's scenario (#864, T8; `OB_SW_TRAFFIC=scenario`), four games in the shared world, game 4 entering late:
/// - game 1 (the first in, so the owner) leaves once game 4 has been there `OB_TW_SETTLE` seconds: the owner leaves;
/// - the others settle `OB_TW_SETTLE` seconds, then game 3 is put `OB_TW_AWAY` seconds at the shop farthest from the
///   group (a split: it runs its own traffic) and back where it was (a merge); games 2 and 4 stay in the group until it is back.
///
/// `OB_SW_TRAFFIC=steady` only drives nothing for `OB_TW_STEADY` seconds (the bandwidth and CPU measure): after
/// `OB_TW_WARM` seconds the game counts its CPU time and the bytes of its network, and reports them (`win_*`).
fn traffic_phase(game: &mut Game, run: &mut Run, mode: &str, idx: usize, players: usize) -> Result<()> {
    let settle = var("OB_TW_SETTLE", 10.0f64);
    let away = var("OB_TW_AWAY", 10.0f64);
    let mut w = Watch::default();
    Watch::event(game, "enter");
    if mode == "steady" {
        w.secs(game, run, var("OB_TW_WARM", 8.0))?;
        let (cpu0, (rx0, tx0), t0) = (cpu_ms(), net_bytes(), Instant::now());
        Watch::event(game, "window begin");
        w.secs(game, run, var("OB_TW_STEADY", 40.0))?;
        let secs = t0.elapsed().as_secs_f64();
        let (cpu1, (rx1, tx1)) = (cpu_ms(), net_bytes());
        Watch::event(game, "window end");
        run.say(format!("win_secs={secs:.2}"));
        run.say(format!("win_cpu_ms={}", cpu1 - cpu0));
        run.say(format!("win_rx_bytes={}", rx1 - rx0));
        run.say(format!("win_tx_bytes={}", tx1 - tx0));
        run.say(format!("win_traffic_cars={}", game.sim.traffic.as_ref().map_or(0, |t| t.cars.iter().filter(|c| c.lane.is_some()).count())));
        return Ok(());
    }
    if idx == 1 {
        w.until(game, run, "the late game", |g| others(g).len() + 1 >= players)?;
        w.secs(game, run, settle)?;
        Watch::event(game, "owner leaves");
        return Ok(());
    }
    // The others: wait for everybody to be there, then for game 1 to go (the list of players falls by one), settle.
    w.until(game, run, "all the games", |g| others(g).len() + 1 >= players)?;
    w.until(game, run, "game 1 to leave", |g| others(g).len() + 2 == players)?;
    Watch::event(game, "game 1 gone");
    w.secs(game, run, settle)?;
    if idx == 3 {
        let home = game.sim.drive.as_ref().map(|d| d.state.position).context("the car")?;
        let far = far_place(game).context("no place 700 m from the group to split to")?;
        Watch::event(game, &format!("away {:.0} m", far.truncate().distance(home.truncate())));
        if let Some(d) = game.sim.drive.as_mut() {
            d.state.position = far;
            d.state.velocity = glam::Vec3::ZERO;
        }
        run.say("split_away_m=".to_string() + &format!("{:.0}", far.truncate().distance(home.truncate())));
        w.secs(game, run, away)?;
        Watch::event(game, "back");
        if let Some(d) = game.sim.drive.as_mut() {
            d.state.position = home;
            d.state.velocity = glam::Vec3::ZERO;
        }
        w.secs(game, run, settle + 4.0)?;
    } else {
        w.secs(game, run, away + settle + 4.0 + 6.0)?;
    }
    Watch::event(game, "leaves");
    Ok(())
}

fn hub(g: &Game) -> Option<&ServerLobby> {
    match &g.mode {
        Mode::Menu(Menu::ServerLobby(s)) => Some(s),
        _ => None,
    }
}

fn hub_names(g: &Game) -> Vec<String> {
    let mut v: Vec<String> = hub(g).map(|s| s.players.iter().map(|p| p.name.clone()).collect()).unwrap_or_default();
    v.sort();
    v
}

/// The Server Lobby's chat (#774): every game says a line (a control character and a `^` typed into it, which the box
/// never takes) through the keyboard path, again every 3 s until the lines of the three others are in its box (a line is
/// not kept by the server, so one sent before another game's chat is up would be lost).
fn hub_chat(game: &mut Game, run: &mut Run, idx: usize, players: usize) -> Result<()> {
    use ob_menus::frontend::screens::ChatKind;
    wait(game, run, "the lobby's chat to be on", |g| g.online_play.hub.as_ref().is_some_and(|h| h.chat_on()))?;
    let shown = |i: usize| format!("hub hello from {i} xy");
    game.key_down(KeyCode::Tab, None, false);
    anyhow::ensure!(game.lan_room_chat_focused(), "server-world: Tab did not focus the lobby's chat box");
    let mut next = Instant::now();
    // Once all three lines are in, the game goes on saying its own for 12 s more: another game's chat may have come up
    // after the first, and a line is not kept.
    let mut seen_all: Option<Instant> = None;
    wait(game, run, "the others' chat lines", |g| {
        if Instant::now() >= next {
            next = Instant::now() + Duration::from_secs(3);
            g.key_down(KeyCode::KeyA, Some(&format!("hub hello from {idx}^ x\u{7}y")), false);
            let _ = g.menu_key(Key::Accept);
        }
        if seen_all.is_none()
            && (1..=players).filter(|&i| i != idx).all(|i| g.online_play.chat.chat.lines.iter().any(|l| l.kind == ChatKind::Say && l.text == shown(i)))
        {
            seen_all = Some(Instant::now());
        }
        seen_all.is_some_and(|t| t.elapsed() > Duration::from_secs(12))
    })?;
    game.menu_key(Key::Back)?; // the box lets go of the focus
    anyhow::ensure!(!game.lan_room_chat_focused(), "server-world: Back did not leave the lobby's chat box");
    let lines = &game.online_play.chat.chat.lines;
    let clean = lines.iter().all(|l| l.text.chars().all(ob_net_proto::remote_glyph));
    let mine = lines.iter().any(|l| l.kind == ChatKind::Mine && l.text == shown(idx));
    run.say(format!("hub_chat_ok={}", u8::from(clean && mine)));
    Ok(())
}

/// The Server Lobby (#773): every game opens it from the Online Main Menu and sees the others listed; game 1 creates a
/// lobby ("Friday Sprint", Sprint) through Create Game's screens; game 2 joins it from the list; they chat in the room
/// (#757), game 2 picks a car and marks Ready, game 1 starts, both race (AI-driven), Event Results, Continue back to the
/// Server Lobby; games 3 and 4 watch the lobby appear in the list with its racers and the presence list turn to "in a
/// game" and "racing", and go once it is gone. Then all four go on to Free roam from the lobby's own button.
fn hub_phase(game: &mut Game, run: &mut Run, idx: usize, players: usize) -> Result<()> {
    game.act(Action::ServerLobby, MenuKind::OnlineMain)?;
    wait(game, run, "the Server Lobby", |g| hub(g).is_some_and(|s| s.state == HubState::In))?;
    run.say("hub_entered=1".into());
    wait(game, run, "every player in the presence list", |g| hub_names(g).len() >= players)?;
    run.say(format!("hub_players={}", hub_names(game).join(",")));
    hub_chat(game, run, idx, players)?;
    let name = "Friday Sprint";
    match idx {
        1 => {
            game.menu_key(Key::Accept)?; // Create lobby
            via(run, |r| ll::through_notice(game, r))?;
            via(run, |r| ll::create_game(game, r))?;
            wait(game, run, "the Game Room", |g| ll::in_room(g))?;
            wait(game, run, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()))?;
            wait(game, run, "the guest", |g| ll::players(g) == 2)?;
            run.say(format!("lobby_room={}", ll::room_rows(game)));
            via(run, |r| ll::chat_exchange(game, r, "host", "guest"))?;
            wait(game, run, "the guest ready", |g| {
                let v = g.lan_room_view();
                v.slots.iter().flatten().filter(|p| !p.me).all(|p| p.ready) && v.can_start
            })?;
            run.say(format!("lobby_room_ready={}", ll::room_rows(game)));
            ll::up_to_button(game)?;
            game.menu_key(Key::Accept)?; // Start Race
            let fps = run.fps;
            via(run, |r| ll::drive_race(game, r, 1, fps))?;
            let t = Instant::now();
            wait(game, run, "the guest's results", |_| t.elapsed() > Duration::from_secs(3))?;
        }
        2 => {
            wait(game, run, "the lobby in the list", |g| hub(g).is_some_and(|s| s.games.iter().any(|x| x.name == name)))?;
            if let Some(g) = hub(game).and_then(|s| s.games.iter().find(|x| x.name == name)) {
                run.say(format!("hub_row={}|{}/{}|{}", g.name, g.racers, g.max_players, g.locked));
            }
            game.menu_key(Key::Right)?; // Join
            game.menu_key(Key::Accept)?;
            via(run, |r| ll::through_notice(game, r))?;
            wait(game, run, "the room", |g| ll::in_room(g) && ll::players(g) >= 2)?;
            run.say(format!("lobby_joined={}", ll::players(game)));
            via(run, |r| ll::chat_exchange(game, r, "guest", "host"))?;
            via(run, |r| ll::room_car_and_ready(game, r))?;
            let fps = run.fps;
            via(run, |r| ll::drive_race(game, r, 1, fps))?;
        }
        _ => {
            wait(game, run, "the lobby in the list", |g| hub(g).is_some_and(|s| s.games.iter().any(|x| x.name == name)))?;
            let mut busy = false;
            let mut racing = false;
            let mut max_racers = 0;
            wait(game, run, "the lobby to be gone", |g| {
                if let Some(s) = hub(g) {
                    busy |= s.players.iter().any(|p| matches!(p.at, HubWhere::InGame(_)));
                    racing |= s.players.iter().any(|p| matches!(p.at, HubWhere::Racing(_)));
                    max_racers = max_racers.max(s.games.iter().map(|x| x.racers).max().unwrap_or(0));
                    s.state == HubState::In && busy && s.games.is_empty()
                } else {
                    false
                }
            })?;
            run.say(format!("hub_saw_in_game={}", u8::from(busy)));
            run.say(format!("hub_saw_racing={}", u8::from(racing)));
            run.say(format!("hub_lobby_racers={max_racers}"));
        }
    }
    // Back in the Server Lobby (the race's Continue, or the lobby's list): every player listed again, in the hub.
    if idx <= 2 {
        game.menu_key(Key::Accept)?; // Event Results' Continue
    }
    wait(game, run, "the Server Lobby again", |g| hub(g).is_some_and(|s| s.state == HubState::In))?;
    // The lobby is over: nobody is listed in a game or racing (a game that is quicker is already on its way to the world).
    wait(game, run, "the lobby's players out of the game", |g| {
        hub(g).is_some_and(|s| s.games.is_empty() && !s.players.iter().any(|p| matches!(p.at, HubWhere::InGame(_) | HubWhere::Racing(_))))
    })?;
    run.say("hub_all_back=1".into());
    Ok(())
}

fn in_strip(g: &Game, kind: MenuKind) -> bool {
    matches!(&g.mode, Mode::Menu(Menu::Icons(_, k)) if *k == kind)
}

fn strip_actions(g: &Game) -> Vec<Action> {
    match &g.mode {
        Mode::Menu(Menu::Icons(m, _)) => m.options.iter().map(|o| o.action).collect(),
        _ => Vec::new(),
    }
}

/// Frames until `done`, taking the privacy notice's two dialogs (first use of verified play, #735) as a player does,
/// for at most `secs`; what it ends on is the caller's to check (the dialog's text is in the error then).
fn wait_trials(game: &mut Game, run: &mut Run, what: &str, secs: u64, mut done: impl FnMut(&Game) -> bool) -> Result<()> {
    use crate::trials::notice::{KEPT, SENT};
    let limit = Instant::now() + Duration::from_secs(secs);
    wait(game, run, what, |g| {
        // The window's loop polls the verified-play client on every tick (`advance_tick`); the harness's step does not.
        g.trials_after_tick();
        let t = dialog_text(g);
        if t == SENT || t == KEPT {
            let _ = g.menu_key(Key::Accept);
            return false;
        }
        done(g) || Instant::now() > limit
    })
}

/// The Online Main Menu's Challenges and Rankings against this very server (#780, #991): the same address the lobby and
/// the world are on. Reads the trial list (the daily run among them), a seeded trial's board in the Rankings screen (what
/// the check put in the server's store before it started) and an empty board.
fn boards_phase(game: &mut Game, run: &mut Run) -> Result<()> {
    use crate::trials::Entry;
    let trial = std::env::var("OB_SW_BOARD_TRIAL").unwrap_or_else(|_| "tt-4701-f.c3".into());
    let acts = strip_actions(game);
    run.say(format!("strip_challenges={}", u8::from(acts.contains(&Action::OnlineChallenges))));
    run.say(format!("strip_rankings={}", u8::from(acts.contains(&Action::OnlineRankings))));
    // Challenges: the server's trials as the Time Trials strip.
    game.act(Action::OnlineChallenges, MenuKind::OnlineMain)?;
    wait_trials(game, run, "the Challenges list", 60, |g| in_strip(g, MenuKind::Trials))?;
    anyhow::ensure!(in_strip(game, MenuKind::Trials), "server-world: no Challenges list: dialog '{}'", dialog_text(game));
    let t = game.trials.as_ref().context("the trials' client")?;
    anyhow::ensure!(t.entry == Entry::Challenges, "server-world: not the Challenges entry");
    let l = t.listing.as_ref().context("the listing")?;
    run.say(format!("challenges_trials={}", l.trials.len()));
    run.say(format!("challenges_daily={}", u8::from(l.trials.iter().any(|t| t.daily))));
    run.say(format!("challenges_has_trial={}", u8::from(l.trials.iter().any(|t| t.id == trial))));
    game.menu_key(Key::Back)?;
    anyhow::ensure!(on_online_main(game), "server-world: Back from Challenges did not return to the Online Main Menu");
    // Rankings: the same trials, each opening its board.
    game.act(Action::OnlineRankings, MenuKind::OnlineMain)?;
    wait_trials(game, run, "the Rankings strip", 60, |g| in_strip(g, MenuKind::RankTrials))?;
    anyhow::ensure!(in_strip(game, MenuKind::RankTrials), "server-world: no Rankings strip: dialog '{}'", dialog_text(game));
    let at = game.trials.as_ref().and_then(|t| t.listing.as_ref()).and_then(|l| l.trials.iter().position(|t| t.id == trial));
    let at = at.with_context(|| format!("the trial {trial} is not on the server's list"))?;
    game.act(Action::RankTrial(at), MenuKind::RankTrials)?;
    wait_trials(game, run, "the board", 60, |g| matches!(g.mode, Mode::Menu(Menu::TrialBoard(_))))?;
    let Mode::Menu(Menu::TrialBoard(b)) = &game.mode else { anyhow::bail!("server-world: no board: dialog '{}'", dialog_text(game)) };
    run.say(format!("board_label={}", b.label));
    let board = game.trials.as_ref().and_then(|t| t.board.as_ref()).context("the board")?;
    let rows: Vec<String> = board.rows.iter().map(|r| format!("{}|{}|{}|{:?}", r.place, r.name, r.ms, r.mark)).collect();
    run.say(format!("board_rows={}", rows.join(";")));
    run.say(format!("board_mine={}", u8::from(board.rows.iter().any(|r| r.key == board.me))));
    game.menu_key(Key::Back)?;
    anyhow::ensure!(in_strip(game, MenuKind::RankTrials), "server-world: Back from the board did not return to the Rankings strip");
    // Another trial's board: nobody is on it.
    let other = game.trials.as_ref().and_then(|t| t.listing.as_ref()).and_then(|l| l.trials.iter().position(|t| t.id != trial && !t.daily));
    if let Some(other) = other {
        game.act(Action::RankTrial(other), MenuKind::RankTrials)?;
        wait_trials(game, run, "the empty board's dialog", 60, |g| dialog_text(g).contains("Nobody"))?;
        run.say(format!("empty_board={}", u8::from(dialog_text(game).contains("Nobody"))));
        game.menu_key(Key::Accept)?;
        wait(game, run, "the Rankings strip again", |g| in_strip(g, MenuKind::RankTrials))?;
    }
    game.menu_key(Key::Back)?;
    anyhow::ensure!(on_online_main(game), "server-world: Back from Rankings did not return to the Online Main Menu");
    run.say("boards_back_on_online_main=1".into());
    Ok(())
}

/// One frame of a challenge's wait, noting every notice the game shows (they last a few seconds) in `notes`.
fn challenge_frame(game: &mut Game, run: &Run, notes: &mut Vec<String>) -> Result<()> {
    frame(game, run)?;
    if let Some(t) = game.online_play.notice()
        && notes.last().map(String::as_str) != Some(t)
    {
        notes.push(t.to_string());
        // Said as it comes (the report is written at the end only): a stuck challenge can be read from the log.
        println!("server-world: note: {t}");
    }
    Ok(())
}

/// A player challenge (#778, #779) from the pause menu: the game pairs with `partner` (1 with 2, 3 with 4). The
/// challenger's pause menu offers Challenge, its strip lists the partner, a Sprint is picked and sent; the partner's
/// popup is declined first (the challenger is told) and answered with Accept the second time; the accepted race loads for
/// the two of them, both drive it with the AI racer, and the server's verdict ends it back in free roam.
fn challenge_phase(game: &mut Game, run: &mut Run, idx: usize) -> Result<()> {
    let partner = match idx {
        1 => 2,
        2 => 1,
        3 => 4,
        _ => 3,
    };
    let challenger = idx == 1 || idx == 3;
    let want = format!("driver{partner}");
    let mut notes: Vec<String> = Vec::new();
    let mut stuck = 0.0f32;
    let mut raced = false;
    let mut answers = 0;
    let mut sent = 0;
    let mut tries = 0;
    let mut was_open = false;
    let mut last_try: Option<Instant> = None;
    let began = Instant::now();
    run.say(format!("challenge_partner={partner}"));
    if challenger {
        wait(game, run, "the pause menu's Challenge", |g| g.challenge_offered())?;
        run.say("challenge_offered=1".into());
    }
    let dt = 1.0 / run.fps as f32;
    // One state machine driven a frame at a time: nothing here waits on the partner except through the server.
    loop {
        anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out in the challenge (sent {sent}, answered {answers}, notes {notes:?})");
        challenge_frame(game, run, &mut notes)?;
        let race = matches!(game.mode, Mode::Race(_));
        raced |= race;
        // The server passed a challenge on (its Sent): counted. A challenge refused ("busy": the other game's activity had
        // not reached the server yet) is tried again 3 s later; the second one goes once the first's decline came back.
        let open = game.online_play.challenges.sent.is_some();
        if open && !was_open {
            sent += 1;
            run.say(format!("challenge_sent_{sent}=1"));
        }
        was_open = open;
        if challenger
            && !race
            && matches!(game.mode, Mode::Explore)
            && sent < 2
            && !notes.iter().any(|n| n.starts_with("Challenge accepted"))
            && game.challenge_offered()
            && last_try.is_none_or(|t: Instant| t.elapsed() > Duration::from_secs(3))
            && (sent == 0 || notes.iter().any(|n| n.contains("declined")))
        {
            last_try = Some(Instant::now());
            tries += 1;
            game.mode = game.icon_menu(MenuKind::ExplorePause);
            game.act(Action::Challenge, MenuKind::ExplorePause)?;
            let ids = game.challenge_candidates();
            let names: Vec<String> = ids.iter().map(|&id| game.online_play.net.as_ref().map_or_else(String::new, |n| n.name_of(id))).collect();
            let i = names.iter().position(|n| n.to_lowercase() == want).with_context(|| format!("{want} is not offered to challenge: {names:?}"))?;
            game.act(Action::ChallengePlayer(i), MenuKind::ChallengePlayers)?;
            anyhow::ensure!(game.online_play.challenges.picking_for.is_some(), "server-world: the pick did not take the player");
            let ty = ob_menus::frontend::quick_race::race_type(screens::QrMode::Sprint);
            game.settings.qr[ty].track = game.quick_track_select(screens::QrMode::Sprint, 0.0).context("a Sprint track")?.tracks[0].number;
            game.online_pick_done(screens::QrMode::Sprint);
        }
        if !challenger && matches!(game.mode, Mode::Menu(Menu::PlayerChallenge(..))) {
            let (name, rows) = match &game.mode {
                Mode::Menu(Menu::PlayerChallenge(p, _)) => (p.name.clone(), format!("{:?}", p.rows)),
                _ => unreachable!(),
            };
            answers += 1;
            run.say(format!("popup_{answers}_from={name}"));
            run.say(format!("popup_{answers}_rows={rows}"));
            if answers == 1 {
                game.menu_key(Key::Back)?; // Back declines
            } else {
                game.menu_key(Key::Accept)?;
            }
        }
        if let (Mode::Race(r), Some(d)) = (&mut game.mode, game.sim.drive.as_mut())
            && game.online_play.stage == Stage::Running
            && r.timing.clock >= 0.0
        {
            if r.autopilot.is_none()
                && let Some(routes) = r.racers.ai_routes.as_ref()
            {
                r.autopilot = Some(Autopilot::new(d, routes, d.car.car_type.handling.race.drift()));
            }
            stuck = if d.state.speed().abs() < 2.0 { stuck + dt } else { 0.0 };
            if stuck > 8.0 {
                ob_world::race::frame::reset_to_road(d, r);
                stuck = 0.0;
            }
        }
        // Over: the race ran, the game is back in free roam and the server's verdict note came.
        if raced && matches!(game.mode, Mode::Explore) && game.online_play.challenges.racing.is_none() && notes.iter().any(|n| n.contains("the challenge") || n.starts_with("Challenge not counted")) {
            break;
        }
    }
    run.say(format!("challenge_tries={tries}"));
    // What the server passed on, from the notes (a Sent and its Accepted can arrive in one frame of a fast game).
    run.say(format!("challenge_sent_notes={}", notes.iter().filter(|n| n.starts_with("Challenge sent to")).count()));
    run.say(format!("challenge_notes={}", notes.join(" / ")));
    run.say(format!("challenge_seconds={:.0}", began.elapsed().as_secs_f64()));
    run.say(format!("challenge_back_in_free_roam={}", u8::from(matches!(game.mode, Mode::Explore))));
    Ok(())
}

pub(crate) fn flow_server_world(game: &mut Game) -> Result<()> {
    let mut run = Run {
        began: Instant::now(),
        timeout: Duration::from_secs(var("OB_SW_TIMEOUT", 120u64)),
        fps: var("OB_SW_FPS", 60u32).clamp(10, 1000),
        out: String::new(),
    };
    let result = if std::env::var("OB_SW_OFF").is_ok_and(|v| v == "1") { off(game, &mut run) } else { steps(game, &mut run) };
    if let Err(e) = &result {
        run.say(format!("error={e:#}"));
    }
    run.say(format!("done={}", u8::from(result.is_ok())));
    if let Some(p) = std::env::var_os("OB_SW_TRACE") {
        crate::dev::traffic_tap::finish(std::path::Path::new(&p))?;
    }
    if let Some(p) = std::env::var_os("OB_SW_REPORT") {
        std::fs::write(p, &run.out)?;
    }
    game.online_session_leave();
    result
}

/// Online play off (the default; `OB_SW_OFF=1`, the online-off check's trace): the Online tab is the original's
/// ("Initializing network ...", the EA login), no list of servers opens, and the shared world has no way in; the run
/// opens no socket and writes nothing (the trace and the player's folders are held to that by the check).
fn off(game: &mut Game, run: &mut Run) -> Result<()> {
    anyhow::ensure!(!game.online_on(), "server-world: OB_SW_OFF=1 with online play on");
    game.act(Action::Online, MenuKind::Main)?;
    anyhow::ensure!(matches!(game.mode, Mode::Menu(Menu::IspConnect(_))), "server-world: Online did not start with 'Initializing network'");
    wait(game, run, "the EA login", |g| matches!(g.mode, Mode::Menu(Menu::EaLogin(..))))?;
    run.say("ea_login=1".into());
    run.say(format!("servers_screen={}", u8::from(matches!(game.mode, Mode::Menu(Menu::Servers(_))))));
    for k in [Key::Accept, Key::Down, Key::Accept, Key::Back] {
        let _ = game.menu_key(k);
        frame(game, run)?;
    }
    run.say(format!("servers_screen_after_keys={}", u8::from(matches!(game.mode, Mode::Menu(Menu::Servers(_) | Menu::OnlineServer(_))))));
    // No Online Main Menu state, so the world's entry has nothing to go to.
    game.act(Action::EnterWorld(false), MenuKind::OnlineMain)?;
    run.say(format!("world_entry_dialog={}", u8::from(matches!(game.mode, Mode::Menu(Menu::Dialog(..))))));
    run.say(format!("net={}", u8::from(game.online_play.net.is_some() || game.online_play.world.is_some())));
    Ok(())
}

fn steps(game: &mut Game, run: &mut Run) -> Result<()> {
    let server = std::env::var("OB_SW_SERVER").context("OB_SW_SERVER (the test server's address)")?;
    let players: usize = var("OB_SW_PLAYERS", 4usize);
    let hold = Duration::from_secs(var("OB_SW_HOLD", 8u64));
    let tw = traffic_mode();
    if tw.is_some() {
        crate::dev::traffic_tap::start();
    }
    let lose = std::env::var("OB_SW_ROLE").is_ok_and(|v| v == "lose");
    let profile = std::env::var("OB_SW_PROFILE").unwrap_or_else(|_| "DRIVER".into());
    game.online_play.settings = ob_net::session::Settings::from_vars(|k| std::env::var(k).ok());
    anyhow::ensure!(game.online_on(), "server-world: online play is off (OVERBRIGHT_ONLINE_ON=1 and the name)");
    // The game's own profile, in this game's own data folder: the one Choose profile will offer.
    let save = ob_menus::frontend::career::fresh_save(&profile);
    profiles::write(&profile, &save)?;
    run.say(format!("name={}", game.online_play.settings.as_ref().map(|s| s.name.clone()).unwrap_or_default()));

    // 1. The Online tab: "Initializing network ...", then the Servers screen.
    game.act(Action::Online, MenuKind::Main)?;
    anyhow::ensure!(matches!(game.mode, Mode::Menu(Menu::IspConnect(_))), "server-world: Online did not start with 'Initializing network'");
    wait(game, run, "the Servers screen", |g| matches!(g.mode, Mode::Menu(Menu::Servers(_))))?;
    run.say("servers_screen=1".into());
    // Add server: Accept on the first button, the address typed through the keyboard path, Accept.
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(matches!(&game.mode, Mode::Menu(Menu::LanOnline(o)) if o.page == crate::menus::lan_online::LanPage::Address), "server-world: Add server did not open the address box");
    game.lan_online_type(false, Some(&server));
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(matches!(game.mode, Mode::Menu(Menu::Servers(_))), "server-world: the address was refused");
    let rows = game.servers_read();
    run.say(format!("listed={}", rows.iter().map(|r| r.addr.clone()).collect::<Vec<_>>().join(",")));
    // Refresh asks the listed server once: its row shows the answer (name, players, the version mark).
    for _ in 0..2 {
        game.menu_key(Key::Left)?;
    }
    game.menu_key(Key::Right)?;
    game.menu_key(Key::Right)?; // Refresh
    game.menu_key(Key::Accept)?;
    wait(game, run, "Refresh's answer", |g| g.online_play.servers_refresh.is_none())?;
    if let Mode::Menu(Menu::Servers(s)) = &game.mode {
        let r = &s.rows[0];
        run.say(format!("row={}|{}|{:?}", r.name.clone().unwrap_or_default(), r.players.map(|p| p.0).unwrap_or(0), r.mark));
    }
    game.menu_key(Key::Right)?; // Connect
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(matches!(game.mode, Mode::Menu(Menu::OnlineServer(_))), "server-world: Connect did not open the key question");

    // 2. The key question's answer, Choose profile, the Online Main Menu.
    let mut chose = false;
    let mut said = None;
    wait(game, run, "the Online Main Menu", |g| {
        if let Mode::Menu(Menu::OnlineServer(s)) = &g.mode {
            use crate::menus::online_server::ServerPage;
            match &s.page {
                ServerPage::Choose(_) if !chose => {
                    chose = true;
                    let _ = g.menu_key(Key::Accept);
                }
                ServerPage::LoadAsk(..) => {
                    let _ = g.menu_key(Key::Left);
                    let _ = g.menu_key(Key::Accept);
                }
                ServerPage::Said(t) => said = Some(t.clone()),
                _ => {}
            }
        }
        said.is_some() || on_online_main(g)
    })?;
    if let Some(t) = said {
        anyhow::bail!("server-world: the connect said: {t}");
    }
    run.say(format!("profile_chosen={}", u8::from(chose)));
    run.say(format!("status={}", game.online_main_status().unwrap_or_default()));
    run.say(format!("profile_loaded={}", profiles::current_name().unwrap_or_default()));

    let challenge = std::env::var("OB_SW_CHALLENGE").is_ok_and(|v| v == "1");
    if challenge {
        boards_phase(game, run)?;
    }

    // 3. The shared world.
    if std::env::var("OB_SW_CAREER").is_ok_and(|v| v == "1") {
        let mut p = Profile::new(&profile);
        p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        game.profile = Some(p);
        game.mode = game.icon_menu(MenuKind::OnlineMain);
    }
    let career = game.shared_world_career();
    run.say(format!("career={}", u8::from(career)));
    if std::env::var("OB_SW_HUB").is_ok_and(|v| v == "1") {
        let idx: usize = var("OB_SW_INDEX", 1usize);
        hub_phase(game, run, idx, players)?;
        // The lobby's Free roam button (third): the hub's connection ends, the world's opens.
        for _ in 0..4 {
            game.menu_key(Key::Left)?;
        }
        game.menu_key(Key::Right)?;
        game.menu_key(Key::Right)?;
        game.menu_key(Key::Accept)?;
        run.say("free_roam_from_hub=1".into());
    } else {
        // The traffic scenario's games enter one after the other (`OB_TW_WAIT` seconds at the Online Main Menu: game 1
        // first, so the owner, and game 4 late): the server numbers players by entry.
        if tw.is_some() {
            let until = Instant::now() + Duration::from_secs_f64(var("OB_TW_WAIT", 0.0f64));
            wait(game, run, "the late game's turn", |_| Instant::now() >= until)?;
        }
        game.act(Action::EnterWorld(career), MenuKind::OnlineMain)?;
    }
    run.say(format!("entering_dialog={}", u8::from(matches!(game.mode, Mode::Menu(Menu::Dialog(..))))));
    wait(game, run, "free roam", |g| matches!(g.mode, Mode::Explore) || !dialog_text(g).is_empty() && g.online_play.world.is_none())?;
    anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: refused at the entry: {}", dialog_text(game));
    run.say("entered=1".into());
    if tw.is_none() && !challenge {
        game.hold_next(KeyCode::ArrowUp, true);
    }
    wait(game, run, "the other players", |g| others(g).len() + 1 >= players)?;
    let at = game.sim.drive.as_ref().map(|d| d.state.position).context("the car")?;
    run.say(format!("others={}", others(game).join(",")));
    run.say(format!("world_players={}", game.online_play.net.as_ref().map_or(0, |n| n.player_count())));
    run.say(format!("instance={}", game.online_play.net.as_ref().and_then(|n| n.world).map_or(0, |w| w.instance)));
    if let Some(mode) = tw.as_deref() {
        let idx: usize = var("OB_SW_INDEX", 1usize);
        run.say(format!("traffic_mode={mode}"));
        traffic_phase(game, run, mode, idx, players)?;
    } else if challenge {
        challenge_phase(game, run, var("OB_SW_INDEX", 1usize))?;
        // The partner may still be reading its verdict: both stay in the world a little.
        let until = Instant::now() + hold;
        while Instant::now() < until {
            anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out after the challenge");
            frame(game, run)?;
            anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: left free roam on its own");
        }
    } else {
        let until = Instant::now() + hold;
        while Instant::now() < until {
            anyhow::ensure!(run.began.elapsed() < run.timeout, "server-world: timed out in the world");
            frame(game, run)?;
            anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: left free roam on its own");
        }
    }
    let after = game.sim.drive.as_ref().map(|d| d.state.position).context("the car")?;
    run.say(format!("drove_m={:.1}", at.distance(after)));
    run.say(format!("others_after={}", others(game).join(",")));

    if lose {
        // The server is stopped by the check: the player keeps driving offline from the same place, with a note.
        wait(game, run, "the server to be lost", |g| g.online_play.net.is_none() && g.online_play.world.is_none())?;
        anyhow::ensure!(matches!(game.mode, Mode::Explore), "server-world: not driving after the loss");
        run.say(format!("lost_throttle_still_held={}", u8::from(game.platform.keys.contains(&KeyCode::ArrowUp))));
        game.hold_next(KeyCode::ArrowUp, true);
        let before = game.sim.drive.as_ref().map(|d| d.state.position).context("the car")?;
        for _ in 0..run.fps * 2 {
            frame(game, run)?;
        }
        run.say(format!("lost_note={}", game.online_play.notice_text().unwrap_or_default()));
        run.say(format!("lost_others={}", others(game).len()));
        run.say(format!("lost_still_driving={}", u8::from(matches!(game.mode, Mode::Explore) && game.sim.drive.is_some())));
        run.say(format!("lost_moved_m={:.1}", before.distance(game.sim.drive.as_ref().map(|d| d.state.position).unwrap_or(before))));
        // Quit to Main Menu now goes to the main menu: the server is gone.
        game.mode = game.icon_menu(MenuKind::ExplorePause);
        game.act(Action::QuitToMainMenu, MenuKind::ExplorePause)?;
        game.menu_key(Key::Left)?;
        game.menu_key(Key::Accept)?;
        wait(game, run, "the main menu", |g| on_main(g))?;
        run.say("left_to_main=1".into());
        return Ok(());
    }

    // 4. Quit to Main Menu, its question (Cancel focused: Left, Accept), then Logoff.
    game.mode = game.icon_menu(MenuKind::ExplorePause);
    game.act(Action::QuitToMainMenu, MenuKind::ExplorePause)?;
    game.menu_key(Key::Left)?;
    game.menu_key(Key::Accept)?;
    wait(game, run, "the Online Main Menu again", |g| on_online_main(g))?;
    run.say(format!("back_on_online_main={}", u8::from(game.fe.online_main.as_ref().is_some_and(|s| s.link.as_ref().is_some_and(|l| l.addr.to_string() == server)))));
    run.say(format!("session_ended={}", u8::from(game.online_play.net.is_none() && game.online_play.world.is_none() && !game.online.active())));
    game.menu_key(Key::Back)?; // the Logoff question, No focused
    run.say(format!("logoff_question={}", u8::from(matches!(game.mode, Mode::Menu(Menu::Dialog(..))))));
    game.menu_key(Key::Left)?;
    game.menu_key(Key::Accept)?;
    wait(game, run, "the main menu", |g| on_main(g))?;
    run.say("logoff=1".into());
    Ok(())
}
