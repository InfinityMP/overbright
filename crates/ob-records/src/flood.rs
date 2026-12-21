//! Flooding: the rule every Infinity game server keeps against players who send far more than play does.
//!
//! Every request a player makes, on the records server, the meeting server and the relay's control messages alike,
//! comes out of one token bucket per player: [`BURST`] at once, refilled at [`REFILL_PER_SEC`]. Requests from a player
//! not signed in count by address, and an address a player was signed in from lately counts as that player. The relayed
//! game itself is not counted here: each relay channel keeps its own byte budget (`ob_server::RelayConfig`).
//!
//! A player is flooding when their bucket has stayed empty for [`SUSTAINED`]: a burst that empties it and stops is
//! play (normal play averages 1 or 2 requests a second, bursts of 10 to 17, about 70 in the second after connecting).
//! The episode ends when the bucket is back above [`ENDS_ABOVE`].
//!
//! - [`Mode::Watch`] (the default) logs one line when an episode starts and one when it ends, and refuses nothing.
//! - [`Mode::Enforce`] refuses requests over the budget, and when the flooding is sustained puts the player out:
//!   their connections end, and requests and sign-ins are refused for 10 minutes (strike 1), an hour (strike 2) or a
//!   day (strike 3 and on, for staff to look at). Strikes count within a day and are kept in memory only.
use std::collections::HashMap;
use std::fmt::Write as _;
use std::net::IpAddr;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{Duration, Instant};

/// Requests a player may make at once.
pub const BURST: f64 = 300.0;
/// Requests a second the bucket refills by.
pub const REFILL_PER_SEC: f64 = 10.0;
/// How long the bucket must stay empty before it is flooding.
pub const SUSTAINED: Duration = Duration::from_secs(30);
/// An episode ends when the bucket is back above this.
pub const ENDS_ABOVE: f64 = 150.0;
/// A bucket back to this many (a second's pause) is not "staying empty" any more: its clock starts again.
const NOT_EMPTY: f64 = REFILL_PER_SEC;
/// How long an address counts as the player last signed in from it.
const LINK: Duration = Duration::from_secs(600);
/// Strikes count within this long.
const STRIKES_LAST: Duration = Duration::from_secs(24 * 3600);
/// The time out for strike 1, 2, and 3 and on.
const TIMEOUTS: [Duration; 3] = [Duration::from_secs(600), Duration::from_secs(3600), Duration::from_secs(24 * 3600)];
/// Buckets kept at most (a full bucket is forgotten: it is the same as none).
const MAX_METERS: usize = 100_000;

/// What the rule does: the setting `--flood` / `OVERBRIGHT_FLOOD`.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    /// Nothing counted.
    Off,
    /// Log only.
    #[default]
    Watch,
    /// Refuse, kick and time out.
    Enforce,
}

impl std::str::FromStr for Mode {
    type Err = ();
    fn from_str(s: &str) -> Result<Mode, ()> {
        match s.trim().to_ascii_lowercase().as_str() {
            "off" => Ok(Mode::Off),
            "watch" => Ok(Mode::Watch),
            "enforce" => Ok(Mode::Enforce),
            _ => Err(()),
        }
    }
}

impl std::fmt::Display for Mode {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Mode::Off => "off",
            Mode::Watch => "watch",
            Mode::Enforce => "enforce",
        })
    }
}

/// What to do with one request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Verdict {
    Pass,
    /// Over the budget (enforce only): refuse this one.
    Refuse,
    /// The player is out for this many more seconds (enforce only): refuse, and end their connections.
    Out { secs: u64 },
}

/// The words a player who is out is shown.
pub fn out_message(secs: u64) -> String {
    let when = match secs {
        0..=60 => "a minute".to_string(),
        61..=3599 => format!("{} minutes", secs.div_ceil(60)),
        3600..=7199 => "an hour".to_string(),
        _ => format!("{} hours", secs.div_ceil(3600)),
    };
    format!("Removed for flooding the server with requests. You can play online again in {when}.")
}

#[derive(Clone, Debug, PartialEq, Eq, Hash)]
enum Key {
    Player(String),
    Addr(IpAddr),
}

struct Meter {
    tokens: f64,
    at: u64,
    /// The name it was last signed in with, and the address it last came from.
    name: Option<String>,
    addr: Option<IpAddr>,
    /// Since when the bucket has been empty, and what came in since then.
    empty_since: Option<u64>,
    last_call: u64,
    calls: u64,
    kinds: HashMap<&'static str, u64>,
    flooding: bool,
}

impl Meter {
    fn grown(&self, now: u64) -> f64 {
        (self.tokens + now.saturating_sub(self.at) as f64 * REFILL_PER_SEC / 1e6).min(BURST)
    }

    fn reset(&mut self) {
        self.empty_since = None;
        self.calls = 0;
        self.kinds.clear();
        self.flooding = false;
    }

    /// `player=… address=… seconds=… calls=… rate=… busiest=…`
    fn numbers(&self) -> String {
        let secs = self.empty_since.map_or(0, |t| self.last_call.saturating_sub(t)) as f64 / 1e6;
        let mut kinds: Vec<_> = self.kinds.iter().collect();
        kinds.sort_by(|a, b| b.1.cmp(a.1).then(a.0.cmp(b.0)));
        let busiest: Vec<String> = kinds.iter().take(3).map(|(k, n)| format!("{k}:{n}")).collect();
        let mut s = String::new();
        let _ = write!(
            s,
            "player={} address={} seconds={secs:.0} calls={} rate={:.1}/s busiest={}",
            self.name.as_deref().unwrap_or("-"),
            self.addr.map_or("-".into(), |a| a.to_string()),
            self.calls,
            if secs > 0.0 { self.calls as f64 / secs } else { 0.0 },
            if busiest.is_empty() { "-".into() } else { busiest.join(",") },
        );
        s
    }
}

#[derive(Default)]
struct Inner {
    meters: HashMap<Key, Meter>,
    /// Address to (player, when last seen signed in from it).
    links: HashMap<IpAddr, (String, u64)>,
    strikes: HashMap<Key, Vec<u64>>,
    /// Player or address to when its time out ends.
    out: HashMap<Key, u64>,
    #[cfg(test)]
    said: Vec<String>,
}

impl Inner {
    fn say(&mut self, warn: bool, line: String) {
        if warn {
            log::warn!("{line}");
        } else {
            log::info!("{line}");
        }
        #[cfg(test)]
        self.said.push(line);
    }

    fn linked(&self, a: IpAddr, now: u64) -> Option<&String> {
        self.links.get(&a).filter(|(_, at)| now.saturating_sub(*at) < LINK.as_micros() as u64).map(|(n, _)| n)
    }

    fn key(&self, name: Option<&str>, addr: Option<IpAddr>, now: u64) -> Option<Key> {
        match (name, addr) {
            (Some(n), _) => Some(Key::Player(n.to_lowercase())),
            (None, Some(a)) => Some(self.linked(a, now).map_or(Key::Addr(a), |n| Key::Player(n.clone()))),
            (None, None) => None,
        }
    }

    /// Seconds left of the time out that covers `key` or `addr`.
    fn out_left(&self, key: Option<&Key>, addr: Option<IpAddr>, now: u64) -> Option<u64> {
        let end = |k: &Key| self.out.get(k).copied().filter(|end| *end > now);
        let ends = [key.and_then(end), addr.and_then(|a| end(&Key::Addr(a)))];
        ends.into_iter().flatten().max().map(|end| (end - now).div_ceil(1_000_000))
    }
}

/// The rule's state, shared by the records server and the meeting server.
pub struct Flood {
    mode: Mode,
    origin: Instant,
    inner: Mutex<Inner>,
}

impl Flood {
    pub fn new(mode: Mode) -> Arc<Flood> {
        Arc::new(Flood { mode, origin: Instant::now(), inner: Mutex::default() })
    }

    pub fn mode(&self) -> Mode {
        self.mode
    }

    fn now(&self) -> u64 {
        self.origin.elapsed().as_micros() as u64
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Counts one request of `kind`, from player `name` (signed in) and/or address `addr`.
    pub fn request(&self, name: Option<&str>, addr: Option<IpAddr>, kind: &'static str) -> Verdict {
        self.request_at(name, addr, kind, self.now())
    }

    /// Whether the player at `addr` is out: the words to show them.
    pub fn out_at(&self, addr: IpAddr) -> Option<String> {
        if self.mode != Mode::Enforce {
            return None;
        }
        let (now, addr) = (self.now(), addr.to_canonical());
        let inner = self.lock();
        let key = inner.key(None, Some(addr), now);
        inner.out_left(key.as_ref(), Some(addr), now).map(out_message)
    }

    /// Ends the episodes of buckets that have refilled, and forgets what is over. Call it every second or so.
    pub fn sweep(&self) {
        self.sweep_at(self.now())
    }

    /// Sweeps every second on a thread of its own, while `self` lives.
    pub fn watch(self: &Arc<Flood>) {
        if self.mode == Mode::Off {
            return;
        }
        let me = Arc::downgrade(self);
        std::thread::spawn(move || {
            while let Some(f) = me.upgrade() {
                f.sweep();
                drop(f);
                std::thread::sleep(Duration::from_secs(1));
            }
        });
    }

    fn request_at(&self, name: Option<&str>, addr: Option<IpAddr>, kind: &'static str, now: u64) -> Verdict {
        if self.mode == Mode::Off {
            return Verdict::Pass;
        }
        let addr = addr.map(|a| a.to_canonical());
        let mut inner = self.lock();
        if let (Some(n), Some(a)) = (name, addr) {
            inner.links.insert(a, (n.to_lowercase(), now));
        }
        let Some(key) = inner.key(name, addr, now) else { return Verdict::Pass };
        if self.mode == Mode::Enforce
            && let Some(secs) = inner.out_left(Some(&key), addr, now)
        {
            return Verdict::Out { secs };
        }
        if inner.meters.len() >= MAX_METERS && !inner.meters.contains_key(&key) {
            inner.meters.retain(|_, m| m.flooding || m.grown(now) < BURST);
            if inner.meters.len() >= MAX_METERS {
                // Full of buckets in use (a flood from very many addresses): this one is not counted.
                return Verdict::Pass;
            }
        }
        let m = inner.meters.entry(key.clone()).or_insert_with(|| Meter {
            tokens: BURST,
            at: now,
            name: None,
            addr: None,
            empty_since: None,
            last_call: now,
            calls: 0,
            kinds: HashMap::new(),
            flooding: false,
        });
        if let Some(n) = name {
            m.name = Some(n.into());
        }
        if addr.is_some() {
            m.addr = addr;
        }
        // Requests handled on several threads may come in a little out of order: the bucket's clock only goes on.
        let now = now.max(m.at);
        m.tokens = m.grown(now);
        m.at = now;
        let mut ended = None;
        if m.flooding && m.tokens > ENDS_ABOVE {
            ended = Some(m.numbers());
            m.reset();
        } else if !m.flooding && m.empty_since.is_some() && m.tokens >= NOT_EMPTY {
            m.reset();
        }
        let had = m.tokens >= 1.0;
        if had {
            m.tokens -= 1.0;
        }
        if m.tokens < 1.0 && m.empty_since.is_none() {
            m.empty_since = Some(now);
        }
        if m.empty_since.is_some() {
            m.calls += 1;
            *m.kinds.entry(kind).or_default() += 1;
            m.last_call = now;
        }
        let started = !m.flooding && m.empty_since.is_some_and(|t| now - t >= SUSTAINED.as_micros() as u64);
        let numbers = started.then(|| m.numbers());
        if started {
            m.flooding = true;
        }
        if let Some(n) = ended {
            inner.say(false, format!("flooding ended: {n}"));
        }
        let Some(n) = numbers else {
            return if self.mode == Mode::Enforce && !had { Verdict::Refuse } else { Verdict::Pass };
        };
        if self.mode == Mode::Watch {
            inner.say(true, format!("flooding (watch only): would kick {n}"));
            return Verdict::Pass;
        }
        // Enforce: a strike, and the player out for its time.
        let day = STRIKES_LAST.as_micros() as u64;
        let strikes = inner.strikes.entry(key.clone()).or_default();
        strikes.retain(|t| now.saturating_sub(*t) < day);
        strikes.push(now);
        let strike = strikes.len();
        let out = TIMEOUTS[(strike - 1).min(TIMEOUTS.len() - 1)];
        let end = now + out.as_micros() as u64;
        inner.out.insert(key.clone(), end);
        // The addresses the player came from lately are out with them (the meeting server knows addresses only).
        let link = LINK.as_micros() as u64;
        let mut addrs: Vec<IpAddr> = addr.into_iter().collect();
        if let Key::Player(p) = &key {
            addrs.extend(inner.links.iter().filter(|(_, (n, at))| n == p && now - at < link).map(|(a, _)| *a));
        }
        for a in addrs {
            inner.out.insert(Key::Addr(a), end);
        }
        let review = if strike >= TIMEOUTS.len() { " (for staff review)" } else { "" };
        inner.say(true, format!("flooding: kicked {n} strike={strike} out={}s{review}", out.as_secs()));
        Verdict::Out { secs: out.as_secs() }
    }

    fn sweep_at(&self, now: u64) {
        let mut inner = self.lock();
        let mut ended = Vec::new();
        inner.meters.retain(|_, m| {
            let grown = m.grown(now);
            if m.flooding && grown > ENDS_ABOVE {
                ended.push(m.numbers());
                m.reset();
            }
            m.flooding || grown < BURST
        });
        for n in ended {
            inner.say(false, format!("flooding ended: {n}"));
        }
        let (link, day) = (LINK.as_micros() as u64, STRIKES_LAST.as_micros() as u64);
        inner.links.retain(|_, (_, at)| now.saturating_sub(*at) < link);
        inner.out.retain(|_, end| *end > now);
        inner.strikes.retain(|_, s| {
            s.retain(|t| now.saturating_sub(*t) < day);
            !s.is_empty()
        });
    }

    #[cfg(test)]
    fn said(&self) -> Vec<String> {
        std::mem::take(&mut self.lock().said)
    }
}

impl ob_server::RvGate for Flood {
    fn request(&self, ip: IpAddr, kind: &'static str) -> ob_server::RvGateSays {
        match Flood::request(self, None, Some(ip), kind) {
            Verdict::Pass => ob_server::RvGateSays::Pass,
            Verdict::Refuse => ob_server::RvGateSays::Refuse,
            Verdict::Out { secs } => ob_server::RvGateSays::Out(out_message(secs)),
        }
    }

    fn out(&self, ip: IpAddr) -> Option<String> {
        self.out_at(ip)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const S: u64 = 1_000_000;

    fn ip(n: u8) -> Option<IpAddr> {
        Some(IpAddr::from([203, 0, 113, n]))
    }

    /// `rate` requests a second from `from` (player `name` or none), from `start` for `secs`: the verdicts.
    fn send(f: &Flood, name: Option<&str>, from: u8, kind: &'static str, rate: u64, start: u64, secs: u64) -> Vec<Verdict> {
        (0..rate * secs).map(|i| f.request_at(name, ip(from), kind, start + i * S / rate)).collect()
    }

    #[test]
    fn play_with_its_bursts_never_floods() {
        let f = Flood::new(Mode::Enforce);
        // 70 in the first second after connecting, then 2 a second with a burst of 17 a second for 20 s every minute.
        let mut v = send(&f, Some("ann"), 1, "events", 70, 0, 1);
        for minute in 0..30 {
            let at = S + minute * 60 * S;
            v.extend(send(&f, Some("ann"), 1, "board", 17, at, 20));
            v.extend(send(&f, Some("ann"), 1, "events", 2, at + 20 * S, 40));
        }
        assert!(v.iter().all(|v| *v == Verdict::Pass));
        assert!(f.said().is_empty());
    }

    #[test]
    fn a_burst_that_empties_the_bucket_and_stops_is_not_flooding() {
        let f = Flood::new(Mode::Watch);
        // 400 in two seconds empties it; then quiet.
        send(&f, None, 1, "lookup", 200, 0, 2);
        send(&f, None, 1, "lookup", 1, 3 * S, 60);
        f.sweep_at(70 * S);
        assert!(f.said().is_empty());
    }

    #[test]
    fn watch_logs_a_sustained_flood_once_and_its_end_and_refuses_nothing() {
        let f = Flood::new(Mode::Watch);
        // 15 a second: 300 last 60 s (5 a second more than the refill), then 30 s empty.
        let v = send(&f, Some("Bob"), 2, "events", 15, 0, 120);
        assert!(v.iter().all(|v| *v == Verdict::Pass));
        let said = f.said();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("flooding (watch only): would kick player=Bob address=203.0.113.2 seconds=30 "), "{}", said[0]);
        assert!(said[0].contains("rate=15.0/s busiest=events:"), "{}", said[0]);
        // It stops: back above 150 in 15 s.
        f.sweep_at(130 * S);
        assert!(f.said().is_empty(), "not yet above 150");
        f.sweep_at(136 * S);
        let said = f.said();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].starts_with("flooding ended: player=Bob address=203.0.113.2 seconds=60 calls=9"), "{}", said[0]);
    }

    #[test]
    fn the_three_busiest_kinds_are_named() {
        let f = Flood::new(Mode::Watch);
        for s in 0..100 {
            let t = s * S;
            send(&f, None, 3, "lookup", 8, t, 1);
            send(&f, None, 3, "register", 4, t + S / 3, 1);
            send(&f, None, 3, "meet", 2, t + S / 2, 1);
            send(&f, None, 3, "relay", 1, t + 2 * S / 3, 1);
        }
        let said = f.said();
        assert_eq!(said.len(), 1, "{said:?}");
        assert!(said[0].contains("player=- address=203.0.113.3"), "{}", said[0]);
        let busiest = said[0].split("busiest=").nth(1).unwrap();
        let names: Vec<&str> = busiest.split(',').map(|k| k.split(':').next().unwrap()).collect();
        assert_eq!(names, ["lookup", "register", "meet"]);
    }

    #[test]
    fn enforce_refuses_over_the_budget_then_kicks_with_growing_time_outs() {
        let f = Flood::new(Mode::Enforce);
        let v = send(&f, Some("Cat"), 4, "events", 39, 0, 60);
        let first_refused = v.iter().position(|v| *v == Verdict::Refuse).expect("refused once empty");
        // 300 at once, refilled at 10 a second, against 39 a second: empty after about 10 s.
        assert!((380..420).contains(&first_refused), "{first_refused}");
        let kicked = v.iter().position(|v| matches!(v, Verdict::Out { .. })).expect("kicked");
        assert_eq!(v[kicked], Verdict::Out { secs: 600 });
        assert!(f.said().iter().any(|l| l.starts_with("flooding: kicked player=Cat") && l.ends_with("strike=1 out=600s")));
        // Out: by name and by address, on the meeting server too.
        let t = 61 * S;
        let Verdict::Out { secs } = f.request_at(Some("cat"), ip(9), "events", t) else { panic!("not out by name") };
        let left = 600 - 61 + kicked as u64 / 39;
        assert!((left..=left + 1).contains(&secs), "{secs}");
        assert!(matches!(f.request_at(None, ip(4), "lookup", t), Verdict::Out { .. }));
        // After 10 minutes it is over; the next sustained flood is strike 2, an hour, then 3, a day.
        let back = 11 * 60 * S;
        let v = send(&f, Some("Cat"), 4, "events", 39, back, 60);
        assert!(v.contains(&Verdict::Out { secs: 3600 }));
        let back = back + 61 * 60 * S;
        let v = send(&f, Some("Cat"), 4, "events", 39, back, 60);
        assert!(v.contains(&Verdict::Out { secs: 86400 }));
        assert!(f.said().iter().any(|l| l.ends_with("strike=3 out=86400s (for staff review)")));
    }

    #[test]
    fn strikes_older_than_a_day_do_not_count() {
        let f = Flood::new(Mode::Enforce);
        send(&f, Some("Dan"), 5, "events", 39, 0, 60);
        let v = send(&f, Some("Dan"), 5, "events", 39, 25 * 3600 * S, 60);
        assert!(v.contains(&Verdict::Out { secs: 600 }));
    }

    #[test]
    fn the_meeting_server_counts_a_signed_in_players_address_as_them() {
        let f = Flood::new(Mode::Enforce);
        assert_eq!(f.request_at(Some("Eve"), ip(6), "events", 0), Verdict::Pass);
        // The meeting server's requests from that address and the records server's add up in one bucket.
        let mut v = Vec::new();
        for i in 0..60 * 30 {
            let t = S + i * S / 30;
            v.push(f.request_at(if i % 2 == 0 { Some("Eve") } else { None }, ip(6), "x", t));
        }
        assert!(v.iter().any(|v| matches!(v, Verdict::Out { .. })), "30 a second in all floods");
        // Another address is someone else.
        assert_eq!(f.request_at(None, ip(7), "lookup", 62 * S), Verdict::Pass);
    }

    #[test]
    fn off_counts_nothing_and_watch_never_puts_anyone_out() {
        for mode in [Mode::Off, Mode::Watch] {
            let f = Flood::new(mode);
            let v = send(&f, None, 8, "lookup", 100, 0, 100);
            assert!(v.iter().all(|v| *v == Verdict::Pass));
            assert_eq!(f.out_at(ip(8).unwrap()), None);
            if mode == Mode::Off {
                assert!(f.said().is_empty());
            }
        }
    }

    #[test]
    fn the_message_says_why_and_for_how_long() {
        assert_eq!(
            out_message(600),
            "Removed for flooding the server with requests. You can play online again in 10 minutes."
        );
        assert!(out_message(3600).ends_with("in an hour."));
        assert!(out_message(86400).ends_with("in 24 hours."));
        assert_eq!("Enforce".parse(), Ok(Mode::Enforce));
        assert!("loud".parse::<Mode>().is_err());
    }
}
