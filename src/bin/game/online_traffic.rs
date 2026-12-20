//! Shared traffic in the game (#864): the connection's traffic messages onto free roam's traffic
//! (`ob_world::traffic::shared`), and what the traffic sends back out. Offline, or with no group (the room's Local
//! mode, nobody near, a race), nothing here runs and the traffic is the original's.

use crate::online_net::{Net, TrafficInbox};
use crate::*;
use glam::{Quat, Vec3};
use ob_net_proto::{ClientMsg, SharedCar, TrafficBatch, TrafficMode, TrafficRole, car_flags, limits};
use ob_world::traffic::Traffic;
use ob_world::traffic::shared::{self, PeerSample, SharedCarState, SharedRole};
use std::collections::BTreeSet;

/// The traffic's shared clock may run this far from the server's before it is set to it (the clocks of two games agree
/// to a few milliseconds; a jump only after a stall).
const CLOCK_SNAP_S: f64 = 0.05;

pub(crate) fn car_in(c: &SharedCar) -> SharedCarState {
    SharedCarState {
        id: c.id,
        model: c.model,
        hit: c.flags & car_flags::HIT != 0,
        brake: c.flags & car_flags::BRAKE != 0,
        headlights: c.flags & car_flags::HEADLIGHTS != 0,
        position: Vec3::from_array(c.position),
        orientation: Quat::from_array(c.orientation).normalize(),
        velocity: Vec3::from_array(c.velocity),
    }
}

pub(crate) fn car_out(c: &SharedCarState) -> SharedCar {
    let flags = if c.hit { car_flags::HIT } else { 0 }
        | if c.brake { car_flags::BRAKE } else { 0 }
        | if c.headlights { car_flags::HEADLIGHTS } else { 0 };
    SharedCar {
        id: c.id,
        model: c.model,
        flags,
        position: c.position.to_array(),
        orientation: c.orientation.to_array(),
        velocity: c.velocity.to_array(),
    }
}

/// The server's role as the traffic takes it.
pub(crate) fn role_of(r: &TrafficRole, me: u32) -> SharedRole {
    if r.group == 0 || r.mode == TrafficMode::Local {
        return SharedRole::Alone;
    }
    if r.owner == me {
        SharedRole::Owner { group: r.group, epoch: r.epoch, held: r.held.iter().map(|h| h.car).collect() }
    } else {
        let mine: BTreeSet<u32> = r.held.iter().filter(|h| h.player == me).map(|h| h.car).collect();
        let others: BTreeSet<u32> = r.held.iter().filter(|h| h.player != me).map(|h| h.car).collect();
        SharedRole::Member { group: r.group, epoch: r.epoch, mine, others }
    }
}

/// One tick's exchange between the connection and the traffic, after the world's tick: the cars and takes the tick
/// made go out, then what came in is given to the traffic for the next tick.
pub(crate) fn exchange(
    net: &mut Net,
    me: u32,
    traffic: &mut Traffic,
    world: &ob_assets::world::World,
    names: &[String],
    now_s: f64,
    player: glam::Vec2,
) {
    if let Some(s) = traffic.shared.as_mut() {
        let out = std::mem::take(&mut s.out);
        crate::dev_hooks::traffic_out(&out.batches);
        let (group, epoch) = (s.group, s.epoch);
        for (t, cars) in out.batches {
            let sent_us = (t * 1e6) as u64 as u32;
            for part in cars.chunks(limits::TRAFFIC_BATCH) {
                net.send_traffic(TrafficBatch { group, epoch, sent_us, cars: part.iter().map(car_out).collect() });
            }
        }
        for car in out.takes {
            net.send_msg(ClientMsg::TrafficTake { epoch, car });
        }
        for part in out.gives.chunks(limits::TRAFFIC_GIVE) {
            net.send_msg(ClientMsg::TrafficGive { epoch, cars: part.iter().map(car_out).collect() });
        }
    }
    let inbox = std::mem::take(&mut net.traffic_in);
    let TrafficInbox { role, role_new, handed, batches, poses } = inbox;
    // The role: when it is new, and again when the traffic was made anew (a reload has no shared state).
    if let Some(r) = role.as_ref() {
        let want = role_of(r, me);
        let lost = !matches!(want, SharedRole::Alone) && traffic.shared.is_none();
        if role_new || lost {
            shared::set_role(world, traffic, want, me, names, now_s, player);
            if let Some(s) = traffic.shared.as_mut() {
                s.ghost = r.mode == TrafficMode::Ghost;
                s.set_members(r.members.iter().copied());
            }
        }
    }
    net.traffic_in.role = role;
    if !handed.is_empty() {
        let cars: Vec<SharedCarState> = handed.iter().map(car_in).collect();
        shared::cars_given(world, traffic, &cars);
    }
    crate::dev_hooks::traffic_in(&batches);
    let Some(s) = traffic.shared.as_mut() else { return };
    if (s.clock_s - now_s).abs() > CLOCK_SNAP_S {
        s.clock_s = now_s;
    }
    for (t, cars) in batches {
        let cars: Vec<SharedCarState> = cars.iter().map(car_in).collect();
        s.push_batch(t, &cars);
    }
    for (player, t, p) in poses {
        let q = Quat::from_array(p.orientation).normalize();
        let sample = PeerSample {
            time_s: t,
            position: Vec3::from_array(p.position),
            velocity: Vec3::from_array(p.velocity),
            forward: q * Vec3::X,
        };
        s.push_peer(player, sample);
    }
}

impl Game {
    /// Shared traffic's tick (#864), after the connection's: free roam only (a race keeps its own traffic rules).
    /// Models of cars another game placed are loaded here, one a tick.
    pub(crate) fn online_traffic_tick(&mut self) {
        let Some(net) = self.online_play.net.as_mut() else { return };
        let Some(me) = net.me else { return };
        if !matches!(self.mode, Mode::Explore) {
            // Not driving free roam: what came in is of no use; the server ends the group when the activity says so.
            let role = net.traffic_in.role.take();
            net.traffic_in = TrafficInbox { role, ..TrafficInbox::default() };
            return;
        }
        let (Some(traffic), Some(drive)) = (self.sim.traffic.as_mut(), self.sim.drive.as_ref()) else { return };
        let names: Vec<String> = self.game_data.car_types.iter().map(|t| t.name.clone()).collect();
        let now_s = net.server_time_us() as f64 / 1e6;
        exchange(net, me, traffic, &drive.world, &names, now_s, drive.state.position.truncate());
        let Some(s) = traffic.shared.as_mut() else { return };
        if let Some(m) = s.wanted.pop_first()
            && let Some(name) = names.get(usize::from(m))
        {
            match ob_world::traffic::load_cars(&self.game_data.root, &[name.as_str()]).pop() {
                Some(Ok(car)) => {
                    s.models.insert(m, std::sync::Arc::new(car));
                }
                _ => log::warn!("online: shared traffic car {name} did not load"),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use ob_net_proto::TrafficHold;

    #[test]
    fn a_car_goes_out_and_comes_back_the_same() {
        let c = SharedCarState {
            id: 7 << 16 | 3,
            model: 12,
            hit: true,
            brake: false,
            headlights: true,
            position: Vec3::new(1.5, -2.25, 3.0),
            orientation: Quat::from_rotation_z(0.7),
            velocity: Vec3::new(10.0, 0.5, 0.0),
        };
        let back = car_in(&car_out(&c));
        assert_eq!((back.id, back.model, back.hit, back.brake, back.headlights), (c.id, 12, true, false, true));
        assert_eq!(back.position, c.position);
        assert!(back.orientation.dot(c.orientation) > 0.999_999);
        use ob_net_proto::Validate;
        assert!(car_out(&c).validate().is_ok());
    }

    #[test]
    fn the_servers_role_is_the_traffics() {
        let r = TrafficRole {
            mode: TrafficMode::Shared,
            group: 4,
            epoch: 9,
            owner: 1,
            members: vec![1, 2, 3],
            held: vec![TrafficHold { car: 77, player: 2 }],
        };
        assert_eq!(role_of(&r, 1), SharedRole::Owner { group: 4, epoch: 9, held: [77].into() });
        assert_eq!(role_of(&r, 2), SharedRole::Member { group: 4, epoch: 9, mine: [77].into(), others: BTreeSet::new() });
        assert_eq!(role_of(&r, 3), SharedRole::Member { group: 4, epoch: 9, mine: BTreeSet::new(), others: [77].into() });
        let local =
            TrafficRole { mode: TrafficMode::Local, group: 0, epoch: 1, owner: 0, members: vec![], held: vec![] };
        assert_eq!(role_of(&local, 1), SharedRole::Alone);
    }

    #[test]
    fn a_stamp_names_the_nearest_server_time() {
        let now = (5u64 << 32) + 1_000;
        assert_eq!(crate::online_net::stamp_seconds(now, 500), ((5u64 << 32) + 500) as f64 / 1e6);
        // Just before the wrap, seen just after it.
        assert_eq!(crate::online_net::stamp_seconds(now, u32::MAX - 10), ((5u64 << 32) - 11) as f64 / 1e6);
    }
}
