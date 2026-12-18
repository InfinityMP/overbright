//! The trials a verified-play server offers (#733, docs/developing/trials.md): time trials per route and car class,
//! and a daily run chosen from the date and the server's seed. Plain data and checks, no sockets: [`crate::verified`]
//! hands out attempts and takes the runs, the verify worker re-simulates them, [`crate::run_store`] keeps the boards.
//!
//! - A route is one of the game's own race tracks driven one way (`tt-<track>-<f|b>`, the run's `race=`): circuits,
//!   sprints and speedways that the Quick Race lists show, no drag, drift or street X track.
//! - A class is the game's own performance class of a stock car (`ob_operator::OperatorData::stock_cars`).
//! - The daily run of day `d` (days since 1970-01-01, UTC) is a route, a direction and a class picked by the SHA-256
//!   of the server's seed and `d`: the same on every start of the same server, different on another server.
//! - Weather is not part of a trial: a time trial's world has the game's own (`ob_world::setup::time_trial`); the world
//!   clock (time of day) is a trial's `clock` (None: the game's own), which the daily run does not change yet.

use ob_map::tools::map::sim::format::{Header, Line, SimMode};
use ob_net_proto::verified::{CarClass, MAX_CLASS_CARS, MAX_CLASSES, TrialInfo};
use sha2::{Digest, Sha256};

/// Seconds in a day.
pub const DAY_S: i64 = 86_400;

/// One trial: what a run of it must be.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TrialSpec {
    /// `tt-<track>-<f|b>.c<class>`, or `daily-<yyyymmdd>`.
    pub id: String,
    /// The run's `race=`: `tt-<track>-<f|b>`.
    pub route: String,
    pub track: u16,
    pub backward: bool,
    pub laps: u32,
    pub class: u8,
    /// The run's `clock=` (whole seconds); None: the game's own (no `clock=`).
    pub clock: Option<u32>,
    /// The run's `settings=` (empty: all native).
    pub settings: String,
    /// The daily run's day.
    pub day: Option<u32>,
}

/// The day of a Unix time (days since 1970-01-01, UTC).
pub fn day_of(unix: i64) -> u32 {
    unix.div_euclid(DAY_S).clamp(0, u32::MAX as i64) as u32
}

/// The civil date of a day (year, month, day; the proleptic Gregorian calendar).
pub fn ymd(day: u32) -> (i64, u32, u32) {
    // H. Hinnant's days-to-civil.
    let z = i64::from(day) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

/// The daily run's id of a day: `daily-<yyyymmdd>`.
pub fn daily_id(day: u32) -> String {
    let (y, m, d) = ymd(day);
    format!("daily-{y:04}{m:02}{d:02}")
}

/// The day of a daily run's id; None for any other id.
pub fn parse_daily_id(id: &str) -> Option<u32> {
    let rest = id.strip_prefix("daily-")?;
    if rest.len() != 8 || !rest.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (y, m, d): (i64, i64, i64) = (rest[..4].parse().ok()?, rest[4..6].parse().ok()?, rest[6..].parse().ok()?);
    // H. Hinnant's days-from-civil; a date that does not exist does not come back as itself.
    let y2 = if m <= 2 { y - 1 } else { y };
    let era = y2.div_euclid(400);
    let yoe = y2 - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let day = u32::try_from(era * 146_097 + doe - 719_468).ok()?;
    (daily_id(day) == id).then_some(day)
}

/// A time trial's id: `tt-<track>-<f|b>.c<class>`.
pub fn time_trial_id(track: u16, backward: bool, class: u8) -> String {
    format!("{}.c{class}", ob_operator::trial_id(track, backward))
}

/// What the server's trials are made of: the routes, the classes, the daily run's seed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Catalog {
    /// The routes (track, and whether it runs backward too), in the game's table order.
    pub routes: Vec<(u16, bool)>,
    /// The classes and their cars.
    pub classes: Vec<CarClass>,
    /// The daily run's seed (kept in the store, made once).
    pub seed: [u8; 32],
    /// Laps of every trial.
    pub laps: u32,
    /// The gameplay settings every trial is run under (empty: all native).
    pub settings: String,
}

/// Whether a track of the game's table is a time-trial route: shown in the Quick Race lists, not a drift, drag or
/// street X track, a race route of the circuit/sprint/speedway kinds (flag 0x10) with a length.
pub fn is_trial_track(t: &ob_map::frontend::career::Track) -> bool {
    (4000..5000).contains(&t.number)
        && !t.hidden
        && t.drift_kind == 0
        && t.length > 0
        && t.flags & 0x10 != 0
        && t.flags & (0x2 | 0x8 | 0x800) == 0
}

impl Catalog {
    /// The routes and classes of the operator's copy.
    pub fn from_operator(data: &ob_operator::OperatorData, seed: [u8; 32]) -> Catalog {
        let mut routes: Vec<(usize, u16, bool)> = data
            .tracks()
            .filter_map(|f| data.track(f.number))
            .filter(|t| is_trial_track(t))
            .map(|t| (t.order, t.number, t.reversible))
            .collect();
        routes.sort();
        let mut classes: Vec<CarClass> = Vec::new();
        for (car, class) in data.stock_cars() {
            let class = class.min(u8::MAX as usize) as u8;
            match classes.iter().position(|c| c.class == class) {
                Some(i) if classes[i].cars.len() < MAX_CLASS_CARS => classes[i].cars.push(car.into()),
                Some(_) => {}
                None if classes.len() < MAX_CLASSES => classes.push(CarClass { class, cars: vec![car.into()] }),
                None => {}
            }
        }
        classes.sort_by_key(|c| c.class);
        Catalog {
            routes: routes.into_iter().map(|(_, n, r)| (n, r)).collect(),
            classes,
            seed,
            laps: 1,
            settings: String::new(),
        }
    }

    fn spec(&self, track: u16, backward: bool, class: u8, day: Option<u32>) -> TrialSpec {
        TrialSpec {
            id: match day {
                Some(d) => daily_id(d),
                None => time_trial_id(track, backward, class),
            },
            route: ob_operator::trial_id(track, backward),
            track,
            backward,
            laps: self.laps,
            class,
            clock: None,
            settings: self.settings.clone(),
            day,
        }
    }

    /// Every time trial: each route, each direction it runs, each class.
    pub fn time_trials(&self) -> Vec<TrialSpec> {
        let mut out = Vec::new();
        for &(track, reversible) in &self.routes {
            for backward in [false, true] {
                if backward && !reversible {
                    continue;
                }
                for c in &self.classes {
                    out.push(self.spec(track, backward, c.class, None));
                }
            }
        }
        out
    }

    /// The daily run of `day`: the SHA-256 of the seed and the day picks a route, a direction (when the route runs
    /// both ways) and a class. None when there are no routes or classes.
    pub fn daily(&self, day: u32) -> Option<TrialSpec> {
        if self.routes.is_empty() || self.classes.is_empty() {
            return None;
        }
        let mut h = Sha256::new();
        h.update(b"overbright daily run v1\0");
        h.update(self.seed);
        h.update(day.to_le_bytes());
        let h: [u8; 32] = h.finalize().into();
        let pick = |i: usize, n: usize| (u64::from_le_bytes(h[i..i + 8].try_into().unwrap()) % n as u64) as usize;
        let (track, reversible) = self.routes[pick(0, self.routes.len())];
        let backward = reversible && h[8] & 1 == 1;
        let class = self.classes[pick(16, self.classes.len())].class;
        Some(self.spec(track, backward, class, Some(day)))
    }

    /// The trial of `id` that takes attempts on `today`: a time trial, or today's daily run.
    pub fn open(&self, id: &str, today: u32) -> Option<TrialSpec> {
        if let Some(d) = parse_daily_id(id) {
            return if d == today { self.daily(d) } else { None };
        }
        self.find(id)
    }

    /// The trial of `id` whatever its day (a past daily run's board and its runs still pending).
    pub fn find(&self, id: &str) -> Option<TrialSpec> {
        if let Some(d) = parse_daily_id(id) {
            return self.daily(d);
        }
        let (route, class) = id.rsplit_once(".c")?;
        let (track, backward) = ob_operator::parse_trial_id(route)?;
        let class: u8 = class.parse().ok().filter(|c: &u8| c.to_string() == class)?;
        let reversible = self.routes.iter().find(|r| r.0 == track)?.1;
        if (backward && !reversible) || !self.classes.iter().any(|c| c.class == class) {
            return None;
        }
        Some(self.spec(track, backward, class, None))
    }

    /// The trials on offer on `today`: the daily run first, then the time trials.
    pub fn list(&self, today: u32, attempt_ttl: i64) -> Vec<TrialInfo> {
        let mut out = Vec::new();
        if let Some(d) = self.daily(today) {
            out.push(self.info(&d, today, attempt_ttl));
        }
        out.extend(self.time_trials().iter().map(|t| self.info(t, today, attempt_ttl)));
        out
    }

    /// A trial as the list shows it.
    pub fn info(&self, t: &TrialSpec, _today: u32, _attempt_ttl: i64) -> TrialInfo {
        let (opens, closes) = match t.day {
            Some(d) => (i64::from(d) * DAY_S, (i64::from(d) + 1) * DAY_S),
            None => (0, 0),
        };
        TrialInfo {
            id: t.id.clone(),
            route: t.route.clone(),
            track: t.track,
            backward: t.backward,
            laps: t.laps,
            class: t.class,
            clock: t.clock,
            settings: t.settings.clone(),
            opens,
            closes,
            daily: t.day.is_some(),
        }
    }

    /// The class of a car (case as the game's table has it, compared without case), if it is a stock car of one.
    pub fn class_of(&self, car: &str) -> Option<u8> {
        self.classes.iter().find(|c| c.cars.iter().any(|n| n.eq_ignore_ascii_case(car))).map(|c| c.class)
    }
}

/// A run's header line read for the trial checks: the header, its attempt token and its portable-run keys.
pub struct RunHead {
    pub header: Header,
    pub attempt: Option<[u8; 32]>,
    pub keys: ob_verify::RunKeys,
}

/// Reads the first line of a run (the server's own look before it queues anything: only the header line is parsed).
pub fn read_head(body: &[u8]) -> Result<RunHead, String> {
    let end = body.iter().position(|&b| b == b'\n').unwrap_or(body.len()).min(64 << 10);
    let line = std::str::from_utf8(&body[..end]).map_err(|_| "the header is not text".to_string())?;
    let line = line.trim_end_matches('\r');
    let header = match Line::parse(line) {
        Ok(Some(Line::Header(h))) => h,
        _ => return Err("the first line is not a run header".into()),
    };
    let attempt = ob_net_proto::verified::attempt_of_header(line).map_err(String::from)?;
    let keys = ob_verify::RunKeys::of_header(line)?;
    Ok(RunHead { header, attempt, keys })
}

/// Whether a run's header is the trial `t` (the race, track, laps, a car of the class, the clock, the settings, inputs
/// carried): Err says what differs in plain words. Free-roam runs and races that are not time trials are refused
/// plainly here, before anything is queued.
pub fn check_head(cat: &Catalog, t: &TrialSpec, head: &RunHead) -> Result<(), String> {
    let h = &head.header;
    if h.mode == SimMode::World {
        return Err("a free-roam run: this server verifies time trials only".into());
    }
    if ob_operator::parse_trial_id(&h.race).is_none() {
        return Err("a race that is not a time trial: this server verifies time trials only".into());
    }
    if h.race != t.route || h.track != t.track {
        return Err(format!("the run drove {} and the trial is {}", clip(&h.race), t.route));
    }
    if h.laps != t.laps {
        return Err(format!("the run has {} laps and the trial {}", h.laps, t.laps));
    }
    if h.at.is_some() {
        return Err("the run starts at a spot, a time trial on the grid".into());
    }
    match cat.class_of(&h.car) {
        Some(c) if c == t.class => {}
        Some(c) => return Err(format!("the car {} is of class {c}, the trial is for class {}", clip(&h.car), t.class)),
        None => return Err(format!("the car `{}` is not a stock car of the game", clip(&h.car))),
    }
    if h.clock != t.clock.map(|c| c as f32) {
        return Err("the run starts at another world clock than the trial".into());
    }
    if head.keys.settings != t.settings {
        return Err(format!(
            "the run was recorded with other gameplay settings ({}) than the trial ({})",
            if head.keys.settings.is_empty() { "all native" } else { &head.keys.settings },
            if t.settings.is_empty() { "all native" } else { &t.settings }
        ));
    }
    if !head.keys.inputs {
        return Err("the run carries no inputs (a ghost): it cannot be re-simulated".into());
    }
    Ok(())
}

fn clip(s: &str) -> String {
    s.chars().take(40).collect()
}

/// The run's input lines (`I …`), in order.
pub fn input_lines(text: &str) -> Vec<&str> {
    text.lines().filter(|l| l.starts_with("I ")).map(|l| l.trim_end_matches('\r')).collect()
}

/// The SHA-256 of a run's inputs (its `I` lines, each with its newline): what decides its simulation. Two runs with
/// the same inputs are the same drive whatever their headers say.
pub fn inputs_hash(text: &str) -> [u8; 32] {
    let mut h = Sha256::new();
    for l in input_lines(text) {
        h.update(l.as_bytes());
        h.update(b"\n");
    }
    h.finalize().into()
}

/// The share of ticks whose inputs are the same in two runs (the same line at the same tick), of the longer run's
/// ticks: near 1 for a run copied and changed a little, far below for two drivers.
pub fn same_inputs(a: &[&str], b: &[&str]) -> f64 {
    let n = a.len().max(b.len());
    if n == 0 {
        return 0.0;
    }
    a.iter().zip(b).filter(|(x, y)| x == y).count() as f64 / n as f64
}

/// A verified run's ghost: its run file without the inputs (`I`), the state hashes (`H`) and the AI channel (`A`),
/// `inputs=0`, no `attempt=`, no `hash=` (the state hashes it promised are gone) and the plain `ob.run/1.0` schema in
/// its header, so the file reads as a complete run as it is. The positions, events and results stay (the cars keep
/// their drive fields): the game draws them, and a ghost re-simulates for nobody (no inputs: a ghost only).
pub fn ghost_of(text: &str) -> String {
    let mut out = String::with_capacity(text.len() / 2);
    for (i, l) in text.lines().enumerate() {
        if i == 0 {
            let words: Vec<&str> = l
                .split(' ')
                .filter(|w| !w.starts_with("attempt=") && !w.starts_with("hash="))
                .map(|w| match w {
                    _ if w.starts_with("inputs=") => "inputs=0",
                    _ if w.starts_with("schema=") => "schema=ob.run/1.0",
                    _ => w,
                })
                .collect();
            out.push_str(&words.join(" "));
            out.push('\n');
            continue;
        }
        if l.starts_with("I ") || l.starts_with("H ") || l.starts_with("A ") {
            continue;
        }
        out.push_str(l);
        out.push('\n');
    }
    out
}

/// Limits and times of the trials.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct TrialsConfig {
    /// How long a time trial's attempt may wait for its run (seconds).
    pub attempt_ttl: i64,
    /// How long after its day a daily run's attempt is still taken (seconds): a run started before midnight.
    pub daily_grace: i64,
    /// Attempts one key may start: a burst, then this many an hour.
    pub attempt_burst: u32,
    pub attempts_per_hour: u32,
    /// Attempts one key may hold open (unused and in time).
    pub max_open_attempts: u64,
    /// A run whose inputs match an earlier verified run of another player on at least this share of its ticks is
    /// refused as a copy.
    pub copy_share: f64,
    /// The earlier verified runs of the trial a new run is compared with (the best first).
    pub copy_compare: usize,
    /// Ghost bytes one key may fetch an hour.
    pub ghost_bytes_per_hour: u64,
}

impl Default for TrialsConfig {
    fn default() -> Self {
        Self {
            attempt_ttl: DAY_S,
            daily_grace: 15 * 60,
            attempt_burst: 20,
            attempts_per_hour: 120,
            max_open_attempts: 50,
            copy_share: 0.9,
            copy_compare: 50,
            ghost_bytes_per_hour: 512 * 1024 * 1024,
        }
    }
}

impl TrialsConfig {
    /// When an attempt at `t` taken at `now` ends.
    pub fn expires(&self, t: &TrialSpec, now: i64) -> i64 {
        match t.day {
            Some(d) => (i64::from(d) + 1) * DAY_S + self.daily_grace,
            None => now + self.attempt_ttl,
        }
    }
}

/// A small catalog for tests without game files.
#[cfg(test)]
pub(crate) fn sample_catalog() -> Catalog {
    tests::cat()
}

#[cfg(test)]
mod tests {
    use super::*;

    pub(super) fn cat() -> Catalog {
        Catalog {
            routes: vec![(4001, true), (4105, true), (4701, true), (4301, false)],
            classes: vec![
                CarClass { class: 2, cars: vec!["RX8".into(), "350Z".into()] },
                CarClass { class: 3, cars: vec!["240SX".into(), "PEUGOT".into()] },
            ],
            seed: [7; 32],
            laps: 1,
            settings: String::new(),
        }
    }

    #[test]
    fn days_and_their_ids() {
        assert_eq!(ymd(0), (1970, 1, 1));
        assert_eq!(ymd(20_438), (2025, 12, 16));
        assert_eq!(daily_id(20_803), "daily-20261216");
        for d in [0, 59, 60, 365, 11_016, 20_803, 2_932_000] {
            assert_eq!(parse_daily_id(&daily_id(d)), Some(d), "{d}");
        }
        for bad in ["daily-2026121", "daily-20261316", "daily-2026-12-1", "daily-20260230", "x", "daily-+0261216"] {
            assert_eq!(parse_daily_id(bad), None, "{bad}");
        }
        assert_eq!(day_of(-1), 0);
        assert_eq!(day_of(20_803 * DAY_S + 86_399), 20_803);
    }

    #[test]
    fn the_daily_run_is_fixed_by_the_date_and_the_seed() {
        let c = cat();
        let a = c.daily(20_803).unwrap();
        assert_eq!(a, c.daily(20_803).unwrap(), "the same day, the same run");
        assert_eq!(a.id, "daily-20261216");
        assert_eq!(a.day, Some(20_803));
        // Over a few months every route and both classes come up, and another seed gives other days.
        let days: Vec<TrialSpec> = (20_000..20_120).map(|d| c.daily(d).unwrap()).collect();
        for &(t, _) in &c.routes {
            assert!(days.iter().any(|s| s.track == t), "track {t}");
        }
        assert!(days.iter().any(|s| s.class == 2) && days.iter().any(|s| s.class == 3));
        assert!(days.iter().any(|s| s.backward) && days.iter().any(|s| !s.backward));
        assert!(days.iter().all(|s| !(s.track == 4301 && s.backward)), "a one-way track is never driven backward");
        let other = Catalog { seed: [8; 32], ..cat() };
        assert!((20_000..20_120).any(|d| other.daily(d).unwrap().route != c.daily(d).unwrap().route));
        // Only today's daily run takes attempts; any day's is found for its board.
        assert_eq!(c.open("daily-20261216", 20_803), Some(a.clone()));
        assert_eq!(c.open("daily-20261216", 20_804), None);
        assert_eq!(c.find("daily-20261216"), Some(a));
    }

    #[test]
    fn time_trial_ids_name_a_route_direction_and_class_of_the_catalog() {
        let c = cat();
        assert_eq!(c.time_trials().len(), (3 * 2 + 1) * 2);
        let t = c.find("tt-4701-b.c2").unwrap();
        assert_eq!((t.track, t.backward, t.class, t.route.as_str()), (4701, true, 2, "tt-4701-b"));
        for bad in ["tt-4701-b", "tt-4701-b.c4", "tt-4301-b.c2", "tt-9999-f.c2", "tt-4701-b.c02", "tt-4701-b.c", ""] {
            assert_eq!(c.find(bad), None, "{bad}");
        }
        assert_eq!(c.list(20_803, DAY_S).len(), 15);
        assert!(c.list(20_803, DAY_S)[0].daily);
        assert_eq!(c.class_of("240sx"), Some(3));
        assert_eq!(c.class_of("TAXI"), None);
    }

    fn head(line: &str) -> RunHead {
        read_head(format!("{line}\nEND\n").as_bytes()).unwrap()
    }

    #[test]
    fn a_header_is_checked_against_its_trial() {
        let c = cat();
        let t = c.find("tt-4701-f.c3").unwrap();
        let ok = "OBSIM 1 schema=ob.run/1.2 mode=race seed=5 race=tt-4701-f track=4701 laps=1 car=240SX math=1 build=0.12.0 inputs=1";
        let h = head(ok);
        assert_eq!(check_head(&c, &t, &h), Ok(()), "{:?}", h.header);
        let words = |from: &str, to: &str| check_head(&c, &t, &head(&ok.replace(from, to))).unwrap_err();
        assert!(words("mode=race", "mode=world").contains("free-roam"));
        assert!(words("race=tt-4701-f", "race=custom1").contains("not a time trial"));
        assert!(words("race=tt-4701-f track=4701", "race=tt-4702-f track=4702").contains("tt-4702-f"));
        assert!(words("laps=1", "laps=3").contains("3 laps"));
        assert!(words("car=240SX", "car=RX8").contains("class 2"));
        assert!(words("car=240SX", "car=TAXI").contains("not a stock car"));
        assert!(words(" inputs=1", " settings=free-purge inputs=1").contains("free-purge"));
        assert!(words(" inputs=1", " inputs=0").contains("no inputs"));
        assert!(words("laps=1", "laps=1 clock=600").contains("world clock"));
        // The attempt token: read when well formed, refused when not.
        let tok = [0xA5u8; 32];
        let with = format!("{ok} {}", ob_net_proto::verified::attempt_word(&tok));
        assert_eq!(head(&with).attempt, Some(tok));
        assert!(read_head(format!("{ok} attempt=12\n").as_bytes()).is_err());
        assert!(read_head(b"not a run").is_err());
    }

    /// Whatever a stranger's header holds, reading and checking it ends in a word, never a panic.
    #[test]
    fn hostile_headers_never_panic() {
        let c = cat();
        let t = c.find("tt-4701-f.c3").unwrap();
        let ok = b"OBSIM 1 schema=ob.run/1.2 mode=race seed=5 race=tt-4701-f track=4701 laps=1 car=240SX math=1 build=0.12.0 inputs=1 attempt=0000000000000000000000000000000000000000000000000000000000000000\nEND\n";
        let mut x = 0x9E37_79B9_7F4A_7C15u64;
        let mut next = || {
            x ^= x << 13;
            x ^= x >> 7;
            x ^= x << 17;
            x
        };
        for i in 0..20_000 {
            let mut b = ok.to_vec();
            if i % 4 == 0 {
                b = (0..next() % 300).map(|_| next() as u8).collect();
            } else {
                for _ in 0..1 + next() % 4 {
                    let at = (next() % b.len() as u64) as usize;
                    b[at] = match next() % 4 {
                        0 => b' ',
                        1 => b'=',
                        2 => b"0123456789abcdefz"[(next() % 17) as usize],
                        _ => next() as u8,
                    };
                }
                b.truncate((next() % (b.len() as u64 + 1)) as usize);
            }
            if let Ok(h) = read_head(&b) {
                let _ = check_head(&c, &t, &h);
            }
            let _ = ghost_of(&String::from_utf8_lossy(&b));
        }
    }

    #[test]
    fn a_ghost_keeps_the_positions_and_loses_the_inputs() {
        let run = "OBSIM 1 race=tt-4701-f inputs=1 attempt=00\nC 0 P 240SX\nI 0 0.016 1 0 0 0\nF 0 0.016 0 1 2 3\nH 0 abc def\nE 5 0 finish\nR 1 P 0 12.5\nEND finish\n";
        let g = ghost_of(run);
        assert_eq!(
            g,
            "OBSIM 1 race=tt-4701-f inputs=0\nC 0 P 240SX\nF 0 0.016 0 1 2 3\nE 5 0 finish\nR 1 P 0 12.5\nEND finish\n"
        );
        assert_eq!(inputs_hash(&g), inputs_hash(""));
        let a = ["I 0 a", "I 1 b", "I 2 c", "I 3 d"];
        let b = ["I 0 a", "I 1 b", "I 2 x", "I 3 d", "I 4 e"];
        assert!((same_inputs(&a, &b) - 0.6).abs() < 1e-9);
        assert_eq!(same_inputs(&[], &[]), 0.0);
    }

    /// A run as the game records a trial (schema 1.2: inputs, drive fields, a state hash every tick), of `ticks` ticks.
    fn recorded_run(ticks: u64) -> String {
        use ob_map::tools::map::sim::format::{CarInfo, CarKind, CarLook, CarSample, Drive, Frame, Input, StateHash};
        let mut o = vec![Line::Header(Header {
            version: 1,
            schema: "ob.run/1.2".into(),
            race: "tt-4701-f".into(),
            track: 4701,
            hash_every: 1,
            car: "240SX".into(),
            ..Default::default()
        })];
        o.push(Line::Car(CarInfo { id: 0, kind: CarKind::Player, name: "Ann".into() }));
        o.push(Line::Look(CarLook { id: 0, model: "240SX".into(), camber_bits: 0, parts: vec![] }));
        let mut text: String = o.iter().map(|l| l.write() + "\n").collect();
        // The words the game adds to the header of a trial's run (`Attempt::header_words`).
        text = text.replacen('\n', " build=0.12.0 rules=1 inputs=1 attempt=00\n", 1);
        let mut hash = StateHash::default();
        for t in 0..ticks {
            let car = CarSample {
                id: 0,
                kind: CarKind::Player,
                position: glam::Vec3::new(t as f32, 0.0, 0.0),
                rotation: glam::Quat::IDENTITY,
                speed: 10.0,
                lap: 0,
                checkpoint: 0,
                place: 1,
                wheels: Some(Default::default()),
                drive: Some(Drive { gear: 2, rpm: 4000.0, throttle: 1.0, ..Default::default() }),
            };
            let input = Input { tick: t, dt: 1.0 / 60.0, throttle: 1.0, ..Default::default() };
            text.push_str(&(Line::Input(input).write() + "\n"));
            text.push_str(&(Line::Frame(Frame { tick: t, time: t as f32 / 60.0, cars: vec![car] }).write() + "\n"));
            hash.tick(t);
            text.push_str(&(Line::Hash { tick: t, hash, root: None }.write() + "\n"));
        }
        text.push_str("END finish\n");
        text
    }

    #[test]
    fn a_ghost_reads_as_a_complete_run_as_the_server_stores_it() {
        use ob_map::tools::map::sim::complete::check_complete;
        let run = recorded_run(4);
        check_complete(&run).expect("the recorded run itself is complete");
        let g = ghost_of(&run);
        let head = g.lines().next().unwrap();
        assert!(!head.contains("hash="), "{head}");
        assert!(head.contains("schema=ob.run/1.0") && head.contains("inputs=0"), "{head}");
        let info = check_complete(&g).unwrap_or_else(|e| panic!("the ghost is refused: {e}\n{g}"));
        assert_eq!((info.frames, info.inputs), (4, false));
        assert!(ob_map::tools::map::sim::ghost::GhostRun::read(&g).is_ok());
    }
}
