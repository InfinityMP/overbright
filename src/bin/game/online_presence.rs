//! Other players' cars in the game (`ob_presence`; nothing without a feed): the poses a feed sends are interpolated
//! by [`RemotePlayers`], and from them the cars are drawn render-only (no collision, head and brake lights, the
//! minimap dots, name labels, the engines through the AI racers' sound chain).
//!
//! What others see of a player (#785): each pose carries what its sender is doing. A player in a career race or
//! paused gets a tag under its name ("Career race", "Paused"); a player in a shop, the garage, a car lot or a scene
//! is not drawn (no car, lights, engine or minimap dot), only its name and tag ("In a shop", "In a scene") where it
//! went in. During the local player's own career race nobody is shown at all, so the race looks and sounds as
//! offline; free roam shows them again. A jump arrives with a new epoch and snaps (`ob_presence::interp`).
//!
//! Nothing here runs in a tick and nothing opens a network connection: the game only ever holds the receiving end
//! of a channel. With no feed attached `active()` is false and every hook returns at once, so the frame, the sound,
//! the minimap and the state hash are as without it. It writes only its own fields and its own car renderers; the
//! simulation, its collisions, its random numbers and its state hash never see a remote car.

use crate::*;
use ob_presence::{DrawnPlayer, Feed, FeedSender, RemotePlayers};
use ob_render::render::display::{Place, UiFrame};
use crate::online_look::{self, Fit};
use ob_net_proto::Activity;
use std::collections::BTreeMap;

/// Name labels: only for cars nearer than this (metres).
const LABEL_RANGE_M: f32 = 150.0;
/// Engine sounds: the most remote cars heard at once, and how near a car must be to be taken in (it is kept to 1.3 times).
pub(crate) const AUDIBLE_MAX: usize = 5;
const AUDIBLE_RANGE_M: f32 = 120.0;
/// Car models kept loaded (past it the ones no remote car wants or shows are dropped).
const MODELS_KEPT: usize = 24;
/// The minimap shows the nearest this many remote cars (the HUD has eight AI racer dots, shared with free roam's racers).
pub(crate) const MAP_DOTS_MAX: usize = 8;

/// How the local player sees a remote player doing `activity` (the pose's number of an [`Activity`]; an unknown
/// number is a driving car with no tag, as an untrusted value must never hide or name more than the sender can).
pub(crate) fn seen_as(activity: u8) -> (bool, Option<&'static str>) {
    match activity_of(activity) {
        Some(Activity::CareerRace) => (false, Some("Career race")),
        Some(Activity::Paused) => (false, Some("Paused")),
        Some(Activity::Shop) => (true, Some("In a shop")),
        Some(Activity::Scene) => (true, Some("In a scene")),
        _ => (false, None),
    }
}

/// The [`Activity`] a pose's number stands for (`online_net` sends `activity as u8`).
fn activity_of(n: u8) -> Option<Activity> {
    [
        Activity::FreeRoam,
        Activity::Racing,
        Activity::Paused,
        Activity::CareerRace,
        Activity::Shop,
        Activity::Scene,
        Activity::Menus,
    ]
    .into_iter()
    .find(|a| *a as u8 == n)
}

/// A remote player as shown this frame.
pub(crate) struct RemoteCar {
    pub(crate) name: String,
    /// The tag under the name: what the player is doing (#785), none while driving free roam or the room's race.
    pub(crate) tag: Option<&'static str>,
    /// In a shop, the garage, a car lot or a scene: only the name and tag are shown, no car, light, sound or dot.
    pub(crate) hidden: bool,
    pub(crate) car: Option<String>,
    /// How its car is fitted, as the feed said (#791): none draws the stock car.
    pub(crate) look: Option<ob_presence::Look>,
    /// The fit this game builds that look into (parts it knows; the stock part for the rest); set by
    /// [`RemoteCars::resolve_looks`].
    pub(crate) fit: Option<Arc<Fit>>,
    /// The model this car wants (the car type's name, and with a look a hash of the fit): see [`Fit::key`].
    pub(crate) want: Option<String>,
    /// The model drawn now: the wanted one once it is loaded, until then the one drawn before (a car does not
    /// vanish while its new look loads).
    pub(crate) drawn_with: Option<String>,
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
    /// This frame's shown players by id (none during the local player's own career race).
    pub(crate) cars: BTreeMap<u32, RemoteCar>,
    /// Car models by key (the type's name, or with a look the name and a hash of its fit, [`Fit::key`]), loaded on a
    /// worker thread one at a time; a failed load stays `None`. Models no car wants any more are dropped past
    /// [`MODELS_KEPT`].
    pub(crate) models: HashMap<String, Option<Arc<Car>>>,
    loading: Option<(String, std::thread::JoinHandle<Result<Car>>)>,
    /// The model each player was last drawn with, kept while it stays loaded.
    shown: HashMap<u32, String>,
    /// The fit each player's look was last resolved to (the look it came from, its car), so a look is resolved once.
    fits: HashMap<u32, (ob_presence::Look, String, Arc<Fit>)>,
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
        self.shown.clear();
        self.fits.clear();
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

    /// One remote model loading at a time, on its own thread: a car without a look as the game loads a stock car
    /// (`Car::load`), a car with one through the assembly the local car is built by (`Car::load_tuned`, #791).
    fn load_models(&mut self, root: &std::path::Path, packages: &[ob_assets::performance::Package]) {
        if let Some((name, h)) = self.loading.take_if(|(_, h)| h.is_finished()) {
            let car = h.join().ok().and_then(|r| r.map_err(|e| log::warn!("presence: car {name}: {e:#}")).ok());
            self.models.insert(name, car.map(Arc::new));
        }
        if self.loading.is_some() {
            return;
        }
        let want = self
            .cars
            .values()
            .filter(|p| !p.hidden)
            .find(|p| p.want.as_ref().is_some_and(|k| !self.models.contains_key(k)))
            .and_then(|p| Some((p.want.clone()?, p.car.clone()?, p.fit.clone())));
        if let Some((key, car, fit)) = want {
            let (root, packages) = (root.to_path_buf(), packages.to_vec());
            match std::thread::Builder::new().name("remote car".into()).spawn(move || load_model(&root, &car, fit.as_deref(), &packages)) {
                Ok(h) => self.loading = Some((key, h)),
                Err(_) => {
                    self.models.insert(key, None);
                }
            }
        }
    }

    /// Resolves each remote player's look to the car this game builds (#791): its numbers checked against this game's
    /// own part table (an unknown or add-on part is the stock part), once per look, and the model key it wants.
    /// A player without a look wants the stock model of its car type.
    pub(crate) fn resolve_looks(&mut self, db: &ob_formats::formats::part_data::PartDb) {
        self.fits.retain(|id, _| self.cars.contains_key(id));
        for (id, c) in self.cars.iter_mut() {
            let (Some(car), Some(look)) = (c.car.as_ref(), c.look.as_ref()) else { continue };
            let cached = self.fits.get(id).filter(|(l, n, _)| l == look && n == car).map(|f| f.2.clone());
            let fit = cached.unwrap_or_else(|| {
                let fit = Arc::new(online_look::fit_of(db, car, look));
                self.fits.insert(*id, (look.clone(), car.clone(), fit.clone()));
                fit
            });
            c.want = Some(fit.key(car));
            c.fit = Some(fit);
        }
    }

    /// Decides which loaded model each car is drawn with and drops the models nobody wants (called every frame, after
    /// the loads).
    pub(crate) fn settle(&mut self) {
        let loaded = |m: &HashMap<String, Option<Arc<Car>>>, k: &str| m.get(k).is_some_and(Option::is_some);
        self.shown.retain(|id, k| self.cars.contains_key(id) && loaded(&self.models, k));
        for (id, c) in self.cars.iter_mut() {
            if let Some(k) = c.want.as_ref().filter(|k| loaded(&self.models, k)) {
                self.shown.insert(*id, k.clone());
            }
            c.drawn_with = self.shown.get(id).cloned();
        }
        if self.models.len() > MODELS_KEPT {
            let loading = self.loading.as_ref().map(|l| l.0.clone());
            let keep: std::collections::HashSet<&String> = self
                .cars
                .values()
                .filter_map(|c| c.want.as_ref())
                .chain(self.shown.values())
                .chain(loading.as_ref())
                .collect();
            self.models.retain(|k, _| keep.contains(k));
        }
    }

    /// Loads every model the players name, on this thread (the dev shots, which draw one frame).
    #[cfg(feature = "dev-harness")]
    pub(crate) fn load_models_now(&mut self, root: &std::path::Path, db: &ob_formats::formats::part_data::PartDb, packages: &[ob_assets::performance::Package]) {
        self.resolve_looks(db);
        let wanted: Vec<(String, String, Option<Arc<Fit>>)> =
            self.cars.values().filter_map(|p| Some((p.want.clone()?, p.car.clone()?, p.fit.clone()))).collect();
        for (key, car, fit) in wanted {
            if !self.models.contains_key(&key) {
                let m = load_model(root, &car, fit.as_deref(), packages).map_err(|e| log::warn!("presence: car {key}: {e:#}")).ok();
                self.models.insert(key, m.map(Arc::new));
            }
        }
        self.settle();
    }

    /// The feed's values in and each remote car's drawn state at `now`, wheels turned with the speed. Once per
    /// drawn frame, so it follows the frame rate, not the tick. `own_race`: the local player is in its own career
    /// race, and nobody is shown (the interpolators still take the feed, so free roam shows them again at once).
    fn step_at(&mut self, now: f64, listener: Vec3, own_race: bool) {
        self.players.step(now);
        self.cars.clear();
        for d in self.players.drawn().filter(|_| !own_race) {
            let c = remote_car(&d);
            self.cars.insert(d.id, c);
        }
        self.settle();
        self.audible.retain(|id| self.cars.contains_key(id));
        self.choose_audible(listener);
    }

    /// The remote cars whose engines are heard: those with a loaded model within range of the listener, the nearest
    /// [`AUDIBLE_MAX`]; one already heard stays while within 1.3 times the range, so slots do not shuffle.
    fn choose_audible(&mut self, listener: Vec3) {
        let ok = |this: &Self, id: u32, range: f32| {
            let p = &this.cars[&id];
            !p.hidden && p.drawn_with.is_some() && p.state.position.distance(listener) <= range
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

    /// The cars to draw: each shown remote player with a loaded model, not in a shop or scene.
    pub(crate) fn drawn(&self) -> impl Iterator<Item = (u32, &Arc<Car>, &RemoteCar)> + '_ {
        self.cars.iter().filter(|(_, p)| !p.hidden).filter_map(|(id, p)| {
            let model = self.models.get(p.drawn_with.as_ref()?)?.as_ref()?;
            Some((*id, model, p))
        })
    }

    /// The players with a name label: each drawn car, and each player in a shop or scene (its name and tag where it
    /// went in).
    pub(crate) fn labelled(&self) -> impl Iterator<Item = &RemoteCar> + '_ {
        let drawn: Vec<u32> = self.drawn().map(|d| d.0).collect();
        self.cars.iter().filter(move |(id, p)| p.hidden || drawn.contains(id)).map(|(_, p)| p)
    }

    /// The engines to play: each audible car with its model, state, engine entry's rpm and throttle.
    pub(crate) fn voices(&self) -> Vec<(&Arc<Car>, &CarState, f32, f32)> {
        self.audible
            .iter()
            .filter_map(|id| {
                let p = self.cars.get(id)?;
                let car = self.models.get(p.drawn_with.as_ref()?)?.as_ref()?;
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
            .filter(|p| !p.hidden)
            .map(|p| (p.state.position.distance(from), p.state.position.truncate(), p.state.heading(), p.name.as_str()))
            .collect();
        v.sort_by(|a, b| a.0.total_cmp(&b.0));
        v.into_iter().take(MAP_DOTS_MAX).map(|(_, p, h, n)| (p, h, n)).collect()
    }
}

/// One remote model: a stock car as the game loads one, or a tuned one built from the player's look (#791) by the
/// assembly that builds the local car (`Car::load_tuned`, the same fitted-performance rule the local drive uses).
fn load_model(root: &std::path::Path, car: &str, fit: Option<&Fit>, packages: &[ob_assets::performance::Package]) -> Result<Car> {
    match fit {
        None => Car::load(root, car),
        Some(f) => Car::load_tuned(root, car, &f.installed, packages, &|id| f.perf.contains(&id), None),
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
    let (hidden, tag) = seen_as(pose.activity);
    RemoteCar {
        name: d.name.clone(),
        tag,
        hidden,
        car: d.car.clone(),
        look: d.look.clone(),
        fit: None,
        // A car with a look wants its tuned model, which [`RemoteCars::resolve_looks`] names.
        want: d.car.clone().filter(|_| d.look.is_none()),
        drawn_with: None,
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
        let own_race = self.online_doing() == crate::online_race::Doing::CareerRace;
        self.online.step_at(now, listener, own_race);
        self.online.resolve_looks(&self.game_data.parts);
        let root = self.game_data.root.clone();
        self.online.load_models(&root, &self.game_data.career.packages);
        self.online.settle();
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
        for p in self.online.labelled() {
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
            // The label stands on the point over the car (its last line ends there, so it never covers the car):
            // the name, and under it the tag, smaller, in the online HUD's lime (`online_hud`).
            let mut name_at = px;
            if let Some(tag) = p.tag {
                label_text(&self.game_data.assets, font, &frame, px, tag, TAG_SCALE, TAG_COLOR, out);
                name_at.y -= (font.line_height * TAG_SCALE + 1.0) * frame.scale.1;
            }
            label_text(&self.game_data.assets, font, &frame, name_at, &p.name, 0.5, [1.0, 1.0, 1.0, 0.9], out);
        }
    }
}

/// The size of a tag's text against the font (the name is 0.5).
const TAG_SCALE: f32 = 0.4;
/// The online HUD's lime (`online_hud`'s notices), a touch softer under a name.
const TAG_COLOR: [f32; 4] = [0.75, 0.95, 0.3, 0.9];

/// One line of label text centred on target pixel `px` across and ending on it (its bottom), placed as
/// [`label_place`] says.
#[allow(clippy::too_many_arguments)]
fn label_text(assets: &Assets, font: &ob_formats::formats::fe_font_data::Font, frame: &UiFrame, px: Vec2, text: &str, scale: f32, color: [f32; 4], out: &mut Vec<Quad>) {
    let place = label_place(frame, px);
    let at = frame.from_pixels(px, place);
    let first = out.len();
    // Justification 1 | 8: centred across, the line's bottom at the origin (`string_quads`).
    text_quads(assets, font, text, 9, Vec2::splat(scale), at, color, 0.0, out);
    for q in &mut out[first..] {
        q.place = place;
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
                let car_type = self.game_data.sound_type(&car.car_type.name);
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
    /// 10 m ahead of `origin` at t = 0, braking if `i` is 1 (its lamps on); cars 2 and 3 further ahead and wide to
    /// either side, so the four labels stand apart from the chase camera at every aspect.
    pub(crate) fn lane_pose(i: usize, t: f64, origin: Vec3, fwd: Vec3, side: Vec3) -> ob_presence::PoseSample {
        let along = [4.0, 10.0, 20.0, 20.0][i % 4] + 10.0 * t as f32;
        let across = [-3.0, 2.0, 14.0, -16.0][i % 4];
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

    /// The dev shot: bots driving along the player's heading beside and ahead of it (`origin`, unit `fwd` and
    /// `side`), bot `i` doing `doing[i]` (free roam where not given), fed `seconds` of a 20 Hz stream on a manual
    /// clock, then stepped once (no real time in it, so the picture repeats).
    pub(crate) fn shot_feed(&mut self, cars: &[String], looks: &[Option<ob_presence::Look>], doing: &[Activity], origin: Vec3, fwd: Vec3, side: Vec3, seconds: f64) {
        let (tx, rx) = ob_presence::feed();
        self.players.attach(rx);
        for (i, car) in cars.iter().enumerate() {
            tx.send(Feed::Join { id: 1 + i as u32, name: ["Night Rider", "Apex", "Mia", "Kenji"][i % 4].to_owned() });
            tx.send(Feed::Car { id: 1 + i as u32, car: car.clone() });
            if let Some(look) = looks.get(i).cloned().flatten() {
                tx.send(Feed::Look { id: 1 + i as u32, look: Some(look) });
            }
        }
        let mut t = 0.0;
        while t <= seconds {
            for i in 0..cars.len() {
                let activity = doing.get(i).copied().unwrap_or_default() as u8;
                tx.send(Feed::Pose { id: 1 + i as u32, sample: ob_presence::PoseSample { activity, ..Bot::lane_pose(i, t, origin, fwd, side) } });
            }
            t += 0.05;
        }
        // The feed's samples reach the interpolators with the shot's clock, then one step, later than the last.
        self.players.step(seconds);
        self.step_at(seconds + 0.02, origin, false);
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
        o.step_at(0.4, Vec3::ZERO, false);
        let c = &o.cars[&7];
        assert!(c.state.brake_lights(false), "the brake lamps follow the sender's lights");
        assert!(c.state.position.is_finite());
        assert_eq!(o.map_dots(Vec3::ZERO).len(), 1, "on the minimap");
        tx.send(Feed::Gone { id: 7 });
        o.step_at(0.5, Vec3::ZERO, false);
        assert!(o.map_dots(Vec3::ZERO).is_empty());
    }

    /// What the local player sees of each activity (#785): tags, the car hidden in a shop or scene (name and tag
    /// kept, no car, dot or engine), nobody at all during its own career race, and every player again after it.
    #[test]
    fn each_activity_is_tagged_hidden_in_shops_and_scenes_and_nobody_shows_in_the_own_race() {
        let all = [
            (Activity::FreeRoam, false, None),
            (Activity::Racing, false, None),
            (Activity::Paused, false, Some("Paused")),
            (Activity::CareerRace, false, Some("Career race")),
            (Activity::Shop, true, Some("In a shop")),
            (Activity::Scene, true, Some("In a scene")),
            (Activity::Menus, false, None),
        ];
        for (a, hidden, tag) in all {
            assert_eq!(seen_as(a as u8), (hidden, tag), "{a:?}");
        }
        // An unknown number (untrusted): a car with no tag.
        for n in 7..=u8::MAX {
            assert_eq!(seen_as(n), (false, None));
        }
        let mut o = RemoteCars::default();
        let (tx, rx) = ob_presence::feed();
        o.attach(rx);
        for (i, (a, ..)) in all.iter().enumerate() {
            let id = i as u32;
            tx.send(Feed::Join { id, name: format!("P{i}") });
            tx.send(Feed::Car { id, car: "COROLLA".into() });
            for k in 0..6u32 {
                let sample = ob_presence::PoseSample {
                    time_s: 1.0 + f64::from(k) * 0.05,
                    position: [i as f32 * 10.0, 0.0, 0.0],
                    activity: *a as u8,
                    ..Default::default()
                };
                tx.send(Feed::Pose { id, sample });
            }
        }
        // No model is loaded here (the shot `online_tags` draws them): the cars themselves are not drawn, the
        // hidden players' names are, and the minimap dots need no model.
        let shown = |o: &RemoteCars| {
            let hidden = o.cars.values().filter(|c| c.hidden).count();
            let tags = o.cars.values().filter(|c| c.tag.is_some()).count();
            (o.cars.len(), hidden, o.labelled().count(), o.map_dots(Vec3::ZERO).len(), tags)
        };
        o.step_at(0.4, Vec3::ZERO, false);
        assert_eq!(shown(&o), (7, 2, 2, 5, 4), "free roam: everybody, two hidden, five dots, four tags");
        assert!(o.map_dots(Vec3::ZERO).iter().all(|d| d.2 != "P4" && d.2 != "P5"), "no dot for a hidden car");
        o.step_at(0.45, Vec3::ZERO, true);
        assert_eq!(shown(&o), (0, 0, 0, 0, 0), "the own career race: nobody");
        assert!(o.audible.is_empty() && o.voices().is_empty() && o.drawn().count() == 0);
        o.step_at(0.5, Vec3::ZERO, false);
        assert_eq!(shown(&o).0, 7, "back in free roam: shown again");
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
