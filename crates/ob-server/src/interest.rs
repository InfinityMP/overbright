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
//!   player left, and on a player's first pose (that one adds the newcomer's links only, see the grid). Everything runs on the times the hub is given (the clock of
//!   the events), in the instance's player order with ties broken by number, with squared distances and integer
//!   rates: the same events give the same poses out on every machine. The game sends its pose on every second
//!   simulation tick (a fixed 30 a second), so a game's frame rate changes nothing here.
//! - **The grid (#796).** The plane is cut into square cells of [`InterestLimits::far_m`] metres and each cell lists the
//!   players in it (kept as poses arrive: a player that crosses a border moves from one list to the other). The
//!   players within `far_m` of a receiver are all in the 3 x 3 cells around its cell, so a plan measures and sorts
//!   only those (the same nearest-first order, so the same cadences, as measuring the whole instance); everybody else
//!   (farther, or with no place yet) is one tier, taken in number order without being measured. Only past 360 others
//!   at the default cap, where the cap drops senders, does that change who goes without: the lowest numbers are
//!   kept instead of the nearest. A newcomer's first pose adds its own links (what it is sent, and what each receiver
//!   gets of it at the cadence of its tier) instead of making the whole plan again, and the plan made every quarter
//!   second settles the caps. A link keeps its due time in the plan itself.
//! - **Cost.** A plan is, per player of the instance, one look at its 9 cells, a sort of the players within `far_m`
//!   and one pass over the rest; a pose then walks only the receivers the plan names.

use crate::hub::{Bucket, ConnId, Hub};
use crate::outbox::PoseRoute;
use ob_net_proto::Pose;
use std::collections::HashMap;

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

/// The plane cut into square cells of [`InterestLimits::far_m`] metres, each with the players whose last place is in it
/// (by number): the players within `far_m` of a place are all in the 3 x 3 cells around its cell, so a plan looks at
/// those and never measures the rest of the instance.
#[derive(Default)]
pub(crate) struct Grid {
    cell_m: f32,
    cells: HashMap<(i32, i32), Vec<u32>>,
    of: HashMap<u32, (i32, i32)>,
}

impl Grid {
    fn cell(&self, p: [f32; 2]) -> (i32, i32) {
        ((p[0] / self.cell_m).floor() as i32, (p[1] / self.cell_m).floor() as i32)
    }

    /// Puts a player at a place; `true` when that is another cell than before (or its first).
    pub(crate) fn place(&mut self, pid: u32, p: [f32; 2], cell_m: f32) -> bool {
        let cell_m = cell_m.max(1.0);
        if self.cell_m != cell_m {
            // The operator's radius changed (a test): start again from the places held now.
            let held: Vec<(u32, (i32, i32))> = self.of.drain().collect();
            let old = self.cell_m;
            self.cells.clear();
            self.cell_m = cell_m;
            for (id, c) in held {
                let at = [(c.0 as f32 + 0.5) * old, (c.1 as f32 + 0.5) * old];
                let nc = self.cell(at);
                self.insert(id, nc);
            }
        }
        let c = self.cell(p);
        match self.of.get(&pid) {
            Some(&old) if old == c => false,
            Some(&old) => {
                self.take_out(pid, old);
                self.insert(pid, c);
                true
            }
            None => {
                self.insert(pid, c);
                true
            }
        }
    }

    fn insert(&mut self, pid: u32, c: (i32, i32)) {
        let v = self.cells.entry(c).or_default();
        let at = v.partition_point(|&x| x < pid);
        v.insert(at, pid);
        self.of.insert(pid, c);
    }

    fn take_out(&mut self, pid: u32, c: (i32, i32)) {
        if let Some(v) = self.cells.get_mut(&c) {
            v.retain(|&x| x != pid);
            if v.is_empty() {
                self.cells.remove(&c);
            }
        }
    }

    pub(crate) fn remove(&mut self, pid: u32) {
        if let Some(c) = self.of.remove(&pid) {
            self.take_out(pid, c);
        }
    }

    /// The players in the 3 x 3 cells around `p`'s, added to `out`.
    pub(crate) fn around(&self, p: [f32; 2], out: &mut Vec<u32>) {
        let (cx, cy) = self.cell(p);
        for x in cx - 1..=cx + 1 {
            for y in cy - 1..=cy + 1 {
                if let Some(v) = self.cells.get(&(x, y)) {
                    out.extend_from_slice(v);
                }
            }
        }
    }

    #[cfg(test)]
    pub(crate) fn cell_of(&self, pid: u32) -> Option<(i32, i32)> {
        self.of.get(&pid).copied()
    }
}

/// A number from a sender's and a receiver's, spread evenly over u64 (the same on every machine).
fn spread(s: u32, r: u32) -> u64 {
    let mut x = (u64::from(s) << 32 | u64::from(r)).wrapping_mul(0x9E37_79B9_7F4A_7C15);
    x ^= x >> 32;
    x = x.wrapping_mul(0xD6E8_FEB8_6659_FD93);
    x ^ (x >> 32)
}

/// One link of the plan: a sender's pose goes to `to` every `every` µs (0: every pose); `due` is when the next is due
/// (0: not yet set). Due times step by the cadence, not from the last send, so a cadence that is not a multiple of the
/// pose spacing still comes out right on average.
#[derive(Clone, Copy)]
pub(crate) struct Link {
    to: u32,
    every: u64,
    due: u64,
}

/// One world instance's interest state (kept in its room; a room that is not a world leaves it empty).
#[derive(Default)]
pub(crate) struct Interest {
    /// Each player's last place (flat) and the grid over them.
    at: HashMap<u32, [f32; 2]>,
    grid: Grid,
    /// Sender → the receivers the plan names and how often, by receiver number.
    links: HashMap<u32, Vec<Link>>,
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
    /// The instance's players in number order with their places: what a plan works on, by index into it.
    fn roster(&self, players: &[u32]) -> Roster {
        let mut ids = players.to_vec();
        ids.sort_unstable();
        let at = ids.iter().map(|i| self.at.get(i).copied()).collect();
        Roster { near: vec![false; ids.len()], ids, at, cand: Vec::new(), others: Vec::new() }
    }

    /// The senders one receiver is sent and how often (both by index into the roster): those within `far_m` from the
    /// grid, measured and sorted nearest first (the same order as sorting the whole instance), then everybody else
    /// (farther, or no place yet) by number: one tier, so they are not measured or sorted.
    fn allocate_for(&self, r: usize, on: &mut Roster, pose_hz: u8, lim: &InterestLimits) -> Vec<(u32, u64)> {
        let f2 = lim.far_m * lim.far_m;
        let me = on.at[r];
        on.cand.clear();
        on.others.clear();
        if let Some(p) = me {
            self.grid.around(p, &mut on.cand);
            for s in &on.cand {
                let Ok(s) = on.ids.binary_search(s) else { continue };
                let d2 = dist2(me, on.at[s]);
                if s != r && d2 <= f2 {
                    on.others.push((d2, s as u32));
                }
            }
            on.others.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
        }
        if lim.beyond_us > 0 {
            // Everybody not within `far_m`, in number order.
            let near = on.others.len();
            for k in 0..near {
                on.near[on.others[k].1 as usize] = true;
            }
            for s in (0..on.ids.len()).filter(|s| *s != r && !on.near[*s]) {
                on.others.push((f32::INFINITY, s as u32));
            }
            for k in 0..near {
                on.near[on.others[k].1 as usize] = false;
            }
        }
        allocate(&on.others, pose_hz, lim)
    }

    fn plan(&mut self, players: &[u32], now: u64, pose_hz: u8, lim: &InterestLimits) {
        let mut on = self.roster(players);
        let mut by_sender: Vec<Vec<Link>> = vec![Vec::with_capacity(on.ids.len()); on.ids.len()];
        for r in 0..on.ids.len() {
            for (s, every) in self.allocate_for(r, &mut on, pose_hz, lim) {
                by_sender[s as usize].push(Link { to: on.ids[r], every, due: 0 });
            }
        }
        let mut links: HashMap<u32, Vec<Link>> = on.ids.iter().copied().zip(by_sender).collect();
        // The due times carry over (both lists are by receiver number). A link the last plan had without a due time
        // (sent at the full rate until now, or not yet) starts at a point of its cadence taken from the two numbers, so
        // a plan that finds many such links (the first one after a crowd came in) does not make them all due together:
        // a receiver's cap would then serve them in one fixed queue, and the last in the queue would wait a cycle more
        // than the others.
        for (s, new) in links.iter_mut() {
            let old = self.links.get(s).map_or(&[][..], |v| v.as_slice());
            let mut o = 0;
            for l in new.iter_mut() {
                while o < old.len() && old[o].to < l.to {
                    o += 1;
                }
                if o < old.len() && old[o].to == l.to {
                    l.due = old[o].due;
                    // A car that was near and is now past the far radius jumped (a map jump, a garage): its next pose goes
                    // at once, so nobody keeps drawing it where it was.
                    let jumped = old[o].every == 0 && l.every > lim.far_us;
                    if l.due == 0 && l.every > 0 && !jumped {
                        l.due = now + spread(*s, l.to) % l.every;
                    }
                }
            }
        }
        self.links = links;
        self.dirty = false;
    }

    /// A player's first pose, with a plan already made: its links as a receiver (what the plan would give it) and as a
    /// sender (the cadence of each receiver's tier for it), added to the plan; the next plan, within a quarter second,
    /// settles everybody's caps. One player's cost, not the instance's.
    fn introduce(&mut self, pid: u32, players: &[u32], pose_hz: u8, lim: &InterestLimits) {
        let mut on = self.roster(players);
        let Ok(r) = on.ids.binary_search(&pid) else { return };
        for (s, every) in self.allocate_for(r, &mut on, pose_hz, lim) {
            let v = self.links.entry(on.ids[s as usize]).or_default();
            let at = v.partition_point(|l| l.to < pid);
            match v.get_mut(at) {
                Some(l) if l.to == pid => l.every = every,
                _ => v.insert(at, Link { to: pid, every, due: 0 }),
            }
        }
        let me = on.at[r];
        let (n2, m2, f2) = (lim.near_m * lim.near_m, lim.mid_m * lim.mid_m, lim.far_m * lim.far_m);
        let mut out: Vec<Link> = Vec::with_capacity(on.ids.len());
        for (&r, at) in on.ids.iter().zip(&on.at) {
            if r == pid {
                continue;
            }
            let d2 = dist2(*at, me);
            let every = if d2 <= n2 {
                0
            } else if d2 <= m2 {
                lim.mid_us
            } else if d2 <= f2 {
                lim.far_us
            } else if lim.beyond_us > 0 {
                lim.beyond_us
            } else {
                continue;
            };
            out.push(Link { to: r, every, due: 0 });
        }
        self.links.insert(pid, out);
    }

    /// A player entered the instance (it is planned with its first pose).
    pub(crate) fn entered(&mut self) {}

    /// A player left the instance.
    pub(crate) fn left(&mut self, pid: u32) {
        self.at.remove(&pid);
        self.grid.remove(pid);
        self.budget.remove(&pid);
        self.links.remove(&pid);
        self.dirty = true;
    }

    /// The receivers a world player's pose goes to now (by player number) and whether it may wait for company (a car past the
    /// far radius, at the slowest cadence),
    /// and the plan made again if it is due.
    fn route(&mut self, pid: u32, pose: &Pose, players: &[u32], now: u64, pose_hz: u8, lim: &InterestLimits) -> Vec<(u32, bool)> {
        let place = [pose.position[0], pose.position[1]];
        let first = self.at.insert(pid, place).is_none();
        self.grid.place(pid, place, lim.far_m);
        if self.planned_us.is_none()
            || self.dirty
            || self.planned_us.is_some_and(|t| now.saturating_sub(t) >= lim.plan_us)
        {
            self.plan(players, now, pose_hz, lim);
            self.planned_us = Some(now);
        } else if first {
            self.introduce(pid, players, pose_hz, lim);
        }
        // Half a pose's spacing of slack: a pose that comes a little early still counts as the due one.
        let slack = 500_000 / u64::from(pose_hz.max(1));
        let Self { links, budget, .. } = self;
        let Some(to) = links.get_mut(&pid) else { return Vec::new() };
        let mut out = Vec::with_capacity(to.len());
        for l in to.iter_mut() {
            let (r, every, new) = (l.to, l.every, l.due == 0);
            if every > 0 && l.due != 0 && now + slack < l.due {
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
                let step = if l.due == 0 || l.due + every + slack < now { now } else { l.due } + every;
                l.due = step;
            }
            // The due time of a link that has sent nothing yet is 0: its first pose never waits.
            out.push((r, every > lim.far_us && !new));
        }
        out
    }
}

/// The players of an instance in number order, their places, and buffers a plan reuses.
struct Roster {
    ids: Vec<u32>,
    at: Vec<Option<[f32; 2]>>,
    /// All false between calls.
    near: Vec<bool>,
    cand: Vec<u32>,
    others: Vec<(f32, u32)>,
}

impl Hub {
    /// The connections a world player's pose goes to and how it travels to each (interest management, see the module).
    pub(crate) fn world_pose_targets(&mut self, pid: u32, key: &str, pose: &Pose, now: u64) -> Vec<(ConnId, PoseRoute)> {
        let (hz, lim) = (self.cfg.pose_hz, &self.cfg.interest);
        let Some(r) = self.rooms.get_mut(key) else { return Vec::new() };
        let to = r.interest.route(pid, pose, &r.players, now, hz, lim);
        to.iter().filter_map(|(o, can_wait)| self.players.get(o).map(|p| (p.conn, p.pose_route(*can_wait)))).collect()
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

    fn spot(i: u32, n: u32) -> [f32; 2] {
        let mut s = u64::from(i).wrapping_mul(0x9E37_79B9_7F4A_7C15) ^ u64::from(n);
        let mut f = || {
            s = s.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
            ((s >> 33) as f32) / ((1u64 << 31) as f32)
        };
        [f() * 5000.0 - 1000.0, f() * 5000.0 - 1000.0]
    }

    #[test]
    fn the_grid_moves_a_player_when_it_crosses_a_cell_and_finds_the_nine_cells_around() {
        let mut g = Grid::default();
        assert!(g.place(1, [10.0, 10.0], 1000.0), "its first place is a new cell");
        assert!(!g.place(1, [990.0, 5.0], 1000.0), "the same cell");
        assert!(g.place(1, [1001.0, 5.0], 1000.0), "across the border");
        assert_eq!(g.cell_of(1), Some((1, 0)));
        assert!(g.place(2, [-1.0, -1.0], 1000.0));
        assert_eq!(g.cell_of(2), Some((-1, -1)), "negative places floor");
        g.place(3, [3500.0, 0.0], 1000.0);
        let mut near = Vec::new();
        g.around([500.0, 500.0], &mut near);
        near.sort_unstable();
        assert_eq!(near, vec![1, 2], "player 3 is three cells away");
        g.remove(1);
        near.clear();
        g.around([500.0, 500.0], &mut near);
        assert_eq!(near, vec![2]);
        assert!(g.cells.get(&(1, 0)).is_none(), "an empty cell goes");
        // The operator's radius changes: everybody is kept, in the cells of the new size.
        g.place(2, [-1.0, -1.0], 500.0);
        assert_eq!(g.cell_of(2), Some((-1, -1)));
    }

    /// The plan from the grid is the plan from measuring everybody, for every sender within the far radius (and for
    /// all of them while the cap is not passed).
    #[test]
    fn the_grid_plan_equals_the_full_plan_within_the_radius() {
        let lim = InterestLimits::default();
        for n in [40u32, 120, 300] {
            let mut it = Interest::default();
            let ids: Vec<u32> = (1..=n).collect();
            for &i in &ids {
                let p = spot(i, n);
                it.at.insert(i, p);
                it.grid.place(i, p, lim.far_m);
            }
            let mut on = it.roster(&ids);
            for &r in ids.iter().step_by(7) {
                let plan = it.allocate_for(r as usize - 1, &mut on, 30, &lim);
                let got: HashMap<u32, u64> = plan.into_iter().map(|(s, every)| (ids[s as usize], every)).collect();
                let me = it.at.get(&r).copied();
                let mut all: Vec<(f32, u32)> =
                    ids.iter().filter(|&&s| s != r).map(|&s| (dist2(me, it.at.get(&s).copied()), s)).collect();
                all.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let want: HashMap<u32, u64> = allocate(&all, 30, &lim).into_iter().collect();
                let in_radius = |s: &u32| dist2(me, it.at.get(s).copied()) <= lim.far_m * lim.far_m;
                for s in ids.iter().filter(|s| **s != r && in_radius(s)) {
                    assert_eq!(got.get(s), want.get(s), "n {n}, receiver {r}, sender {s}");
                }
                if n <= 240 {
                    assert_eq!(got, want, "n {n}, receiver {r}: while the cap is not passed everybody is the same");
                }
            }
        }
    }

    #[test]
    fn a_first_pose_adds_the_newcomers_links_without_a_whole_plan() {
        let lim = InterestLimits::default();
        let mut it = Interest::default();
        let pose = |x: f32| Pose { position: [x, 0.0, 0.0], ..Pose::default() };
        let players = [1u32, 2, 3];
        for (i, x) in [(1u32, 0.0), (2, 100.0)] {
            it.route(i, &pose(x), &players[..2], 1_000_000, 30, &lim);
        }
        let planned = it.planned_us;
        // Player 3 comes in 240 m from 1 (mid tier) and 140 m from 2 (near). Its first pose does not make a plan again.
        it.route(3, &pose(240.0), &players, 1_010_000, 30, &lim);
        assert_eq!(it.planned_us, planned, "no whole plan for a newcomer");
        let to = |s: u32| it.links[&s].iter().map(|l| (l.to, l.every)).collect::<Vec<_>>();
        assert_eq!(to(3), vec![(1, lim.mid_us), (2, 0)], "what the others get of the newcomer, by their tiers");
        assert!(to(1).contains(&(3, lim.mid_us)) && to(2).contains(&(3, 0)), "what the newcomer gets of the others");
    }

    /// Only a car past the far radius may wait in the outbox, and not with its first pose; a near car that jumps past
    /// that radius is passed on at once, so nobody keeps drawing it where it was.
    #[test]
    fn only_cars_past_the_far_radius_wait_and_a_jump_is_passed_on_at_once() {
        let lim = InterestLimits::default();
        let mut it = Interest::default();
        let pose = |x: f32| Pose { position: [x, 0.0, 0.0], ..Pose::default() };
        let players = [1u32, 2, 3, 4];
        for (i, x) in [(1u32, 0.0), (2, 100.0), (3, 900.0), (4, 5_000.0)] {
            it.route(i, &pose(x), &players, 1_000_000, 30, &lim);
        }
        // Later poses, each at its cadence: what reaches player 1 and whether it may wait.
        let mut now = 5_000_000;
        let mut to_1 = |it: &mut Interest, s: u32, x: f32| {
            now += 1_100_000;
            it.route(s, &pose(x), &players, now, 30, &lim).into_iter().find(|t| t.0 == 1).map(|t| t.1)
        };
        assert_eq!(to_1(&mut it, 2, 100.0), Some(false), "near");
        assert_eq!(to_1(&mut it, 3, 900.0), Some(false), "inside the far radius");
        to_1(&mut it, 4, 5_000.0);
        assert_eq!(to_1(&mut it, 4, 5_000.0), Some(true), "past it");
        // Player 2 jumps 6 km away: the next plan has it on the slowest cadence, and its pose goes out all the same.
        assert_eq!(to_1(&mut it, 2, 6_000.0), Some(false), "the jump");
    }
}
