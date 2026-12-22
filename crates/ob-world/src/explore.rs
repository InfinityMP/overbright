use crate::*;
use ob_core::detmath;

/// One explore frame's cars: the traffic's think (seeing the encounter
/// racers placed as racers, as a race's traffic sees the rivals), one
/// collision step for the player, the encounter racers on the road and the
/// traffic (0x609CF0 → 0x5FFA60) in the traffic's car field (the
/// encounters' own without traffic), then `traffic_settle`.
pub fn step_explore(
    d: &mut Drive,
    t: Option<&mut Traffic>,
    e: Option<&mut Encounters>,
    player: Controls,
    dt: f32,
    rng: &mut ob_core::game_rng::GameRng,
    sounds: &mut ob_sim::drive::ContactSounds,
) {
    step_explore_traced(d, t, e, player, dt, None, rng, sounds);
}

/// One encounter recovery placement as the post-motion hook consumed it:
/// the world step, the steps in the frame, the velocity before and after.
pub type RecoveryPhase = (u32, u32, Vec3, Vec3);

/// [`step_explore`] with a trace sink for the encounter recovery
/// placements (the tests'; None in the game). With a sink each placement
/// is also checked to keep the post-motion nitrous tank.
pub fn step_explore_traced(
    d: &mut Drive,
    mut t: Option<&mut Traffic>,
    mut e: Option<&mut Encounters>,
    player: Controls,
    dt: f32,
    mut trace: Option<&mut Vec<RecoveryPhase>>,
    rng: &mut ob_core::game_rng::GameRng,
    sounds: &mut ob_sim::drive::ContactSounds,
) {
    use ob_sim::drive::{Input, Racer, step_world};
    if t.is_none() && e.as_ref().is_none_or(|e| e.cars.iter().all(|c| !c.active)) {
        crate::step_drive(d, &crate::TickInputs { controls: player, dt }, rng, sounds);
        return;
    }
    // Online shared traffic (#864): None offline and alone, and then nothing below differs from the native step.
    let shared = t.as_deref().and_then(|t| t.shared.as_deref()).map(|s| (s.owner, s.ghost));
    if shared.is_some()
        && let Some(t) = t.as_deref_mut()
    {
        crate::traffic::shared::shared_pre(t, dt);
    }
    let mut racers: Vec<ob_sim::ai::traffic::Other> = e
        .as_deref()
        .map_or(Vec::new(), |e| e.cars.iter().filter(|c| c.active).map(|c| traffic_body(&c.car, &c.state)).collect());
    // The group's other players, as the owner's traffic sees human racers.
    if shared.is_some_and(|s| s.0)
        && let Some(s) = t.as_deref().and_then(|t| t.shared.as_deref())
    {
        racers.extend(s.humans());
    }
    // A member runs no placer and no thinks: the owner's cars come from the network.
    let before = t.as_deref_mut().filter(|_| shared.is_none_or(|s| s.0)).map(|t| {
        traffic_think(
            &d.world,
            t,
            &d.state,
            ob_sim::ai::traffic::Other::half_box(&d.car.hull),
            &racers,
            None,
            None,
            d.human_road.node,
            false,
            None,
            (d.world_clock.tick, dt),
        )
    });
    let placed: Vec<usize> =
        t.as_deref().map_or(Vec::new(), |t| (0..t.cars.len()).filter(|&i| t.cars[i].lane.is_some()).collect());
    // The traffic's bodies in the step: the placed cars, and shared cars another game runs unless they pass through
    // (Ghost). Offline the same as `placed`.
    let ghost = shared.is_some_and(|s| s.1);
    let bodies: Vec<usize> = t.as_deref().map_or(Vec::new(), |t| {
        (0..t.cars.len()).filter(|&i| t.cars[i].lane.is_some() || (t.cars[i].remote && !ghost)).collect()
    });
    // The slice's cars by identity, so the field's pairs follow their cars
    // as traffic is placed and parked.
    let ids: Vec<u64> = std::iter::once(0)
        .chain(
            e.as_deref()
                .into_iter()
                .flat_map(|e| e.cars.iter().enumerate().filter(|(_, c)| c.active).map(|(j, _)| 1 + j as u64)),
        )
        .chain(bodies.iter().map(|&i| TRAFFIC_ID + i as u64))
        .collect();
    match (t.as_deref_mut(), e.as_deref_mut()) {
        (Some(t), _) => t.field.bind(&ids),
        (None, Some(e)) => e.field.bind(&ids),
        _ => {}
    }
    // The human controller's road (0x42CAA0 → 0x40A390 / 0x42A190)
    // on the free-roam routes, in the controllers' pass before the motion,
    // from the car's centre of mass (+0x60); half
    // the body's width stands for 0x5EC260's (+0xF4 − +0xE4) / 2.
    if let Some(e) = e.as_deref() {
        let com = belt_car_position(&d.car, &d.state);
        let half = d.car.car_type.handling.dimensions[1] * 0.5;
        // No 0x418620 branch switch: in free roam every junction key and the
        // car's +0x8FC are 0, so no junction lies ahead of it.
        let step = d.human_road.update(&e.routes, com, d.state.velocity, d.state.forward(), d.state.speed(), half, None);
        d.node_counts.0 += step.node_updates;
        d.node_counts.1 += step.node_searches;
    }
    let player_sample = d.state.begin_world_update(dt);
    let encounter_samples: Vec<_> = e.as_ref().map_or(Vec::new(), |e| {
        e.cars.iter().enumerate().filter(|(_, c)| c.active).map(|(i, c)| (i, c.state.begin_world_update(dt))).collect()
    });
    if let Some(e) = e.as_deref_mut() {
        let list = d.world.visible_sections_at(d.state.position).map(|(_, l)| l);
        for c in e.cars.iter_mut().filter(|c| c.active && c.belt.belt.is_some()) {
            let loaded = streamed_in(&d.world, list, c.state.position);
            if step_belt_state(&d.world, &c.car, &mut c.state, &mut c.belt, &*c.accel, &c.driver_plan, loaded, dt) {
                c.belt_block_ticks = 4000; // 591550 drop notification:1s
            }
        }
    }
    let steps = world_steps(dt);
    let sub = dt / steps as f32;
    for step in 0..steps {
        if let Some(e) = e.as_deref_mut() {
            let list = d.world.visible_sections_at(d.state.position).map(|(_, l)| l);
            for c in e.cars.iter_mut().filter(|c| c.active) {
                let loaded = streamed_in(&d.world, list, c.state.position);
                // An unloaded car's body meets nothing (0x593990).
                c.state.streamed = loaded;
                encounter_belt_contact(c, loaded);
            }
        }

        d.state.misc_style = true;
        let mut cars = vec![Racer { car: &d.car, state: &mut d.state, input: Input::Player(player) }];
        let mut field = None;
        let consume_recovery =
            step + 1 == steps && e.as_ref().is_some_and(|e| e.cars.iter().any(|c| c.active && c.recovery_pending));
        let mut recoveries = Vec::new();
        if consume_recovery {
            recoveries.push(None);
        }
        let mut history = None;
        if let Some(e) = e.as_deref_mut() {
            for (i, c) in e.cars.iter_mut().enumerate().filter(|(_, c)| c.active) {
                let input = if c.belt.belt.is_some() {
                    Input::Belt(c.controls)
                } else if c.state.melo.is_some() {
                    Input::Melo(c.controls)
                } else {
                    Input::Ai(c.controls)
                };
                cars.push(Racer { car: &c.car, state: &mut c.state, input });
                if consume_recovery {
                    recoveries.push(c.recovery_pending.then(|| EncounterReset {
                        belt: &mut c.belt,
                        driver_plan: &mut c.driver_plan,
                        route: &mut c.route,
                        driver: &mut c.driver,
                        controller: &mut c.controller,
                        controls: &mut c.controls,
                        pending: &mut c.recovery_pending,
                        cap: c.cap,
                        world_id: (i + 1) as i16,
                        routes: &e.routes,
                    }));
                }
            }
            field = Some(&mut e.field);
            history = Some(&mut e.road_prev);
        }
        if let Some(t) = t.as_deref_mut() {
            for c in t.cars.iter_mut().filter(|c| c.lane.is_some() || (c.remote && !ghost)) {
                let input = if c.belt.belt.is_some() {
                    Input::Belt(c.controls)
                } else if c.mover.is_some() {
                    Input::Ai(c.controls)
                } else {
                    Input::Melo(c.controls)
                };
                c.state.traffic = true;
                cars.push(Racer { car: &c.car, state: &mut c.state, input });
            }
            field = Some(&mut t.field);
        }
        if let Some(field) = field {
            // Existing outer subdivision/contact cadence is retained. A
            // request waits for complete outer motion, then runs before the
            // final contact pass and acceleration publication.
            if !consume_recovery {
                d.posed.extend(step_world(&mut cars, field, &mut d.props, &d.world, sub, sounds));
                continue;
            }
            d.posed.extend(ob_sim::drive::step_world_with_post_motion(
                &mut cars,
                field,
                &mut d.props,
                &d.world,
                sub,
                sounds,
                |i, car| {
                    if let Some(mut reset) = recoveries.get_mut(i).and_then(Option::take) {
                        let before = trace.is_some().then(|| (car.state.velocity, car.state.nitrous));
                        if reset.apply(&d.world, car.car, car.state) {
                            if let (Some(trace), Some(before)) = (trace.as_deref_mut(), before) {
                                assert_eq!(car.state.nitrous, before.1, "placement preserves the post-motion tank");
                                trace.push((step, steps, before.0, car.state.velocity));
                            }
                            car.input = Input::Ai(*reset.controls);
                            if let Some(history) = history.as_deref_mut() {
                                history.insert(reset.world_id as usize, car.state.velocity);
                            }
                        }
                    }
                },
            ));
        }
    }
    if let (Some(t), Some(before)) = (t.as_deref_mut(), before) {
        traffic_settle(&d.world, &mut t.cars, &placed, &before, dt);
        traffic_contact_log(t.clock, &t.field, e.as_deref().map_or(0, |e| e.cars.len()));
    }
    if let Some(t) = t.as_deref_mut() {
        if shared.is_some() {
            crate::traffic::shared::shared_post(&d.world, t, d.state.position, dt);
        } else if t.pool_cap.is_some() {
            crate::traffic::shared::trim_pool(t);
        }
    }
    d.state.finish_world_update(player_sample);
    d.impact_trigger();
    if let Some(e) = e.as_deref_mut() {
        for (i, sample) in encounter_samples {
            let c = &mut e.cars[i];
            let loaded =
                streamed_in(&d.world, d.world.visible_sections_at(d.state.position).map(|(_, l)| l), c.state.position);
            encounter_belt_contact(c, loaded);
            c.state.finish_world_update(sample);
        }
    }
    // The chase eye lifted over the drawn traffic it sits in (0x44B040).
    d.chase_view_lifted(dt, &traffic_lift_cars(t.as_deref()));
    // The racer's saved places (0x602AEE), as in a race (`Progress::save_place`).
    d.roam.save_place(&d.state, &d.world);
    // The world clock (0x7FB718), the sky cycle (0x60FAB0) and the rain run
    // on every in-world frame, as `Drive::step` does; this path had left
    // them out, so free roam with traffic stayed on the sunrise sky.
    d.tick_clock(dt, rng);
}

/// Where free roam's reset key puts the car: the career stage's free-roam road network and PathsFreeRoam.bin's kind-4
/// reset zones (0x5D9C00(point, 4, 0) in free roam).
#[derive(Clone, Default)]
pub struct ResetRoads {
    pub routes: Option<std::sync::Arc<ob_sim::ai::route::AiRoutes>>,
    pub zones: Vec<ob_sim::ai::route::ResetZone>,
    pub angles: ResetAngles,
}

/// The two angle functions of free roam's reset. The game gives the system's maths, which its recorded free-roam runs
/// were made with: `ob_core::detmath`, the default, gives other last bits for some road directions, so a run with a
/// reset in it would replay differently. (A race's reset, `race::frame::reset_to_road`, is on `detmath`.)
#[derive(Clone, Copy)]
pub struct ResetAngles {
    /// The heading of a direction.
    pub heading: fn(Vec2) -> f32,
    /// The direction of a heading.
    pub direction: fn(f32) -> Vec2,
}

impl Default for ResetAngles {
    fn default() -> ResetAngles {
        ResetAngles {
            heading: |d| detmath::atan2(d.y, d.x),
            direction: |h| Vec2::new(detmath::cos(h), detmath::sin(h)),
        }
    }
}

/// Racer_ResetCar (0x6009B0, **verified** decompile) in free roam (no race
/// coordinates, 0x88F2BE clear): the car in a kind-4 zone (at car +0x60)
/// goes to the zone's point facing its direction at 8 m/s (0x8021CC);
/// else onto the human's road node when within 150 m (0x43CE10), facing
/// the node's way, at the kept speed max(speed, 0) × max(way · forward, 0),
/// at most 8 m/s; else to the oldest saved place (racer +0xBC + 1 & 3) at
/// rest. Each placement is stamped (flag 1: 0x600DAC / 0x600DF1). The
/// road node is the clone's stand-in for the human controller's +0x0C
/// (the nearest human-flagged control point, as `reset_to_road`;
/// **inferred**); a car on the road drops from 5 m as there.
pub fn reset_in_free_roam(d: &mut Drive, roads: &ResetRoads) {
    use crate::race::frame::RESET_SPEED;
    let st = &d.state;
    let at = st.position;
    let forward = st.forward().truncate().normalize_or_zero();
    let mut placed: Option<(Vec3, f32, f32)> = None;
    let ResetAngles { heading, direction } = roads.angles;
    if let Some(z) = roads.zones.iter().find(|z| z.trigger.contains(at.truncate())) {
        placed = Some((z.trigger.position, heading(z.direction), RESET_SPEED));
    } else if let Some(routes) = roads.routes.as_deref() {
        let h = st.heading();
        let f = &routes.file;
        if let Some((record, cp, backward)) = ob_sim::ai::route::RacerRoute::find_flagged(
            routes,
            at,
            direction(h),
            None,
            true,
            0x0800_0000,
        ) {
            let p = f.records[record].points[cp].position;
            if p.distance(at - Vec3::Z) < 150.0 {
                let dir = f.direction(record, cp, backward);
                let kept = (st.speed().max(0.0) * dir.normalize_or_zero().dot(forward).max(0.0)).min(RESET_SPEED);
                placed = Some((p, heading(dir), kept));
            }
        }
    }
    let (p, facing, speed) = placed.unwrap_or_else(|| {
        // The ring fills on the first free-roam update (all four places),
        // so it is never empty here but before that update.
        if d.roam.place_index == 0 {
            (at - Vec3::Z * 5.0, st.heading(), 0.0)
        } else {
            let (p, h) = d.roam.places[(d.roam.place_index.wrapping_add(1) & 3) as usize];
            (p, h, 0.0)
        }
    });
    d.place_reset(p + Vec3::Z * 5.0, facing);
    d.state.set_placement_speed(speed);
    d.stamp_placement();
}
