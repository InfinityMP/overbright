//! What a game tells the records server (crates/ob-records): every race with its laps, every visit to a lobby. Both
//! sides use the types here.
//!
//! The game's side is a [`Sender`]: a queue kept in a file until the server has taken it, so a race survives a lost
//! connection and the end of the game. An event carries an id of its own, and the server takes each id once.
use serde::{Deserialize, Serialize};

/// The most events in one request, and the most bytes one event may have as JSON.
pub const MAX_EVENTS: usize = 32;
pub const MAX_EVENT_BYTES: usize = 16 * 1024;
/// The modes a race may have, in the order the original's online listed its leaders.
pub const MODES: [&str; 6] = ["circuit", "sprint", "drag", "drift", "streetx", "url"];

/// The body of `POST /v1/events`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Batch {
    /// The game's version.
    pub version: String,
    /// [`Event`]s. The server reads each by itself: one it does not know is kept as it came.
    pub events: Vec<serde_json::Value>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Event {
    /// 32 hex digits, made once.
    pub id: String,
    /// When it ended, Unix seconds by the player's clock.
    pub at: u64,
    #[serde(flatten)]
    pub what: What,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "lowercase")]
pub enum What {
    Race(Race),
    Visit(Visit),
}

/// Where a race was run.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Source {
    Online,
    Quick,
    Career,
}

/// How a racer ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Ended {
    Finished,
    /// Out of time, a blown engine, a totaled car.
    Dnf,
    /// Left or lost the connection during the race.
    Left,
}

/// One player's race.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Race {
    /// The same for every racer of an online race (the lobby's room part and the race's go time); the event's id else.
    pub key: String,
    pub source: Source,
    /// The room part of the lobby's code.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lobby: Option<String>,
    pub mode: String,
    /// The game's own track number.
    pub track: u32,
    pub reverse: bool,
    pub laps: u32,
    pub racers: u32,
    pub own: Own,
    pub lap_times: Vec<Lap>,
    /// The whole result as this game was told it (online).
    #[serde(default)]
    pub standings: Vec<Standing>,
}

/// The player's own part.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Own {
    pub place: u32,
    pub ended: Ended,
    #[serde(default)]
    pub time_ms: Option<u32>,
    /// A drift race's points.
    #[serde(default)]
    pub score: Option<u32>,
    pub car: String,
    /// Metres per second, as the race's own statistics count them.
    pub top_speed: f32,
    pub average_speed: f32,
    /// Metres.
    pub distance: f32,
    pub shifts: u32,
    pub perfect_shifts: u32,
    #[serde(default)]
    pub drift: Option<Drift>,
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Drift {
    pub total: f32,
    pub best: f32,
    pub longest: f32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Lap {
    pub ms: u32,
    /// The place at the lap's end (0: not known).
    pub place: u32,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Standing {
    pub name: String,
    pub place: u32,
    pub ended: Ended,
    #[serde(default)]
    pub time_ms: Option<u32>,
    #[serde(default)]
    pub score: Option<u32>,
    /// The lobby's host doubts this result.
    pub flagged: bool,
}

/// A stay in a lobby.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Visit {
    pub lobby: String,
    pub public: bool,
    /// Whether this game hosted it, at any time.
    pub hosted: bool,
    pub seconds: u32,
    pub most_players: u32,
}

fn word(s: &str, max: usize) -> bool {
    !s.is_empty() && s.len() <= max && s.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_".contains(&b))
}

impl Event {
    pub fn new(what: impl FnOnce(&str) -> What) -> Event {
        let mut b = [0u8; 16];
        ring::rand::SecureRandom::fill(&ring::rand::SystemRandom::new(), &mut b).expect("system randomness");
        let id: String = b.iter().map(|b| format!("{b:02x}")).collect();
        Event { what: what(&id), id, at: crate::unix_now() }
    }

    /// Whether `who` may say this: everything in its bounds, and `who` among the racers of an online race.
    pub fn sound(&self, who: &str) -> Result<(), &'static str> {
        if self.id.len() != 32 || !self.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("id");
        }
        let r = match &self.what {
            What::Visit(v) => {
                let ok = word(&v.lobby, 8) && v.seconds <= 7 * 86400 && (1..=8).contains(&v.most_players);
                return if ok { Ok(()) } else { Err("visit") };
            }
            What::Race(r) => r,
        };
        let o = &r.own;
        let real = |v: f32, max: f32| v.is_finite() && (0.0..=max).contains(&v);
        // A lap is not run in under three seconds, nor a race in more than six hours.
        let ms = |v: u32| (3_000..=21_600_000).contains(&v);
        if !word(&r.key, 40) || !MODES.contains(&r.mode.as_str()) || r.track > 0xFFFF || !(1..=100).contains(&r.laps) {
            return Err("race");
        }
        if !(1..=16).contains(&r.racers)
            || !(1..=r.racers.max(1)).contains(&o.place)
            || o.car.len() > 32
            || o.car.chars().any(char::is_control)
        {
            return Err("result");
        }
        if !real(o.top_speed, 300.0) || !real(o.average_speed, 300.0) || !real(o.distance, 1.0e6) {
            return Err("speed");
        }
        if o.drift.is_some_and(|d| [d.total, d.best, d.longest].iter().any(|v| !real(*v, 1.0e9))) {
            return Err("drift");
        }
        if o.time_ms.is_some_and(|t| !ms(t))
            || r.lap_times.len() > 100
            || r.lap_times.iter().any(|l| !ms(l.ms) || l.place > 16)
        {
            return Err("times");
        }
        if r.source == Source::Online {
            let me = r.standings.iter().any(|s| s.name.eq_ignore_ascii_case(who));
            let fine = r.standings.len() <= 8
                && r.standings.iter().all(|s| (1..=16).contains(&s.place) && s.name.chars().count() <= 32);
            // One who left the race was not told how it ended.
            if !r.lobby.as_deref().is_some_and(|l| word(l, 8))
                || !fine
                || !(me || (o.ended == Ended::Left && r.standings.is_empty()))
            {
                return Err("standings");
            }
        } else if r.key != self.id || !r.standings.is_empty() || r.lobby.is_some() {
            return Err("offline");
        }
        Ok(())
    }
}

/// A player's record: the answer of `GET /v1/players/<name>`.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Stats {
    pub name: String,
    /// Online races two or more of the racers told of, by mode.
    pub online: Vec<ModeStats>,
    /// Every race, online or not.
    pub races: u32,
    pub laps: u32,
    /// Metres raced.
    pub distance: f64,
    pub lobby_seconds: u64,
    /// This month's points, and the place among everybody's (none: no points).
    pub month_points: u32,
    pub month_place: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModeStats {
    pub mode: String,
    pub wins: u32,
    pub losses: u32,
    pub disconnects: u32,
}

pub(crate) use sender::Sender;

mod sender {
    use super::*;
    use crate::http::{Http, Method, QUICK};
    use crate::identity::Session;
    use serde_json::json;
    use std::path::PathBuf;
    use std::time::{Duration, Instant};

    /// The most events kept for later; the oldest go first.
    const MAX_KEPT: usize = 500;
    const TOKEN_LASTS: Duration = Duration::from_secs(240);

    /// An event and the gamertag it is of: another player of this device does not send it.
    #[derive(Clone, Serialize, Deserialize)]
    struct Kept {
        who: String,
        event: Event,
    }

    pub(crate) struct Sender {
        http: Http,
        url: String,
        version: String,
        file: Option<PathBuf>,
        kept: Vec<Kept>,
        token: Option<(String, String, Instant)>,
        next: Instant,
        misses: u32,
    }

    impl Sender {
        pub(crate) fn new(http: Http, url: &str, version: &str, file: Option<PathBuf>) -> Sender {
            let kept = file.as_ref().and_then(|f| std::fs::read(f).ok()).and_then(|b| serde_json::from_slice(&b).ok());
            Sender {
                http,
                url: url.trim().trim_end_matches('/').into(),
                version: version.into(),
                file,
                kept: kept.unwrap_or_default(),
                token: None,
                next: Instant::now(),
                misses: 0,
            }
        }

        pub(crate) fn add(&mut self, who: String, event: Event) {
            self.kept.push(Kept { who, event });
            let over = self.kept.len().saturating_sub(MAX_KEPT);
            self.kept.drain(..over);
            self.save();
        }

        fn save(&self) {
            let Some(f) = &self.file else { return };
            let write = || -> std::io::Result<()> {
                if let Some(d) = f.parent() {
                    std::fs::create_dir_all(d)?;
                }
                let part = f.with_extension("part");
                std::fs::write(&part, serde_json::to_vec(&self.kept)?)?;
                std::fs::rename(&part, f)
            };
            if let Err(e) = write() {
                log::warn!("infinity: records not kept for later: {e}");
            }
        }

        fn later(&mut self) {
            self.next = Instant::now() + Duration::from_secs((15u64 << self.misses.min(5)).min(300));
            self.misses += 1;
        }

        /// Sends what waits, when it is time to.
        pub(crate) fn step(&mut self, session: &Session) {
            if self.kept.is_empty() || Instant::now() < self.next {
                return;
            }
            let Ok(me) = session.signed() else { return self.later() };
            let batch: Vec<&Kept> = self.kept.iter().filter(|k| k.who == me.name).take(MAX_EVENTS).collect();
            if batch.is_empty() {
                return self.later();
            }
            let ids: Vec<String> = batch.iter().map(|k| k.event.id.clone()).collect();
            let events: Vec<&Event> = batch.iter().map(|k| &k.event).collect();
            let body = json!({"version": self.version, "events": events}).to_string();
            let token = match &self.token {
                Some((who, t, at)) if *who == me.name && at.elapsed() < TOKEN_LASTS => t.clone(),
                _ => match session.token_for(&self.url) {
                    Ok((t, who)) if who == me.name => {
                        self.token = Some((who, t.clone(), Instant::now()));
                        t
                    }
                    _ => return self.later(),
                },
            };
            let auth = format!("Bearer {token}");
            let url = format!("{}/v1/events", self.url);
            match self.http.send(Method::Post, &url, &[("Authorization", &auth)], Some(body.as_bytes()), QUICK) {
                // 400, 413: it will not be taken the next time either.
                Ok(r) if r.ok() || matches!(r.status, 400 | 413) => {
                    if !r.ok() {
                        log::warn!("infinity: the records server refused {} event(s): {}", ids.len(), r.code());
                    }
                    self.kept.retain(|k| !ids.contains(&k.event.id));
                    self.save();
                    self.misses = 0;
                    self.next = Instant::now();
                }
                Ok(r) => {
                    log::warn!("infinity: records: {}", r.code());
                    self.token = None;
                    self.later();
                }
                Err(e) => {
                    log::warn!("infinity: records: {e}");
                    self.later();
                }
            }
        }
    }
}

/// Tests (this crate's and the server's): a race of `who`.
#[doc(hidden)]
pub fn test_race(key: Option<&str>, who: &str, order: &[(&str, Ended)]) -> Event {
    Event::new(|id| {
        let standings: Vec<Standing> = order
            .iter()
            .enumerate()
            .map(|(i, (n, e))| Standing {
                name: (*n).into(),
                place: i as u32 + 1,
                ended: *e,
                time_ms: Some(60_000 + i as u32),
                score: None,
                flagged: false,
            })
            .collect();
        let at = order.iter().position(|o| o.0 == who).unwrap_or(0);
        What::Race(Race {
            key: key.unwrap_or(id).into(),
            source: if key.is_some() { Source::Online } else { Source::Quick },
            lobby: key.map(|_| "R7KQ".into()),
            mode: "circuit".into(),
            track: 4001,
            reverse: false,
            laps: 2,
            racers: order.len().max(1) as u32,
            own: Own {
                place: at as u32 + 1,
                ended: order.get(at).map_or(Ended::Finished, |o| o.1),
                time_ms: Some(60_000 + at as u32),
                score: None,
                car: "240SX".into(),
                top_speed: 50.0,
                average_speed: 40.0,
                distance: 2400.0,
                shifts: 9,
                perfect_shifts: 2,
                drift: None,
            },
            lap_times: vec![Lap { ms: 31_000, place: 1 }, Lap { ms: 29_000 + at as u32, place: 1 }],
            standings: if key.is_some() { standings } else { Vec::new() },
        })
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::http::Http;
    use crate::identity::{
        Session,
        tests::{ann, serve},
    };
    use serde_json::{Value, json};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };

    #[test]
    fn an_event_reads_back_and_stays_in_bounds() {
        let two = [("Ann", Ended::Finished), ("Bob", Ended::Left)];
        let e = test_race(Some("r7kq-5"), "Ann", &two);
        assert_eq!(serde_json::from_str::<Event>(&serde_json::to_string(&e).unwrap()).unwrap(), e);
        assert_eq!(e.sound("ann"), Ok(()));
        assert_eq!(e.sound("Cid"), Err("standings"), "not in that race");
        assert_eq!(test_race(None, "Ann", &[]).sound("Ann"), Ok(()));
        let bad = |f: &dyn Fn(&mut Race)| {
            let mut e = e.clone();
            let What::Race(r) = &mut e.what else { unreachable!() };
            f(r);
            e.sound("Ann").is_err()
        };
        assert!(bad(&|r| r.lap_times[0].ms = 5) && bad(&|r| r.mode = "x".into()) && bad(&|r| r.own.place = 3));
        assert!(
            bad(&|r| r.own.top_speed = f32::NAN)
                && bad(&|r| r.key = "a b".into())
                && bad(&|r| r.source = Source::Quick)
        );
        let visit = |n| {
            Event::new(|_| {
                What::Visit(Visit { lobby: "R7KQ".into(), public: true, hosted: false, seconds: 5, most_players: n })
            })
        };
        assert!(visit(2).sound("Ann").is_ok() && visit(9).sound("Ann").is_err());
    }

    /// What the server did not take stays in the file, for the same player only.
    #[test]
    fn a_race_waits_for_the_server() {
        let up = Arc::new(AtomicBool::new(false));
        let on = up.clone();
        let (url, seen) = serve(Arc::new(move |s| match s.line.as_str() {
            "POST /identity/v1/presence" => (200, json!({"token": "t", "name": "Ann"}), ""),
            "POST /identity/v1/tokens" => (200, json!({"token": "nplnid1.a.b", "name": "Ann"}), ""),
            "POST /v1/events" if !on.load(Ordering::SeqCst) => (503, Value::Null, ""),
            _ => (200, json!({"taken": 1}), ""),
        }));
        let file = std::env::temp_dir().join(format!("ob-records-{}.json", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let session = Session::with_reader(Http::default(), &url, Box::new(ann));
        let make = || Sender::new(Http::default(), &url, "1", Some(file.clone()));
        let posts = || seen.lock().unwrap().iter().filter(|s| s.line == "POST /v1/events").cloned().collect::<Vec<_>>();
        let mut s = make();
        s.add("Ann".into(), test_race(None, "Ann", &[]));
        s.add("Bob".into(), test_race(None, "Bob", &[]));
        s.step(&session);
        s.step(&session);
        assert_eq!(posts().len(), 1, "left alone for a while");
        up.store(true, Ordering::SeqCst);
        let mut s = make();
        s.step(&session);
        let sent: Value = serde_json::from_slice(&posts()[1].body).unwrap();
        assert_eq!(sent["events"].as_array().unwrap().len(), 1, "Ann's, after a new start");
        assert!(posts()[1].head.to_lowercase().contains("bearer nplnid1.a.b"));
        let kept: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
        assert_eq!((kept.as_array().unwrap().len(), &kept[0]["who"]), (1, &json!("Bob")));
        std::fs::remove_file(&file).unwrap();
    }
}
