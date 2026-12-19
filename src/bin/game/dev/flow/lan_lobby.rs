//! `--flow lan-lobby` (#747): one game of the LAN lobby check (`scripts/checks/online_two_hosts.sh`, case `lan-lobby`),
//! headless, keyed as a player keys it. The game reads online play from the environment as a launcher start without a
//! room does (`OVERBRIGHT_ONLINE_ON=1`, name, identity, session and connection files), opens the LAN tab and:
//!
//! - `OB_LOBBY_ROLE=host`: presses Create Game and goes through its screens (#748) as `OB_LOBBY_CREATE` says
//!   (`name|mode|players|access`: the name typed over the online name, empty keeps it; circuit, sprint, url or streetx;
//!   2 to 8; open or code; default `|circuit|4|open`), writes the room code to `OB_LOBBY_CODE_FILE` once the room's lobby game
//!   is set up, waits for a second player in the room (and for it to leave and come back), Refreshes its own list and
//!   reports it;
//! - `OB_LOBBY_ROLE=guest`: Refreshes until the game named `OB_LOBBY_EXPECT` is listed, joins it from the list (Down,
//!   Accept, the code typed, Join), leaves, then joins again through Join code alone, and reports.
//!
//! Both games meet in the Game Room (#749): the guest picks the car `OB_LOBBY_GUEST_CAR` (default 350Z) through the
//! room's car select and marks itself ready; the host waits until the guest's row shows that car and the Ready mark,
//! and each reports the room's rows as it sees them (`host_room`, `guest_room`: name|car|ready|host per row). The guest
//! then cancels Ready and leaves through Back and the leave question.
//!
//! Then they chat (#757): each focuses the room's chat box with Tab, types a line as a keyboard does (with a control
//! character and a `^` in it, which the box never takes), sends it with Enter, and waits for the other's line to show in
//! its own box; `host_chat` / `guest_chat` list the box's lines (kind|who|text), `chat_ok` is 1 when the other's cleaned
//! line arrived and nothing unclean did, `chat_log` reports the host's log file (the host runs with `Keep chat log` on,
//! the guest with it off: the guest's folder must hold no log).
//!
//! Part 2 (#750), after the guest is back by Join code: the guest marks itself ready, the host presses Start Race (the
//! room's button), both see the countdown (`countdown`, `guest_countdown`); the guest's Cancel Ready stops it on both
//! (`stopped`, `guest_stopped`); then the host's Kick Player on the guest's row (`kicked`: the host alone, the guest's
//! name on the barred list), and the guest sees the original's words over the lobby (`kicked_dialog`), goes on with
//! OK and is refused when it tries Join code again (`rejoin_refused`).
//!
//! The report (`OB_LOBBY_REPORT`, key=value lines) holds the rows each list showed (name|type|racers|course), how each
//! join went and the player count the room reached. `OB_LOBBY_TIMEOUT` (seconds, default 60) bounds the run.

use crate::menus::lan_online::LanPage;
use crate::*;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

struct Run {
    began: Instant,
    timeout: Duration,
    out: String,
}

impl Run {
    fn say(&mut self, line: String) {
        println!("lan-lobby: {line}");
        let _ = writeln!(self.out, "{line}");
    }
}

/// Steps the game in real time (the network threads run) until `done`; an error at the time-out.
fn wait(game: &mut Game, run: &Run, what: &str, mut done: impl FnMut(&mut Game) -> bool) -> Result<()> {
    while !done(game) {
        anyhow::ensure!(run.began.elapsed() < run.timeout, "lan-lobby: timed out waiting for {what}");
        game.step_for(1.0 / 60.0)?;
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

fn lobby(game: &Game) -> Option<&screens::LanLobby> {
    match &game.mode {
        Mode::Menu(Menu::LanLobby(l)) => Some(l),
        Mode::Menu(Menu::LanOnline(o)) => o.lobby.as_deref(),
        _ => None,
    }
}

fn page(game: &Game) -> Option<LanPage> {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => Some(o.page),
        _ => None,
    }
}

fn notice(game: &Game) -> String {
    match &game.mode {
        Mode::Menu(Menu::LanOnline(o)) => o.notice.clone().unwrap_or_default(),
        _ => String::new(),
    }
}

/// The list's rows as the report writes them.
fn rows(game: &Game) -> Vec<String> {
    let label = |h: u32| game.game_data.assets.strings.get(h).unwrap_or("").to_string();
    lobby(game)
        .map(|l| {
            l.rows
                .iter()
                .map(|r| {
                    format!(
                        "{}|{}|{}/{}|{}|{}",
                        r.name,
                        label(r.mode.label()),
                        r.racers,
                        r.max_players,
                        r.course,
                        r.locked
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}

fn searched(game: &mut Game, run: &Run) -> Result<()> {
    wait(game, run, "the search", |g| g.online_play.lan_search.is_none() && lobby(g).is_some_and(|l| !l.searching))
}

/// Focus the nth button from wherever the focus is (Up leaves the list; Left to the first), and press it.
fn press_button(game: &mut Game, n: usize) -> Result<()> {
    for _ in 0..2 {
        game.menu_key(Key::Up)?;
    }
    for _ in 0..4 {
        game.menu_key(Key::Left)?;
    }
    for _ in 0..n {
        game.menu_key(Key::Right)?;
    }
    game.menu_key(Key::Accept)
}

/// The first-use notice (#746), when it holds the action back: Continue.
fn through_notice(game: &mut Game, run: &mut Run) -> Result<()> {
    if page(game) == Some(LanPage::Notice) {
        run.say("notice=1".into());
        game.menu_key(Key::Accept)?;
    }
    Ok(())
}

fn in_room(game: &Game) -> bool {
    matches!(game.mode, Mode::Menu(Menu::LanRoom(_)))
}

/// The room's rows as the report writes them: name|car|ready|host, by slot.
fn room_rows(game: &Game) -> String {
    let v = game.lan_room_view();
    v.slots
        .iter()
        .flatten()
        .map(|s| format!("{}|{}|{}|{}", s.name, s.car, u8::from(s.ready), u8::from(s.host)))
        .collect::<Vec<_>>()
        .join(";")
}

/// The car's name as the room shows it.
fn car_label(game: &Game, car: &str) -> String {
    game.game_data.assets.strings.label(&format!("CAR_NAME_{car}"))
}

/// What each game says in the room: typed with a control character and a `^`, shown without them.
fn chat_typed(role: &str) -> String {
    format!("hello from the {role}^ ready\u{7} when you are")
}

fn chat_shown(role: &str) -> String {
    format!("hello from the {role} ready when you are")
}

/// The chat exchange (#757): this game says its line through the keyboard path and waits for the other's.
fn chat_exchange(game: &mut Game, run: &mut Run, me: &str, other: &str) -> Result<()> {
    use ob_menus::frontend::screens::ChatKind;
    anyhow::ensure!(in_room(game), "lan-lobby: not in the room for chat");
    wait(game, run, "chat to be on", |g| g.lan_room_chat_on())?;
    anyhow::ensure!(g_mode_idle(game), "lan-lobby: the chat box starts with the focus");
    game.key_down(KeyCode::Tab, None, false);
    anyhow::ensure!(game.lan_room_chat_focused(), "lan-lobby: Tab did not focus the chat box");
    game.key_down(KeyCode::KeyA, Some(&chat_typed(me)), false);
    game.menu_key(Key::Accept)?; // Enter: send
    let want = chat_shown(other);
    wait(game, run, "the other's chat line", |g| g.online_play.chat.chat.lines.iter().any(|l| l.kind == ChatKind::Say && l.text == want))?;
    wait(game, run, "the own chat line back", |g| g.online_play.chat.chat.lines.iter().any(|l| l.kind == ChatKind::Mine))?;
    game.menu_key(Key::Back)?; // the box lets go of the focus
    anyhow::ensure!(!game.lan_room_chat_focused(), "lan-lobby: Back did not leave the chat box");
    let lines: Vec<String> = game
        .online_play
        .chat
        .chat
        .lines
        .iter()
        .map(|l| format!("{:?}|{}|{}", l.kind, l.who, l.text))
        .collect();
    run.say(format!("{me}_chat={}", lines.join(";")));
    let clean = game.online_play.chat.chat.lines.iter().all(|l| l.text.chars().all(|c| ob_net_proto::remote_glyph(c)));
    let mine = game.online_play.chat.chat.lines.iter().any(|l| l.kind == ChatKind::Mine && l.text == chat_shown(me));
    run.say(format!("chat_ok={}", u8::from(clean && mine)));
    // The log: only with Keep chat log on.
    let dir = game.online_play.settings.as_ref().map(|s| ob_net::chat_log::ChatLog::dir_for(&s.identity));
    let kept = dir.as_ref().and_then(|d| std::fs::read_dir(d).ok()).map(|r| r.filter_map(|e| e.ok()).collect::<Vec<_>>());
    run.say(format!("chat_log_dir={}", u8::from(dir.as_ref().is_some_and(|d| d.exists()))));
    if let Some(files) = kept {
        let text: String = files.iter().filter_map(|f| std::fs::read_to_string(f.path()).ok()).collect();
        run.say(format!("chat_log_has_both={}", u8::from(text.contains(&chat_shown(me)) && text.contains(&chat_shown(other)))));
    }
    Ok(())
}

fn g_mode_idle(game: &Game) -> bool {
    !game.lan_room_chat_focused()
}

fn players(game: &Game) -> usize {
    game.online_play.net.as_ref().map_or(0, |n| n.player_count())
}

pub(crate) fn flow_lan_lobby(game: &mut Game) -> Result<()> {
    let role = std::env::var("OB_LOBBY_ROLE").unwrap_or_default();
    let secs = std::env::var("OB_LOBBY_TIMEOUT").ok().and_then(|v| v.trim().parse().ok()).unwrap_or(60u64);
    let mut run = Run { began: Instant::now(), timeout: Duration::from_secs(secs), out: String::new() };
    let code_file =
        std::env::var_os("OB_LOBBY_CODE_FILE").map(std::path::PathBuf::from).context("OB_LOBBY_CODE_FILE")?;
    game.online_play.settings = ob_net::session::Settings::from_vars(|k| std::env::var(k).ok());
    anyhow::ensure!(game.online_on(), "lan-lobby: online play is off (OVERBRIGHT_ONLINE_ON=1 and the name)");
    run.say(format!("role={role}"));
    game.act(Action::Lan, MenuKind::Main)?;
    anyhow::ensure!(lobby(game).is_some(), "lan-lobby: the LAN tab is not the lobby");
    searched(game, &run)?;
    run.say(format!("first_rows={}", rows(game).len()));
    let result = match role.as_str() {
        "host" => host(game, &mut run, &code_file),
        "guest" => guest(game, &mut run, &code_file),
        _ => Err(anyhow::anyhow!("lan-lobby: OB_LOBBY_ROLE is host or guest")),
    };
    if let Err(e) = &result {
        run.say(format!("error={e}"));
    }
    run.say(format!("done={}", u8::from(result.is_ok())));
    if let Some(p) = std::env::var_os("OB_LOBBY_REPORT") {
        std::fs::write(p, &run.out)?;
    }
    game.online_session_leave();
    result
}

/// Create Game's screens (#748), keyed: the name box, Race Mode Select, Track Select (Quick Race's track for the mode),
/// Race Mode Options (Access, Maximum Players), Continue.
fn create_game(game: &mut Game, run: &mut Run) -> Result<()> {
    let spec = std::env::var("OB_LOBBY_CREATE").unwrap_or_else(|_| "|circuit|4|open".into());
    let f: Vec<&str> = spec.split('|').collect();
    anyhow::ensure!(f.len() == 4, "lan-lobby: OB_LOBBY_CREATE is name|mode|players|access");
    let mode = match f[1] {
        "circuit" => screens::QrMode::Circuit,
        "sprint" => screens::QrMode::Sprint,
        "url" => screens::QrMode::Url,
        "streetx" => screens::QrMode::StreetX,
        m => anyhow::bail!("lan-lobby: no lobby mode {m:?}"),
    };
    let players: u8 = f[2].parse().context("lan-lobby: players")?;
    anyhow::ensure!(page(game) == Some(LanPage::Name), "lan-lobby: Create Game did not open the name box");
    if !f[0].is_empty() {
        for _ in 0..32 {
            game.key_down(KeyCode::Backspace, None, false);
        }
        game.key_down(KeyCode::KeyA, Some(f[0]), false);
    }
    game.menu_key(Key::Accept)?;
    let at = match &game.mode {
        Mode::Menu(Menu::Icons(m, MenuKind::QrMode)) => m.options.iter().position(|o| o.action == Action::QrMode(mode)),
        _ => None,
    }
    .context("lan-lobby: Race Mode Select did not offer the mode")?;
    for _ in 0..8 {
        game.menu_key(Key::Left)?;
    }
    for _ in 0..at {
        game.menu_key(Key::Right)?;
    }
    game.menu_key(Key::Accept)?;
    wait(game, run, "Track Select", |g| matches!(g.mode, Mode::Menu(Menu::QuickRace(_))))?;
    game.menu_key(Key::Accept)?;
    let lobby = |g: &Game| match &g.mode {
        Mode::Menu(Menu::QrOptions(o)) => o.lobby,
        _ => None,
    };
    anyhow::ensure!(lobby(game).is_some(), "lan-lobby: Race Mode Options did not open");
    if f[3] == "code" {
        game.menu_key(Key::Right)?; // Access, the first row
    }
    for _ in 0..8 {
        game.menu_key(Key::Down)?; // Maximum Players, the last row
    }
    for _ in 0..8 {
        if lobby(game).is_some_and(|l| l.max_players == players) {
            break;
        }
        game.menu_key(Key::Right)?;
    }
    game.menu_key(Key::Accept)?;
    run.say(format!("created={spec}"));
    Ok(())
}

fn host(game: &mut Game, run: &mut Run, code_file: &std::path::Path) -> Result<()> {
    press_button(game, 0)?; // Create Game
    through_notice(game, run)?;
    create_game(game, run)?;
    anyhow::ensure!(in_room(game), "lan-lobby: Create Game did not open the Game Room: {}", notice(game));
    wait(game, run, "the lobby game", |g| g.online_play.net.as_ref().is_some_and(|n| n.lobby().is_some()))?;
    let net = game.online_play.net.as_ref().expect("hosting");
    let setup = net.lobby().expect("staged").setup.clone();
    let code = net.room_code().context("no room code")?;
    run.say(format!(
        "staged={}|{:?}|{}|{}|{:?}",
        setup.name, setup.race.mode, setup.race.track, setup.max_players, setup.access
    ));
    std::fs::write(code_file, &code)?;
    wait(game, run, "the guest", |g| players(g) == 2)?;
    run.say("joined=2".into());
    // The guest's car and Ready mark, as this game's room shows them.
    let car = car_label(game, &std::env::var("OB_LOBBY_GUEST_CAR").unwrap_or_else(|_| "350Z".into()));
    let want = format!("|{car}|1|0");
    wait(game, run, "the guest's car and Ready mark", |g| room_rows(g).split(';').any(|r| r.ends_with(&want)))?;
    run.say(format!("host_room={}", room_rows(game)));
    anyhow::ensure!(game.lan_room_view().can_start, "lan-lobby: Start Race is not open with the guest ready");
    run.say("host_can_start=1".into());
    chat_exchange(game, run, "host", "guest")?;
    // The guest leaves and comes back by Join code.
    wait(game, run, "the guest gone", |g| players(g) == 1)?;
    wait(game, run, "the guest back", |g| players(g) == 2)?;
    run.say("rejoined=2".into());
    // The server publishes the count on its tick: a short wait, then the own list.
    let t = Instant::now();
    wait(game, run, "a moment", |_| t.elapsed() > Duration::from_millis(300))?;
    // The host stays in its room: the lobby's own query, as Refresh runs it, from here.
    anyhow::ensure!(in_room(game), "lan-lobby: the host left its room");
    let found = ob_net::discovery::find_games(
        crate::menus::lan_lobby::discovery_port(),
        Duration::from_millis(crate::menus::lan_lobby::SEARCH_MS),
    )?;
    for (i, r) in game.lan_lobby_rows(&found).iter().enumerate() {
        let label = |h: u32| game.game_data.assets.strings.get(h).unwrap_or("").to_string();
        run.say(format!("host_row{i}={}|{}|{}/{}|{}|{}", r.name, label(r.mode.label()), r.racers, r.max_players, r.course, r.locked));
    }
    host_part2(game, run)?;
    // Stay up until the guest has reported (it removes the code file).
    wait(game, run, "the guest's report", |_| !code_file.exists())?;
    Ok(())
}

/// The host's part 2 (#750): Start Race with the guest ready, the countdown the guest stops, then Kick Player.
fn host_part2(game: &mut Game, run: &mut Run) -> Result<()> {
    let guest_ready = |g: &Game| g.lan_room_view().slots.iter().flatten().any(|p| !p.me && p.ready);
    wait(game, run, "the guest's Ready again", |g| guest_ready(g))?;
    up_to_button(game)?;
    game.menu_key(Key::Accept)?; // Start Race
    wait(game, run, "the countdown", |g| g.lan_room_view().countdown.is_some())?;
    run.say("countdown=1".into());
    wait(game, run, "the countdown stopped", |g| g.lan_room_view().countdown.is_none() && !guest_ready(g))?;
    anyhow::ensure!(in_room(game), "lan-lobby: the stopped countdown loaded a race");
    run.say("stopped=1".into());
    // Kick Player: down onto the guest's row, Accept (the options), Accept (Kick Player, the first row).
    let row = game.lan_room_view().slots.iter().position(|s| s.as_ref().is_some_and(|p| !p.me)).context("the guest's row")?;
    up_to_button(game)?;
    for _ in 0..=row {
        game.menu_key(Key::Down)?;
    }
    game.menu_key(Key::Accept)?;
    game.menu_key(Key::Accept)?;
    wait(game, run, "the guest out", |g| players(g) == 1)?;
    let barred = game.online_play.net.as_ref().map(|n| n.barred().join(",")).unwrap_or_default();
    run.say(format!("kicked={barred}"));
    Ok(())
}

fn guest(game: &mut Game, run: &mut Run, code_file: &std::path::Path) -> Result<()> {
    let expect = std::env::var("OB_LOBBY_EXPECT").unwrap_or_else(|_| "Host".into());
    // Refresh until the host's game is listed (each new list reported, for a run that never sees it).
    let mut seen = String::new();
    loop {
        if rows(game).iter().any(|r| r.split('|').next() == Some(expect.as_str())) {
            break;
        }
        let now = format!("{:?} {:?}", rows(game), lobby(game).and_then(|l| l.notice.clone()));
        if now != seen {
            run.say(format!("seen={now}"));
            seen = now;
        }
        anyhow::ensure!(run.began.elapsed() < run.timeout, "lan-lobby: {expect:?} never listed");
        let t = Instant::now();
        wait(game, run, "a moment", |_| t.elapsed() > Duration::from_millis(500))?;
        press_button(game, 2)?;
        searched(game, run)?;
    }
    for (i, r) in rows(game).iter().enumerate() {
        run.say(format!("guest_row{i}={r}"));
    }
    wait(game, run, "the room code", |_| code_file.exists())?;
    let code = std::fs::read_to_string(code_file)?.trim().to_string();
    // Join Game from the list: down into it, onto the host's row, Accept, the code typed, Join.
    let at = lobby(game).and_then(|l| l.rows.iter().position(|r| r.name == expect)).context("the row")?;
    if std::env::var("OB_LOBBY_WRONG_CODE").is_ok_and(|v| v == "1") {
        wrong_code(game, run, at, &code)?;
    }
    join_row(game, run, at, &code)?;
    room_car_and_ready(game, run)?;
    chat_exchange(game, run, "guest", "host")?;
    // Leave (Cancel Ready first: a ready guest's Back does nothing), then Join code alone.
    game.menu_key(Key::Back)?;
    anyhow::ensure!(in_room(game), "lan-lobby: Back left while ready");
    up_to_button(game)?;
    game.menu_key(Key::Accept)?; // Cancel Ready
    wait(game, run, "Cancel Ready", |g| !g.lan_room_view().ready)?;
    game.menu_key(Key::Back)?; // the question, Cancel focused
    game.menu_key(Key::Left)?;
    game.menu_key(Key::Accept)?; // OK
    wait(game, run, "the lobby", |g| lobby(g).is_some() && matches!(g.mode, Mode::Menu(Menu::LanLobby(_))))?;
    anyhow::ensure!(game.online_play.net.is_none(), "lan-lobby: leaving the room did not leave");
    run.say("left_room=1".into());
    searched(game, run)?;
    press_button(game, 3)?; // Join code
    anyhow::ensure!(page(game) == Some(LanPage::Code), "lan-lobby: Join code did not open the box");
    game.key_down(KeyCode::KeyA, Some(&code), false);
    game.menu_key(Key::Accept)?;
    game.menu_key(Key::Accept)?; // Join
    through_notice(game, run)?;
    anyhow::ensure!(in_room(game), "lan-lobby: Join code did not join: {}", notice(game));
    wait(game, run, "the room", |g| players(g) == 2)?;
    run.say("joined_by_code=2".into());
    // TODO(#754 follow-up): Start Race, an AI-driven race in both processes, back to the room, race again. Reported, so the check
    // prints a SKIP instead of passing silently.
    run.say("race=skipped (start, race and a second race are not run in the two-process case yet)".into());
    // The host refreshes its list now; let it see the guest in the room for a while.
    let t = Instant::now();
    wait(game, run, "the host's refresh", |_| t.elapsed() > Duration::from_secs(3))?;
    guest_part2(game, run, &code)?;
    let _ = std::fs::remove_file(code_file);
    Ok(())
}

/// Joins from the list with the room's code changed in its last character: refused, no session, and the lobby again.
/// Reports `wrong_code=refused|<words>`.
fn wrong_code(game: &mut Game, run: &mut Run, at: usize, code: &str) -> Result<()> {
    let mut bad = code.to_string();
    let last = bad.pop().context("an empty code")?;
    bad.push(if last == 'A' { 'B' } else { 'A' });
    game.menu_key(Key::Down)?;
    for _ in 0..at {
        game.menu_key(Key::Down)?;
    }
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(page(game) == Some(LanPage::Code), "lan-lobby: Accept on the row did not open the join code box");
    game.key_down(KeyCode::KeyA, Some(&bad), false);
    game.menu_key(Key::Accept)?;
    game.menu_key(Key::Accept)?; // Join
    through_notice(game, run)?;
    let refused = |g: &Game| match g.online_play.net.as_ref() {
        None => Some(String::new()),
        Some(n) => match &n.link {
            crate::online_net::Link::Closed(why) => Some(why.clone()),
            _ => None,
        },
    };
    let mut why = None;
    wait(game, run, "the wrong code's refusal", |g| {
        why = refused(g);
        why.is_some() || players(g) >= 2
    })?;
    anyhow::ensure!(players(game) < 2, "lan-lobby: a wrong code joined the room");
    run.say(format!("wrong_code=refused|{}", why.unwrap_or_default()));
    game.online_session_leave();
    for _ in 0..3 {
        if matches!(&game.mode, Mode::Menu(Menu::LanOnline(_))) {
            game.menu_key(Key::Back)?;
        }
    }
    anyhow::ensure!(lobby(game).is_some(), "lan-lobby: not back in the lobby after the refusal");
    for _ in 0..2 {
        game.menu_key(Key::Up)?;
    }
    for _ in 0..4 {
        game.menu_key(Key::Left)?;
    }
    Ok(())
}

/// The guest's part 2 (#750): Ready, the host's countdown seen and stopped by Cancel Ready, then kicked: the dialog over
/// the lobby, OK, and Join code refused.
fn guest_part2(game: &mut Game, run: &mut Run, code: &str) -> Result<()> {
    up_to_button(game)?;
    game.menu_key(Key::Accept)?; // Ready
    wait(game, run, "the host's countdown", |g| g.lan_room_view().countdown.is_some())?;
    run.say("guest_countdown=1".into());
    game.menu_key(Key::Accept)?; // Cancel Ready
    wait(game, run, "the countdown stopped", |g| g.lan_room_view().countdown.is_none())?;
    anyhow::ensure!(in_room(game), "lan-lobby: the stopped countdown loaded a race");
    run.say("guest_stopped=1".into());
    let dialog = |g: &Game| match &g.mode {
        Mode::Menu(Menu::Dialog(d, outcomes)) if matches!(outcomes.first(), Some(Mode::Menu(Menu::LanLobby(_)))) => {
            Some(d.text.clone())
        }
        _ => None,
    };
    wait(game, run, "the kick", |g| dialog(g).is_some())?;
    run.say(format!("kicked_dialog={}", dialog(game).unwrap_or_default()));
    anyhow::ensure!(game.online_play.net.is_none(), "lan-lobby: the kicked game's session goes on");
    game.menu_key(Key::Accept)?; // OK
    wait(game, run, "the lobby", |g| matches!(g.mode, Mode::Menu(Menu::LanLobby(_))))?;
    searched(game, run)?;
    press_button(game, 3)?; // Join code
    game.key_down(KeyCode::KeyA, Some(code), false);
    game.menu_key(Key::Accept)?;
    game.menu_key(Key::Accept)?; // Join
    let refused = |g: &Game| {
        let why = lobby(g).and_then(|l| l.notice.clone()).unwrap_or_else(|| notice(g));
        (!in_room(g) && g.online_play.net.is_none() && !why.is_empty()).then_some(why)
    };
    let mut last = String::new();
    while refused(game).is_none() {
        let now = format!(
            "{} {:?} {}",
            game.input_tag(),
            game.online_play.net.as_ref().map(|n| format!("{:?}", n.link)),
            in_room(game)
        );
        if now != last {
            run.say(format!("rejoin_seen={now}"));
            last = now;
        }
        let t = Instant::now();
        wait(game, run, "the refusal", |_| t.elapsed() > Duration::from_millis(100))?;
    }
    run.say(format!("rejoin_refused={}", refused(game).unwrap_or_default().replace('\n', " ")));
    Ok(())
}

fn join_row(game: &mut Game, run: &mut Run, at: usize, code: &str) -> Result<()> {
    // Down into the list (its first row is selected on a fresh list), onto the row.
    anyhow::ensure!(lobby(game).is_some_and(|l| l.selected == 0), "lan-lobby: the list's selection moved");
    game.menu_key(Key::Down)?;
    for _ in 0..at {
        game.menu_key(Key::Down)?;
    }
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(page(game) == Some(LanPage::Code), "lan-lobby: Accept on the row did not open the join code box");
    game.key_down(KeyCode::KeyA, Some(code), false);
    game.menu_key(Key::Accept)?; // out of the box
    game.menu_key(Key::Accept)?; // Join
    through_notice(game, run)?;
    anyhow::ensure!(in_room(game), "lan-lobby: joining from the list failed: {}", notice(game));
    wait(game, run, "the room", |g| players(g) == 2)?;
    run.say("joined_from_list=2".into());
    Ok(())
}

fn up_to_button(game: &mut Game) -> Result<()> {
    for _ in 0..8 {
        game.menu_key(Key::Up)?;
    }
    Ok(())
}

/// In the Game Room: the own row, Accept (the car select, stock cars), onto `OB_LOBBY_GUEST_CAR`, Accept (back in the
/// room); then the button, Ready. Reports the room's rows once the host's room state shows both.
fn room_car_and_ready(game: &mut Game, run: &mut Run) -> Result<()> {
    let name = std::env::var("OB_LOBBY_GUEST_CAR").unwrap_or_else(|_| "350Z".into());
    let mine = game.lan_room_view().slots.iter().position(|s| s.as_ref().is_some_and(|s| s.me)).context("no own row")?;
    up_to_button(game)?;
    for _ in 0..=mine {
        game.menu_key(Key::Down)?;
    }
    game.menu_key(Key::Accept)?;
    let at = match &game.mode {
        Mode::Menu(Menu::CarLot(l)) => l.cars.iter().position(|c| c.name == name),
        _ => anyhow::bail!("lan-lobby: the own row did not open the car select"),
    }
    .with_context(|| format!("lan-lobby: {name} is not among the stock cars"))?;
    for _ in 0..64 {
        game.menu_key(Key::Left)?;
    }
    for _ in 0..at {
        game.menu_key(Key::Right)?;
    }
    game.menu_key(Key::Accept)?;
    anyhow::ensure!(in_room(game), "lan-lobby: the car select did not return to the room");
    up_to_button(game)?;
    game.menu_key(Key::Accept)?; // Ready
    let want = format!("|{}|1|0", car_label(game, &name));
    wait(game, run, "the own car and Ready mark", |g| room_rows(g).split(';').any(|r| r.ends_with(&want)))?;
    run.say(format!("guest_room={}", room_rows(game)));
    // The host checks and reports; a moment for it.
    let t = Instant::now();
    wait(game, run, "the host's look", |_| t.elapsed() > Duration::from_secs(2))?;
    Ok(())
}
