//! Online shared traffic (#864): one game of a group runs the traffic with the game's own traffic code, the others draw
//! and meet its cars. Nothing here runs offline or when the game is alone: [`Traffic::shared`] is None then, and every
//! step takes the native path (`explore.rs`, `think.rs` test `shared.is_some()` / `remote` / peers only).
//!
//! - **The owner** (the group's game that runs the traffic) runs the pool as offline, with the group's other players
//!   as more human racers: a car stays while it is near any of them (the original's 0x417BB0 → 0x5F0FC0 measures from
//!   every world player slot, **verified**, the disassembly), the placer draws which human it places for (0x42F800's
//!   0x5EA4F0 over the human count 0x8900BC, **verified**) and draws a spacing for each human (0x42F910's loop over
//!   0x8900BC → 0x418240, **verified**). It sends its cars every [`SEND_EVERY_TICKS`] ticks (10 a second).
//! - **A member** draws the owner's cars where the owner had them [`DRAW_DELAY_S`] earlier, on the server's clock
//!   (Hermite between the samples by their velocities, the orientation slerped), and meets them as bodies of their
//!   true mass. A member that hits one takes it over: the car leaves the owner's feed and rolls in this game on the
//!   MeloMvr, as offline after a hit (`traffic_settle`); its states go up with this game's batches. When it has come
//!   to rest or the player is far from it, it goes back to the owner, which puts it on a lane again
//!   ([`TrafficLane::adopt`](ob_sim::ai::traffic::TrafficLane::adopt)). With `ghost` (the room's Ghost mode) a
//!   member's car passes through shared cars.
//! - **Changes.** Becoming a member, the game hands its placed cars to the owner and draws them from its last states
//!   until the owner's arrive, so nothing pops; becoming the owner or alone again, it takes the cars it draws onto
//!   lanes where they are. The pool never stays above the native size for long: extra parked cars go
//!   ([`Traffic::pool_cap`]).
//! - **Any frame rate.** Everything runs in the 1/60 s ticks; the clock is the tick count's, and samples are only
//!   used once their time has come, so the cars drawn at a tick are the same at 30, 60, 120 and 200 frames a second.

use super::{Traffic, TrafficCar};
use crate::*;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

/// How far behind the server's clock a member draws shared cars (s): two of the owner's sends, so a sample is nearly
/// always there on either side.
pub const DRAW_DELAY_S: f64 = 0.2;
/// How long a car is carried on its last velocity past its last sample (s), then held.
pub const EXTRAPOLATE_S: f64 = 0.15;
/// A shared car with no sample for this long (past the draw time) is gone (s).
pub const STALE_S: f64 = 1.5;
/// Two times this close are one (the wire carries microseconds).
pub const SAME_TIME_S: f64 = 1.5e-6;
/// The owner (and a holder) sends its cars every this many ticks: 10 a second at the 60 Hz tick.
pub const SEND_EVERY_TICKS: u64 = 6;
/// Samples kept per car or player.
pub const KEEP_SAMPLES: usize = 24;
/// A taken car goes back to the owner after resting (under [`REST_SPEED`]) this long (s), or once the player is
/// farther than [`GIVE_BACK_FAR`] (m).
pub const REST_S: f32 = 2.0;
pub const REST_SPEED: f32 = 0.5;
pub const GIVE_BACK_FAR: f32 = 150.0;
/// Cars one give-back hands over at most (the protocol's `TRAFFIC_GIVE`).
pub const GIVE_MAX: usize = 16;

/// One shared car's state as the network carries it (the protocol's `SharedCar`, mapped by the game).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SharedCarState {
    pub id: u32,
    /// The car type number.
    pub model: u16,
    /// Hit: rolling free on the MeloMvr.
    pub hit: bool,
    pub brake: bool,
    pub headlights: bool,
    pub position: Vec3,
    pub orientation: glam::Quat,
    pub velocity: Vec3,
}

/// Another member's car as its poses say (the owner's view of the group's humans).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PeerSample {
    pub time_s: f64,
    pub position: Vec3,
    pub velocity: Vec3,
    pub forward: Vec3,
}

/// What the game sends for the shared traffic (drained by it after each frame).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct SharedOut {
    /// The cars this game runs for the group, with the clock (s) they were taken at.
    pub batches: Vec<(f64, Vec<SharedCarState>)>,
    /// Cars this game hit and took over.
    pub takes: Vec<u32>,
    /// Cars handed to the owner.
    pub gives: Vec<SharedCarState>,
}

/// This game's part in the group's traffic.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SharedRole {
    /// Runs its own traffic, as offline (no group).
    Alone,
    /// Runs the group's traffic; `held`: cars other members run after hitting them.
    Owner { group: u32, epoch: u16, held: BTreeSet<u32> },
    /// Draws the owner's cars; `mine`: the ones this game took after hitting them (as the server says); `others`: the
    /// ones other members hold.
    Member { group: u32, epoch: u16, mine: BTreeSet<u32>, others: BTreeSet<u32> },
}

/// The shared traffic's state of one game ([`Traffic::shared`]).
pub struct SharedTraffic {
    /// This player's number (car identities: number × 65536 + count).
    pub me: u32,
    pub group: u32,
    pub epoch: u16,
    pub owner: bool,
    /// Shared cars pass through this game's car (a member's, the room's Ghost mode).
    pub ghost: bool,
    /// The server's clock at this tick (s), as the game set it and the ticks moved it on.
    pub clock_s: f64,
    ticks: u64,
    /// The other members' cars (owner).
    pub peers: BTreeMap<u32, VecDeque<PeerSample>>,
    /// The group's other members as the server last said ([`SharedTraffic::set_members`]); None: not said, every pose
    /// counts. A player of the world that is not in the group is no human of this traffic's.
    pub members: Option<BTreeSet<u32>>,
    /// Shared cars as received, by identity, each with its samples' times (s).
    pub feed: BTreeMap<u32, VecDeque<(f64, SharedCarState)>>,
    /// Car models by type number, and the type names they are known by.
    pub models: BTreeMap<u16, Arc<Car>>,
    pub names: Vec<String>,
    /// Model numbers a shared car needs and this game has not loaded (the game loads them).
    pub wanted: BTreeSet<u16>,
    /// Cars others run (owner) or this game runs though it is not the owner (member).
    pub held_elsewhere: BTreeSet<u32>,
    /// The cars this game runs though it is not the owner: the server's list, and the takes it has not answered yet.
    pub mine: BTreeSet<u32>,
    /// Takes the server has not answered yet (a member's): the car stays this game's until a role lists it under this
    /// game (taken) or under another member (that one's: drawn from its sends again). A role that lists it under nobody
    /// was sent before the server had the take.
    pub taking: BTreeSet<u32>,
    /// How long each car this game took has rested (s).
    rest: BTreeMap<u32, f32>,
    /// The last states this game sent of each car it sends, as the others received them (the wire's microsecond time
    /// and normalised orientation): a car this game hands on is drawn from them, as every other game draws it.
    sent: BTreeMap<u32, VecDeque<(f64, SharedCarState)>>,
    placements: u16,
    pub out: SharedOut,
}

impl SharedTraffic {
    pub fn new(me: u32, names: Vec<String>, clock_s: f64) -> SharedTraffic {
        SharedTraffic {
            me,
            group: 0,
            epoch: 0,
            owner: true,
            ghost: false,
            clock_s,
            ticks: 0,
            peers: BTreeMap::new(),
            members: None,
            feed: BTreeMap::new(),
            models: BTreeMap::new(),
            names,
            wanted: BTreeSet::new(),
            held_elsewhere: BTreeSet::new(),
            mine: BTreeSet::new(),
            taking: BTreeSet::new(),
            rest: BTreeMap::new(),
            sent: BTreeMap::new(),
            placements: 0,
            out: SharedOut::default(),
        }
    }

    fn fresh_id(&mut self) -> u32 {
        self.placements = self.placements.wrapping_add(1).max(1);
        (self.me << 16) | u32::from(self.placements)
    }

    /// A car's model number (its type's place in the game's list).
    pub fn model_of(&self, car: &Car) -> u16 {
        self.names.iter().position(|n| *n == car.car_type.name).unwrap_or(0) as u16
    }

    /// The other members' cars at this tick, as the traffic's avoidance and placer see a human racer.
    /// Taken at the same delay as the cars are drawn, so a pose is used only once its time has come (any frame rate
    /// places the same).
    pub fn humans(&self) -> Vec<ob_sim::ai::traffic::Other> {
        let t = self.clock_s - DRAW_DELAY_S;
        self.peers
            .values()
            .enumerate()
            .filter_map(|(k, s)| {
                let p = sample_peer(s, t)?;
                Some(ob_sim::ai::traffic::Other {
                    position: p.position.truncate(),
                    z: p.position.z,
                    velocity: p.velocity.truncate(),
                    forward: p.forward.truncate().normalize_or(Vec2::X),
                    half: Vec2::new(2.3, 0.95),
                    traffic: None,
                    human: true,
                    id: usize::MAX - 100 - k,
                    accel: glam::Vec2::ZERO,
                    coord: None,
                })
            })
            .collect()
    }

    /// The group's members (the server's role): only their poses count as the group's humans; a player that left the
    /// group is forgotten at once (its last pose would otherwise stay a human that cars are placed and kept around).
    pub fn set_members(&mut self, members: impl IntoIterator<Item = u32>) {
        let me = self.me;
        let m: BTreeSet<u32> = members.into_iter().filter(|&p| p != me).collect();
        self.peers.retain(|p, _| m.contains(p));
        self.members = Some(m);
    }

    /// A peer's pose, its time on the server's clock (s). A player not in the group is not taken.
    pub fn push_peer(&mut self, player: u32, s: PeerSample) {
        if self.members.as_ref().is_some_and(|m| !m.contains(&player)) {
            return;
        }
        let q = self.peers.entry(player).or_default();
        if q.back().is_some_and(|b| b.time_s >= s.time_s) {
            return;
        }
        q.push_back(s);
        while q.len() > KEEP_SAMPLES {
            q.pop_front();
        }
    }

    /// A batch of shared cars taken at `time_s` (the server's clock). A car this game runs itself is not taken from
    /// the network: the owner keeps its own (it takes only the cars others hold), a member keeps the ones it took.
    pub fn push_batch(&mut self, time_s: f64, cars: &[SharedCarState]) {
        for c in cars {
            let ours = if self.owner { !self.held_elsewhere.contains(&c.id) } else { self.mine.contains(&c.id) };
            if ours {
                continue;
            }
            if !self.models.contains_key(&c.model) {
                self.wanted.insert(c.model);
            }
            let q = self.feed.entry(c.id).or_default();
            if q.back().is_some_and(|b| b.0 >= time_s) {
                continue;
            }
            q.push_back((time_s, *c));
            while q.len() > KEEP_SAMPLES {
                q.pop_front();
            }
        }
    }
}

fn sample_peer(q: &VecDeque<PeerSample>, t: f64) -> Option<PeerSample> {
    let last = *q.back()?;
    if t >= last.time_s {
        let dt = (t - last.time_s).min(EXTRAPOLATE_S) as f32;
        return Some(PeerSample { position: last.position + last.velocity * dt, time_s: t, ..last });
    }
    let i = q.iter().position(|s| s.time_s > t)?;
    if i == 0 {
        return Some(q[0]);
    }
    let (a, b) = (q[i - 1], q[i]);
    let u = ((t - a.time_s) / (b.time_s - a.time_s)) as f32;
    Some(PeerSample {
        time_s: t,
        position: a.position.lerp(b.position, u),
        velocity: a.velocity.lerp(b.velocity, u),
        forward: a.forward.lerp(b.forward, u),
    })
}

/// A shared car at time `t` (s) from its samples taken up to then: Hermite between the two around `t` by their
/// velocities, the orientation slerped; past the last, carried on its velocity for at most [`EXTRAPOLATE_S`], then
/// held. None before the first sample or once the last is [`STALE_S`] old.
pub fn sample_car(q: &VecDeque<(f64, SharedCarState)>, t: f64) -> Option<SharedCarState> {
    let (lt, last) = *q.back()?;
    if t - lt > STALE_S {
        return None;
    }
    // At a sample's time (to the wire's microsecond): the sample itself, to the bit.
    if let Some(&(_, at)) = q.iter().rev().find(|s| (s.0 - t).abs() <= SAME_TIME_S) {
        return Some(at);
    }
    if t >= lt {
        let dt = (t - lt).min(EXTRAPOLATE_S) as f32;
        return Some(SharedCarState { position: last.position + last.velocity * dt, ..last });
    }
    let i = q.iter().position(|s| s.0 > t)?;
    if i == 0 {
        return None;
    }
    let ((ta, a), (tb, b)) = (q[i - 1], q[i]);
    let h = (tb - ta) as f32;
    let u = ((t - ta) / (tb - ta)) as f32;
    let (u2, u3) = (u * u, u * u * u);
    let position = a.position * (2.0 * u3 - 3.0 * u2 + 1.0)
        + a.velocity * h * (u3 - 2.0 * u2 + u)
        + b.position * (-2.0 * u3 + 3.0 * u2)
        + b.velocity * h * (u3 - u2);
    let velocity = a.velocity.lerp(b.velocity, u);
    let orientation = a.orientation.slerp(b.orientation, u).normalize();
    Some(SharedCarState {
        position,
        velocity,
        orientation,
        hit: b.hit && a.hit,
        brake: a.brake,
        headlights: a.headlights,
        ..b
    })
}

/// A car's shared state now.
pub fn car_state(s: &SharedTraffic, c: &TrafficCar) -> SharedCarState {
    SharedCarState {
        id: c.shared_id,
        model: s.model_of(&c.car),
        hit: c.state.melo.is_some(),
        brake: c.controls.brake > 0.0,
        headlights: true,
        position: c.state.position,
        orientation: c.state.orientation,
        velocity: c.state.velocity,
    }
}

/// Puts a remote car where its sample says: placed as a traffic car is drawn and met (its wheels down and rolling).
fn pose_remote(c: &mut TrafficCar, s: &SharedCarState) {
    c.state.position = s.position;
    c.state.orientation = s.orientation;
    c.state.velocity = s.velocity;
    c.state.spin = Vec3::ZERO;
    c.state.angular_momentum = Vec3::ZERO;
    c.state.streamed = true;
    c.state.traffic = true;
    let speed = s.velocity.dot(c.state.orientation * Vec3::X);
    c.state.set_exported_forward_speed(speed);
    for (ws, wheel) in c.state.wheels.iter_mut().zip(&c.car.car_type.wheels) {
        ws.spin = speed / wheel.radius;
        ws.on_ground = true;
        ws.sliding = false;
        ws.slip = 0.0;
    }
    c.controls.brake = if s.brake { 1.0 } else { 0.0 };
}

/// A traffic car run by another game.
fn remote_car(car: Arc<Car>, s: &SharedCarState) -> TrafficCar {
    let h = &car.car_type.handling;
    let driver = ob_sim::ai::driver::AiDriver::new(h, car.car_type.suv, ob_sim::ai::traffic::TRAFFIC_THROTTLE_CAP);
    let accel = Arc::new(ob_assets::handling::acceleration(h));
    let state = CarState::new(s.position, 0.0);
    let mut c = TrafficCar {
        car,
        id: CarId::new(),
        state,
        lane: None,
        driver,
        controls: Default::default(),
        mover: None,
        plan: None,
        rating: 0.0,
        stopped: false,
        belt: Default::default(),
        accel,
        active: true,
        held: false,
        coast: None,
        coord: None,
        shared_id: s.id,
        remote: true,
    };
    pose_remote(&mut c, s);
    c
}

/// Takes a car onto this game's own traffic where it is: on a lane at its speed (the TrafficMover), or rolling on the
/// MeloMvr when it was hit or no lane runs its way there.
fn adopt(world: &Region, routes: &ob_formats::formats::route_data::RouteFile, c: &mut TrafficCar, s: &SharedCarState) {
    use ob_sim::ai::traffic::{TrafficLane, TrafficMover};
    pose_remote(c, s);
    c.remote = false;
    c.held = false;
    c.active = true;
    c.coast = None;
    c.coord = None;
    c.plan = None;
    c.belt.belt = None;
    c.shared_id = s.id;
    let forward = (s.orientation * Vec3::X).truncate().normalize_or(Vec2::X);
    let rng = ob_core::game_rng::GameRng(s.id);
    let lane = TrafficLane::adopt(routes, s.position.truncate(), forward, &rng);
    match lane {
        Some((lane, _)) if !s.hit => {
            let speed = s.velocity.truncate().length();
            c.lane = Some(lane);
            c.state.leave_melo();
            c.mover = Some(TrafficMover {
                position: s.position.truncate(),
                heading: ob_core::detmath::atan2(forward.y, forward.x),
                speed,
            });
            let position = c.state.position;
            c.plan = c.lane.as_mut().and_then(|l| l.update(routes, position, speed));
        }
        lane => {
            // Rolling: it keeps a lane (`adopt_rolling` where no lane runs its way), so it stays one of the traffic's
            // cars, drawn, met and sent on like a car this game hit itself. Without one it would be parked: gone for
            // every game.
            c.lane = match lane {
                Some((l, _)) => Some(l),
                None => TrafficLane::adopt_rolling(routes, s.position.truncate(), forward, &rng),
            };
            c.mover = None;
            c.state.melo = Some(ob_sim::melo::Melo::new(&c.car, &c.state, c.rating));
        }
    }
    let _ = world;
}

/// A car this game hands nobody and no longer needs, parked as the placer parks a car no human is near (it has no lane
/// and is neither drawn nor met; the placer may place it again). Its shared identity goes with it.
fn park(c: &mut TrafficCar) {
    c.lane = None;
    c.mover = None;
    c.plan = None;
    c.coast = None;
    c.coord = None;
    c.belt.belt = None;
    c.state.leave_melo();
    c.shared_id = 0;
}

/// A time as the wire carries it and a receiver reads it back (whole microseconds of the server's clock).
fn wire_time(t: f64) -> f64 {
    ((t * 1e6) as u64) as f64 / 1e6
}

/// How a car this game ran is drawn from now on ([`to_remote`]).
#[derive(Clone, Copy, PartialEq)]
enum Handed {
    /// From what this game sent of it (as every other game draws it), else from its state now: the car goes on
    /// without a pop until the next runner's sends come.
    Sent,
    /// Only from the next runner's sends: this game's own sends of it were not passed on (a take another member won).
    Runner,
}

/// A car this game ran that another game runs from now on: drawn from that game's sends; until they come, from what
/// this game sent of it, so every game draws it from the same samples.
fn to_remote(s: &mut SharedTraffic, c: &mut TrafficCar, how: Handed) -> SharedCarState {
    let st = car_state(s, c);
    c.remote = true;
    c.lane = None;
    c.mover = None;
    c.state.leave_melo();
    s.rest.remove(&st.id);
    let sent = s.sent.remove(&st.id);
    let old = s.feed.remove(&st.id).unwrap_or_default();
    let mut q: VecDeque<(f64, SharedCarState)> = match (how, sent) {
        (Handed::Sent, Some(q)) if !q.is_empty() => q,
        (Handed::Sent, _) => VecDeque::from([(s.clock_s, st)]),
        (Handed::Runner, _) => VecDeque::new(),
    };
    for x in old {
        if q.back().is_none_or(|b| b.0 < x.0) {
            q.push_back(x);
        }
    }
    if !q.is_empty() {
        s.feed.insert(st.id, q);
    }
    st
}

/// The shared identities of the cars this game runs itself.
fn local_ids(t: &Traffic) -> BTreeSet<u32> {
    t.cars.iter().filter(|c| !c.remote && c.shared_id != 0).map(|c| c.shared_id).collect()
}

/// A change of this game's role (the server's word, mapped by the game).
///
/// `player`: this game's player car's place (a game that becomes a member hands the owner only the cars near the group's
/// players; the others go, as the original's placer takes away a car no human is near).
pub fn set_role(
    world: &Region,
    t: &mut Traffic,
    role: SharedRole,
    me: u32,
    names: &[String],
    clock_s: f64,
    player: Vec2,
) {
    match role {
        SharedRole::Alone => {
            let Some(mut s) = t.shared.take() else { return };
            // Every car it draws becomes its own, where it is.
            adopt_remote(world, t, &mut s, |_| true);
            t.pool_cap = Some(t.pool_cap.unwrap_or(t.cars.len()));
        }
        SharedRole::Owner { group, epoch, held } => {
            let mut s = t.shared.take().unwrap_or_else(|| Box::new(SharedTraffic::new(me, names.to_vec(), clock_s)));
            let was_member = !s.owner;
            if t.pool_cap.is_none() {
                t.pool_cap = Some(t.cars.iter().filter(|c| !c.remote).count());
            }
            s.group = group;
            s.epoch = epoch;
            s.owner = true;
            // Cars it took as a member are simply its own now; cars others hold stay remote.
            s.mine.clear();
            s.taking.clear();
            s.held_elsewhere = held.clone();
            if was_member {
                adopt_remote(world, t, &mut s, |id| !held.contains(&id));
            }
            // Its own cars others took: drawn from their feed from now on.
            let taken: Vec<usize> = (0..t.cars.len())
                .filter(|&i| !t.cars[i].remote && t.cars[i].shared_id != 0 && held.contains(&t.cars[i].shared_id))
                .collect();
            for i in taken {
                to_remote(&mut s, &mut t.cars[i], Handed::Sent);
            }
            // A car given back by its holder (no longer held) the owner gets with `cars_given`.
            ids_for_placed(t, &mut s);
            t.shared = Some(s);
        }
        SharedRole::Member { group, epoch, mine, others } => {
            let mut s = t.shared.take().unwrap_or_else(|| Box::new(SharedTraffic::new(me, names.to_vec(), clock_s)));
            if t.pool_cap.is_none() {
                t.pool_cap = Some(t.cars.iter().filter(|c| !c.remote).count());
            }
            let (was_owner, new_group) = (s.owner, s.group != group);
            s.group = group;
            s.epoch = epoch;
            s.owner = false;
            // Cars other members hold: this game does not take them.
            s.held_elsewhere = others.clone();
            if was_owner || new_group {
                s.taking.clear();
                // Its own placed cars near the group's players go to the owner, nearest first, and it draws them from
                // their last states until the owner's come; the others go (the original keeps a car only within the
                // despawn distance of a human, 0x417BB0 → 0x5F0FC0).
                ids_for_placed(t, &mut s);
                let humans: Vec<Vec2> = std::iter::once(player).chain(s.humans().iter().map(|h| h.position)).collect();
                let near = |p: Vec2| humans.iter().map(|h| p.distance(*h)).fold(f32::MAX, f32::min);
                let mut placed: Vec<(f32, u32, usize)> = t
                    .cars
                    .iter()
                    .enumerate()
                    .filter(|(_, c)| !c.remote && c.lane.is_some() && !mine.contains(&c.shared_id))
                    .map(|(i, c)| (near(c.state.position.truncate()), c.shared_id, i))
                    .collect();
                placed.sort_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)));
                let mut given: Vec<SharedCarState> = Vec::new();
                for (d, _, i) in placed {
                    let c = &mut t.cars[i];
                    if d <= ob_sim::ai::traffic::DESPAWN && given.len() < GIVE_MAX {
                        given.push(to_remote(&mut s, c, Handed::Sent));
                    } else {
                        park(c);
                    }
                }
                s.out.gives.extend(given);
            }
            // Takes the server has answered: this game's now (listed under it), or another member's (it runs the car
            // from its sends: this game draws it again). A take listed under nobody stays this game's: the role was
            // sent before the server had it.
            s.taking.retain(|id| !mine.contains(id) && !others.contains(id));
            // This game runs what the server lists under it and its unanswered takes; a car it ran that the server no
            // longer lists under it (another's now) is drawn from the network again. One car, one runner.
            let local = local_ids(t);
            let runs: BTreeSet<u32> = mine.intersection(&local).copied().chain(s.taking.iter().copied()).collect();
            let lost: Vec<usize> = (0..t.cars.len())
                .filter(|&i| {
                    let c = &t.cars[i];
                    !c.remote && s.mine.contains(&c.shared_id) && !runs.contains(&c.shared_id)
                })
                .collect();
            for i in lost {
                to_remote(&mut s, &mut t.cars[i], Handed::Runner);
            }
            s.mine = runs;
            t.shared = Some(s);
        }
    }
}

/// Gives every placed car of this game's own an identity (a new placement has none).
fn ids_for_placed(t: &mut Traffic, s: &mut SharedTraffic) {
    for c in t.cars.iter_mut().filter(|c| !c.remote && c.lane.is_some() && c.shared_id == 0) {
        c.shared_id = s.fresh_id();
    }
}

/// Takes the remote cars `take` names onto this game's own traffic, where they are now.
fn adopt_remote(world: &Region, t: &mut Traffic, s: &mut SharedTraffic, take: impl Fn(u32) -> bool) {
    let at = s.clock_s - DRAW_DELAY_S;
    for c in t.cars.iter_mut().filter(|c| c.remote && take(c.shared_id)) {
        let st = s.feed.get(&c.shared_id).and_then(|q| sample_car(q, at)).unwrap_or_else(|| car_state(s, c));
        adopt(world, &t.routes, c, &st);
        s.feed.remove(&c.shared_id);
    }
    // A remote car that could not be adopted (none) stays out.
    let before = t.cars.len();
    t.cars.retain(|c| !c.remote || !take(c.shared_id));
    t.crossings.fit(t.cars.len(), t.cars.len() != before);
}

/// The owner is handed cars (a previous owner's, a merged group's, a give-back): each becomes one of its own where it
/// is; a car it already runs keeps its own state.
pub fn cars_given(world: &Region, t: &mut Traffic, cars: &[SharedCarState]) {
    let Some(mut s) = t.shared.take() else { return };
    for st in cars {
        s.held_elsewhere.remove(&st.id);
        if let Some(c) = t.cars.iter_mut().find(|c| c.shared_id == st.id) {
            if c.remote {
                adopt(world, &t.routes, c, st);
                s.feed.remove(&st.id);
            }
            continue;
        }
        let Some(model) = s.models.get(&st.model).cloned() else {
            s.wanted.insert(st.model);
            continue;
        };
        let mut c = remote_car(model, st);
        adopt(world, &t.routes, &mut c, st);
        t.cars.push(c);
    }
    t.crossings.fit(t.cars.len(), false);
    t.shared = Some(s);
}

/// The tick's start (before the traffic's think): the clock moves on, remote cars follow the feed (made when a new
/// one's model is loaded, gone when stale).
pub fn shared_pre(t: &mut Traffic, dt: f32) {
    let Some(mut s) = t.shared.take() else { return };
    s.clock_s += f64::from(dt);
    s.ticks += 1;
    let at = s.clock_s - DRAW_DELAY_S;
    // A car this game runs itself is never drawn from the network as well.
    let local = local_ids(t);
    let mut seen: BTreeSet<u32> = BTreeSet::new();
    for c in t.cars.iter_mut().filter(|c| c.remote && !local.contains(&c.shared_id)) {
        if let Some(st) = s.feed.get(&c.shared_id).and_then(|q| sample_car(q, at)) {
            pose_remote(c, &st);
            seen.insert(c.shared_id);
        }
    }
    // Cars it has no sample for any more are gone.
    let before = t.cars.len();
    t.cars.retain(|c| !c.remote || seen.contains(&c.shared_id));
    let moved = t.cars.len() != before;
    let ids: Vec<u32> = s.feed.keys().copied().collect();
    for id in ids {
        if seen.contains(&id) || local.contains(&id) {
            continue;
        }
        let q = &s.feed[&id];
        if q.back().is_some_and(|b| at - b.0 > STALE_S) {
            s.feed.remove(&id);
            continue;
        }
        let Some(st) = sample_car(q, at) else { continue };
        let Some(model) = s.models.get(&st.model).cloned() else {
            s.wanted.insert(st.model);
            continue;
        };
        t.cars.push(remote_car(model, &st));
    }
    t.crossings.fit(t.cars.len(), moved);
    t.shared = Some(s);
}

/// The tick's end (after the cars' step): contacts with shared cars (a member takes a car it hit), cars a member took
/// go back when done, and every [`SEND_EVERY_TICKS`] the cars this game runs for the group go out.
pub fn shared_post(world: &Region, t: &mut Traffic, me: Vec3, dt: f32) {
    let Some(mut s) = t.shared.take() else { return };
    let at = s.clock_s - DRAW_DELAY_S;
    let mut local = local_ids(t);
    for c in t.cars.iter_mut().filter(|c| c.remote) {
        let hit = std::mem::take(&mut c.state.resolved) > 0;
        let sample = s.feed.get(&c.shared_id).and_then(|q| sample_car(q, at));
        if hit && !s.owner && !s.ghost && !s.held_elsewhere.contains(&c.shared_id) && !local.contains(&c.shared_id) {
            // Taken: it rolls on in this game as offline after a hit, from its state after the contact, with a lane
            // (`adopt_rolling`) so it stays one of the traffic's cars (a car without one is parked: neither stepped nor
            // drawn). Where no road has a lane it is not taken.
            let st = car_state(&s, c);
            let (at, forward) = (st.position.truncate(), (st.orientation * Vec3::X).truncate());
            let rng = ob_core::game_rng::GameRng(st.id);
            let lane = ob_sim::ai::traffic::TrafficLane::adopt_rolling(&t.routes, at, forward, &rng);
            if let Some(lane) = lane {
                c.remote = false;
                c.lane = Some(lane);
                c.mover = None;
                c.state.melo = Some(ob_sim::melo::Melo::new(&c.car, &c.state, c.rating));
                s.mine.insert(c.shared_id);
                s.taking.insert(c.shared_id);
                s.feed.remove(&c.shared_id);
                s.out.takes.push(c.shared_id);
                local.insert(c.shared_id);
                continue;
            }
        }
        // The step moved it; it stays where the feed says.
        if let Some(st) = sample {
            pose_remote(c, &st);
        }
    }
    // A member's taken cars: back to the owner once at rest or far.
    if !s.owner {
        let mut back: Vec<usize> = Vec::new();
        for (i, c) in t.cars.iter().enumerate().filter(|(_, c)| !c.remote && s.mine.contains(&c.shared_id)) {
            let r = s.rest.entry(c.shared_id).or_insert(0.0);
            *r = if c.state.velocity.length() < REST_SPEED { *r + dt } else { 0.0 };
            if *r >= REST_S || c.state.position.distance(me) > GIVE_BACK_FAR {
                back.push(i);
            }
        }
        for &i in back.iter().take(GIVE_MAX) {
            let st = to_remote(&mut s, &mut t.cars[i], Handed::Sent);
            s.out.gives.push(st);
            s.mine.remove(&st.id);
            s.taking.remove(&st.id);
        }
    }
    if s.owner {
        ids_for_placed(t, &mut s);
    }
    if s.ticks.is_multiple_of(SEND_EVERY_TICKS) {
        // The cars this game runs for the group, each once: the owner's placed ones, a member's taken ones.
        let mut sent: BTreeSet<u32> = BTreeSet::new();
        let cars: Vec<SharedCarState> = t
            .cars
            .iter()
            .filter(|c| !c.remote && c.shared_id != 0)
            .filter(|c| if s.owner { c.lane.is_some() || s.mine.contains(&c.shared_id) } else { s.mine.contains(&c.shared_id) })
            .filter(|c| sent.insert(c.shared_id))
            .map(|c| car_state(&s, c))
            .collect();
        // What the others will have of them: the wire's time and orientation.
        let at = wire_time(s.clock_s);
        s.sent.retain(|id, _| sent.contains(id));
        for c in &cars {
            let q = s.sent.entry(c.id).or_default();
            q.push_back((at, SharedCarState { orientation: c.orientation.normalize(), ..*c }));
            while q.len() > KEEP_SAMPLES {
                q.pop_front();
            }
        }
        if !cars.is_empty() {
            s.out.batches.push((s.clock_s, cars));
        }
    }
    let _ = world;
    t.shared = Some(s);
}

/// The connection is gone for good (#771: the shared world's server was lost): nothing another game or the server
/// owns stays. The cars drawn from another game's feed go, and so do the cars a member took over from its owner (they
/// belong to the owner's group); the game's own cars stay where they are, on their lanes, and the pool shrinks back to
/// its size ([`trim_pool`]). The traffic is the game's own from here on, as offline.
pub fn drop_shared(t: &mut Traffic) {
    let Some(s) = t.shared.take() else { return };
    let taken: BTreeSet<u32> = if s.owner { BTreeSet::new() } else { s.mine.clone() };
    let before = t.cars.len();
    t.cars.retain(|c| !c.remote && (c.shared_id == 0 || !taken.contains(&c.shared_id)));
    // The ids were the group's: the cars left are plain cars of this game.
    for c in t.cars.iter_mut() {
        c.shared_id = 0;
    }
    t.crossings.fit(t.cars.len(), t.cars.len() != before);
    trim_pool(t);
}

/// The pool back to its size once the game no longer needs more (after taking cars over): parked cars of its own past
/// the size go. Nothing while shared cars may still come back (a group), and nothing offline (no cap).
pub fn trim_pool(t: &mut Traffic) {
    let Some(cap) = t.pool_cap else { return };
    if t.shared.is_some() {
        return;
    }
    let mut extra = t.cars.len().saturating_sub(cap);
    if extra == 0 {
        t.pool_cap = None;
        return;
    }
    let mut i = t.cars.len();
    while extra > 0 && i > 0 {
        i -= 1;
        let c = &t.cars[i];
        if c.lane.is_none() && !c.remote && !c.held && c.coast.is_none() {
            t.cars.remove(i);
            extra -= 1;
        }
    }
    t.crossings.fit(t.cars.len(), true);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(x: f32, time_s: f64) -> PeerSample {
        PeerSample { time_s, position: Vec3::new(x, 0.0, 0.0), velocity: Vec3::ZERO, forward: Vec3::X }
    }

    /// Only the group's members are the traffic's other humans: a player of the world outside the group (put far away,
    /// or never in it) is not, and one that leaves the group is forgotten at once.
    #[test]
    fn only_the_groups_members_are_humans() {
        let mut s = SharedTraffic::new(1, Vec::new(), 10.0);
        s.push_peer(2, at(100.0, 9.0));
        s.push_peer(3, at(4000.0, 9.0));
        assert_eq!(s.humans().len(), 2, "not said yet: every pose counts");
        s.set_members([1, 2]);
        assert_eq!(s.humans().iter().map(|h| h.position.x).collect::<Vec<_>>(), vec![100.0], "3 left the group");
        s.push_peer(3, at(4000.0, 9.5));
        assert_eq!(s.humans().len(), 1, "a pose of a player outside the group is not taken");
    }
}
