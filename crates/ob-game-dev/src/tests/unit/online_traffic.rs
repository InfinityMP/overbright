//! `online_traffic`'s unit tests (were `crates/ob-game/src/online_traffic.rs`'s `mod tests`; docs/developing/game-crate-split.md, step 4).
use crate::*;
use ob_game::online_traffic::*;
use ob_net_proto::TrafficHold;
use ob_net_proto::TrafficMode;
use ob_net_proto::TrafficRole;
use ob_world::traffic::shared::SharedCarState;
use ob_world::traffic::shared::SharedRole;
use std::collections::BTreeSet;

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
    let local = TrafficRole { mode: TrafficMode::Local, group: 0, epoch: 1, owner: 0, members: vec![], held: vec![] };
    assert_eq!(role_of(&local, 1), SharedRole::Alone);
}

#[test]
fn a_stamp_names_the_nearest_server_time() {
    let now = (5u64 << 32) + 1_000;
    assert_eq!(ob_online::net::stamp_seconds(now, 500), ((5u64 << 32) + 500) as f64 / 1e6);
    // Just before the wrap, seen just after it.
    assert_eq!(ob_online::net::stamp_seconds(now, u32::MAX - 10), ((5u64 << 32) - 11) as f64 / 1e6);
}
