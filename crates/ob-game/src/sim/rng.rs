//! The game's random-number routines on the shared generator (0x7EA624,
//! `Game::rng`) and the world generator (world +0xF8) in the original's
//! sites and order (docs/original/rng.md). The draws whose values the
//! clone does not read are in `ob_sim::rng_sites`.

use crate::*;
use ob_world::traffic::traffic_seed;

/// The seed of the sound's own generator under a verified session's rules ([`Game::sound_rng`]): a constant, so it
/// is the same on every machine and takes no draw from the shared generator.
const SESSION_SOUND_SEED: u32 = 0x534F_554E;

/// The generator the sound draws on: `shared` (the game's, 0x7EA624, as natively) with the rules off; under a
/// verified session's rules (`verified`) the audio's own `session`, made at its first draw.
fn sound_rng_of<'a>(
    session: &'a mut Option<ob_core::game_rng::GameRng>,
    shared: &'a mut ob_core::game_rng::GameRng,
    verified: bool,
) -> &'a mut ob_core::game_rng::GameRng {
    if verified { session.get_or_insert_with(|| ob_core::game_rng::GameRng::seeded(SESSION_SOUND_SEED)) } else { shared }
}

impl Game {
    /// The generator the sound's random draws are made on: the tick's sounds' window ([`Game::audio_sounds`]) and
    /// every draw that is made only with sound (the speech library's seeds, the in-game audio load's, CARSFX_Stereo's
    /// rolls, SfxCtlEngine's). With the rules off (single player) it is the game's shared generator
    /// (`Game::rng`), as the original's audio objects draw on 0x7EA624, at the same sites and in the same order.
    /// Under a verified session's rules (`SessionRules::verified`) it is the audio's own ([`Audio::session_rng`]),
    /// so how many draws the sound makes (the device's playback, the playlist, sound on or off) never moves the
    /// shared generator: the world seed, the start scene's pick and the root hash are the same on every machine
    /// (docs/developing/verify.md "Runs with sound").
    pub(crate) fn sound_rng(&mut self) -> &mut ob_core::game_rng::GameRng {
        let verified = self.session_rules.is_on();
        match self.audio.as_mut() {
            Some(a) => sound_rng_of(&mut a.session_rng, &mut self.rng, verified),
            None => &mut self.rng,
        }
    }

    /// The start-up's draws after the boot seed (0x57ED20's chain): the two
    /// views' lens set-up (0x57ED7C → 0x5C2FA0, 120 draws; the clone keeps
    /// view 1's), the input binding's draw (0x57ED90 → 0x579560, 1), then
    /// the traffic manager list's first build (0x4FE9F0 → 0x41AAF0 →
    /// 0x412840 with no world: 15 × 2). **Measured** on the pinned original:
    /// 151 shared draws from the process start to the main menu with the
    /// sound off (c1/d1 `boot`); the sequence log gives this order, then
    /// with the sound on the speech library's start (0x4866F0) and EA
    /// Trax's first pick, then the main menu's car render info (0x6383A5,
    /// [`Game::menu_car_draw`]). Made again when the window reseeds the
    /// generator from the clock.
    pub fn boot_draws(&mut self) {
        // The impact sounds' round-robin counters are process globals (0x82CBxx): at 0 as the process starts.
        ob_audio::audio::collision::reset_round_robin();
        self.sim.traffic_paints = ob_sim::rng_sites::traffic_paints(&self.game_data.parts, &self.game_data.car_types);
        self.sim.lens = ob_sim::weather::LensSetup::boot(&mut self.rng);
        ob_sim::rng_sites::input_bind(&mut self.rng);
        ob_sim::rng_sites::model_slots(&mut self.rng, None, &self.sim.traffic_paints);
        self.sim.menu_car_pending = true;
        // With sound the menu car's draw comes after the sound's start-up draws (the first audio frame). Under a
        // verified session's rules those are the sound's own generator's, so it is made here, as without sound.
        if self.audio.is_none() || self.session_rules.is_on() {
            self.menu_car_draw();
        }
    }

    /// The main menu's car render info (0x63A660 → 0x6381A0, its
    /// `Rand_Int(8)` at 0x6383A5): the start-up's last shared draw, after
    /// the sound's (**measured**, the sequence log: 0x4866F0, EA Trax's
    /// pick 0x46BA2F, then 0x6383A5). Once a process; the other front-end
    /// cars' render infos (the garage's, the shops', the car lots') are
    /// **open**.
    pub(crate) fn menu_car_draw(&mut self) {
        if std::mem::take(&mut self.sim.menu_car_pending) {
            ob_sim::rng_sites::render_info(&mut self.rng);
        }
    }

    /// The render infos of `n` world cars (0x63A5B0 → 0x6381A0 at
    /// 0x6383A5, one `Rand_Int(8)` each; **measured**, the sequence log).
    pub(crate) fn render_infos(&mut self, n: usize) {
        for _ in 0..n {
            ob_sim::rng_sites::render_info(&mut self.rng);
        }
    }

    /// A world build's draws (World_Start 0x60A690 → the world's
    /// constructor 0x5FF4A0; every free-roam entry, race load and restart),
    /// in the original's order: the world generator's seed (0x5FF557), the
    /// traffic manager's slot reset with the world (0x4179F0 → 0x412840:
    /// 15 × {paint, shared, world}), the rain set-up of both views
    /// (0x5FF6A5 → 0x61E100: 3260 shared draws). Returns the world
    /// generator. **Measured**: ≈ 3341 shared draws a build (c1/d1 `entry`,
    /// `setup`). The callers then make, in the sequence log's order
    /// (docs/original/rng.md "World build"): the late in-game audio load's draws
    /// ([`Game::audio_load_late`]), the render infos of the player and the
    /// other racers, the traffic fill (world generator; a render info per
    /// car placed), the career's slot-event picks (free roam, 0x527D40),
    /// CARSFX_Stereo's rolls, Traffic_AssignModels (0x412C9A),
    /// SfxCtlEngine's draws and the placed traffic cars' render infos again
    /// ([`Game::traffic_models_draws`]).
    pub fn world_build(&mut self) -> ob_core::game_rng::GameRng {
        // The player's sound context is made anew with the world (0x481720).
        if let Some(a) = self.audio.as_mut() {
            a.car_sfx.new_context();
        }
        let mut world = ob_sim::rng_sites::world_seed(&mut self.rng);
        ob_sim::rng_sites::model_slots(&mut self.rng, Some(&mut world), &self.sim.traffic_paints);
        if let Some(d) = self.sim.drive.as_mut() {
            d.weather.rain_init(&mut self.rng);
        }
        // The harness's traffic knob varies the world's stream.
        world.0 ^= traffic_seed();
        world
    }

    /// The in-game audio load (0x57DDA6 → 0x486EA0 → Audio_LoadInGame
    /// 0x486C10) when it comes before the world build: with the sound on,
    /// the speech library's re-seed (MixMap_Select's `Rand_Int(0xFFFFFFFF)`
    /// 0x486A2C, [`Game::speech_seed`]), then in a race the traffic sound's
    /// set-up (0x464217) and the accel transitions (0x45CADE × 3).
    /// **Measured** (the sequence log): first free-roam entry from the
    /// front end and a drag race from free roam: here, after the line-up
    /// and before the world generator's seed; a circuit race from free
    /// roam: no re-seed, and the other two after the rain set-up
    /// ([`Game::audio_load_late`]). Taken as the mix map's kind (`kind`,
    /// 0x4869A0: drag 2, drift 1, else 0) changing since the last load
    /// (**inferred**: what makes the load step skip MixMap_Select is not
    /// traced). Returns whether it ran.
    pub(crate) fn audio_load_early(&mut self, kind: u8, race: bool) -> bool {
        let Some(a) = self.audio.as_mut() else { return false };
        if a.mix_kind == Some(kind) {
            return false;
        }
        a.mix_kind = Some(kind);
        self.speech_seed();
        self.audio_objects_draws(race);
        true
    }

    /// The in-game audio objects' draws after the rain set-up, when
    /// [`Game::audio_load_early`] did not run (sound on only).
    pub(crate) fn audio_load_late(&mut self, early: bool, race: bool) {
        if !early && self.audio.is_some() {
            self.audio_objects_draws(race);
        }
    }

    fn audio_objects_draws(&mut self, race: bool) {
        if race {
            ob_sim::rng_sites::audio_setup::traffic_add(self.sound_rng());
        }
        ob_sim::rng_sites::audio_setup::accel_trans(self.sound_rng());
    }

    /// CARSFX_Stereo's nine rolls (0x4765F5) after the traffic fill (and
    /// in free roam the slot events), sound on only; the racers' stereo
    /// objects take them ([`ob_audio::audio::collision::set_stereo_rolls`]).
    pub(crate) fn stereo_rolls(&mut self) {
        if self.audio.is_some() {
            let rolls = ob_sim::rng_sites::audio_setup::stereo_rolls(self.sound_rng());
            ob_audio::audio::collision::set_stereo_rolls(&rolls);
        }
    }

    /// After Traffic_AssignModels (0x412C9A): SfxCtlEngine's draws (sound
    /// on) and the placed traffic cars' render infos again, their models
    /// given (**measured**: as many as the fill placed).
    pub(crate) fn traffic_models_draws(&mut self, placed: usize) {
        if self.audio.is_some() {
            ob_sim::rng_sites::audio_setup::engine_controls(self.sound_rng());
        }
        self.render_infos(placed);
    }

    /// The speech library's init (0x486220) on the game's draw
    /// `Rand_Int(0xFFFFFFFF)`: at the audio start (0x4866F0, made at the
    /// first audio frame: nothing draws between the start-up and the main
    /// menu) and at an in-game audio load (MixMap_Select 0x486A2C,
    /// [`Game::audio_load_early`]). Only with the sound on (no audio, no
    /// draw: **measured**, c1 sound off).
    pub(crate) fn speech_seed(&mut self) {
        let verified = self.session_rules.is_on();
        if let Some(a) = self.audio.as_mut() {
            let rng = sound_rng_of(&mut a.session_rng, &mut self.rng, verified);
            if !a.speech_seeded {
                a.speech_seeded = true;
                a.streams.init_speech_library(rng.below(0xFFFF_FFFF));
            }
            a.streams.init_speech_library(rng.below(0xFFFF_FFFF));
        }
    }

    /// The audio start's speech init (0x4866F0) once, at the first audio
    /// frame.
    pub(crate) fn speech_start(&mut self) {
        let verified = self.session_rules.is_on();
        if let Some(a) = self.audio.as_mut()
            && !a.speech_seeded
        {
            a.speech_seeded = true;
            let rng = sound_rng_of(&mut a.session_rng, &mut self.rng, verified);
            a.streams.init_speech_library(rng.below(0xFFFF_FFFF));
        }
    }

    /// Renderers for traffic cars the load's fill placed (the frame makes
    /// a car's renderer where it first draws it, and the tick steps a car's
    /// wet state only once it has one: made here, the cars on the road at
    /// the first tick step it from that tick at every display rate).
    pub(crate) fn placed_traffic_renderers<'a>(
        &mut self,
        cars: impl Iterator<Item = (&'a ob_world::draw_id::DrawId, &'a Car)>,
    ) {
        let Some(w) = self.platform.window.as_ref() else { return };
        let opts = ob_render::render::RenderOptions::in_force();
        for (id, car) in cars {
            if self.render.cars.get(id).is_none() {
                self.render.cars.set(id, CarRenderer::new(&w.gpu, car, w.config.format, &opts));
            }
        }
    }
}
