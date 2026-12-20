//! Shared traffic in free roam (protocol version 5, feature `TRAFFIC`, #864).
//!
//! - **Groups.** Every quarter second the server groups the players of each room or world instance that took the
//!   feature and drive free roam (their last pose says so, at most [`TrafficLimits::stale_us`] old): two players are
//!   linked when they are at most [`TrafficLimits::join_m`] apart (each game keeps its traffic within 250 m of its
//!   player, the original's despawn distance, so their traffic areas touch), and stay linked up to
//!   [`TrafficLimits::keep_m`] while they are in the same group, so a pair at the border does not flicker. A linked set
//!   of two or more is a group; a player in none is alone and runs its own traffic, as offline.
//! - **The owner.** One game of each group runs the group's traffic with the game's own traffic code (its pool,
//!   placer and cars, around every member): the group's owner. A group that goes on keeps its owner while it is in
//!   it; a new group, or one whose owner left, takes the member with the lowest number. Groups that merge keep the
//!   number of the one with the most members (on a tie the lowest number) and its owner.
//! - **No cars pop.** The server keeps the last state of every car it was sent. A group's owner that is new to the
//!   group, or a group that took in another one, gets the cars the server knows near its members
//!   ([`ServerMsg::TrafficCars`]); a game that becomes a member gives its own cars to the owner
//!   ([`ClientMsg::TrafficGive`]), so the cars around it go on where they were.
//! - **Hits.** A member that hits a shared car takes it over ([`ClientMsg::TrafficTake`]) and runs it in its own game
//!   as offline after a hit; it sends that car's states itself, and gives it back when it is done
//!   ([`ClientMsg::TrafficGive`]). The group learns who holds what from the next [`ServerMsg::Traffic`]. A holder that
//!   leaves the group gives its cars back to the owner through the server (their last states).
//! - **Sending by distance.** The owner (and a holder) sends its cars up ([`DatagramUp::Traffic`]); the server passes
//!   each car on to each other member by its distance from that member: every [`TrafficLimits::near_us`] within
//!   [`TrafficLimits::near_m`], every [`TrafficLimits::far_us`] within [`TrafficLimits::far_m`], never farther; nearest
//!   first within the member's allowance ([`TrafficLimits::budget_per_s`] cars a second).
//! - **Trust.** Nothing a game sends about traffic changes another player's car or progress: shared cars are scenery
//!   another game draws and meets. Every batch is size-capped and validated by the decoder; a member may send only the
//!   cars its role lets it (the owner's not held by others, a holder's own); up-rates are capped.
//! - **Modes.** [`ServerConfig::traffic`](crate::ServerConfig::traffic): `Shared` (default), `Ghost` (shared cars pass
//!   through the players that do not run them: each game's own rule) or `Local` (every player alone, as offline).

use crate::hub::{Bucket, Hub, Out};
use ob_net_proto::limits::{MAX_TRAFFIC_CARS, MAX_TRAFFIC_GROUP, MAX_TRAFFIC_HELD, TRAFFIC_BATCH};
use ob_net_proto::*;
use std::collections::{BTreeMap, HashMap};

/// The shared traffic's distances, cadences and allowances (the operator's; the defaults are the issue's numbers).
#[derive(Clone, Debug, PartialEq)]
pub struct TrafficLimits {
    /// Players this near (m, flat) share their traffic.
    pub join_m: f32,
    /// Players of one group stay in it up to this far apart.
    pub keep_m: f32,
    /// Cars this near a member go to it every `near_us`.
    pub near_m: f32,
    pub near_us: u64,
    /// Cars this near (past `near_m`) go every `far_us`; farther ones not at all.
    pub far_m: f32,
    pub far_us: u64,
    /// Cars a second the server sends one player at most, and its burst.
    pub budget_per_s: f64,
    pub budget_burst: f64,
    /// Traffic datagrams a second a player may send (more are dropped), and their burst.
    pub up_per_s: f64,
    pub up_burst: f64,
    /// How often groups are formed again.
    pub regroup_us: u64,
    /// A pose older than this does not place a player in a group.
    pub stale_us: u64,
    /// A car the server was not sent for this long is forgotten.
    pub forget_us: u64,
}

impl Default for TrafficLimits {
    fn default() -> Self {
        Self {
            join_m: 500.0,
            keep_m: 600.0,
            near_m: 150.0,
            near_us: 100_000,
            far_m: 400.0,
            far_us: 250_000,
            budget_per_s: 250.0,
            budget_burst: 50.0,
            up_per_s: 120.0,
            up_burst: 40.0,
            regroup_us: 250_000,
            stale_us: 3_000_000,
            forget_us: 5_000_000,
        }
    }
}

/// One traffic group.
#[derive(Clone, Debug)]
pub(crate) struct Group {
    owner: u32,
    /// Ascending.
    members: Vec<u32>,
    epoch: u16,
    held: Vec<TrafficHold>,
    /// The last state of each car the server was sent or handed, and when.
    cars: BTreeMap<u32, (SharedCar, u64)>,
}

/// Where a player was last seen driving free roam.
#[derive(Clone, Copy, Debug)]
struct Seen {
    at: [f32; 2],
    us: u64,
    free_roam: bool,
}

/// The hub's shared traffic state.
#[derive(Default)]
pub(crate) struct TrafficState {
    seen: HashMap<u32, Seen>,
    groups: BTreeMap<u32, Group>,
    /// Player → its group.
    member_of: HashMap<u32, u32>,
    next_group: u32,
    /// The role each player was last told.
    told: HashMap<u32, TrafficRole>,
    last_regroup: u64,
    /// When each car last went to each receiver.
    sent: HashMap<(u32, u32), u64>,
    budget: HashMap<u32, Bucket>,
    up: HashMap<u32, Bucket>,
    /// Cars sent down, all receivers (the budget check's measure).
    pub(crate) cars_down: u64,
}

/// The ground distance (a square root is exact in IEEE arithmetic: the same on every machine).
fn flat(a: [f32; 2], b: [f32; 2]) -> f32 {
    let (x, y) = (a[0] - b[0], a[1] - b[1]);
    (x * x + y * y).sqrt()
}

fn car_at(c: &SharedCar) -> [f32; 2] {
    [c.position[0], c.position[1]]
}

impl Hub {
    fn traffic_mode(&self) -> TrafficMode {
        self.cfg.traffic
    }

    /// Whether this player takes part in shared traffic: it took the feature.
    fn traffic_player(&self, pid: u32) -> bool {
        self.players.get(&pid).is_some_and(|p| p.features & features::TRAFFIC != 0)
    }

    /// A pose went through: where the player is and whether it drives free roam.
    pub(crate) fn traffic_pose(&mut self, pid: u32, pose: &Pose) {
        let us = self.traffic_now;
        self.traffic.seen.insert(
            pid,
            Seen { at: [pose.position[0], pose.position[1]], us, free_roam: pose.activity == Activity::FreeRoam },
        );
    }

    /// The group a player is in and the player's role there now.
    pub fn traffic_role(&self, pid: u32) -> TrafficRole {
        let mode = self.traffic_mode();
        let Some(g) = self.traffic.member_of.get(&pid).and_then(|g| self.traffic.groups.get(g).map(|x| (*g, x))) else {
            return TrafficRole { mode, ..Default::default() };
        };
        let (id, g) = g;
        TrafficRole {
            mode,
            group: id,
            epoch: g.epoch,
            owner: g.owner,
            members: g.members.clone(),
            held: g.held.clone(),
        }
    }

    /// Cars the server sent players so far (the bandwidth measure of the tests).
    pub fn traffic_cars_sent(&self) -> u64 {
        self.traffic.cars_down
    }

    /// The tick's part: groups formed again every `regroup_us`, roles told, cars forgotten.
    pub(crate) fn traffic_tick(&mut self, now: u64) {
        self.traffic_now = now;
        if now.saturating_sub(self.traffic.last_regroup) < self.cfg.traffic_limits.regroup_us {
            return;
        }
        self.traffic.last_regroup = now;
        self.traffic_regroup(now);
    }

    /// Forms the groups again from the players' last places, hands cars to owners that need them and tells every
    /// player whose role changed.
    pub(crate) fn traffic_regroup(&mut self, now: u64) {
        let lim = self.cfg.traffic_limits.clone();
        let forget = lim.forget_us;
        for g in self.traffic.groups.values_mut() {
            g.cars.retain(|_, (_, at)| now.saturating_sub(*at) <= forget);
        }
        // Who can be grouped, room by room, ascending.
        let mut by_room: BTreeMap<String, Vec<(u32, [f32; 2])>> = BTreeMap::new();
        let mode = self.traffic_mode();
        let mut ids: Vec<u32> = self.players.keys().copied().collect();
        ids.sort_unstable();
        for pid in ids {
            let Some(p) = self.players.get(&pid) else { continue };
            if !self.traffic_player(pid) || mode == TrafficMode::Local {
                continue;
            }
            let Some(s) = self.traffic.seen.get(&pid) else { continue };
            if !s.free_roam || now.saturating_sub(s.us) > lim.stale_us {
                continue;
            }
            // In a race the room runs no shared traffic.
            if self.rooms.get(&p.room).is_some_and(|r| r.race.is_some()) {
                continue;
            }
            by_room.entry(p.room.clone()).or_default().push((pid, s.at));
        }
        let old_groups = std::mem::take(&mut self.traffic.groups);
        let old_member = std::mem::take(&mut self.traffic.member_of);
        let mut new_groups: BTreeMap<u32, Group> = BTreeMap::new();
        let mut handed: Vec<(u32, Vec<SharedCar>)> = Vec::new();
        for ps in by_room.into_values() {
            // Union-find over the room's players.
            let n = ps.len();
            let mut root: Vec<usize> = (0..n).collect();
            fn find(r: &mut [usize], mut i: usize) -> usize {
                while r[i] != i {
                    r[i] = r[r[i]];
                    i = r[i];
                }
                i
            }
            for i in 0..n {
                for j in i + 1..n {
                    let d = flat(ps[i].1, ps[j].1);
                    let same =
                        old_member.get(&ps[i].0).is_some() && old_member.get(&ps[i].0) == old_member.get(&ps[j].0);
                    if d <= lim.join_m || (same && d <= lim.keep_m) {
                        let (a, b) = (find(&mut root, i), find(&mut root, j));
                        if a != b {
                            root[a.max(b)] = a.min(b);
                        }
                    }
                }
            }
            let mut sets: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
            for i in 0..n {
                let r = find(&mut root, i);
                sets.entry(r).or_default().push(i);
            }
            for (_, set) in sets {
                if set.len() < 2 {
                    continue;
                }
                let mut members: Vec<u32> = set.iter().map(|&i| ps[i].0).collect();
                members.truncate(MAX_TRAFFIC_GROUP);
                // The old groups its members come from, with how many of them each brings.
                let mut from: BTreeMap<u32, usize> = BTreeMap::new();
                for m in &members {
                    if let Some(&g) = old_member.get(m) {
                        *from.entry(g).or_default() += 1;
                    }
                }
                let kept = from
                    .iter()
                    .filter(|(g, _)| !new_groups.contains_key(g))
                    .max_by(|a, b| a.1.cmp(b.1).then(b.0.cmp(a.0)))
                    .map(|(&g, _)| g);
                let (id, mut group) = match kept.and_then(|g| old_groups.get(&g).map(|x| (g, x.clone()))) {
                    Some((g, mut old)) => {
                        let before = (old.owner, old.members.clone(), old.held.clone());
                        if !members.contains(&old.owner) {
                            old.owner = members[0];
                        }
                        old.members = members.clone();
                        old.held.retain(|h| members.contains(&h.player) && h.player != old.owner);
                        if before != (old.owner, old.members.clone(), old.held.clone()) {
                            old.epoch = old.epoch.wrapping_add(1);
                        }
                        (g, old)
                    }
                    None => {
                        self.traffic.next_group = self.traffic.next_group.wrapping_add(1).max(1);
                        let g = self.traffic.next_group;
                        (
                            g,
                            Group {
                                owner: members[0],
                                members: members.clone(),
                                epoch: 1,
                                held: Vec::new(),
                                cars: BTreeMap::new(),
                            },
                        )
                    }
                };
                // Cars the owner did not run until now: the kept group's when its owner is new to it, and every other
                // old group's that a member comes from, near the group's members; held cars stay with their holders.
                let owner_was = kept.and_then(|g| old_groups.get(&g)).map(|g| g.owner);
                let mut inherit: Vec<SharedCar> = Vec::new();
                for (&g, _) in &from {
                    let Some(old) = old_groups.get(&g) else { continue };
                    let own = Some(g) == kept && owner_was == Some(group.owner);
                    for (&cid, &(car, at)) in &old.cars {
                        let held = group.held.iter().any(|h| h.car == cid);
                        let near = members.iter().any(|m| {
                            ps.iter().find(|p| p.0 == *m).is_some_and(|p| flat(p.1, car_at(&car)) <= lim.keep_m)
                        });
                        if !near || held {
                            continue;
                        }
                        group.cars.entry(cid).or_insert((car, at));
                        // A car the old owner ran that this owner does not have yet; also a car a holder that is
                        // gone from the group held.
                        let was_held_elsewhere = old.held.iter().any(|h| h.car == cid && !members.contains(&h.player));
                        if !own || was_held_elsewhere {
                            inherit.push(car);
                        }
                    }
                }
                if !inherit.is_empty() {
                    let o = ps.iter().find(|p| p.0 == group.owner).map_or([0.0; 2], |p| p.1);
                    inherit.sort_by(|a, b| flat(car_at(a), o).total_cmp(&flat(car_at(b), o)).then(a.id.cmp(&b.id)));
                    inherit.dedup_by_key(|c| c.id);
                    inherit.truncate(MAX_TRAFFIC_CARS);
                    handed.push((group.owner, inherit));
                }
                for &m in &members {
                    self.traffic.member_of.insert(m, id);
                }
                new_groups.insert(id, group);
            }
        }
        // Held cars of groups that ended: their last states go nowhere (no group, no owner): the holder keeps them as
        // its own traffic (it is alone now).
        self.traffic.groups = new_groups;
        for (owner, cars) in handed {
            let epoch = self.traffic.groups.get(&self.traffic.member_of[&owner]).map_or(0, |g| g.epoch);
            if let Some(c) = self.players.get(&owner).map(|p| p.conn) {
                self.send(c, ServerMsg::TrafficCars { epoch, cars });
            }
        }
        self.traffic_tell(now);
    }

    /// Tells every traffic player whose role changed (and a new one its first).
    fn traffic_tell(&mut self, _now: u64) {
        let mut ids: Vec<u32> = self.players.keys().copied().filter(|&p| self.traffic_player(p)).collect();
        ids.sort_unstable();
        for pid in ids {
            let role = self.traffic_role(pid);
            if self.traffic.told.get(&pid) == Some(&role) {
                continue;
            }
            self.traffic.told.insert(pid, role.clone());
            if let Some(c) = self.players.get(&pid).map(|p| p.conn) {
                self.send(c, ServerMsg::Traffic(role));
            }
        }
    }

    /// A player left the server or its room: its group is formed again now, and its traffic state is forgotten.
    pub(crate) fn traffic_gone(&mut self, pid: u32, now: u64) {
        self.traffic.seen.remove(&pid);
        self.traffic.told.remove(&pid);
        self.traffic.budget.remove(&pid);
        self.traffic.up.remove(&pid);
        self.traffic.sent.retain(|(r, _), _| *r != pid);
        if self.traffic.member_of.contains_key(&pid) {
            self.traffic_regroup(now);
        }
    }

    /// [`ClientMsg::TrafficTake`]: a member that is not the owner takes a car of its group it hit.
    pub(crate) fn traffic_take(&mut self, pid: u32, car: u32, now: u64) {
        let Some(&gid) = self.traffic.member_of.get(&pid) else { return };
        let Some(g) = self.traffic.groups.get_mut(&gid) else { return };
        if g.owner == pid || g.held.iter().any(|h| h.car == car) || g.held.len() >= MAX_TRAFFIC_HELD {
            return;
        }
        if !g.cars.contains_key(&car) {
            return;
        }
        g.held.push(TrafficHold { car, player: pid });
        g.epoch = g.epoch.wrapping_add(1);
        log::debug!("traffic: player {pid} holds car {car} in group {gid}");
        self.traffic_tell(now);
    }

    /// [`ClientMsg::TrafficGive`]: cars back to the group's owner (a holder's, or a new member's own traffic).
    pub(crate) fn traffic_give(&mut self, pid: u32, cars: Vec<SharedCar>, now: u64) {
        let Some(&gid) = self.traffic.member_of.get(&pid) else { return };
        let Some(g) = self.traffic.groups.get_mut(&gid) else { return };
        if g.owner == pid {
            return;
        }
        let mut given = Vec::new();
        let mut changed = false;
        for c in cars {
            // A car held by somebody else, or one of the group's that this player does not hold, is not its to give.
            let holder = g.held.iter().find(|h| h.car == c.id).map(|h| h.player);
            match holder {
                Some(h) if h != pid => continue,
                Some(_) => {
                    g.held.retain(|h| h.car != c.id);
                    changed = true;
                }
                None if g.cars.contains_key(&c.id) => continue,
                None => {}
            }
            g.cars.insert(c.id, (c, now));
            given.push(c);
        }
        if changed {
            g.epoch = g.epoch.wrapping_add(1);
        }
        let (owner, epoch) = (g.owner, g.epoch);
        if !given.is_empty()
            && let Some(c) = self.players.get(&owner).map(|p| p.conn)
        {
            self.send(c, ServerMsg::TrafficCars { epoch, cars: given });
        }
        if changed {
            self.traffic_tell(now);
        }
    }

    /// [`DatagramUp::Traffic`]: a member's cars, kept and passed on to the other members by distance.
    pub(crate) fn traffic_batch(&mut self, pid: u32, batch: TrafficBatch, now: u64) {
        self.traffic_now = now;
        let lim = self.cfg.traffic_limits.clone();
        if !self.traffic.up.entry(pid).or_insert_with(|| Bucket::new(lim.up_burst, lim.up_per_s, now)).take(now) {
            return;
        }
        let Some(&gid) = self.traffic.member_of.get(&pid) else { return };
        if gid != batch.group {
            return;
        }
        let Some(g) = self.traffic.groups.get_mut(&gid) else { return };
        // Only the cars this player may send: the owner's that others do not hold, a holder's own.
        let cars: Vec<SharedCar> = batch
            .cars
            .into_iter()
            .filter(|c| match g.held.iter().find(|h| h.car == c.id) {
                Some(h) => h.player == pid,
                None => g.owner == pid,
            })
            .collect();
        for c in &cars {
            g.cars.insert(c.id, (*c, now));
        }
        let (members, epoch) = (g.members.clone(), g.epoch);
        for m in members {
            if m == pid {
                continue;
            }
            let (Some(seen), Some(conn)) = (self.traffic.seen.get(&m).copied(), self.players.get(&m).map(|p| p.conn))
            else {
                continue;
            };
            let mut due: Vec<(f32, SharedCar)> = cars
                .iter()
                .filter_map(|c| {
                    let d = flat(seen.at, car_at(c));
                    let every = if d <= lim.near_m {
                        lim.near_us
                    } else if d <= lim.far_m {
                        lim.far_us
                    } else {
                        return None;
                    };
                    // A little slack: a batch that comes a few milliseconds early still counts as the next one.
                    let last = self.traffic.sent.get(&(m, c.id)).copied();
                    last.is_none_or(|t| now.saturating_sub(t) + 20_000 >= every).then_some((d, *c))
                })
                .collect();
            due.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.id.cmp(&b.1.id)));
            let bucket =
                self.traffic.budget.entry(m).or_insert_with(|| Bucket::new(lim.budget_burst, lim.budget_per_s, now));
            let mut out: Vec<SharedCar> = Vec::new();
            for (_, c) in due {
                if !bucket.take(now) {
                    break;
                }
                self.traffic.sent.insert((m, c.id), now);
                out.push(c);
            }
            self.traffic.cars_down += out.len() as u64;
            for chunk in out.chunks(TRAFFIC_BATCH) {
                let b = TrafficBatch { group: gid, epoch, sent_us: batch.sent_us, cars: chunk.to_vec() };
                self.push_out(Out::Datagram(conn, DatagramDown::Traffic(b)));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::flat;

    #[test]
    fn flat_distance() {
        assert_eq!(flat([0.0, 0.0], [3.0, 4.0]), 5.0);
    }
}
