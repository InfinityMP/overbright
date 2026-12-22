//! `--flow online`: one player of an online race, headless, for the two-machine check
//! (`scripts/checks/online_two_hosts.sh`). The game takes its online request from the environment as a launcher
//! start does (`OVERBRIGHT_ONLINE_*`, `online_net.rs`), goes to free roam, and plays:
//!
//! - the host waits for `OB_ONLINE_PLAYERS` players (default 2) to be in the room, then picks the race: the mode
//!   `OB_ONLINE_MODE` (`sprint` default, `circuit`, `url`, `streetx`, `drift`, `drag`), the track `OB_ONLINE_TRACK` (default the first
//!   of that mode's Quick Race list) and, for the lapped modes, `OB_ONLINE_LAPS` laps (default 2);
//! - every player loads it, is held for the server's go time, and the car is driven to the finish by the AI racer
//!   controller that drives the player's car past the line (`Autopilot`);
//! - `OB_ONLINE_FALSE_START=1` makes this player's game jump the light: the race is not driven, the game reports "did
//!   not finish" once the race is released (the original has no false-start rule, so only the test driver forces one);
//! - each player drives `OB_ONLINE_CAR` (default 350Z), so a case can give the games different speeds;
//! - the run ends when the results list arrives, and writes a report (`OB_ONLINE_REPORT`, key=value lines).
//!
//! - `OB_ONLINE_ROAM=1` (#719): no race. Everybody stays in free roam; the check kills the host's game, and this game
//!   reports when it was back in the room (`OB_ONLINE_ROAM_LINGER` seconds, default 6, after that: the room's names, who
//!   hosts, the room code, the cars drawn). Lines "online: handover ready" and "online: race running" tell the checks
//!   when to kill the host (#719, #720).
//!
//! - `OB_ONLINE_CAREER=1` (#790): every game has a career loaded (a fresh one past the intro, kept in memory only: it
//!   writes no save) with "Online races count for my career" on, and the host picks the first open career event of
//!   `OB_ONLINE_MODE` instead of a Quick Race track. The report adds the career line, what was counted, and whether the
//!   career's progress (cash, reputation, stage, events won, filed and tried, races entered, open events) changed. A game whose room is gone with nobody carrying it on (the host killed, no successor) does not
//!   fail: it plays on `OB_ONLINE_GONE_LINGER` seconds (default 3) and reports where it is (`room_gone=1`).
//!
//! Frames are paced like the window's frame loop at `OB_ONLINE_FPS` (default 60): each waits for its slot and steps
//! by the time that really passed. `OB_ONLINE_TIMEOUT` (seconds, default 600) bounds the run.

use ob_online::net::Link;
use crate::online_race::Stage;
use crate::*;
use ob_world::ai::autopilot::Autopilot;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

fn var<T: std::str::FromStr>(name: &str, default: T) -> T {
    std::env::var(name).ok().and_then(|v| v.trim().parse().ok()).unwrap_or(default)
}

#[derive(Default)]
struct Seen {
    go_at_us: Option<u64>,
    arm_tick: Option<u64>,
    need_s: f64,
    run_tick: Option<u64>,
    /// The green's moment on the server clock (the first tick the race clock read 0 or more, less that reading),
    /// minus the go time (ms).
    green_err_ms: Option<f64>,
    /// Own finish: the race time reported (ms) and the server clock then, minus the go time (ms). The report goes out
    /// after the race-over hold, so the server clock has moved on by that hold.
    finish: Option<(u32, f64)>,
    /// The line crossed: the race time (s) and the server clock at that tick, minus the go time (ms).
    crossed: Option<(f32, f64)>,
    longest_hold_frame_ms: f64,
    /// The laps the game's own lap code had counted at the line, and the grid slot the car stood on.
    laps_done: usize,
    grid_slot: Option<usize>,
    /// This game reported "did not finish" (a forced false start, or a blown engine): the race clock then (s).
    dnf_at: Option<f32>,
}

pub(crate) fn flow_online(game: &mut Game) -> Result<()> {
    let fps: u32 = var("OB_ONLINE_FPS", 60u32).clamp(10, 1000);
    let players: usize = var("OB_ONLINE_PLAYERS", 2usize).max(1);
    let timeout = Duration::from_secs(var("OB_ONLINE_TIMEOUT", 600u64));
    let track_wanted: Option<u16> = std::env::var("OB_ONLINE_TRACK").ok().and_then(|v| v.trim().parse().ok());
    // The race mode the host picks (`OB_ONLINE_MODE`, default `sprint`). A mode the room cannot play yet is an error,
    // so a test case naming one fails instead of quietly racing a sprint.
    let mode_wanted = std::env::var("OB_ONLINE_MODE").unwrap_or_else(|_| "sprint".into());
    let qr_mode = match mode_wanted.trim() {
        "sprint" => screens::QrMode::Sprint,
        "circuit" => screens::QrMode::Circuit,
        "url" => screens::QrMode::Url,
        "streetx" => screens::QrMode::StreetX,
        "drift" => screens::QrMode::Drift,
        "drag" => screens::QrMode::Drag,
        _ => anyhow::bail!("online: unknown race mode {mode_wanted:?} (OB_ONLINE_MODE: sprint, circuit, url, streetx, drift, drag)"),
    };
    let laps_wanted: u8 = var("OB_ONLINE_LAPS", 2u8).clamp(1, 10);
    let false_start = var("OB_ONLINE_FALSE_START", 0u8) != 0;
    let report = std::env::var_os("OB_ONLINE_REPORT").map(std::path::PathBuf::from);
    game.quick.car = Some(std::env::var("OB_ONLINE_CAR").unwrap_or_else(|_| "350Z".into()));
    game.race_flow.quick_free_run = true;
    let career = var("OB_ONLINE_CAREER", 0u8) != 0;
    if career {
        let mut p = career::Profile::new("ONLINE");
        p.skip_intro(&game.game_data.career, &game.game_data.root, "PEUGOT", &mut game.rng);
        p.scratch = true;
        game.profile = Some(p);
    }
    game.explore(None)?;
    game.online_net_start();
    if career {
        let s = game.online_play.settings.get_or_insert_with(|| ob_net::session::Settings {
            name: std::env::var("OVERBRIGHT_ONLINE_NAME").unwrap_or_default(),
            rendezvous: String::new(),
            relay: true,
            portmap: false,
            address: String::new(),
            chat_log: false,
            chat_filter: false,
            lobby_server: String::new(),
            career_counts: true,
            identity: std::path::PathBuf::new(),
            session: std::path::PathBuf::new(),
            connection: std::path::PathBuf::new(),
        });
        s.career_counts = true;
    }
    let profile_before = game.profile.clone();
    let cash_before = game.profile.as_ref().map(|p| p.cash);
    let mut room_gone: Option<Instant> = None;
    let net = game
        .online_play
        .net
        .as_ref()
        .context("no online request in the environment (OVERBRIGHT_ONLINE_HOST / _JOIN)")?;
    // Only the game that hosts from the start picks: a successor that hosts after a takeover leaves the room's next race
    // alone (the run ends with the race it was in).
    let first_host = net.code.is_some();
    println!("online: role {} fps {fps} players {players}", if first_host { "host" } else { "join" });
    if let Some(code) = net.code.as_deref() {
        println!("online: join code {code}");
    }
    if let Some(room) = net.room_code() {
        println!("online: room code {room}");
    }

    let frame = Duration::from_secs_f64(1.0 / f64::from(fps));
    let began = Instant::now();
    let mut last = Instant::now();
    let mut seen = Seen::default();
    let roam = var("OB_ONLINE_ROAM", 0u8) != 0;
    let roam_linger = Duration::from_secs(var("OB_ONLINE_ROAM_LINGER", 6u64));
    let mut picked = roam || !first_host;
    let mut ready_logged = false;
    let mut running_logged = false;
    let mut link_lost = false;
    let mut roam_back: Option<Instant> = None;
    let mut roam_back_unix_ms = 0u128;
    let mut roam_out = String::new();
    let mut all_in: Option<Instant> = None;
    let mut online_logged = false;
    let mut stuck = 0.0f32;
    let results = loop {
        anyhow::ensure!(began.elapsed() < timeout, "online: no results within {} s", timeout.as_secs());
        if let Some(w) = (last + frame).checked_duration_since(Instant::now()) {
            std::thread::sleep(w);
        }
        let now = Instant::now();
        let elapsed = now - last;
        last = now;
        if seen.arm_tick.is_some() && seen.green_err_ms.is_none() {
            seen.longest_hold_frame_ms = seen.longest_hold_frame_ms.max(elapsed.as_secs_f64() * 1000.0);
        }
        let dt = elapsed.as_secs_f32();
        game.step_for_each(dt, |g, _| {
            let tick = g.next_tick();
            let server = g.online_tick_time_us();
            match g.online_play.stage {
                Stage::Armed { go_at_us, lead, arm_us, .. } if seen.arm_tick.is_none() => {
                    seen.arm_tick = Some(tick);
                    seen.go_at_us = Some(go_at_us);
                    seen.need_s = (go_at_us as f64 - f64::from(lead) * 1.0e6 - arm_us as f64) / 1.0e6;
                }
                Stage::Running if seen.run_tick.is_none() => seen.run_tick = Some(tick),
                Stage::Finished { time_ms } if seen.finish.is_none() => {
                    let go = seen.go_at_us.unwrap_or(server) as f64;
                    seen.finish = Some((time_ms, (server as f64 - go) / 1000.0));
                }
                _ => {}
            }
            if let Mode::Race(r) = &g.mode {
                seen.grid_slot.get_or_insert(r.grid_slot);
            }
            if let (Mode::Race(r), Some(go)) = (&g.mode, seen.go_at_us)
                && seen.run_tick.is_some()
            {
                if seen.green_err_ms.is_none() && r.timing.clock >= 0.0 {
                    // The tick the race clock passed 0 on, less how far past 0 it is: the green's moment.
                    seen.green_err_ms = Some((server as f64 - go as f64) / 1000.0 - f64::from(r.timing.clock) * 1000.0);
                }
                seen.laps_done = seen.laps_done.max(r.racers.me.lap_times.len());
                if seen.crossed.is_none()
                    && let Some(t) = r.racers.me.finished
                {
                    seen.crossed = Some((t, (server as f64 - go as f64) / 1000.0));
                }
            }
            Ok(())
        })?;
        // The drawn frame's share of the other players' cars (the flow draws nothing): without it they are not heard.
        game.online_frame();
        let Some(net) = game.online_play.net.as_ref() else { anyhow::bail!("online: the connection was dropped") };
        if let Link::Closed(why) = &net.link {
            anyhow::ensure!(career, "online: connection closed: {why}");
            // A career run: the room is gone; the game plays on offline for a moment, then says where it is.
            if room_gone.is_none() {
                println!("online: connection closed: {why}");
            }
            link_lost = true;
            if room_gone.get_or_insert_with(Instant::now).elapsed() >= Duration::from_secs(var("OB_ONLINE_GONE_LINGER", 3u64)) {
                break Vec::new();
            }
            continue;
        }
        if net.link == Link::Online && !online_logged {
            online_logged = true;
            println!(
                "online: in the room after {:.1} s, path {}",
                began.elapsed().as_secs_f32(),
                net.path().map_or("-", |p| p.as_str())
            );
        }
        // The host picks once everybody is in and drawn.
        let (host, count) = (net.is_host(), net.player_count());
        if !ready_logged && count >= players && net.handover_ready() {
            ready_logged = true;
            println!("online: handover ready");
        }
        if ready_logged && net.link != Link::Online {
            link_lost = true;
        }
        if roam && link_lost && roam_back.is_none() && net.link == Link::Online && count + 1 >= players {
            roam_back = Some(Instant::now());
            roam_back_unix_ms =
                std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_millis());
            println!("online: back in the room, {count} players");
        }
        if roam && roam_back.is_some_and(|t| t.elapsed() >= roam_linger) {
            let net = game.online_play.net.as_ref().unwrap();
            let mut names: Vec<String> = net.others().into_iter().map(|(_, n)| n).collect();
            names.push(std::env::var("OVERBRIGHT_ONLINE_NAME").unwrap_or_default().trim().to_string());
            names.sort();
            let _ = writeln!(roam_out, "roam_names={}", names.join(","));
            let _ = writeln!(roam_out, "roam_back_unix_ms={roam_back_unix_ms}");
            let _ = writeln!(roam_out, "roam_is_host={}", u8::from(net.is_host()));
            let _ = writeln!(roam_out, "roam_room_code={}", net.room_code().unwrap_or_else(|| "-".into()));
            let _ = writeln!(roam_out, "roam_me={}", net.me.map_or_else(|| "-".to_string(), |m| m.to_string()));
            let _ = writeln!(roam_out, "roam_players={}", net.player_count());
            let _ = writeln!(roam_out, "roam_poses={}", net.poses_received());
            break Vec::new();
        }
        if count >= players {
            all_in.get_or_insert_with(Instant::now);
        }
        // Two seconds after everybody is in, so each game has the others' cars too.
        if !picked
            && host
            && all_in.is_some_and(|t| t.elapsed() >= Duration::from_secs(2))
            && matches!(game.mode, Mode::Explore)
        {
            let kind = crate::online_race::race_mode(qr_mode).context("a mode that races online")?;
            if career {
                // The first open career event of the mode, as the host's Career strip lists it (#787).
                let events = &game.game_data.career.events;
                let (e, setup) = game
                    .online_career_list()
                    .into_iter()
                    .filter_map(|i| {
                        let r = career::online::OnlineRace::of_event(&events[i])?;
                        game.online_career_setup(&r).filter(|s| s.mode == kind).map(|s| (&events[i], s))
                    })
                    .next()
                    .context("no open career event of that mode")?;
                println!("online: {count} players in; picking career event {} {setup:?}", e.name);
                game.online_play.net.as_ref().unwrap().pick_career_race(setup, e.unlock);
            } else {
                let list = game.quick_track_select(qr_mode, 0.0).context("the track list")?;
                let t = track_wanted.unwrap_or(list.tracks[0].number);
                let setup = ob_net_proto::RaceSetup {
                    mode: kind,
                    track: u32::from(t),
                    laps: if kind.lapped() { laps_wanted } else { 1 },
                    options: 0,
                };
                println!("online: {count} players in; picking {setup:?}");
                game.online_play.net.as_ref().unwrap().pick_race(setup);
            }
            picked = true;
        }
        if !running_logged && game.online_play.stage == Stage::Running {
            running_logged = true;
            println!("online: race running");
        }
        // Racing: the AI racer controller drives the player's car from the green on; a car stuck for 8 s is put
        // back on the road (the pause's Reset Car).
        if false_start
            && seen.dnf_at.is_none()
            && game.online_play.stage == Stage::Running
            && let Mode::Race(r) = &game.mode
        {
            seen.dnf_at = Some(r.timing.clock);
            let _ = game.online_report_did_not_finish();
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
            anyhow::ensure!(r.timing.clock < 900.0, "online: no finish in 15 minutes");
        }
        // Done once the line is crossed and the results are in (the results may come in the very tick the own
        // report went out, before a tick shows the reported state).
        if game.online_play.stage == Stage::DidNotFinish {
            seen.dnf_at.get_or_insert(f32::NAN);
        }
        if (seen.crossed.is_some() || seen.dnf_at.is_some())
            && let Some((lines, _)) = game.online_play.results.as_ref()
        {
            break lines.clone();
        }
    };

    // The host's game is the server: it stays a few seconds, so the others get the results before it goes.
    if game.online_play.net.as_ref().is_some_and(|n| n.code.is_some()) {
        let until = Instant::now() + Duration::from_secs(var("OB_ONLINE_LINGER", 5u64));
        while Instant::now() < until {
            std::thread::sleep(frame);
            let now = Instant::now();
            let dt = (now - last).as_secs_f32();
            last = now;
            game.step_for(dt)?;
        }
    }
    let mut out = String::new();
    let net = game.online_play.net.as_ref().unwrap();
    let _ = writeln!(out, "mode={}", mode_wanted.trim());
    let _ = writeln!(out, "laps={}", game.online_play.last_setup.map_or(1, |s| s.laps));
    let _ = writeln!(out, "laps_done={}", seen.laps_done);
    let _ = writeln!(out, "grid_slot={}", seen.grid_slot.map_or_else(|| "-".to_string(), |g| g.to_string()));
    let me_name = std::env::var("OVERBRIGHT_ONLINE_NAME").unwrap_or_default();
    // The live order's place at the line against the server's results: the line's place the display showed, the place
    // the results give, and how close the neighbouring times are (a finish within the network's delay of another may
    // be seen either way; the results are final).
    let result_place = results.iter().find(|l| l.name == me_name.trim()).map(|l| l.place);
    let _ = writeln!(out, "line_place={}", game.online_play.order.at_line.map_or_else(|| "-".to_string(), |p| p.to_string()));
    let _ = writeln!(out, "result_place={}", result_place.map_or_else(|| "-".to_string(), |p| p.to_string()));
    let mine = results.iter().find(|l| l.name == me_name.trim()).and_then(|l| l.time_ms);
    let gap = results
        .iter()
        .filter(|l| l.name != me_name.trim())
        .filter_map(|l| l.time_ms.zip(mine).map(|(a, b)| a.abs_diff(b)))
        .min();
    let _ = writeln!(out, "neighbour_gap_ms={}", gap.map_or_else(|| "-".to_string(), |g| g.to_string()));
    let _ = writeln!(out, "did_not_finish={}", u8::from(seen.dnf_at.is_some()));
    let _ = writeln!(out, "link_lost={}", u8::from(link_lost));
    out.push_str(&roam_out);
    let _ = writeln!(out, "role={}", if net.code.is_some() { "host" } else { "join" });
    let _ = writeln!(out, "fps={fps}");
    let _ = writeln!(out, "path={}", net.path().map_or("-", |p| p.as_str()));
    let st = net.conn_status();
    let _ = writeln!(out, "status={}", st.summary());
    let _ = writeln!(out, "route={}", st.route.map_or("-", ob_net::Route::word));
    let _ = writeln!(out, "go_at_us={}", seen.go_at_us.unwrap_or(0));
    let _ = writeln!(out, "need_s={:.3}", seen.need_s);
    let _ = writeln!(out, "held_ticks={}", seen.run_tick.zip(seen.arm_tick).map_or(0, |(r, a)| r - a));
    let _ = writeln!(out, "green_err_ms={:.1}", seen.green_err_ms.unwrap_or(f64::NAN));
    let _ = writeln!(out, "longest_hold_frame_ms={:.1}", seen.longest_hold_frame_ms);
    // The time this game reported: as its state said, else its own line of the results.
    let me = std::env::var("OVERBRIGHT_ONLINE_NAME").unwrap_or_default();
    let time_ms = seen
        .finish
        .map(|f| f.0)
        .or(game.online_play.reported_time_ms)
        .or_else(|| results.iter().find(|l| l.name == me.trim()).and_then(|l| l.time_ms));
    // A drift race: the score this game reported (the offline scoring's total) and the one the results list gives it.
    let _ = writeln!(out, "score={}", game.online_play.reported_score.map_or_else(|| "-".to_string(), |p| p.to_string()));
    let _ = writeln!(
        out,
        "result_score={}",
        results.iter().find(|l| l.name == me_name.trim()).and_then(|l| l.score()).map_or_else(|| "-".to_string(), |p| p.to_string())
    );
    let _ = writeln!(out, "finish_ms={}", time_ms.map_or_else(|| "-".to_string(), |t| t.to_string()));
    if let Some((t, server_ms)) = seen.finish {
        let _ = writeln!(out, "report_after_ms={:.0}", server_ms - f64::from(t));
    }
    let (cross_s, cross_server_ms) = seen.crossed.unwrap_or((f32::NAN, f64::NAN));
    let _ = writeln!(out, "crossed_ms={:.0}", cross_s * 1000.0);
    let _ = writeln!(out, "crossed_server_ms={cross_server_ms:.0}");
    let _ = writeln!(out, "finish_drift_ms={:.0}", cross_server_ms - f64::from(cross_s) * 1000.0);
    for l in &results {
        let _ = writeln!(
            out,
            "result={}|{}|{:?}|{}",
            l.place,
            l.name,
            l.status,
            l.time_ms.or(l.score()).map_or_else(|| "-".to_string(), |t| t.to_string())
        );
    }
    if career {
        let p = game.profile.as_ref();
        let _ = writeln!(out, "room_gone={}", u8::from(room_gone.is_some()));
        let _ = writeln!(out, "in_free_roam={}", u8::from(matches!(game.mode, Mode::Explore)));
        let _ = writeln!(out, "online_stage={:?}", game.online_play.stage);
        let _ = writeln!(out, "career_loaded={}", u8::from(p.is_some()));
        let _ = writeln!(out, "career_line={}", game.online_play.career_line.map_or("-", |l| l.words()));
        let _ = writeln!(out, "career_applied={}", u8::from(game.online_play.career_applied_at.is_some()));
        let _ = writeln!(out, "career_note={}", game.online_play.career_note.as_deref().unwrap_or("-"));
        let _ = writeln!(out, "notice={}", game.online_play.notice_text().unwrap_or_default());
        let _ = writeln!(out, "career_cash_before={}", cash_before.map_or_else(|| "-".to_string(), |c| c.to_string()));
        let _ = writeln!(out, "career_cash_after={}", p.map_or_else(|| "-".to_string(), |p| p.cash.to_string()));
        // The career as a counted result changes it (#788's list); free roam's own clocks (the hints' driving clock, the
        // outrun timer, the car's place) move on as offline while the player drives, and the save keeps them.
        let progress = |p: &career::Profile| {
            format!("{:?}", (p.cash, p.reputation, p.stage, &p.completed, &p.filed, &p.tried, p.races_entered, &p.open))
        };
        let same = profile_before.as_ref().map(progress).is_some() && profile_before.as_ref().map(progress) == p.map(progress);
        let after = p;
        let _ = writeln!(out, "career_progress_same={}", u8::from(same));
        // The first field that differs, for a check that fails.
        let diff = match (profile_before.as_ref(), after) {
            (Some(a), Some(b)) if !same => {
                let (a, b) = (format!("{a:#?}"), format!("{b:#?}"));
                let (a, b): (Vec<&str>, Vec<&str>) = (a.lines().collect(), b.lines().collect());
                match a.iter().zip(&b).position(|(x, y)| x != y) {
                    // With the field it is in: the nearest line above that names one.
                    Some(i) => {
                        let field = a[..i].iter().rev().find(|l| l.contains(": ")).map_or("", |l| l.trim());
                        format!("{field} ... {} -> {}", a[i].trim(), b[i].trim())
                    }
                    None => String::new(),
                }
            }
            _ => "-".to_string(),
        };
        let _ = writeln!(out, "career_progress_diff={diff}");
    }
    let _ = writeln!(out, "seconds={:.1}", began.elapsed().as_secs_f32());
    print!("{out}");
    if let Some(p) = report {
        std::fs::write(&p, &out).with_context(|| format!("writing {}", p.display()))?;
    }
    Ok(())
}
