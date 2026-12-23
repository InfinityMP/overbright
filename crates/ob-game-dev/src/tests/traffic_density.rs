//! The traffic density of the shared online free roam against offline free roam (a measure, not a gate: the ignored
//! tests `measure`, `matrix` and `rates`), and the gate that free roam's traffic is the same at every frame rate.
//!
//! `TD_OUT=<file> TD_CASE=offline|online TD_OFFSETS=0,15 TD_LATE=0 TD_MOVE=stand|bot TD_SECS=180 TD_HZ=60
//!  cargo test --release --features dev-harness -p ob-game-dev --lib -- --ignored --exact tests::traffic_density::measure`
//!
//! - `TD_OFFSETS`: one player per number, each put that many metres along the scripted route (0 = the free roam's
//!   start) once in free roam. `offline`: one game each, no server; `online`: one in-process server, `world` on,
//!   `traffic = shared`, every player a real game that enters the shared world through the menus.
//! - `TD_LATE`: seconds after which the last player enters (0: all at once).
//! - Every second of each player's free roam a row: `case player t sim150 sim300 drawn150 drawn300 total role`
//!   (sim: cars this game runs itself, on a lane and active; drawn: the cars the frame draws, `placed && active`,
//!   its own and other games' shared ones; total: all drawn cars; the radii are from the player's car).
use super::online_world::{game_named, server_with};
use super::traffic_harness::{Bot, bot_route, set_keys, traffic_cars};
use crate::*;
use glam::{Quat, Vec2, Vec3};
use std::io::Write;
use std::time::{Duration, Instant};

pub(crate) struct Counts {
    pub sim150: usize,
    pub sim300: usize,
    pub drawn150: usize,
    pub drawn300: usize,
    pub total: usize,
}

/// The closed barriers of free roam at a career stage (0x578070), as segments on the ground.
pub(crate) fn closed_barriers(root: &std::path::Path, stage: u32) -> Vec<[Vec2; 2]> {
    let p = ob_core::game_fs::path(root, &format!("TRACKS/ROUTES{}/PathsFreeRoam.bin", ob_world::race::EXPLORE_REGION));
    let mut net = ob_formats::formats::roads::RoadNet::parse(&ob_core::game_fs::read_route(&p).unwrap());
    net.close_barriers(&["BARRIERS_4000", "PLAYER_BARRIERS_4000", &format!("BARRIERS_CAREER{stage}")]);
    let all = ob_formats::formats::route_data::RouteBarrier::from_net(&net);
    all.into_iter().filter(|b| b.closed).map(|b| b.ends).collect()
}

pub(crate) fn crosses(barriers: &[[Vec2; 2]], p: Vec2, q: Vec2) -> bool {
    let side = |a: Vec2, b: Vec2, c: Vec2| (b - a).perp_dot(c - a);
    barriers.iter().any(|&[a, b]| side(a, b, p) * side(a, b, q) < 0.0 && side(p, q, a) * side(p, q, b) < 0.0)
}

/// The cars of a game's traffic around its player.
pub(crate) fn counts(g: &Game) -> Option<Counts> {
    let p = g.sim.drive.as_ref()?.state.position.truncate();
    let t = g.sim.traffic.as_ref()?;
    let mut c = Counts { sim150: 0, sim300: 0, drawn150: 0, drawn300: 0, total: 0 };
    for car in &t.cars {
        if !(car.placed() && car.active) {
            continue;
        }
        let d = car.state.position.truncate().distance(p);
        c.total += 1;
        let own = !car.remote && car.lane.is_some();
        if d <= 150.0 {
            c.drawn150 += 1;
            c.sim150 += usize::from(own);
        }
        if d <= 300.0 {
            c.drawn300 += 1;
            c.sim300 += usize::from(own);
        }
    }
    Some(c)
}

fn role_of(g: &Game) -> &'static str {
    match g.sim.traffic.as_ref().and_then(|t| t.shared.as_ref()) {
        None => "alone",
        Some(s) if s.owner => "owner",
        Some(_) => "member",
    }
}

fn env_or<T: std::str::FromStr>(k: &str, d: T) -> T {
    std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(d)
}

struct Player {
    g: Game,
    offset: f32,
    bot: Option<Bot>,
    /// Ticks of free roam so far (None: not in free roam yet).
    ticks: Option<u64>,
    started: bool,
    route: Vec<Vec2>,
    /// Where and when the car last got on, for the wedged test; how often it was put back; metres driven.
    seen: (Vec2, f32),
    put_back: u32,
    driven: f32,
    last: Option<Vec2>,
    /// The drawn cars' places at the last tick, by identity.
    cars: std::collections::HashMap<u64, Vec2>,
    /// Drawn cars that went through a barrier closed for this player.
    through: u32,
}

impl Player {
    fn new(g: Game, offset: f32) -> Player {
        Player {
            g,
            offset,
            bot: None,
            ticks: None,
            started: false,
            route: Vec::new(),
            seen: (Vec2::splat(1e9), 0.0),
            put_back: 0,
            driven: 0.0,
            last: None,
            cars: Default::default(),
            through: 0,
        }
    }
}

/// A wedged player car (under 4 m in 5 s of game time, not behind a car waiting) goes back on its route 25 m on.
fn unwedge(p: &mut Player, t: f32) {
    let (Some(b), Some(d)) = (p.bot.as_mut(), p.g.sim.drive.as_mut()) else { return };
    let at = d.state.position.truncate();
    if at.distance(p.seen.0) > 4.0 {
        p.seen = (at, t);
        return;
    }
    if t - p.seen.1 < 5.0 {
        return;
    }
    let near = (0..p.route.len()).min_by(|&i, &j| p.route[i].distance(at).total_cmp(&p.route[j].distance(at))).unwrap();
    let mut i = near;
    let mut run = 0.0;
    while i + 2 < p.route.len() && run < 25.0 {
        run += p.route[i].distance(p.route[i + 1]);
        i += 1;
    }
    let q = p.route[i];
    let dir = (p.route[i + 1] - q).normalize_or_zero();
    let Some(traffic) = p.g.sim.traffic.as_ref() else { return };
    d.state.position = q.extend(road_z(&traffic.routes, q) + 1.0);
    d.state.orientation = Quat::from_rotation_z(dir.y.atan2(dir.x));
    d.state.velocity = dir.extend(0.0) * 10.0;
    d.state.angular_momentum = Vec3::ZERO;
    *b = Bot::new(p.route[i..].to_vec());
    p.put_back += 1;
    p.seen = (q, t);
}

/// The road's height at a point: the nearest control point's.
fn road_z(f: &ob_formats::formats::route_data::RouteFile, p: Vec2) -> f32 {
    let points = f.records.iter().flat_map(|r| &r.points);
    points
        .min_by(|a, b| a.position.truncate().distance(p).total_cmp(&b.position.truncate().distance(p)))
        .unwrap()
        .position
        .z
}

/// Puts the player `metres` along the route from the measuring spot `at` (x, y, heading°), heading along it, and makes
/// the bot drive the rest. The same spot offline and online (online the game starts elsewhere and is moved).
fn place_on_route(p: &mut Player, at: Option<&[f32]>, drive_bot: bool) {
    let g = &mut p.g;
    let (pos, hd) = match at {
        Some(at) => (Vec2::new(at[0], at[1]), at[3].to_radians()),
        None => {
            let d = g.sim.drive.as_ref().unwrap();
            let f = (d.state.orientation * Vec3::X).truncate();
            (d.state.position.truncate(), f.y.atan2(f.x))
        }
    };
    let routes = &g.sim.traffic.as_ref().unwrap().routes;
    let route = bot_route(routes, pos, hd, 12000.0);
    assert!(route.len() > 10, "no route");
    let mut i = 0;
    let mut run = 0.0;
    while i + 1 < route.len() && run < p.offset {
        run += route[i].distance(route[i + 1]);
        i += 1;
    }
    let route: Vec<Vec2> = route[i..].to_vec();
    let dir = (route[1] - route[0]).normalize_or_zero();
    let z = road_z(routes, route[0]) + 1.0;
    let d = g.sim.drive.as_mut().unwrap();
    d.state.position = route[0].extend(z);
    d.state.orientation = Quat::from_rotation_z(dir.y.atan2(dir.x));
    d.state.velocity = Vec3::ZERO;
    d.state.angular_momentum = Vec3::ZERO;
    p.route = route.clone();
    p.bot = drive_bot.then(|| Bot::new(route));
}

/// One measuring run's settings.
#[derive(Clone)]
pub(crate) struct Cfg {
    pub online: bool,
    /// One player each, that many metres along the route from the start.
    pub offsets: Vec<f32>,
    /// Seconds after which the last player enters (0: all at once).
    pub late: f32,
    pub secs: f32,
    pub hz: u32,
    pub bot: bool,
    /// Offline: Quick Race's Free Run instead of career free roam.
    pub qfr: bool,
    /// Online: the career's free roam instead of Free Run.
    pub career: bool,
    /// Each player's career stage (the last one for the players past the list).
    pub stages: Vec<u8>,
    /// Seconds after which the first player leaves the world (0: never).
    pub leave: f32,
    pub at: Option<Vec<f32>>,
    /// The game's random numbers' state at the start (None: the headless default).
    pub seed: Option<u32>,
}

/// One second of one player's free roam.
pub(crate) struct Sample {
    pub player: usize,
    pub t: u32,
    pub c: Counts,
    pub role: &'static str,
    /// The player's place, and its traffic group's number (−1: none).
    pub at: Vec2,
    pub group: i64,
}

fn cfg_from_env() -> (Cfg, String, String) {
    let case = std::env::var("TD_CASE").unwrap_or_else(|_| "offline".into());
    let cfg = Cfg {
        online: case == "online",
        offsets: std::env::var("TD_OFFSETS")
            .unwrap_or_else(|_| "0".into())
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect(),
        late: env_or("TD_LATE", 0.0),
        secs: env_or("TD_SECS", 180.0),
        hz: env_or("TD_HZ", 60),
        bot: std::env::var("TD_MOVE").is_ok_and(|v| v == "bot"),
        qfr: std::env::var("TD_QFR").is_ok_and(|v| v == "1"),
        career: std::env::var("TD_CAREER").is_ok_and(|v| v == "1"),
        stages: std::env::var("TD_STAGES")
            .unwrap_or_else(|_| "1".into())
            .split(',')
            .filter_map(|x| x.trim().parse().ok())
            .collect(),
        leave: env_or("TD_LEAVE", 0.0),
        // `TD_AT=x,y,z,heading°`: the spot every player is put on (offline: the game starts there; online: moved there
        // once in free roam, which the server's trust check may count as a jump). Unset: the free roam's own start.
        at: std::env::var("TD_AT").ok().map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect()),
        seed: std::env::var("TD_SEED").ok().and_then(|v| v.parse().ok()),
    };
    let out = std::env::var("TD_OUT").expect("TD_OUT=<file>");
    (cfg, case, out)
}

#[test]
#[ignore = "measure: the traffic density, offline against the shared world"]
fn measure() {
    crate::tests::testkit::game();
    let (cfg, case, out) = cfg_from_env();
    let mut w = std::io::BufWriter::new(std::fs::File::create(&out).unwrap());
    run(&cfg, &case, Some(&mut w));
    w.flush().unwrap();
}

/// Runs the players of `cfg` and returns a sample a second of each; writes the table to `w`.
pub(crate) fn run(cfg: &Cfg, case: &str, mut w: Option<&mut dyn Write>) -> Vec<Sample> {
    let Cfg { online, ref offsets, late, secs, hz, bot: drive_bot, qfr, career, ref stages, leave, ref at, seed } =
        *cfg;
    let mut samples = Vec::new();
    let server = online.then(|| server_with(true, ob_net_proto::TrafficMode::Shared));
    let mut players: Vec<Player> = offsets
        .iter()
        .enumerate()
        .map(|(i, &offset)| {
            let mut g = match &server {
                Some((_, link)) => game_named(&format!("td{i}"), link, &format!("Dens{i}")),
                None => Game::new().unwrap(),
            };
            let mut profile = Profile::new("Dens");
            profile.skip_intro(&g.game_data.career, &g.game_data.root, "PEUGOT", &mut g.rng);
            profile.stage = stages.get(i).or(stages.last()).copied().unwrap_or(1);
            g.profile = Some(profile);
            if let Some(seed) = seed {
                g.rng = ob_core::game_rng::GameRng(seed.wrapping_add(i as u32));
            }
            Player::new(g, offset)
        })
        .collect();
    if let Some(w) = w.as_mut() {
        writeln!(
            w,
            "# case={case} offsets={offsets:?} late={late} secs={secs} hz={hz} move={}",
            if drive_bot { "bot" } else { "stand" }
        )
        .unwrap();
        writeln!(w, "case\tplayer\tt\tsim150\tsim300\tdrawn150\tdrawn300\ttotal\trole\tx\ty\tgroup").unwrap();
    }
    let root = players[0].g.game_data.root.clone();
    let barriers: Vec<Vec<[Vec2; 2]>> = (0..players.len())
        .map(|i| closed_barriers(&root, u32::from(stages.get(i).or(stages.last()).copied().unwrap_or(1))))
        .collect();
    let mut gone = false;
    let dt = 1.0 / hz as f32;
    let begin = Instant::now();
    let mut round = 0u64;
    let n = players.len();
    loop {
        let elapsed = round as f32 * dt;
        if leave > 0.0 && !gone && players[0].ticks.is_some_and(|t| t as f32 * dt >= leave) {
            gone = true;
            // Out of the world as a player who quits: the connection is closed, the others play on.
            players[0].g.online_session_leave();
        }
        for (i, p) in players.iter_mut().enumerate().filter(|(i, _)| *i > 0 || !gone) {
            let enter_at = if i + 1 == n && n > 1 { late } else { 0.0 };
            if !p.started && elapsed >= enter_at {
                p.started = true;
                if online {
                    let free_run = screens::shared_world_options(career)[0];
                    p.g.act(free_run.action, MenuKind::OnlineMain).unwrap();
                } else {
                    // `TD_QFR=1`: Quick Race's Free Run (its mode record's traffic level), else career free roam's.
                    p.g.race_flow.quick_free_run = qfr;
                    // A seeded comparison: Free Run at the career's level.
                    if seed.is_some() {
                        p.g.settings.qr[9].traffic = ob_sim::ai::traffic::FREE_ROAM_LEVEL as _;
                    }
                    match at {
                        Some(at) => p.g.explore(Some((Vec3::new(at[0], at[1], at[2]), at[3].to_radians()))).unwrap(),
                        None => p.g.explore(None).unwrap(),
                    }
                }
            }
            if !p.started {
                continue;
            }
            if let (Some(b), Some(d), Some(t)) = (p.bot.as_mut(), p.g.sim.drive.as_ref(), p.g.sim.traffic.as_ref()) {
                let f = (d.state.orientation * Vec3::X).truncate().normalize_or_zero();
                let tt = p.ticks.unwrap_or(0) as f32 * dt;
                let k = b.think(tt, d.state.position.truncate(), f, d.state.speed(), &traffic_cars(t));
                set_keys(&mut p.g, k);
            } else {
                p.g.platform.keys.clear();
            }
            p.g.step_for_each(dt, |_, _| Ok(())).unwrap();
            if p.ticks.is_some() {
                let t = p.ticks.unwrap_or(0) as f32 * dt;
                unwedge(p, t);
                let at = p.g.sim.drive.as_ref().unwrap().state.position.truncate();
                p.driven += p.last.map_or(0.0, |l| l.distance(at)).min(5.0);
                p.last = Some(at);
                let mut now = std::collections::HashMap::new();
                for c in p.g.sim.traffic.iter().flat_map(|t| &t.cars).filter(|c| c.placed() && c.active) {
                    // One number for a car whether this game or another runs it.
                    let id = if c.shared_id != 0 { u64::from(c.shared_id) } else { u64::MAX - c.id.key() };
                    let at = c.state.position.truncate();
                    if let Some(&was) = p.cars.get(&id)
                        && was.distance(at) < 10.0
                        && crosses(&barriers[i], was, at)
                    {
                        p.through += 1;
                        println!(
                            "THROUGH {case} player {i} t={t:.1} car {id} remote={} at ({:.0},{:.0}) role {}",
                            c.remote,
                            at.x,
                            at.y,
                            role_of(&p.g)
                        );
                    }
                    now.insert(id, at);
                }
                p.cars = now;
            }
            if p.ticks.is_none() && matches!(p.g.mode, Mode::Explore) && p.g.sim.traffic.is_some() {
                p.ticks = Some(0);
                if let (Some(t), Some(w)) = (p.g.sim.traffic.as_ref(), w.as_mut()) {
                    writeln!(
                        w,
                        "# player {i}: traffic level {} stage {:?} pool cars {} density knob {}",
                        t.level,
                        t.stage,
                        t.cars.len(),
                        ob_settings::qol::traffic_density()
                    )
                    .unwrap();
                }
                place_on_route(p, at.as_deref(), drive_bot);
            } else if let Some(t) = p.ticks.as_mut() {
                // Ticks of the 1/60 s world: frames at `hz` give `60 / hz` of them each.
                let before = *t;
                *t += 1;
                let (a, b) = (before as f32 * dt, *t as f32 * dt);
                if (a as u32) != (b as u32) {
                    if let Some(c) = counts(&p.g) {
                        let role = p.g.online_play.net.as_ref().and_then(|n| n.traffic_in.role.as_ref());
                        let group = role.map_or(-1, |r| i64::from(r.group));
                        let pos = p.g.sim.drive.as_ref().unwrap().state.position;
                        if let Some(w) = w.as_mut() {
                            writeln!(
                                w,
                                "{case}\t{i}\t{}\t{}\t{}\t{}\t{}\t{}\t{}\t{:.0}\t{:.0}\t{}",
                                b as u32,
                                c.sim150,
                                c.sim300,
                                c.drawn150,
                                c.drawn300,
                                c.total,
                                role_of(&p.g),
                                pos.x,
                                pos.y,
                                group
                            )
                            .unwrap();
                        }
                        samples.push(Sample {
                            player: i,
                            t: b as u32,
                            c,
                            role: role_of(&p.g),
                            at: pos.truncate(),
                            group,
                        });
                    }
                }
            }
        }
        round += 1;
        if players.iter().skip(usize::from(gone)).all(|p| p.ticks.is_some_and(|t| t as f32 * dt >= secs)) {
            break;
        }
        assert!(elapsed < secs + late + 120.0, "timed out");
        if online {
            let due = begin + Duration::from_secs_f64(round as f64 * f64::from(dt));
            if let Some(w) = due.checked_duration_since(Instant::now()) {
                std::thread::sleep(w);
            }
        }
    }
    for (i, p) in players.iter().enumerate() {
        let line = format!(
            "# {case} player {i}: driven {:.0} m, put back {}, cars through closed barriers {}",
            p.driven, p.put_back, p.through
        );
        println!("{line}");
        if let Some(w) = w.as_mut() {
            writeln!(w, "{line}").unwrap();
        }
    }
    drop(server);
    samples
}

/// The places the matrix starts from (x, y, z, heading°): the centre's garage, the south-west, among the centre's
/// closed roads.
const PLACES: [[f32; 4]; 3] = [[462.4, -46.2, 0.0, -20.2], [-824.0, -923.0, 0.0, 0.0], [-249.5, 183.3, 0.0, 100.0]];

/// The whole comparison in one run: every case from the same places on the same routes; prints one line a player: the
/// mean and range a second of the cars within 150 m and 300 m of it, simulated here and drawn.
/// `OB_TD_JOBS` cases at once (6), `OB_TD_SECS` seconds a player (180), `OB_TD_ONLY=<part of a case's name>`.
#[test]
#[ignore = "measure: the traffic density, every case (about 15 minutes)"]
fn matrix() {
    crate::tests::testkit::game();
    let secs = env_or("OB_TD_SECS", 180.0);
    let only = std::env::var("OB_TD_ONLY").unwrap_or_default();
    let mut cases: Vec<(String, Cfg)> = Vec::new();
    let base = Cfg {
        online: true,
        offsets: vec![0.0],
        late: 0.0,
        secs,
        hz: 60,
        bot: true,
        qfr: false,
        career: false,
        stages: vec![1],
        leave: 0.0,
        at: None,
        seed: None,
    };
    for (k, at) in PLACES.iter().enumerate() {
        let b = Cfg { at: Some(at.to_vec()), ..base.clone() };
        let mut add = |name: &str, c: Cfg| cases.push((format!("p{k} {name}"), c));
        for hz in [30, 60, 144] {
            let b = Cfg { hz, ..b.clone() };
            add(&format!("offline-career {hz}"), Cfg { online: false, ..b.clone() });
            add(&format!("offline-freerun {hz}"), Cfg { online: false, qfr: true, ..b.clone() });
            add(&format!("alone-freerun {hz}"), b.clone());
            add(&format!("together {hz}"), Cfg { offsets: vec![0.0, 15.0], ..b.clone() });
        }
        add("alone-career 60", Cfg { career: true, ..b.clone() });
        add("together-career 60", Cfg { career: true, offsets: vec![0.0, 15.0], ..b.clone() });
        add("apart-400 60", Cfg { offsets: vec![0.0, 400.0], ..b.clone() });
        // The pool shared by players of one group that are spread out, at the career free roam's level.
        for metres in [200.0, 400.0] {
            add(&format!("spread-{metres}-career 60"), Cfg { career: true, offsets: vec![0.0, metres], ..b.clone() });
        }
        add("apart-5000 60", Cfg { offsets: vec![0.0, 5000.0], ..b.clone() });
        add("late 60", Cfg { offsets: vec![0.0, 15.0], late: 60.0, ..b.clone() });
        // The first player's roads are all open, the second's closed as in stage 1; the first leaves half-way.
        add("owner-leaves 60", Cfg { offsets: vec![0.0, 15.0], stages: vec![5, 1], leave: secs / 2.0, ..b.clone() });
        add("same-stage-leaves 60", Cfg { offsets: vec![0.0, 15.0], leave: secs / 2.0, ..b });
    }
    cases.retain(|c| c.0.contains(&only));
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..env_or("OB_TD_JOBS", 6usize) {
            sc.spawn(|| {
                while let Some((name, cfg)) = cases.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let ran = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| run(cfg, name, None)));
                    let Ok(samples) = ran else {
                        println!("DENSITY {name}: FAILED");
                        continue;
                    };
                    // Two players: how far apart, and how long in one group.
                    let pairs: Vec<(f32, bool)> = samples
                        .iter()
                        .filter(|a| a.player == 0 && a.t > 20)
                        .filter_map(|a| {
                            let b = samples.iter().find(|b| b.player == 1 && b.t == a.t)?;
                            Some((a.at.distance(b.at), a.role != "alone" && b.role != "alone" && a.group == b.group))
                        })
                        .collect();
                    if !pairs.is_empty() {
                        println!(
                            "APART {name}: mean {:.0} m, in one group {} of {} s",
                            pairs.iter().map(|p| p.0).sum::<f32>() / pairs.len() as f32,
                            pairs.iter().filter(|p| p.1).count(),
                            pairs.len()
                        );
                    }
                    for i in 0..cfg.offsets.len() {
                        let of: Vec<&Sample> = samples.iter().filter(|s| s.player == i && s.t > 20).collect();
                        let mean = |f: &dyn Fn(&Counts) -> usize| {
                            of.iter().map(|s| f(&s.c) as f32).sum::<f32>() / of.len().max(1) as f32
                        };
                        let owner = of.iter().filter(|s| s.role == "owner").count();
                        println!(
                            "DENSITY {name} player {i}: n {} sim150 {:.2} sim300 {:.2} drawn150 {:.2} drawn300 {:.2} total {:.2} owner {owner} s",
                            of.len(),
                            mean(&|c| c.sim150),
                            mean(&|c| c.sim300),
                            mean(&|c| c.drawn150),
                            mean(&|c| c.drawn300),
                            mean(&|c| c.total),
                        );
                    }
                }
            });
        }
    });
}

/// Whether the offline career's density depends on the frame rate, and Free Run's (60 fps) at the same traffic level:
/// the same start and route, each with `OB_TD_SEEDS` seeds (12); one line a run (metres driven are on its `#` line) for a comparison of the means.
/// The bot thinks once a frame at most, so its car drives another line at another rate: see the test below for the
/// same input.
#[test]
#[ignore = "measure: the density at each frame rate over many seeds"]
fn rates() {
    crate::tests::testkit::game();
    let seeds = env_or("OB_TD_SEEDS", 12u32);
    let kinds = [("career", 30), ("career", 60), ("career", 144), ("freerun", 60)];
    let runs: Vec<(u32, &str, u32)> = (0..seeds).flat_map(|s| kinds.map(|(kind, hz)| (s, kind, hz))).collect();
    let next = std::sync::atomic::AtomicUsize::new(0);
    std::thread::scope(|sc| {
        for _ in 0..env_or("OB_TD_JOBS", 4usize) {
            sc.spawn(|| {
                while let Some(&(s, kind, hz)) = runs.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                    let cfg = Cfg {
                        online: false,
                        offsets: vec![0.0],
                        late: 0.0,
                        secs: env_or("OB_TD_SECS", 180.0),
                        hz,
                        bot: true,
                        qfr: kind == "freerun",
                        career: false,
                        stages: vec![1],
                        leave: 0.0,
                        at: Some(PLACES[0].to_vec()),
                        seed: Some(0x1234_5678 ^ s.wrapping_mul(0x9E37_79B9)),
                    };
                    let of: Vec<Sample> =
                        run(&cfg, &format!("{kind} {hz} seed {s}"), None).into_iter().filter(|x| x.t > 20).collect();
                    if s < 3 {
                        for x in of.iter().filter(|x| x.t % 10 == 1) {
                            let (c, at) = (&x.c, x.at);
                            println!(
                                "AT {kind} {hz} seed {s} t {} at ({:.0},{:.0}) within300 {} total {}",
                                x.t, at.x, at.y, c.drawn300, c.total
                            );
                        }
                    }
                    let mean = |f: &dyn Fn(&Counts) -> usize| {
                        of.iter().map(|x| f(&x.c) as f32).sum::<f32>() / of.len().max(1) as f32
                    };
                    println!(
                        "RATE {kind} {hz} seed {s} within150 {:.2} within300 {:.2} total {:.2}",
                        mean(&|c| c.drawn150),
                        mean(&|c| c.drawn300),
                        mean(&|c| c.total)
                    );
                }
            });
        }
    });
}

/// `secs` of the offline career's free roam at `hz`, the bot's keys chosen every fourth world tick whatever the rate:
/// at each second the player's place and every traffic car's, to the bit, and the cars within 300 m.
fn same_input(hz: u32, seed: u32, secs: u64) -> Vec<(Vec<[u32; 3]>, usize)> {
    let mut g = Game::new().unwrap();
    let mut profile = Profile::new("Dens");
    profile.skip_intro(&g.game_data.career, &g.game_data.root, "PEUGOT", &mut g.rng);
    profile.stage = 1;
    g.profile = Some(profile);
    g.rng = ob_core::game_rng::GameRng(seed);
    let at = PLACES[0];
    g.explore(Some((Vec3::new(at[0], at[1], at[2]), at[3].to_radians()))).unwrap();
    let mut p = Player::new(g, 0.0);
    while !(matches!(p.g.mode, Mode::Explore) && p.g.sim.traffic.is_some()) {
        p.g.step_for_each(1.0 / 60.0, |_, _| Ok(())).unwrap();
    }
    place_on_route(&mut p, Some(&at), true);
    let bits = |v: Vec3| [v.x, v.y, v.z].map(f32::to_bits);
    let mut out = Vec::new();
    let (mut ticks, mut thought) = (0u64, None);
    while ticks < secs * 60 {
        if ticks % 4 == 0 && thought != Some(ticks) {
            thought = Some(ticks);
            let t = ticks as f32 / 60.0;
            unwedge(&mut p, t);
            let (d, tr) = (p.g.sim.drive.as_ref().unwrap(), p.g.sim.traffic.as_ref().unwrap());
            let f = (d.state.orientation * Vec3::X).truncate().normalize_or_zero();
            let at = d.state.position.truncate();
            let keys = p.bot.as_mut().unwrap().think(t, at, f, d.state.speed(), &traffic_cars(tr));
            set_keys(&mut p.g, keys);
        }
        p.g.step_for_each(1.0 / hz as f32, |g, _| {
            ticks += 1;
            if ticks % 60 == 0 {
                let mut v = vec![bits(g.sim.drive.as_ref().unwrap().state.position)];
                v.extend(g.sim.traffic.iter().flat_map(|t| &t.cars).map(|c| bits(c.state.position)));
                out.push((v, counts(g).map_or(0, |c| c.drawn300)));
            }
            Ok(())
        })
        .unwrap();
    }
    out
}

/// Free roam's traffic does not depend on the frame rate: with the same input at the same world ticks, the player and
/// every traffic car are at the same places to the bit at 30, 60, 144 and 200 fps.
#[test]
#[cfg_attr(not(ob_game), ignore = "needs NFSU2_ROOT (the player's own game files)")]
fn free_roam_traffic_is_the_same_at_every_frame_rate() {
    let secs = env_or("OB_TD_SAME_SECS", 60);
    let want = same_input(60, 7, secs);
    assert!(want.iter().any(|(_, near)| *near > 3), "traffic near the player");
    for hz in [30, 144, 200] {
        let got = same_input(hz, 7, secs);
        assert_eq!(got.len(), want.len());
        for (t, (a, b)) in want.iter().zip(&got).enumerate() {
            assert!(a == b, "{hz} fps: another traffic than at 60 fps from second {} on", t + 1);
        }
    }
}
