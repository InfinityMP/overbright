//! Trust and moderation (#760): what the server checks itself, and what its operator decides. Nothing here trusts the
//! client: every check runs on the server with the server's own clock (docs/developing/ob-server.md, "Trust model").
//!
//! - **The car table.** A profile carries a name, a car number and a colour, nothing else: the car's performance is
//!   the server's own [`CarTable`], made from the operator's copy of the game (`--game-dir`). With it the server
//!   refuses a car no player can drive ([`RefuseReason::BadCar`], [`ErrorCode::BadCar`]) and holds every pose of a
//!   player to that car's own top speed (below the server-wide `max_speed_mps`). Without game data the server knows no
//!   car and keeps the server-wide limit.
//! - **Poses in the shared world.** Every pose of a world player is checked before it is relayed: out-of-range
//!   controls and an orientation that is not a rotation, a speed above the car's, a jump farther than the time since
//!   allows (a teleport), and more resets than `world_reset_burst` per minute. A flagged pose is not relayed; flags
//!   count as in a race (at most one per `flag_cooldown_us`), and at `max_flags` the player is taken out of the world
//!   and its name and key are barred from it for `world_bar_us`. Pose and message rates are the connection's own
//!   limits (hub.rs): a flood is a kick.
//! - **Keys.** A connection proves a player key by signing its TLS binding ([`ClientMsg::ChatKey`]); the shared world
//!   asks for one within `world_key_wait_us` of the join ([`KickReason::NoKey`]). A proven key on the operator's ban
//!   list is removed ([`KickReason::Banned`]); a key the operator kicked, or the world barred, is removed with the time
//!   left ([`KickReason::Barred`]). A new key is a new player: a ban stops a key, not a person.
//! - **The operator's file** (`--ban-file`, [`Moderation::parse`]), read at the start and again whenever it changes:
//!   a line `FINGERPRINT [note]` bans a key, a line `kick FINGERPRINT [note]` takes it off the server once (when the
//!   line is new) and bars it for `kick_bar_us`.
//! - **The name filter** (`--name-filter`): words a player name may not contain, compared in lower case with
//!   everything but letters and digits left out ([`RefuseReason::BadName`], [`ErrorCode::BadName`]).

use crate::hub::{ConnId, Hub};
use crate::plausible::{Limits, Violation};
use ob_net_proto::*;
use std::collections::{BTreeMap, HashMap, HashSet};

/// What the server holds of one car of the game's table.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct CarRules {
    /// The fastest believable speed of this car, metres per second: its drag-limited top speed with every performance
    /// part fitted (or stock, if that is higher), with the margin of [`CarTable::believable`].
    pub max_speed_mps: f32,
}

/// The cars a player may drive on this server, by the game's car number (the profile's `car`).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct CarTable(pub BTreeMap<u16, CarRules>);

impl CarTable {
    /// The believable top speed of a car whose engine tops out at `top_mps` (gearing or drag, fully upgraded): a
    /// quarter more and 10 m/s on top, for nitrous, a downhill run, a slipstream and a bump from another car.
    /// Inferred, not traced: no car of the game's table reaches it in an honest drive (the test in ob-operator holds
    /// the table to the game's own top speeds).
    pub fn believable(top_mps: f32) -> f32 {
        top_mps * 1.25 + 10.0
    }

    pub fn rules(&self, car: u16) -> Option<&CarRules> {
        self.0.get(&car)
    }
}

/// The operator's ban file: banned keys and keys to take off the server once, by fingerprint in lower case.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Moderation {
    pub bans: Vec<String>,
    pub kicks: Vec<String>,
    /// The line (from 1) each of `bans` is on, in the same order: the admin's lists name it (#1079).
    pub ban_lines: Vec<u32>,
}

/// True for a fingerprint as the logs write it: four groups of four hex digits.
pub fn fingerprint_ok(fp: &str) -> bool {
    fp.len() == 19
        && fp.split('-').count() == 4
        && fp.split('-').all(|g| g.len() == 4 && g.bytes().all(|b| b.is_ascii_hexdigit()))
}

impl Moderation {
    /// Reads a ban file: `FINGERPRINT [note]` bans, `kick FINGERPRINT [note]` kicks; blank lines and `#` comments are
    /// skipped. A line that is neither names its number.
    pub fn parse(text: &str) -> Result<Moderation, String> {
        let mut m = Moderation::default();
        for (i, raw) in text.lines().enumerate() {
            let line = raw.trim();
            if line.is_empty() || line.starts_with('#') {
                continue;
            }
            let mut words = line.split_whitespace();
            let first = words.next().unwrap_or_default().to_ascii_lowercase();
            let kick = first == "kick";
            let (list, fp) = if kick {
                (&mut m.kicks, words.next().unwrap_or_default().to_ascii_lowercase())
            } else {
                (&mut m.bans, first)
            };
            if !fingerprint_ok(&fp) {
                return Err(format!(
                    "line {}: '{fp}' is not a key fingerprint (four groups of four hex digits, as the log writes it)",
                    i + 1
                ));
            }
            if !list.contains(&fp) {
                list.push(fp);
                if !kick {
                    m.ban_lines.push(i as u32 + 1);
                }
            }
        }
        Ok(m)
    }
}

/// A name as the filter compares it: lower case, letters and digits only.
fn folded(s: &str) -> String {
    s.chars().filter(|c| c.is_alphanumeric()).flat_map(char::to_lowercase).collect()
}

/// Reads a name filter: one word per line, `#` comments. Words that fold to nothing are left out.
pub fn parse_name_filter(text: &str) -> Vec<String> {
    let mut v: Vec<String> = text
        .lines()
        .map(str::trim)
        .filter(|l| !l.is_empty() && !l.starts_with('#'))
        .map(folded)
        .filter(|w| !w.is_empty())
        .collect();
    v.sort();
    v.dedup();
    v
}

/// What the Hub keeps for moderation (beside the config).
#[derive(Default)]
pub(crate) struct Mod {
    /// Banned keys by fingerprint (the config's and the file's).
    bans: HashSet<String>,
    /// The ban file's bans and their lines, as last read (the admin's lists, #1079).
    pub(crate) file_bans: Vec<(String, u32)>,
    /// The file's kick lines at its last read: a kick acts once, when its line is new.
    kicks_seen: HashSet<String>,
    /// Keys the operator kicked: barred from the whole server until then.
    pub(crate) barred: HashMap<String, u64>,
    /// Names (lower case) and keys (`key:` and the fingerprint) barred from the shared world for flags, until then.
    world_barred: HashMap<String, u64>,
}

impl Mod {
    pub(crate) fn new(bans: &[String]) -> Self {
        Mod { bans: bans.iter().map(|b| b.to_ascii_lowercase()).collect(), ..Mod::default() }
    }
}

fn secs_left(until: u64, now: u64) -> u32 {
    (until.saturating_sub(now).div_ceil(1_000_000)).min(u64::from(u32::MAX)) as u32
}

impl Hub {
    /// Applies the operator's ban file (at the start and whenever it changes): the bans replace the old ones, a new
    /// kick line takes its key off the server and bars it; keys now on the server that are banned or barred go.
    pub fn set_moderation(&mut self, m: &Moderation, now: u64) {
        self.moderation.bans = self.cfg.bans.iter().chain(&m.bans).map(|b| b.to_ascii_lowercase()).collect();
        let kicks: HashSet<String> = m.kicks.iter().cloned().collect();
        for fp in kicks.difference(&self.moderation.kicks_seen) {
            log::info!("moderation: the operator kicked {fp}");
            self.moderation.barred.insert(fp.clone(), now.saturating_add(self.cfg.kick_bar_us));
        }
        self.moderation.kicks_seen = kicks;
        self.moderation.file_bans = m.bans.iter().cloned().zip(m.ban_lines.iter().copied()).collect();
        // A reload is one of the times the admin's timed bans and mutes are checked for their end (#1079).
        self.admin_expire(now);
        log::info!("moderation: {} banned keys", self.moderation.bans.len());
        let proven: Vec<(ConnId, [u8; 32])> = self.conns.iter().filter_map(|(&c, x)| x.key.map(|k| (c, k))).collect();
        for (cid, key) in proven {
            self.enforce_key(cid, &key, now);
        }
    }

    /// The banned keys now in force (tests, the operator's log).
    pub fn banned_count(&self) -> usize {
        self.moderation.bans.len()
    }

    /// Removes the connection when its key is banned, or barred from the server or (for a world player) the world.
    /// Returns whether it was removed.
    pub(crate) fn enforce_key(&mut self, cid: ConnId, key: &[u8; 32], now: u64) -> bool {
        let fp = ob_net::player_key::fingerprint_of(key).to_ascii_lowercase();
        if self.moderation.bans.contains(&fp) {
            log::info!("moderation: banned key {fp} removed");
            self.kick(cid, KickReason::Banned, now);
            return true;
        }
        if self.admin_server_banned(key, now) {
            log::info!("moderation: key {fp} under an admin's ban removed");
            self.kick(cid, KickReason::Banned, now);
            return true;
        }
        let mut until = self.moderation.barred.get(&fp).copied().filter(|&u| u > now);
        let in_world = self.joined_room(cid).is_some_and(|r| self.rooms.get(&r).is_some_and(|r| r.world.is_some()));
        if in_world {
            let w = self.moderation.world_barred.get(&format!("key:{fp}")).copied().filter(|&u| u > now);
            until = until.max(w);
        }
        if let Some(u) = until {
            log::info!("moderation: barred key {fp} removed");
            self.kick(cid, KickReason::Barred { secs: secs_left(u, now) }, now);
            return true;
        }
        false
    }

    /// [`ClientMsg::ChatKey`]'s proof: the key is kept for the connection when it signs the connection's binding (one
    /// key per connection; a second is ignored, so a barred key cannot be swapped). A proof that does not hold is a
    /// strike. Returns the key now proven, or `None` (also when the key was banned and the connection removed).
    pub(crate) fn prove_key(&mut self, cid: ConnId, pid: u32, proof: &KeyProof, now: u64) -> Option<[u8; 32]> {
        let conn = self.conns.get(&cid)?;
        if conn.key.is_some() {
            return None;
        }
        let proven = conn.binding.is_some_and(|b| ob_net::player_key::room_key_proven(proof, &b));
        if !proven {
            log::info!("key: player {pid} sent a key proof that does not hold");
            self.strike_conn(cid, now);
            return None;
        }
        if let Some(c) = self.conns.get_mut(&cid) {
            c.key = Some(proof.key);
        }
        log::info!("key: player {pid} is {}", ob_net::player_key::fingerprint_of(&proof.key));
        if self.enforce_key(cid, &proof.key, now) {
            return None;
        }
        Some(proof.key)
    }

    /// Why this profile may not play here, if it may not: the name filter, then the car table.
    pub(crate) fn profile_refusal(&self, profile: &Profile) -> Option<RefuseReason> {
        if !self.cfg.name_filter.is_empty() {
            let name = folded(&profile.name);
            if self.cfg.name_filter.iter().any(|w| name.contains(w.as_str())) {
                return Some(RefuseReason::BadName);
            }
        }
        if let Some(cars) = &self.cfg.cars {
            if cars.rules(profile.car).is_none() {
                return Some(RefuseReason::BadCar);
            }
        }
        None
    }

    /// The same check for a profile change inside a room or the world, as the error it answers.
    pub(crate) fn profile_error(&self, profile: &Profile) -> Option<ErrorCode> {
        self.profile_refusal(profile)
            .map(|r| if r == RefuseReason::BadCar { ErrorCode::BadCar } else { ErrorCode::BadName })
    }

    /// The pose checks' limits for this player: its car's top speed when the server has the car table.
    pub(crate) fn pose_limits(&self, pid: u32) -> Limits {
        let car = self.players.get(&pid).map(|p| p.profile.car);
        let car_max = car.and_then(|c| self.cfg.cars.as_ref()?.rules(c)).map(|r| r.max_speed_mps);
        Limits {
            max_speed_mps: car_max.map_or(self.cfg.max_speed_mps, |m| m.min(self.cfg.max_speed_mps)),
            slack_m: self.cfg.jump_slack_m,
            max_resets: self.cfg.max_resets,
        }
    }

    /// A world player's pose: checked, counted, and whether it may be relayed.
    pub(crate) fn world_pose(&mut self, pid: u32, pose: &Pose, now: u64) -> bool {
        let lim = Limits { max_resets: u32::MAX, ..self.pose_limits(pid) };
        let window = self.cfg.watch_window_us;
        let Some(p) = self.players.get_mut(&pid) else { return false };
        let mut why = crate::plausible::range_violation(pose);
        // A reset (a new epoch) is free in a race's count here; the world counts them per minute instead.
        if p.watch.epoch().is_some_and(|e| e != pose.epoch) && !p.resets.take(now) {
            why = why.or(Some(Violation::Resets));
        }
        let seen = p.watch.pose(pose, now, window, &lim);
        let Some(why) = why.or(seen) else { return true };
        log::info!("flag: player {pid} in the world: {why:?}");
        self.world_flag(pid, now);
        false
    }

    /// Counts a world flag (at most one per `flag_cooldown_us`); at `max_flags` the player is taken out of the world
    /// and its name and key are barred from it for `world_bar_us`.
    fn world_flag(&mut self, pid: u32, now: u64) {
        let (max, cooldown) = (self.cfg.max_flags, self.cfg.flag_cooldown_us);
        let Some(p) = self.players.get_mut(&pid) else { return };
        if p.flags > 0 && now.saturating_sub(p.last_flag_us) < cooldown {
            return;
        }
        p.flags += 1;
        p.last_flag_us = now;
        if p.flags < max {
            return;
        }
        let (cid, name) = (p.conn, p.profile.name.to_lowercase());
        let until = now.saturating_add(self.cfg.world_bar_us);
        self.moderation.world_barred.insert(name, until);
        if let Some(k) = self.conns.get(&cid).and_then(|c| c.key) {
            let fp = ob_net::player_key::fingerprint_of(&k).to_ascii_lowercase();
            self.moderation.world_barred.insert(format!("key:{fp}"), until);
        }
        log::info!("flag: player {pid} taken out of the world for flags");
        self.send(cid, ServerMsg::Removed(RemovedReason::Flagged));
        self.remove_player(pid, now, false);
        self.greeted_again(cid);
    }

    /// Whether a name is barred from the shared world now.
    pub(crate) fn world_name_barred(&self, name: &str, now: u64) -> bool {
        self.moderation.world_barred.get(&name.to_lowercase()).is_some_and(|&u| u > now)
    }

    /// Each tick: world players that proved no key in time go, and ended bars are forgotten.
    pub(crate) fn trust_tick(&mut self, now: u64) {
        self.moderation.barred.retain(|_, &mut u| u > now);
        self.moderation.world_barred.retain(|_, &mut u| u > now);
        let wait = self.cfg.world_key_wait_us;
        if wait == 0 {
            return;
        }
        let late: Vec<ConnId> = self
            .players
            .values()
            .filter(|p| now.saturating_sub(p.since_us) > wait)
            .filter(|p| self.rooms.get(&p.room).is_some_and(|r| r.world.is_some()))
            .filter(|p| self.conns.get(&p.conn).is_some_and(|c| c.key.is_none()))
            .map(|p| p.conn)
            .collect();
        for cid in late {
            log::info!("key: conn {cid} proved no key in the world");
            self.kick(cid, KickReason::NoKey, now);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ban_file_bans_and_kicks_and_names_a_bad_line() {
        let m = Moderation::parse(
            "# bans\n\n0123-4567-89AB-cdef  spammed\nkick 1111-2222-3333-4444 for an hour\n0123-4567-89ab-cdef again\n",
        )
        .unwrap();
        assert_eq!(m.bans, ["0123-4567-89ab-cdef"]);
        assert_eq!(m.kicks, ["1111-2222-3333-4444"]);
        assert_eq!(m.ban_lines, [3], "the line of each ban, the repeat not counted");
        assert!(Moderation::parse("\nkick\n").unwrap_err().starts_with("line 2:"));
        assert!(Moderation::parse("0123-4567-89ab\n").unwrap_err().starts_with("line 1:"));
        assert!(Moderation::parse("ban 0123-4567-89ab-cdef\n").is_err());
    }

    #[test]
    fn the_name_filter_folds_case_and_punctuation() {
        let f = parse_name_filter("# words\nBad Word\n\n--\nbadword\nrude\n");
        assert_eq!(f, ["badword", "rude"]);
        assert_eq!(folded("B.a-d W0rd!"), "badw0rd");
    }

    #[test]
    fn believable_speed_has_room_above_the_car() {
        assert!(CarTable::believable(80.0) > 100.0);
        assert!(CarTable::believable(80.0) < 150.0);
    }
}
