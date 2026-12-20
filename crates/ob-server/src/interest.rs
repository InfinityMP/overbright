//! Interest management in the shared world (#770): a world player gets the poses of the players near it at the full
//! rate, those farther away less often, and never more than a cap a second, so what one player costs stays about the
//! same however full its instance is. Rooms (races and their lobbies) are not touched: every pose goes to every other
//! player there, as before.
//!
//! - **Distance tiers.** Each receiver sorts the others of its instance by their ground distance (the last pose's X
//!   and Y; the game's world is Z up) to it. Within [`InterestLimits::near_m`] a sender's every pose is passed on (the
//!   server's pose rate, 30 a second); within [`InterestLimits::mid_m`] one every [`InterestLimits::mid_us`]; within
//!   [`InterestLimits::far_m`] one every [`InterestLimits::far_us`]; farther ones one every
//!   [`InterestLimits::beyond_us`] (0: not at all). The default far cadence keeps a remote car drawn: a game hides a
//!   car that sent nothing for 3 s (`ob_presence::STALE_S`). A player whose place is not known yet (no pose so far)
//!   counts as farthest.
//! - **The cap.** Each receiver takes at most [`InterestLimits::max_per_s`] poses a second. The plan gives every
//!   sender, nearest first, the far cadence while the cap allows it (so nobody vanishes from a crowded meeting), then
//!   raises them, nearest first, to the cadence of their tier or the best one that still fits. When the far cadence
//!   for everybody does not fit the cap (more than 240 others at the default one a second, #793), the floor is
//!   stretched to the slowest cadence that fits, but never slower than [`InterestLimits::keep_drawn_us`] (half of
//!   the game's 3 s): so a 256-player instance keeps every car drawn under the default cap. Only past that do the
//!   farthest go without. A token bucket per receiver (half a second of the cap) holds the line when poses arrive
//!   unevenly.
//! - **When.** The plan is made again when a pose arrives and the last plan is [`InterestLimits::plan_us`] old, when a
//!   player entered or left, and on a player's first pose. Everything runs on the times the hub is given (the clock of
//!   the events), in the instance's player order with ties broken by number, with squared distances and integer
//!   rates: the same events give the same poses out on every machine. The game sends its pose on every second
//!   simulation tick (a fixed 30 a second), so a game's frame rate changes nothing here.
//! - **Cost.** A plan is one sort per player of the instance (n² log n every quarter second); a pose then walks only
//!   the receivers the plan names.

use crate::hub::{Bucket, ConnId, Hub};
use ob_net_proto::Pose;
use std::collections::{HashMap, HashSet};

/// The shared world's interest management (the operator's; `ob-server --world-pose-cap`).
#[derive(Clone, Debug, PartialEq)]
pub struct InterestLimits {
    /// Senders this near (m, flat) go at the full rate: every pose.
    pub near_m: f32,
    /// Senders this near (past `near_m`) go one pose every `mid_us`.
    pub mid_m: f32,
    pub mid_us: u64,
    /// Senders this near (past `mid_m`) go one pose every `far_us`.
    pub far_m: f32,
    pub far_us: u64,
    /// Senders farther go one pose every `beyond_us`; 0: not at all.
    pub beyond_us: u64,
    /// Poses a second one player is sent at most; 0: no cap.
    pub max_per_s: u32,
    /// How often the plan is made again.
    pub plan_us: u64,
    /// The slowest cadence the floor may be stretched to when everybody at the far cadence would pass the cap (µs
    /// between poses): below the 3 s after which a game stops drawing a car, with room for a lost pose.
    pub keep_drawn_us: u64,
}

impl Default for InterestLimits {
    fn default() -> Self {
        Self {
            near_m: 150.0,
            mid_m: 400.0,
            mid_us: 100_000,
            far_m: 1000.0,
            far_us: 250_000,
            beyond_us: 1_000_000,
            max_per_s: 240,
            plan_us: 250_000,
            keep_drawn_us: 1_500_000,
        }
    }
}

/// One world instance's interest state (kept in its room; a room that is not a world leaves it empty).
#[derive(Default)]
pub(crate) struct Interest {
    /// Each player's last place (flat).
    at: HashMap<u32, [f32; 2]>,
    /// Sender → the receivers the plan names and how often (µs between poses; 0: every pose), in the instance's order.
    links: HashMap<u32, Vec<(u32, u64)>>,
    /// When a sender's next pose is due at a receiver (a thinned link only). Due times step by the cadence, not from
    /// the last send, so a cadence that is not a multiple of the pose spacing still comes out right on average.
    due: HashMap<(u32, u32), u64>,
    /// Each receiver's cap.
    budget: HashMap<u32, Bucket>,
    planned_us: Option<u64>,
    dirty: bool,
}

/// Squared flat distance; unknown places are farthest.
fn dist2(a: Option<[f32; 2]>, b: Option<[f32; 2]>) -> f32 {
    match (a, b) {
        (Some(a), Some(b)) => {
            let (x, y) = (a[0] - b[0], a[1] - b[1]);
            x * x + y * y
        }
        _ => f32::INFINITY,
    }
}

/// Poses a second, in thousandths, at one pose every `every_us` (0: every pose of a sender at `pose_hz`).
fn rate_milli(every_us: u64, pose_hz: u8) -> u64 {
    let full = u64::from(pose_hz.max(1)) * 1000;
    if every_us == 0 { full } else { (1_000_000_000 / every_us).min(full) }
}

/// The cadence of each sender for one receiver. `others` is sorted nearest first (squared distance, number).
/// Returns (sender, µs between poses) for the senders the receiver is sent at all.
pub(crate) fn allocate(others: &[(f32, u32)], pose_hz: u8, lim: &InterestLimits) -> Vec<(u32, u64)> {
    let mut levels: Vec<u64> = vec![0, lim.mid_us, lim.far_us];
    if lim.beyond_us > 0 {
        levels.push(lim.beyond_us);
    }
    let (n2, m2, f2) = (lim.near_m * lim.near_m, lim.mid_m * lim.mid_m, lim.far_m * lim.far_m);
    let top = |d2: f32| -> Option<usize> {
        if d2 <= n2 {
            Some(0)
        } else if d2 <= m2 {
            Some(1)
        } else if d2 <= f2 {
            Some(2)
        } else if lim.beyond_us > 0 {
            Some(3)
        } else {
            None
        }
    };
    let cap = if lim.max_per_s == 0 { u64::MAX } else { u64::from(lim.max_per_s) * 1000 };
    // A crowd bigger than the cap at the far cadence (#793): the floor becomes the slowest cadence that fits everybody
    // (whole milliseconds, rounded up), at most `keep_drawn_us`. Integers only: the same on every machine.
    let in_range = others.iter().filter(|o| top(o.0).is_some()).count() as u64;
    let slowest = *levels.last().unwrap_or(&0);
    if lim.max_per_s > 0 && in_range * rate_milli(slowest, pose_hz) > cap {
        let fits = (in_range * 1_000_000).div_ceil(u64::from(lim.max_per_s)).div_ceil(1000) * 1000;
        let stretched = fits.min(lim.keep_drawn_us.max(slowest));
        if stretched > slowest {
            levels.push(stretched);
        }
    }
    let rates: Vec<u64> = levels.iter().map(|&e| rate_milli(e, pose_hz)).collect();
    let floor = levels.len() - 1;
    let mut used = 0u64;
    // (sender, its tier, the level it has now)
    let mut got: Vec<(u32, usize, usize)> = Vec::new();
    // Everybody in range first gets the floor, nearest first, while it fits.
    for &(d2, s) in others {
        let Some(t) = top(d2) else { continue };
        let lvl = floor.max(t);
        if used.saturating_add(rates[lvl]) > cap {
            continue;
        }
        used += rates[lvl];
        got.push((s, t, lvl));
    }
    // Then nearest first up to its tier, or the best level that still fits.
    for g in got.iter_mut() {
        for lvl in g.1..g.2 {
            let extra = rates[lvl] - rates[g.2];
            if used.saturating_add(extra) <= cap {
                used += extra;
                g.2 = lvl;
                break;
            }
        }
    }
    got.into_iter().map(|(s, _, lvl)| (s, levels[lvl])).collect()
}

impl Interest {
    fn plan(&mut self, players: &[u32], pose_hz: u8, lim: &InterestLimits) {
        let mut links: HashMap<u32, Vec<(u32, u64)>> = HashMap::with_capacity(players.len());
        let mut others: Vec<(f32, u32)> = Vec::with_capacity(players.len());
        for &r in players {
            let me = self.at.get(&r).copied();
            others.clear();
            others.extend(players.iter().filter(|&&s| s != r).map(|&s| (dist2(me, self.at.get(&s).copied()), s)));
            others.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
            for (s, every) in allocate(&others, pose_hz, lim) {
                links.entry(s).or_default().push((r, every));
            }
        }
        self.links = links;
        let here: HashSet<u32> = players.iter().copied().collect();
        self.due.retain(|(s, r), _| here.contains(s) && here.contains(r));
        self.dirty = false;
    }

    /// A player entered the instance.
    pub(crate) fn entered(&mut self) {
        self.dirty = true;
    }

    /// A player left the instance.
    pub(crate) fn left(&mut self, pid: u32) {
        self.at.remove(&pid);
        self.budget.remove(&pid);
        self.links.remove(&pid);
        self.dirty = true;
    }

    /// The receivers a world player's pose goes to now (by player number), and the plan made again if it is due.
    fn route(&mut self, pid: u32, pose: &Pose, players: &[u32], now: u64, pose_hz: u8, lim: &InterestLimits) -> Vec<u32> {
        let first = self.at.insert(pid, [pose.position[0], pose.position[1]]).is_none();
        if first || self.dirty || self.planned_us.is_none_or(|t| now.saturating_sub(t) >= lim.plan_us) {
            self.plan(players, pose_hz, lim);
            self.planned_us = Some(now);
        }
        // Half a pose's spacing of slack: a pose that comes a little early still counts as the due one.
        let slack = 500_000 / u64::from(pose_hz.max(1));
        let Self { links, due, budget, .. } = self;
        let Some(to) = links.get(&pid) else { return Vec::new() };
        let mut out = Vec::with_capacity(to.len());
        for &(r, every) in to {
            let next = due.get(&(pid, r)).copied();
            if every > 0 && next.is_some_and(|t| now + slack < t) {
                continue;
            }
            if lim.max_per_s > 0 {
                let cap = f64::from(lim.max_per_s);
                if !budget.entry(r).or_insert_with(|| Bucket::new((cap * 0.5).max(1.0), cap, now)).take(now) {
                    continue;
                }
            }
            if every > 0 {
                // The next one a cadence after this one was due; after a gap (no poses, a new link), from now.
                let step = next.map_or(now, |t| if t + every + slack < now { now } else { t }) + every;
                due.insert((pid, r), step);
            }
            out.push(r);
        }
        out
    }
}

impl Hub {
    /// The connections a world player's pose goes to (interest management, see the module).
    pub(crate) fn world_pose_targets(&mut self, pid: u32, key: &str, pose: &Pose, now: u64) -> Vec<ConnId> {
        let (hz, lim) = (self.cfg.pose_hz, &self.cfg.interest);
        let Some(r) = self.rooms.get_mut(key) else { return Vec::new() };
        let to = r.interest.route(pid, pose, &r.players, now, hz, lim);
        to.iter().filter_map(|o| self.players.get(o)).map(|p| p.conn).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lim(cap: u32) -> InterestLimits {
        InterestLimits { max_per_s: cap, ..InterestLimits::default() }
    }

    #[test]
    fn tiers_without_a_cap() {
        let o = [(100.0 * 100.0, 1), (300.0 * 300.0, 2), (900.0 * 900.0, 3), (5000.0 * 5000.0, 4), (f32::INFINITY, 5)];
        let got = allocate(&o, 30, &lim(0));
        assert_eq!(got, vec![(1, 0), (2, 100_000), (3, 250_000), (4, 1_000_000), (5, 1_000_000)]);
        let none = InterestLimits { beyond_us: 0, max_per_s: 0, ..InterestLimits::default() };
        assert_eq!(allocate(&o, 30, &none), vec![(1, 0), (2, 100_000), (3, 250_000)]);
    }

    #[test]
    fn the_cap_keeps_everybody_at_the_floor_and_raises_the_nearest() {
        // 63 senders all 10 m away: 63 at 1 a second, then 30 a second for as many as fit in 240.
        let o: Vec<(f32, u32)> = (1..=63).map(|s| (100.0, s)).collect();
        let got = allocate(&o, 30, &lim(240));
        assert_eq!(got.len(), 63);
        let total: u64 = got.iter().map(|&(_, e)| rate_milli(e, 30)).sum();
        assert!(total <= 240_000, "{total}");
        // 63 + 29 * 6 = 237: six at the full rate, then the rest of the room for the next ones' lower levels.
        assert_eq!(got.iter().filter(|g| g.1 == 0).count(), 6);
        assert_eq!(got[..6].iter().map(|g| g.0).collect::<Vec<_>>(), vec![1, 2, 3, 4, 5, 6]);
        assert!(got[6..].iter().all(|g| g.1 > 0));
    }

    #[test]
    fn a_crowd_past_the_cap_stretches_the_floor_and_keeps_everybody() {
        // 255 senders all 10 m away (a 256-player instance in one square, #793): one a second each would be 255 > 240.
        let o: Vec<(f32, u32)> = (1..=255).map(|s| (100.0, s)).collect();
        let got = allocate(&o, 30, &lim(240));
        assert_eq!(got.len(), 255, "everybody stays drawn");
        let total: u64 = got.iter().map(|&(_, e)| rate_milli(e, 30)).sum();
        assert!(total <= 240_000, "{total}");
        // 255 / 240 s = 1.0625 s, rounded up to whole milliseconds.
        assert_eq!(got.iter().map(|g| g.1).max(), Some(1_063_000));
        assert!(got.iter().all(|g| g.1 <= 1_500_000));
        // Past what even the slowest kept cadence fits (240 x 1.5 s = 360), the farthest go without.
        let o: Vec<(f32, u32)> = (1..=400).map(|s| (100.0 + s as f32, s)).collect();
        let got = allocate(&o, 30, &lim(240));
        assert_eq!(got.len(), 360);
        assert_eq!(got.last().map(|g| g.0), Some(360), "the nearest are kept");
        // Under the cap nothing changes: 63 others keep the one-a-second floor.
        let o: Vec<(f32, u32)> = (1..=63).map(|s| (100.0, s)).collect();
        assert!(allocate(&o, 30, &lim(240)).iter().all(|g| g.1 <= 1_000_000));
    }
}
