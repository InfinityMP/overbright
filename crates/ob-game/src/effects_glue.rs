use crate::*;

/// The first place of the other players' cars in the effects' car list.
const ONLINE_PLACES: usize = 32;

impl Game {
    /// The particle effects while driving (frozen under a pause, as the
    /// game's 0x492E10 runs in the world update).
    /// `settings`: the tick's (`Pacing::tick_settings`, docs/developing/frame-settings.md).
    pub fn particle_effects(&mut self, dt: f32, settings: &crate::sim::TickSettings) {
        let (Some(d), Some(v)) = (self.sim.drive.as_mut(), self.sim.view.as_mut()) else { return };
        let mut cars = vec![Some((&d.car, &d.state))];
        match &self.mode {
            Mode::Race(r) => cars.extend(r.racers.rivals.iter().map(|r| Some((&r.car, &r.state)))),
            // Keep parked slots as holes: carried particles and emitter caches
            // retain the same owner when earlier encounter slots activate.
            Mode::Explore => cars.extend(
                self.sim.encounters.iter().flat_map(|e| e.cars.iter()).map(|c| c.active.then_some((&*c.car, &c.state))),
            ),
            // A race's ending scene (EndingNis01..04) plays on under the
            // post-race menus: the world keeps updating, the particles with
            // it (0x492E10 runs in the world update 0x609CF0), so the scene
            // cars' burnout smokes (the original's EndingNis01 win under
            // Wine: tyre smoke behind the 240SX under Event Results,
            // docs/notes/graphics/smoke.md "Scene smoke"). Its cars: the player
            // and the AI winner it may bind (`ShopRun::companion`).
            _ if self
                .sim.scene
                .as_ref()
                .is_some_and(|r| matches!(r.scene.kind, ob_sim::shop_scene::SceneKind::Ending(_))) =>
            {
                cars.extend(
                    self.sim.scene.as_ref().and_then(|r| r.companion.as_ref()).map(|c| Some((&c.car, &c.state))),
                );
            }
            _ => {
                ob_assets::particles::drain();
                return;
            }
        }
        // The other players' cars (online play; none without it) after every place the game's own cars can take.
        let others = self.online.smoking();
        if others.iter().any(Option::is_some) {
            cars.resize(cars.len().max(ONLINE_PLACES), None);
            cars.extend(others);
        }
        // Particle System (custom value 10, 0x870CEC).
        v.effects.system.particles_off = self.settings.custom[10] == 0;
        // The marker effects' race gate (0x605790, every world update):
        // with a race on (race type 0x89E7B0 non-zero, but for type 1
        // with no laps) all 12 slots go off (0x605C37 → 0x602230): the
        // event, game-tip (SMS) and cash markers together. A race on the
        // free-roam drive would keep the last placement; back in free roam
        // `marker_effects` places them again.
        if matches!(self.mode, Mode::Race(_)) {
            v.effects.set_markers(&d.world.emitters, [None; 12], |_| None);
        }
        // The start scene's flag girl (0x436050 → 0x4335C0 → 0x433090).
        // prov: inferred game.particle_effects
        // **Inferred**: her flares fire before the world's particle update
        // (0x492E10) in the frame.
        if let (Mode::Race(_), Some(c)) = (&self.mode, self.sim.crowd.as_ref()) {
            let flares = c.set.flares(c.frame / ob_assets::world::SCENE_FPS, c.origin, &c.lifts);
            v.effects.system.views = vec![d.camera.position];
            v.effects.flag_girl(&d.world.emitters, &flares);
        }
        // The race start scene's car effects (`shop_scene::effects`): the
        // player on its grid slot's car, each rival on its own (the
        // prov: inferred game.particle_effects-2
        // clone's Car<n> = grid slot n; **inferred**, 0x827BA8's slot → car
        // binding is not traced).
        let scene_flames: Vec<f32> = match (&self.mode, self.sim.scene.as_ref()) {
            (Mode::Race(r), Some(run)) if !run.scene.effect_events.is_empty() => {
                let at = |slot: usize| {
                    ob_sim::shop_scene::effects::intensity(
                        &run.scene.effect_events,
                        slot,
                        ob_sim::shop_scene::effects::NITRO,
                        run.frame,
                    )
                };
                std::iter::once(at(r.grid_slot + 1)).chain(r.racers.rivals.iter().map(|rv| at(rv.slot + 1))).collect()
            }
            _ => Vec::new(),
        };
        let order = v.effects.order;
        v.effects.rain = d.weather.amount;
        v.effects.knocked = d.props.knocked_poses(&d.world);
        if v.effects.placed.is_none() {
            v.effects.places = self.sim.route_triggers.places().clone();
        }
        v.effects.step_in_order(&d.world, d.camera.position, &cars, &scene_flames, order, dt, settings);
        // The player's pop to this game's own sound (heard from the next tick's sounds on).
        if std::mem::take(&mut v.effects.player_popped)
            && let Some(a) = self.audio.as_mut()
        {
            a.car_sfx.note_backfire();
        }
    }
}

impl Game {
    /// The tyre skid marks on the world's update (`ob_sim::skidmarks`):
    /// each laying car's wheels (0x59DBC0 from the movers' updates), then
    /// the draw's list touches with the update's main view (0x5D7E80).
    pub(crate) fn skid_marks(&mut self) {
        let clock = self.pacing.clocks.world_counter;
        let (Some(d), Some(v)) = (self.sim.drive.as_ref(), self.sim.view.as_mut()) else { return };
        // The movers that lay (0x5F6800: not traffic, shown, active):
        // (slot, car, state, path mover). Slots are stable per car: the
        // player 0, race rivals 1.., encounter slots 1.. with holes, the
        // scene companion 1.
        let mut cars: Vec<(usize, &ob_assets::car::Car, &ob_sim::drive::CarState, bool)> = vec![(0, &d.car, &d.state, false)];
        // 0x5B74F7 / 0x5A2F5E: never on a drag track (4400..4499).
        let drag = matches!(&self.mode, Mode::Race(r) if r.drag);
        match &self.mode {
            Mode::Race(r) => {
                cars.extend(r.racers.rivals.iter().enumerate().map(|(i, r)| (1 + i, &r.car, &r.state, r.belt.belt.is_some())))
            }
            Mode::Explore => cars.extend(
                self.sim
                    .encounters
                    .iter()
                    .flat_map(|e| e.cars.iter())
                    .enumerate()
                    .filter(|(_, c)| c.active)
                    .map(|(i, c)| (1 + i, &*c.car, &c.state, false)),
            ),
            _ => {
                if let Some(c) = self.sim.scene.as_ref().and_then(|r| r.companion.as_ref()) {
                    cars.push((1, &c.car, &c.state, false));
                }
            }
        }
        let world = &d.world;
        let eye = d.camera.position;
        let mut ground = |p: glam::Vec3| {
            world.ground_for(&mut ob_assets::ground::GroundQuery::default(), p).map_or(p.z, |(z, _, _)| z)
        };
        for (slot, car, state, path) in cars {
            // The physics mover's lay is skipped while held (mover +0x84,
            // 0x5B74E9); the NIS mover's state comes the same way here.
            if drag || state.aero_off || state.melo.is_some() {
                continue;
            }
            // The path mover lays only within 200 m of the nearest view
            // (0x59F4B6, 0x5F1170 < 0x7A1824).
            if path && (state.position - eye).length() >= 200.0 {
                continue;
            }
            for (i, w) in state.skid_wheels(car).iter().enumerate() {
                v.skids.lay((slot, i), state.position, w, clock, &mut ground);
            }
        }
        let cam = &d.camera;
        let view = ob_sim::skidmarks::View::new(
            cam.position,
            cam.forward(),
            cam.game_fov.unwrap_or(cam.fov_y),
            cam.view_projection(v.skid_aspect),
        );
        v.skids.touch(&view, clock);
    }
}
