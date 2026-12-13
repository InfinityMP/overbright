//! Other players' cars in the game (`ob_presence`; nothing without a feed): the poses a feed sends are interpolated
//! by [`RemotePlayers`], and from them the cars are drawn render-only (no collision, head and brake lights, the
//! minimap dots, name labels, the engines through the AI racers' sound chain).
//!
//! Nothing here runs in a tick and nothing opens a network connection: the game only ever holds the receiving end
//! of a channel. With no feed attached `active()` is false and every hook returns at once, so the frame, the sound,
//! the minimap and the state hash are as without it. It writes only its own fields and its own car renderers; the
//! simulation, its collisions, its random numbers and its state hash never see a remote car.

use crate::*;
use ob_presence::{DrawnPlayer, Feed, FeedSender, RemotePlayers};
use ob_render::render::display::{Place, UiFrame};
use std::collections::BTreeMap;

/// Name labels: only for cars nearer than this (metres).
const LABEL_RANGE_M: f32 = 150.0;
/// Engine sounds: the most remote cars heard at once, and how near a car must be to be taken in (it is kept to 1.3 times).
pub(crate) const AUDIBLE_MAX: usize = 5;
const AUDIBLE_RANGE_M: f32 = 120.0;
/// The minimap shows the nearest this many remote cars (the HUD has eight AI racer dots, shared with free roam's racers).
pub(crate) const MAP_DOTS_MAX: usize = 8;

/// A remote car as drawn this frame.
pub(crate) struct RemoteCar {
    pub(crate) name: String,
    pub(crate) car: Option<String>,
    pub(crate) state: CarState,
    /// The sender's engine rpm and throttle as drawn, for its engine sound.
    pub(crate) rpm: f32,
    pub(crate) throttle: f32,
    pub(crate) headlights: bool,
}

/// The game's view of the remote players: empty and inert unless a feed is attached.
#[derive(Default)]
pub(crate) struct RemoteCars {
    players: RemotePlayers,
    /// This frame's drawn cars by player id.
    pub(crate) cars: BTreeMap<u32, RemoteCar>,
    /// Car models by type name, loaded on a worker thread one at a time; a failed load stays `None`.
    pub(crate) models: HashMap<String, Option<Arc<Car>>>,
    loading: Option<(String, std::thread::JoinHandle<Result<Car>>)>,
    /// The clock the interpolators run on.
    began: Option<Instant>,
    /// The remote cars whose engines play (stable order: a car keeps its sound slot while it stays near).
    pub(crate) audible: Vec<u32>,
    /// The harness's synthetic players (no network): their sender and the last update's time.
    #[cfg(feature = "dev-harness")]
    bot: Option<Bot>,
}

impl RemoteCars {
    /// Whether any feed or player exists.
    pub(crate) fn active(&self) -> bool {
        self.players.active() || self.has_bot()
    }

    /// Where a transport hooks in: the receiving end of its feed (the sender stays with the transport).
    #[allow(dead_code)] // the server unit's client calls it
    pub(crate) fn attach(&mut self, rx: std::sync::mpsc::Receiver<Feed>) {
        self.players.attach(rx);
    }

    #[allow(dead_code)]
    pub(crate) fn detach(&mut self) {
        self.players.detach();
        self.cars.clear();
        self.audible.clear();
    }

    #[cfg(feature = "dev-harness")]
    fn has_bot(&self) -> bool {
        self.bot.is_some()
    }

    #[cfg(not(feature = "dev-harness"))]
    fn has_bot(&self) -> bool {
        false
    }

    /// Seconds on the interpolators' clock.
    fn clock(&mut self) -> f64 {
        self.began.get_or_insert_with(Instant::now).elapsed().as_secs_f64()
    }

    /// One remote model loading at a time, on its own thread.
    fn load_models(&mut self, root: &std::path::Path) {
        if let Some((name, h)) = self.loading.take_if(|(_, h)| h.is_finished()) {
            let car = h.join().ok().and_then(|r| r.map_err(|e| log::warn!("presence: car {name}: {e:#}")).ok());
            self.models.insert(name, car.map(Arc::new));
        }
        if self.loading.is_some() {
            return;
        }
        let want = self.cars.values().filter_map(|p| p.car.as_ref()).find(|m| !self.models.contains_key(*m));
        if let Some(name) = want.cloned() {
            let root = root.to_path_buf();
            let n = name.clone();
            match std::thread::Builder::new().name("remote car".into()).spawn(move || Car::load(&root, &n)) {
                Ok(h) => self.loading = Some((name, h)),
                Err(_) => {
                    self.models.insert(name, None);
                }
            }
        }
    }

    /// Loads every model the players name, on this thread (the dev shots, which draw one frame).
    #[cfg(feature = "dev-harness")]
    pub(crate) fn load_models_now(&mut self, root: &std::path::Path) {
        let names: Vec<String> = self.cars.values().filter_map(|p| p.car.clone()).collect();
        for n in names {
            if !self.models.contains_key(&n) {
                let car = Car::load(root, &n).map_err(|e| log::warn!("presence: car {n}: {e:#}")).ok();
                self.models.insert(n, car.map(Arc::new));
            }
        }
    }

    /// The feed's values in and each remote car's drawn state at `now`, wheels turned with the speed. Once per
    /// drawn frame, so it follows the frame rate, not the tick.
    fn step_at(&mut self, now: f64, listener: Vec3) {
        self.players.step(now);
        self.cars.clear();
        for d in self.players.drawn() {
            let c = remote_car(&d);
            self.cars.insert(d.id, c);
        }
        self.audible.retain(|id| self.cars.contains_key(id));
        self.choose_audible(listener);
    }

    /// The remote cars whose engines are heard: those with a loaded model within range of the listener, the nearest
    /// [`AUDIBLE_MAX`]; one already heard stays while within 1.3 times the range, so slots do not shuffle.
    fn choose_audible(&mut self, listener: Vec3) {
        let ok = |this: &Self, id: u32, range: f32| {
            let p = &this.cars[&id];
            p.car.as_ref().is_some_and(|m| this.models.get(m).is_some_and(Option::is_some))
                && p.state.position.distance(listener) <= range
        };
        let mut keep: Vec<u32> =
            self.audible.iter().copied().filter(|id| self.cars.contains_key(id) && ok(self, *id, AUDIBLE_RANGE_M * 1.3)).collect();
        if keep.len() < AUDIBLE_MAX {
            let mut rest: Vec<(f32, u32)> = self
                .cars
                .keys()
                .copied()
                .filter(|id| !keep.contains(id) && ok(self, *id, AUDIBLE_RANGE_M))
                .map(|id| (self.cars[&id].state.position.distance(listener), id))
                .collect();
            rest.sort_by(|a, b| a.0.total_cmp(&b.0));
            keep.extend(rest.into_iter().take(AUDIBLE_MAX - keep.len()).map(|r| r.1));
        }
        self.audible = keep;
    }

    /// The cars to draw: each remote player with a loaded model.
    pub(crate) fn drawn(&self) -> impl Iterator<Item = (u32, &Arc<Car>, &RemoteCar)> + '_ {
        self.cars.iter().filter_map(|(id, p)| {
            let model = self.models.get(p.car.as_ref()?)?.as_ref()?;
            Some((*id, model, p))
        })
    }

    /// The engines to play: each audible car with its model, state, engine entry's rpm and throttle.
    pub(crate) fn voices(&self) -> Vec<(&Arc<Car>, &CarState, f32, f32)> {
        self.audible
            .iter()
            .filter_map(|id| {
                let p = self.cars.get(id)?;
                let car = self.models.get(p.car.as_ref()?)?.as_ref()?;
                Some((car, &p.state, p.rpm, p.throttle))
            })
            .collect()
    }

    /// The nearest remote cars for the minimap: (position, heading, name), at most [`MAP_DOTS_MAX`], by distance to
    /// `from`. Any remote with a drawn state counts, whether its model has loaded or not.
    pub(crate) fn map_dots(&self, from: Vec3) -> Vec<(Vec2, f32, &str)> {
        let mut v: Vec<(f32, Vec2, f32, &str)> = self
            .cars
            .values()
            .map(|p| (p.state.position.distance(from), p.state.position.truncate(), p.state.heading(), p.name.as_str()))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().take(MAP_DOTS_MAX).map(|(_, p, h, n)| (p, h, n)).collect()
    }
}

/// A drawn player as the game's car state (render-only: no physics, only what the drawing reads).
fn remote_car(d: &DrawnPlayer) -> RemoteCar {
    let pose = &d.pose;
    let mut st = CarState::new(Vec3::from_array(pose.position), 0.0);
    st.orientation = Quat::from_array(pose.rotation).normalize();
    st.velocity = Vec3::from_array(pose.velocity);
    st.steer_degrees = (pose.steer * 45.0).clamp(-45.0, 45.0);
    // The brake lamps as the game's own cars' (`CarState::brake_lights`).
    st.brake_input = if pose.lights.brake() { 1.0 } else { 0.0 };
    st.last_gas = pose.throttle.clamp(0.0, 1.0);
    for w in st.wheels.iter_mut() {
        w.roll = d.wheel_roll;
    }
    RemoteCar {
        name: d.name.clone(),
        car: d.car.clone(),
        state: st,
        rpm: pose.rpm,
        throttle: pose.throttle.clamp(0.0, 1.0),
        headlights: pose.lights.head(),
    }
}

impl Game {
    /// Once per drawn frame, when a feed is attached: its values in, the cars' drawn states, remote models loaded.
    /// Reads the game; writes only `self.online`.
    pub(crate) fn online_frame(&mut self) {
        if !self.online.active() {
            return;
        }
        let listener = self.sim.drive.as_ref().map_or(Vec3::ZERO, |d| d.state.position);
        let now = self.online.clock();
        #[cfg(feature = "dev-harness")]
        self.online.bot_feed(now, listener);
        self.online.step_at(now, listener);
        let root = self.game_data.root.clone();
        self.online.load_models(&root);
    }

    /// The name labels over the remote cars (canvas quads), for the frame's camera. The canvas is the centred 4:3
    /// one; a car beside it on a wide (or tall) screen gets a label placed by the HUD's side anchor, so it is neither
    /// offset nor clipped at any resolution, aspect ratio or HUD layout.
    pub(crate) fn online_labels(&self, cam: &Camera, size: (u32, u32), out: &mut Vec<Quad>) {
        if !self.online.active() || !matches!(self.mode, Mode::Explore | Mode::Race(_)) || size.0 == 0 || size.1 == 0 {
            return;
        }
        let Some(font) = self.game_data.assets.fonts.values().find(|f| f.name.contains("tt21i")) else { return };
        let frame = UiFrame::new(size);
        let vp = cam.view_projection(size.0 as f32 / size.1 as f32);
        let eye = cam.position;
        for (_, _, p) in self.online.drawn() {
            let top = p.state.position + Vec3::Z * 1.8;
            if top.distance(eye) > LABEL_RANGE_M {
                continue;
            }
            let clip = vp * top.extend(1.0);
            if clip.w <= 0.01 {
                continue;
            }
            let ndc = clip.truncate() / clip.w;
            if ndc.x.abs() > 1.0 || ndc.y.abs() > 1.0 {
                continue;
            }
            let px = Vec2::new((ndc.x * 0.5 + 0.5) * size.0 as f32, (0.5 - ndc.y * 0.5) * size.1 as f32);
            let place = label_place(&frame, px);
            let at = frame.from_pixels(px, place);
            let first = out.len();
            text_quads(&self.game_data.assets, font, &p.name, 1, Vec2::splat(0.5), at, [1.0, 1.0, 1.0, 0.9], 0.0, out);
            for q in &mut out[first..] {
                q.place = place;
            }
        }
    }
}

/// One remote car's engine for the game's own AI-racer sound chain (`audio::world`, `audio::mix`).
pub(crate) struct RemoteVoice {
    pub(crate) fields: ob_audio::audio::mixmap::CarFields,
    pub(crate) input: ob_audio::audio::traffic::AiInput,
}

impl Game {
    /// The remote cars' engines for this frame's audio (free roam, a feed attached; none otherwise): each runs
    /// through the native AI engine (`audio::others`) and the mix map's AI copies, so its level follows the
    /// distance, the azimuth and the game's own sound options like every other car's. At most [`AUDIBLE_MAX`],
    /// stable slots.
    pub(crate) fn remote_voices(&self) -> Vec<RemoteVoice> {
        if !self.online.active() || !matches!(self.mode, Mode::Explore) {
            return Vec::new();
        }
        self.online
            .voices()
            .into_iter()
            .map(|(car, st, rpm, throttle)| {
                let e = &car.car_type.handling.engine;
                let ctx_rpm = ((rpm - e.idle_rpm) / (e.max_rpm - e.idle_rpm).max(1.0) * 9000.0 + 1000.0).clamp(1000.0, 10000.0);
                let car_type = self.game_data.car_types.iter().position(|t| t.name == car.car_type.name).unwrap_or(0);
                let side = |s: f32| {
                    let p = st.position + st.orientation * Vec3::X * 1.5 + st.orientation * Vec3::Y * (0.8 * s);
                    [p.x, p.y]
                };
                RemoteVoice {
                    fields: ob_audio::audio::mixmap::CarFields {
                        pos: [st.position.x, st.position.y],
                        right: side(-1.0),
                        left: side(1.0),
                        speed: st.speed(),
                        ctx_rpm,
                        airborne: false,
                        skid: 0,
                        view_slew: 0,
                    },
                    input: ob_audio::audio::traffic::AiInput {
                        entry: ob_audio::audio::engine::entry(car_type, &Default::default()),
                        ctx_rpm,
                        throttle,
                        position: st.position,
                        mix: Default::default(),
                    },
                }
            })
            .collect()
    }
}

/// The placement of a label at target pixel `px`: the centred canvas inside it, else the HUD's side (or top and
/// bottom) anchor, so the quad lands where the pixel is and is not scissored with the 4:3 canvas.
pub(crate) fn label_place(frame: &UiFrame, px: Vec2) -> Place {
    let (ox, oy) = frame.origin;
    let (w, h) = (640.0 * frame.scale.0, 480.0 * frame.scale.1);
    let axis = |p: f32, o: f32, len: f32| if p < o { -1 } else if p >= o + len { 1 } else { 0 };
    let (x, y) = (axis(px.x, ox, w), axis(px.y, oy, h));
    if x == 0 && y == 0 { Place::CENTRE } else { Place::hud(x, y) }
}

/// The developer harness's synthetic players: a bot feed through the same channel a transport would use (no
/// network). Free roam's `NFSU2_BENCH_REMOTE=n` (perf and look runs) and the shot target `online_roam`.
#[cfg(feature = "dev-harness")]
pub(crate) struct Bot {
    tx: FeedSender,
    n: usize,
    models: Vec<String>,
    last: f64,
    joined: bool,
}

#[cfg(feature = "dev-harness")]
impl Bot {
    /// Pose of shot bot `i` at time `t`: cruising at 10 m/s along `fwd`, car 0 left and 4 m ahead, car 1 right and
    /// 10 m ahead of `origin` at t = 0, braking if `i` is 1 (its lamps on).
    pub(crate) fn lane_pose(i: usize, t: f64, origin: Vec3, fwd: Vec3, side: Vec3) -> ob_presence::PoseSample {
        let along = if i == 0 { 4.0 } else { 10.0 } + 10.0 * t as f32;
        let across = if i == 0 { -3.0 } else { 2.0 };
        let p = origin + fwd * along + side * across;
        let v = fwd * 10.0;
        let heading = fwd.y.atan2(fwd.x);
        let (hs, hc) = (heading * 0.5).sin_cos();
        ob_presence::PoseSample {
            time_s: t,
            position: p.to_array(),
            velocity: v.to_array(),
            rotation: [0.0, 0.0, hs, hc],
            throttle: 0.3,
            rpm: 3000.0 + 400.0 * i as f32,
            speed: 10.0,
            lights: ob_presence::Lights::new(true, i == 1),
            ..Default::default()
        }
    }

    /// Pose of bot `i` at time `t`: a circle of radius 12 + 3 i round `centre`, 25 m/s, every third braking.
    pub(crate) fn pose(i: usize, t: f64, centre: Vec3) -> ob_presence::PoseSample {
        let r = 12.0 + 3.0 * i as f32;
        let sign = if i % 2 == 0 { 1.0 } else { -1.0 };
        let a = t * f64::from(25.0 / r) * sign + i as f64;
        let (s, c) = a.sin_cos();
        let heading = a as f32 + std::f32::consts::FRAC_PI_2 * sign as f32;
        let (hs, hc) = (heading * 0.5).sin_cos();
        ob_presence::PoseSample {
            time_s: t,
            position: [centre.x + r * c as f32, centre.y + r * s as f32, centre.z],
            velocity: [-25.0 * s as f32 * sign as f32, 25.0 * c as f32 * sign as f32, 0.0],
            rotation: [0.0, 0.0, hs, hc],
            throttle: 0.7,
            rpm: 3500.0 + 100.0 * i as f32,
            speed: 25.0,
            lights: ob_presence::Lights::new(true, i % 3 == 0),
            ..Default::default()
        }
    }
}

#[cfg(feature = "dev-harness")]
impl RemoteCars {
    /// `n` synthetic players driving circles round the local car, fed through a channel (no network).
    pub(crate) fn start_bot(&mut self, n: usize, models: Vec<String>) {
        let (tx, rx) = ob_presence::feed();
        self.players.attach(rx);
        self.bot = Some(Bot { tx, n, models, last: f64::NEG_INFINITY, joined: false });
    }

    /// The bot's updates: 20 a second each, through the channel like a transport's.
    fn bot_feed(&mut self, now: f64, centre: Vec3) {
        let Some(b) = self.bot.as_mut() else { return };
        if !b.joined {
            b.joined = true;
            for i in 0..b.n {
                let id = 9000 + i as u32;
                b.tx.send(Feed::Join { id, name: format!("Bot{i}") });
                b.tx.send(Feed::Car { id, car: b.models[i % b.models.len()].clone() });
            }
        }
        if now - b.last < 0.05 {
            return;
        }
        b.last = now;
        for i in 0..b.n {
            b.tx.send(Feed::Pose { id: 9000 + i as u32, sample: Bot::pose(i, now, centre) });
        }
    }

    /// The dev shot: two bots driving along the player's heading beside and ahead of it (`origin`, unit `fwd` and
    /// `side`), fed `seconds` of a 20 Hz stream on a manual clock, then stepped once (no real time in it, so the
    /// picture repeats).
    pub(crate) fn shot_feed(&mut self, cars: &[String], origin: Vec3, fwd: Vec3, side: Vec3, seconds: f64) {
        let (tx, rx) = ob_presence::feed();
        self.players.attach(rx);
        for (i, car) in cars.iter().enumerate() {
            tx.send(Feed::Join { id: 1 + i as u32, name: ["Night Rider", "Apex"][i % 2].to_owned() });
            tx.send(Feed::Car { id: 1 + i as u32, car: car.clone() });
        }
        let mut t = 0.0;
        while t <= seconds {
            for i in 0..cars.len() {
                tx.send(Feed::Pose { id: 1 + i as u32, sample: Bot::lane_pose(i, t, origin, fwd, side) });
            }
            t += 0.05;
        }
        // The feed's samples reach the interpolators with the shot's clock, then one step, later than the last.
        self.players.step(seconds);
        self.step_at(seconds + 0.02, origin);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn labels_land_on_their_pixel_at_every_aspect() {
        // A pixel's label place and canvas point map back to the same pixel for any screen shape.
        for size in [(640, 480), (1920, 1080), (2560, 1080), (3440, 1440), (1280, 1024), (1080, 1920), (5120, 1440)] {
            let frame = UiFrame::new(size);
            for fx in [0.02_f32, 0.2, 0.5, 0.8, 0.98] {
                for fy in [0.05_f32, 0.5, 0.95] {
                    let px = Vec2::new(fx * size.0 as f32, fy * size.1 as f32);
                    let place = label_place(&frame, px);
                    let back = frame.to_pixels(frame.from_pixels(px, place), place);
                    assert!((back - px).length() < 0.01, "{size:?} {px:?}");
                    let c = frame.from_pixels(px, place);
                    assert!(c.x.is_finite() && c.y.is_finite());
                    if place == Place::CENTRE {
                        assert!((0.0..=640.0).contains(&c.x) && (0.0..=480.0).contains(&c.y), "{size:?} {c:?}");
                    }
                }
            }
        }
    }

    #[test]
    fn a_remote_car_gets_a_drawn_state_with_its_brake_lamps() {
        let mut o = RemoteCars::default();
        assert!(!o.active(), "nothing attached: inert");
        let (tx, rx) = ob_presence::feed();
        o.attach(rx);
        tx.send(Feed::Join { id: 7, name: "Ann".into() });
        for i in 0..6u32 {
            let sample = ob_presence::PoseSample {
                time_s: 1.0 + f64::from(i) * 0.05,
                position: [i as f32, 0.0, 0.0],
                velocity: [20.0, 0.0, 0.0],
                lights: ob_presence::Lights::new(true, true),
                ..Default::default()
            };
            tx.send(Feed::Pose { id: 7, sample });
        }
        o.step_at(0.4, Vec3::ZERO);
        let c = &o.cars[&7];
        assert!(c.state.brake_lights(false), "the brake lamps follow the sender's lights");
        assert!(c.state.position.is_finite());
        assert_eq!(o.map_dots(Vec3::ZERO).len(), 1, "on the minimap");
        tx.send(Feed::Gone { id: 7 });
        o.step_at(0.5, Vec3::ZERO);
        assert!(o.map_dots(Vec3::ZERO).is_empty());
    }

    #[test]
    fn without_a_feed_nothing_happens() {
        let o = RemoteCars::default();
        assert!(!o.active());
        assert!(o.cars.is_empty() && o.audible.is_empty() && o.models.is_empty());
        assert!(o.map_dots(Vec3::ZERO).is_empty());
        assert!(o.voices().is_empty());
    }
}
