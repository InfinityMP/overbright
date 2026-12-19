//! The one SQLite file: what every player's game told (`events`, word for word) and the same in tables.
//!
//! `events` is the truth: a kind of event this version does not know, or a field it does not read, is there for a later
//! one. The tables are what is asked for often, and the views work out the rest (records, boards), so a rule that
//! changes needs no new data.
//!
//! Of a player it holds the gamertag and what they did in the game. No address, no PIN, no account.
use ob_infinity::records::{Event, MODES, ModeStats, Race, Stats, What};
use rusqlite::{Connection, OptionalExtension, Transaction, params};
use serde::Serialize;
use std::path::Path;

pub type Result<T> = rusqlite::Result<T>;

const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS players (
    id         INTEGER PRIMARY KEY,
    key        TEXT NOT NULL UNIQUE,   -- the gamertag in lower case
    name       TEXT NOT NULL,
    first_seen INTEGER NOT NULL,       -- Unix seconds, as everywhere
    last_seen  INTEGER NOT NULL,
    version    TEXT NOT NULL           -- the game they last played with
);
CREATE TABLE IF NOT EXISTS events (
    id       TEXT PRIMARY KEY,
    player   INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    kind     TEXT NOT NULL,
    received INTEGER NOT NULL,
    version  TEXT NOT NULL,
    read     INTEGER NOT NULL,         -- 1: in the tables below too
    body     TEXT NOT NULL             -- the JSON as it came
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS events_player ON events(player, received);
CREATE TABLE IF NOT EXISTS races (
    id      INTEGER PRIMARY KEY,
    key     TEXT NOT NULL UNIQUE,      -- shared by the racers of an online race
    source  TEXT NOT NULL,             -- online | quick | career
    lobby   TEXT,
    mode    TEXT NOT NULL,
    track   INTEGER NOT NULL,          -- the game's own number
    reverse INTEGER NOT NULL,
    laps    INTEGER NOT NULL,
    racers  INTEGER NOT NULL,
    at      INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS races_track ON races(track, reverse, mode);
CREATE TABLE IF NOT EXISTS results (   -- each player's own word on their race
    race           INTEGER NOT NULL REFERENCES races(id) ON DELETE CASCADE,
    player         INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    place          INTEGER NOT NULL,
    ended          TEXT NOT NULL,      -- finished | dnf | left
    time_ms        INTEGER,
    score          INTEGER,            -- drift
    car            TEXT NOT NULL,
    top_speed      REAL NOT NULL,      -- m/s
    average_speed  REAL NOT NULL,
    distance       REAL NOT NULL,      -- m
    shifts         INTEGER NOT NULL,
    perfect_shifts INTEGER NOT NULL,
    drift_total    REAL,
    drift_best     REAL,
    drift_longest  REAL,
    at             INTEGER NOT NULL,
    PRIMARY KEY (race, player)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS results_player ON results(player);
CREATE TABLE IF NOT EXISTS laps (
    race   INTEGER NOT NULL,
    player INTEGER NOT NULL,
    lap    INTEGER NOT NULL,           -- from 1
    ms     INTEGER NOT NULL,
    place  INTEGER NOT NULL,           -- at the lap's end (0: not known)
    PRIMARY KEY (race, player, lap),
    FOREIGN KEY (race, player) REFERENCES results(race, player) ON DELETE CASCADE
) WITHOUT ROWID;
CREATE TABLE IF NOT EXISTS standings ( -- an online race's whole result, as each racer was told it
    race     INTEGER NOT NULL REFERENCES races(id) ON DELETE CASCADE,
    reporter INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    key      TEXT NOT NULL,            -- the racer's gamertag in lower case
    place    INTEGER NOT NULL,
    ended    TEXT NOT NULL,
    time_ms  INTEGER,
    score    INTEGER,
    flagged  INTEGER NOT NULL,         -- the lobby's host doubted it
    PRIMARY KEY (race, reporter, key)
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS standings_key ON standings(key);
CREATE TABLE IF NOT EXISTS visits (    -- stays in lobbies
    event        TEXT PRIMARY KEY REFERENCES events(id) ON DELETE CASCADE,
    player       INTEGER NOT NULL REFERENCES players(id) ON DELETE CASCADE,
    lobby        TEXT NOT NULL,
    public       INTEGER NOT NULL,
    hosted       INTEGER NOT NULL,
    seconds      INTEGER NOT NULL,
    most_players INTEGER NOT NULL,
    at           INTEGER NOT NULL
) WITHOUT ROWID;
CREATE INDEX IF NOT EXISTS visits_player ON visits(player);

-- What an online race came to: for each racer the place most of the others were told (the worse one when they are
-- split), and only when at least two racers told of the race. One player's word alone counts for nothing.
CREATE VIEW IF NOT EXISTS places AS
SELECT race, key, place, ended FROM (
    SELECT race, key, place, ended,
           ROW_NUMBER() OVER (PARTITION BY race, key ORDER BY COUNT(*) DESC, place DESC) AS nth
    FROM standings GROUP BY race, key, place, ended
) WHERE nth = 1 AND race IN (SELECT race FROM results GROUP BY race HAVING COUNT(*) >= 2);

CREATE VIEW IF NOT EXISTS mode_stats AS
SELECT p.key, r.mode,
       SUM(p.place = 1 AND p.ended = 'finished') AS wins,
       SUM(p.ended <> 'left' AND NOT (p.place = 1 AND p.ended = 'finished')) AS losses,
       SUM(p.ended = 'left') AS disconnects
FROM places p JOIN races r ON r.id = p.race GROUP BY p.key, r.mode;

-- Points: one for every racer left behind in an online race, by calendar month (UTC).
CREATE VIEW IF NOT EXISTS month_points AS
SELECT strftime('%Y-%m', r.at, 'unixepoch') AS month, p.key,
       SUM(CASE WHEN p.ended = 'finished' THEN r.racers - p.place ELSE 0 END) AS points
FROM places p JOIN races r ON r.id = p.race GROUP BY month, p.key;

-- Times that may stand on a board: finished, and no host doubted them.
CREATE VIEW IF NOT EXISTS clean_results AS
SELECT * FROM results e WHERE e.ended = 'finished' AND NOT EXISTS (
    SELECT 1 FROM standings s JOIN players p ON p.key = s.key
    WHERE s.race = e.race AND p.id = e.player AND s.flagged);
PRAGMA user_version = 1;
";

/// What became of an event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Taken {
    Kept,
    /// It was here already.
    Again,
    /// Kept word for word only: this version cannot read it.
    Unread,
    /// It breaks the rules, or does not fit what the others said of the race.
    Refused(&'static str),
}

/// A line of a board.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Line {
    pub place: u32,
    pub name: String,
    /// Milliseconds, or points.
    pub value: i64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub car: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub at: Option<u64>,
}

/// Which board.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Board {
    Lap,
    /// Over a whole race of so many laps.
    Race(u32),
    /// A drift track's points.
    Score,
}

pub struct Store {
    db: Connection,
}

fn now_or(at: u64, now: u64) -> i64 {
    // A clock ahead of ours, or a month behind: the time it came.
    (if at > now + 300 || at + 31 * 86400 < now { now } else { at }) as i64
}

fn plain(e: impl Serialize) -> String {
    serde_json::to_value(e).ok().and_then(|v| v.as_str().map(Into::into)).unwrap_or_default()
}

impl Store {
    pub fn open(path: &Path) -> Result<Store> {
        Self::with(Connection::open(path)?)
    }
    pub fn memory() -> Result<Store> {
        Self::with(Connection::open_in_memory()?)
    }
    fn with(db: Connection) -> Result<Store> {
        db.busy_timeout(std::time::Duration::from_secs(5))?;
        db.pragma_update(None, "journal_mode", "WAL")?;
        db.pragma_update(None, "synchronous", "NORMAL")?;
        db.pragma_update(None, "foreign_keys", true)?;
        db.pragma_update(None, "secure_delete", true)?;
        db.execute_batch(SCHEMA)?;
        Ok(Store { db })
    }

    /// Takes what `name` (proven by the caller) says, all in one transaction.
    pub fn take(&mut self, name: &str, version: &str, events: &[serde_json::Value], now: u64) -> Result<Vec<Taken>> {
        let t = self.db.transaction()?;
        let key = name.to_lowercase();
        t.execute(
            "INSERT INTO players (key, name, first_seen, last_seen, version) VALUES (?1, ?2, ?3, ?3, ?4)
             ON CONFLICT (key) DO UPDATE SET name = ?2, last_seen = ?3, version = ?4",
            params![key, name, now as i64, version],
        )?;
        let player: i64 = t.query_row("SELECT id FROM players WHERE key = ?1", [&key], |r| r.get(0))?;
        let mut out = Vec::new();
        for raw in events {
            out.push(take_one(&t, player, name, version, raw, now)?);
        }
        t.commit()?;
        Ok(out)
    }

    pub fn stats(&self, name: &str, now: u64) -> Result<Option<Stats>> {
        let key = name.to_lowercase();
        let who = self
            .db
            .query_row("SELECT id, name FROM players WHERE key = ?1", [&key], |r| Ok((r.get::<_, i64>(0)?, r.get(1)?)));
        let Some((id, name)) = who.optional()? else { return Ok(None) };
        let mut q = self.db.prepare("SELECT mode, wins, losses, disconnects FROM mode_stats WHERE key = ?1")?;
        let mut online: Vec<ModeStats> = q
            .query_map([&key], |r| {
                Ok(ModeStats { mode: r.get(0)?, wins: r.get(1)?, losses: r.get(2)?, disconnects: r.get(3)? })
            })?
            .collect::<Result<_>>()?;
        online.sort_by_key(|m| MODES.iter().position(|x| *x == m.mode));
        let one = |sql: &str| {
            self.db.query_row(sql, [id], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, Option<f64>>(1)?.unwrap_or(0.0))))
        };
        let (races, distance) = one("SELECT COUNT(*), SUM(distance) FROM results WHERE player = ?1")?;
        let (laps, _) = one("SELECT COUNT(*), NULL FROM laps WHERE player = ?1")?;
        let (_, seconds) = one("SELECT COUNT(*), CAST(SUM(seconds) AS REAL) FROM visits WHERE player = ?1")?;
        let mine = self.months(0, now, 100_000)?.into_iter().find(|l| l.name.to_lowercase() == key);
        Ok(Some(Stats {
            name,
            online,
            races: races as u32,
            laps: laps as u32,
            distance,
            lobby_seconds: seconds as u64,
            month_points: mine.as_ref().map_or(0, |l| l.value as u32),
            month_place: mine.map(|l| l.place),
        }))
    }

    fn lines(&self, sql: &str, args: impl rusqlite::Params) -> Result<Vec<Line>> {
        let mut q = self.db.prepare(sql)?;
        let mut out: Vec<Line> = Vec::new();
        let rows = q.query_map(args, |r| {
            Ok(Line {
                place: 0,
                name: r.get(0)?,
                value: r.get(1)?,
                car: r.get(2)?,
                at: r.get::<_, Option<i64>>(3)?.map(|v| v as u64),
            })
        })?;
        for (i, l) in rows.enumerate() {
            let l = l?;
            // Equal values share a place.
            let place = out.last().filter(|o| o.value == l.value).map_or(i as u32 + 1, |o| o.place);
            out.push(Line { place, ..l });
        }
        Ok(out)
    }

    /// The month's points, best first: `back` 0 is this month, 1 the last.
    pub fn months(&self, back: u32, now: u64, limit: u32) -> Result<Vec<Line>> {
        self.lines(
            "SELECT p.name, m.points, NULL, NULL FROM month_points m JOIN players p ON p.key = m.key
             WHERE m.points > 0 AND m.month = strftime('%Y-%m', ?1, 'unixepoch', 'start of month', '-' || ?2 || ' months')
             ORDER BY m.points DESC, p.key LIMIT ?3",
            params![now as i64, back, limit],
        )
    }

    /// Each player's best on a track.
    pub fn board(&self, board: Board, mode: &str, track: u32, reverse: bool, limit: u32) -> Result<Vec<Line>> {
        let (value, from, laps, best) = match board {
            Board::Lap => ("l.ms", "JOIN laps l ON l.race = e.race AND l.player = e.player", None, "MIN"),
            Board::Race(n) => ("e.time_ms", "", Some(n), "MIN"),
            Board::Score => ("e.score", "", None, "MAX"),
        };
        // With one MIN or MAX, SQLite takes the other columns from the row that has it.
        let sql = format!(
            "SELECT p.name, {best}({value}) AS v, e.car, e.at FROM clean_results e
             JOIN races r ON r.id = e.race JOIN players p ON p.id = e.player {from}
             WHERE r.mode = ?1 AND r.track = ?2 AND r.reverse = ?3 AND (?4 IS NULL OR r.laps = ?4) AND {value} IS NOT NULL
             GROUP BY e.player ORDER BY v {}, e.at LIMIT ?5",
            if best == "MIN" { "ASC" } else { "DESC" }
        );
        self.lines(&sql, params![mode, track, reverse, laps, limit])
    }

    /// Everything kept of a player, for them.
    pub fn export(&self, name: &str) -> Result<Option<serde_json::Value>> {
        let key = name.to_lowercase();
        let who = self.db.query_row(
            "SELECT id, name, first_seen, last_seen, version FROM players WHERE key = ?1",
            [&key],
            |r| {
                Ok((
                    r.get::<_, i64>(0)?,
                    r.get::<_, String>(1)?,
                    r.get::<_, i64>(2)?,
                    r.get::<_, i64>(3)?,
                    r.get::<_, String>(4)?,
                ))
            },
        );
        let Some((id, name, first, last, version)) = who.optional()? else { return Ok(None) };
        let mut q = self.db.prepare("SELECT body FROM events WHERE player = ?1 ORDER BY received, id")?;
        let events: Vec<serde_json::Value> = q
            .query_map([id], |r| r.get::<_, String>(0))?
            .map(|b| b.map(|b| serde_json::from_str(&b).unwrap_or(serde_json::Value::String(b))))
            .collect::<Result<_>>()?;
        Ok(Some(
            serde_json::json!({"name": name, "firstSeen": first, "lastSeen": last, "version": version, "events": events}),
        ))
    }

    /// Forgets a player: all they told, and their name in what the others told (word for word copies too).
    pub fn delete(&mut self, name: &str) -> Result<bool> {
        let key = name.to_lowercase();
        let t = self.db.transaction()?;
        // Their name in others' standings goes; the place stays, held by nobody.
        let told: Vec<(String, String)> = {
            let mut q = t.prepare(
                "SELECT e.id, e.body FROM events e WHERE e.kind = 'race' AND e.player IN
                 (SELECT reporter FROM standings WHERE key = ?1) AND instr(lower(e.body), ?1) > 0",
            )?;
            q.query_map([&key], |r| Ok((r.get(0)?, r.get(1)?)))?.collect::<Result<_>>()?
        };
        for (id, body) in told {
            let Ok(mut v) = serde_json::from_str::<serde_json::Value>(&body) else { continue };
            for s in v["standings"].as_array_mut().into_iter().flatten() {
                if s["name"].as_str().is_some_and(|n| n.to_lowercase() == key) {
                    s["name"] = "".into();
                }
            }
            t.execute("UPDATE events SET body = ?2 WHERE id = ?1", params![id, v.to_string()])?;
        }
        // Two deleted racers of one race may not share the empty name.
        t.execute("DELETE FROM standings WHERE key = ?1", [&key])?;
        let gone = t.execute("DELETE FROM players WHERE key = ?1", [&key])? > 0;
        t.execute("DELETE FROM races WHERE id NOT IN (SELECT race FROM results)", [])?;
        t.commit()?;
        Ok(gone)
    }

    /// A copy of the whole file, good while the server runs.
    pub fn backup(&self, to: &Path) -> Result<()> {
        let mut dst = Connection::open(to)?;
        rusqlite::backup::Backup::new(&self.db, &mut dst)?.run_to_completion(
            256,
            std::time::Duration::from_millis(5),
            None,
        )
    }
}

fn take_one(
    t: &Transaction<'_>,
    player: i64,
    name: &str,
    version: &str,
    raw: &serde_json::Value,
    now: u64,
) -> Result<Taken> {
    let Some(id) = raw["id"].as_str().filter(|i| i.len() == 32 && i.bytes().all(|b| b.is_ascii_hexdigit())) else {
        return Ok(Taken::Refused("id"));
    };
    let kind: String =
        raw["kind"].as_str().unwrap_or_default().chars().filter(char::is_ascii_lowercase).take(16).collect();
    if t.query_row("SELECT 1 FROM events WHERE id = ?1", [id], |_| Ok(())).optional()?.is_some() {
        return Ok(Taken::Again);
    }
    let event: Option<Event> = serde_json::from_value(raw.clone()).ok();
    if let Some(e) = &event {
        if let Err(why) = e.sound(name) {
            return Ok(Taken::Refused(why));
        }
        if let What::Race(r) = &e.what
            && !fits(t, player, r)?
        {
            return Ok(Taken::Refused("another race"));
        }
    } else if kind == "race" || kind == "visit" || kind.is_empty() {
        return Ok(Taken::Refused("shape"));
    }
    t.execute(
        "INSERT INTO events (id, player, kind, received, version, read, body) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7)",
        params![id, player, kind, now as i64, version, event.is_some(), raw.to_string()],
    )?;
    let Some(e) = event else { return Ok(Taken::Unread) };
    let at = now_or(e.at, now);
    match &e.what {
        What::Race(r) => race(t, player, r, at)?,
        What::Visit(v) => {
            t.execute(
                "INSERT INTO visits VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
                params![id, player, v.lobby, v.public, v.hosted, v.seconds, v.most_players, at],
            )?;
        }
    }
    Ok(Taken::Kept)
}

/// Whether `r` is the race the others told of under its key, and this player has not told of it yet.
fn fits(t: &Transaction<'_>, player: i64, r: &Race) -> Result<bool> {
    let known = t.query_row("SELECT id, source, mode, track, reverse, laps FROM races WHERE key = ?1", [&r.key], |q| {
        let same = q.get::<_, String>(1)? == plain(r.source)
            && q.get::<_, String>(2)? == r.mode
            && q.get::<_, u32>(3)? == r.track
            && q.get::<_, bool>(4)? == r.reverse
            && q.get::<_, u32>(5)? == r.laps;
        Ok((q.get::<_, i64>(0)?, same))
    });
    let Some((id, same)) = known.optional()? else { return Ok(true) };
    let told =
        t.query_row("SELECT 1 FROM results WHERE race = ?1 AND player = ?2", [id, player], |_| Ok(())).optional()?;
    Ok(same && told.is_none())
}

fn race(t: &Transaction<'_>, player: i64, r: &Race, at: i64) -> Result<()> {
    t.execute(
        "INSERT INTO races (key, source, lobby, mode, track, reverse, laps, racers, at) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)
         ON CONFLICT (key) DO UPDATE SET racers = MAX(racers, ?8)",
        params![r.key, plain(r.source), r.lobby, r.mode, r.track, r.reverse, r.laps, r.racers, at],
    )?;
    let id: i64 = t.query_row("SELECT id FROM races WHERE key = ?1", [&r.key], |q| q.get(0))?;
    let o = &r.own;
    t.execute(
        "INSERT INTO results VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
        params![
            id,
            player,
            o.place,
            plain(o.ended),
            o.time_ms,
            o.score,
            o.car,
            o.top_speed,
            o.average_speed,
            o.distance,
            o.shifts,
            o.perfect_shifts,
            o.drift.map(|d| d.total),
            o.drift.map(|d| d.best),
            o.drift.map(|d| d.longest),
            at
        ],
    )?;
    for (i, l) in r.lap_times.iter().enumerate() {
        t.execute("INSERT INTO laps VALUES (?1, ?2, ?3, ?4, ?5)", params![id, player, i as i64 + 1, l.ms, l.place])?;
    }
    for s in &r.standings {
        t.execute(
            "INSERT OR IGNORE INTO standings VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
            params![id, player, s.name.to_lowercase(), s.place, plain(s.ended), s.time_ms, s.score, s.flagged],
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_infinity::records::{Ended, test_race};

    const NOW: u64 = 1_800_000_000;

    fn tell(s: &mut Store, who: &str, e: &Event) -> Taken {
        let mut e = e.clone();
        e.at = NOW;
        s.take(who, "0.12.0", &[serde_json::to_value(e).unwrap()], NOW).unwrap()[0]
    }

    #[test]
    fn a_race_counts_when_two_tell_of_it() {
        let mut s = Store::memory().unwrap();
        let order = [("Ann", Ended::Finished), ("Bob", Ended::Finished), ("Cid", Ended::Left)];
        let of = |who: &str| test_race(Some("r7kq-5"), who, &order);
        let ann = of("Ann");
        assert_eq!(tell(&mut s, "Ann", &ann), Taken::Kept);
        assert_eq!(tell(&mut s, "Ann", &ann), Taken::Again);
        assert_eq!(tell(&mut s, "Ann", &of("Ann")), Taken::Refused("another race"), "told of it already");
        assert!(s.stats("ann", NOW).unwrap().unwrap().online.is_empty(), "Ann's word alone");
        assert_eq!(tell(&mut s, "Dan", &of("Ann")), Taken::Refused("standings"));
        assert_eq!(tell(&mut s, "Bob", &of("Bob")), Taken::Kept);
        let a = s.stats("ANN", NOW).unwrap().unwrap();
        assert_eq!((a.name.as_str(), a.races, a.laps, a.month_points, a.month_place), ("Ann", 1, 2, 2, Some(1)));
        let m = |wins, losses, disconnects| vec![ModeStats { mode: "circuit".into(), wins, losses, disconnects }];
        assert_eq!(a.online, m(1, 0, 0));
        assert_eq!(s.stats("Bob", NOW).unwrap().unwrap().online, m(0, 1, 0));
        // Cid never told anything, but the others saw them leave.
        assert_eq!(s.stats("Cid", NOW).unwrap(), None);
        let cid: i64 =
            s.db.query_row("SELECT disconnects FROM mode_stats WHERE key = 'cid'", [], |r| r.get(0)).unwrap();
        assert_eq!(cid, 1);
        assert!(s.months(1, NOW, 10).unwrap().is_empty(), "last month");
    }

    #[test]
    fn one_liar_does_not_win() {
        let mut s = Store::memory().unwrap();
        let (f, key) = (Ended::Finished, Some("r7kq-9"));
        tell(&mut s, "Ann", &test_race(key, "Ann", &[("Ann", f), ("Bob", f), ("Cid", f)]));
        tell(&mut s, "Bob", &test_race(key, "Bob", &[("Ann", f), ("Bob", f), ("Cid", f)]));
        tell(&mut s, "Cid", &test_race(key, "Cid", &[("Cid", f), ("Ann", f), ("Bob", f)]));
        let wins = |n: &str| s.stats(n, NOW).unwrap().unwrap().online[0].wins;
        assert_eq!((wins("Ann"), wins("Cid")), (1, 0));
    }

    #[test]
    fn boards_hold_each_player_s_best() {
        let mut s = Store::memory().unwrap();
        for (who, lap, time) in [("Ann", 29_500, 61_000), ("Ann", 29_000, 62_000), ("Bob", 28_000, 63_000)] {
            let mut e = test_race(None, who, &[]);
            let What::Race(r) = &mut e.what else { unreachable!() };
            (r.lap_times[1].ms, r.own.time_ms) = (lap, Some(time));
            assert_eq!(tell(&mut s, who, &e), Taken::Kept);
        }
        let of = |b, reverse| {
            s.board(b, "circuit", 4001, reverse, 10)
                .unwrap()
                .into_iter()
                .map(|l| (l.place, l.name, l.value))
                .collect::<Vec<_>>()
        };
        assert_eq!(of(Board::Lap, false), [(1, "Bob".into(), 28_000), (2, "Ann".into(), 29_000)]);
        assert_eq!(of(Board::Race(2), false), [(1, "Ann".into(), 61_000), (2, "Bob".into(), 63_000)]);
        assert!(
            of(Board::Race(3), false).is_empty()
                && of(Board::Lap, true).is_empty()
                && of(Board::Score, false).is_empty()
        );
    }

    #[test]
    fn what_is_not_known_is_kept_and_a_player_can_be_forgotten() {
        let mut s = Store::memory().unwrap();
        let new = serde_json::json!({"id": "0".repeat(32), "at": NOW, "kind": "paint", "colour": 5});
        assert_eq!(s.take("Ann", "9", &[new.clone()], NOW).unwrap(), [Taken::Unread]);
        assert_eq!(
            s.take("Ann", "9", &[serde_json::json!({"id": "1".repeat(32), "kind": "race"})], NOW).unwrap(),
            [Taken::Refused("shape")]
        );
        let order = [("Ann", Ended::Finished), ("Bob", Ended::Finished)];
        for who in ["Ann", "Bob"] {
            tell(&mut s, who, &test_race(Some("r7kq-5"), who, &order));
        }
        let mine = s.export("ann").unwrap().unwrap();
        assert_eq!(
            (mine["events"].as_array().unwrap().len(), mine["events"].as_array().unwrap().contains(&new)),
            (2, true)
        );
        assert!(s.delete("ANN").unwrap() && !s.delete("Ann").unwrap());
        assert!(s.export("Ann").unwrap().is_none());
        let left: i64 =
            s.db.query_row("SELECT COUNT(*) FROM events WHERE body LIKE '%Ann%'", [], |r| r.get(0)).unwrap();
        assert_eq!((left, s.stats("Bob", NOW).unwrap().unwrap().races), (0, 1));
    }
}
