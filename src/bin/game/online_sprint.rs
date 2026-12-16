//! Online play in the game (experimental): the connection's tick, the status text, and the sprint race the host picks.
//!
//! Everything here returns at once while `Game::online_play.net` is `None` (the default, and always with Online off).
//! The sprint flow: the host picks a sprint from the Quick Race sprint list (pause menu, "Online sprint") -> the server
//! tells everybody to load it -> each game starts that sprint alone on the track (no rivals, no traffic: the other
//! players are render-only ghosts, never in the simulation) and says it is ready -> the server names the go time ->
//! the race is held until its start scene and countdown, which take `lead` seconds, end at that moment -> each game
//! reports its own finish time and goes back to free roam, where the results list appears once the server has
//! everybody's time (or the time-outs).

use crate::online_net::{LocalCar, Net, NetEvent, OnlineConfig, ResultLine};
use ob_net_proto::RaceMode;
use ob_server::{TrackRules, TrackTable};
use crate::*;
use ob_net_proto::{Activity, FinishStatus};
use ob_render::render::display::UiFrame;
use std::time::{Duration, Instant};

/// How far past its go time (server microseconds) a held race is released by the wall clock when ticks lag.
const STALL_US: u64 = 50_000;
/// How long the results list stays on screen.
const RESULTS_SHOWN: Duration = Duration::from_secs(30);
/// How long a notice stays.
const NOTICE_SHOWN: Duration = Duration::from_secs(6);

/// Where this game is in the room's sprint.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub(crate) enum Sprint {
    #[default]
    None,
    /// Loaded, waiting for the go time. `lead` is the seconds from the race's first tick to its green.
    Ready {
        lead: f32,
    },
    /// The go time is known; the race starts `lead` seconds before it. `arm_us` is the server clock when the game
    /// learned it and `held_s` the simulation time held since: the release is counted in ticks, not in the clock
    /// time a drawn frame happens to be seen at, so it falls on the same tick at every display rate.
    Armed {
        go_at_us: u64,
        lead: f32,
        arm_us: u64,
        held_s: f64,
    },
    Running,
    /// Reported; waiting for the results.
    Finished {
        time_ms: u32,
    },
}

/// The online part of the game (a field of [`Game`]).
#[derive(Default)]
pub(crate) struct OnlinePlay {
    pub(crate) net: Option<Net>,
    pub(crate) sprint: Sprint,
    /// The host is choosing a sprint in the Quick Race list.
    pub(crate) picking: bool,
    pub(crate) results: Option<(Vec<ResultLine>, Instant)>,
    notice: Option<(String, Instant)>,
    /// The Sprint record Quick Race keeps, put back after the online sprint.
    saved_qr: Option<ob_menus::frontend::quick_race::QrRecord>,
    /// Where free roam was when the sprint began.
    back_to: Option<(Vec3, f32)>,
    /// The last car index told to the room.
    car: Option<u16>,
}

impl OnlinePlay {
    pub(crate) fn note(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    /// The race is held on its grid until the go time is near.
    pub(crate) fn holds_race(&self) -> bool {
        matches!(self.sprint, Sprint::Ready { .. } | Sprint::Armed { .. })
    }
}

impl Game {
    /// Online play from the environment (the launcher's Online page sets it): connects, or hosts and connects. A
    /// failure is a notice on screen; the game plays on, offline. Does nothing unless asked.
    pub(crate) fn online_net_start(&mut self) {
        match OnlineConfig::from_env() {
            None => {}
            Some(Ok(cfg)) => self.online_net_begin(cfg),
            Some(Err(e)) => {
                log::error!("{e}");
                self.online_play.note(e);
            }
        }
    }

    pub(crate) fn online_net_begin(&mut self, cfg: OnlineConfig) {
        let names: Vec<String> = self.game_data.car_types.iter().map(|t| t.name.clone()).collect();
        let car = self.local_car_index().unwrap_or(0);
        let tracks = self.online_track_table();
        match Net::start(&cfg, car, 0x336699, names, Some(tracks)) {
            Ok((net, rx)) => {
                log::info!(
                    "online: started{}",
                    net.code.as_deref().map(|c| format!(", join code {c}")).unwrap_or_default()
                );
                self.online.attach(rx);
                self.online_play.net = Some(net);
            }
            Err(e) => {
                log::error!("{e}");
                self.online_play.note(e);
            }
        }
    }

    fn local_car_index(&self) -> Option<u16> {
        let name = self.sim.drive.as_ref().map(|d| d.car.car_type.name.clone()).or_else(|| self.quick.car.clone())?;
        self.game_data.car_types.iter().position(|t| t.name == name).map(|i| i as u16)
    }

    /// The local car for the pose, with the world it is in.
    fn local_car(&self) -> Option<LocalCar> {
        let d = self.sim.drive.as_ref()?;
        let s = &d.state;
        let activity = match &self.mode {
            Mode::Race(_) => Activity::Racing,
            Mode::Menu(_) => Activity::Paused,
            Mode::Explore => Activity::FreeRoam,
        };
        let gear = match s.drivetrain.as_ref().map(|t| t.gear) {
            Some(0) => -1,
            Some(g) if g <= ob_assets::handling::NEUTRAL => 0,
            Some(g) => (g - ob_assets::handling::NEUTRAL) as i8,
            None => 0,
        };
        let brake = s.brake_input;
        let lights =
            ob_net_proto::lights::HEADLIGHTS | if s.brake_lights(false) { ob_net_proto::lights::BRAKE } else { 0 };
        Some(LocalCar {
            position: s.position.to_array(),
            orientation: s.orientation.to_array(),
            velocity: s.velocity.to_array(),
            spin: s.spin.to_array(),
            // The game's sign (positive left) as the remote car's drawing reads it.
            steer: s.steer_degrees / 45.0,
            throttle: s.last_gas,
            brake,
            rpm: s.shown_rpm,
            speed: s.speed(),
            gear,
            lights,
            activity,
        })
    }

    /// Once per simulation tick (`Game::update`): the connection's events in, the local car out at the server's
    /// rate, the sprint flow stepped. Not per drawn frame, so it is the same at any frame rate.
    pub(crate) fn online_net_tick(&mut self) {
        if self.online_play.net.is_none() {
            return;
        }
        let car = self.local_car();
        let idx = self.local_car_index();
        let events = {
            let net = self.online_play.net.as_mut().expect("checked");
            if let Some(i) = idx.filter(|i| Some(*i) != self.online_play.car) {
                net.set_car(i);
                self.online_play.car = Some(i);
            }
            let events = net.poll();
            net.tick(car.as_ref());
            events
        };
        // The go time near: the held race starts. Stepped before this tick's events, so the tick a go time arrives
        // in is not counted as held (the wait starts at that tick's end).
        if let Sprint::Armed { go_at_us, lead, arm_us, held_s } = self.online_play.sprint {
            let now = self.online_tick_time_us();
            // The simulation's ticks are the clock: a drawn frame holds 0, 1 or more of them, and the clock read per
            // tick would put the release on a different tick at each frame rate. The wall clock only steps in when
            // the ticks have fallen behind it (a stall), so the race is never held past its go time.
            let need_s = (go_at_us as f64 - f64::from(lead) * 1.0e6 - arm_us as f64) / 1.0e6;
            let held_s = held_s + f64::from(self.pacing.clocks.dt);
            let behind = now + (lead * 1.0e6) as u64 >= go_at_us + STALL_US;
            if held_s >= need_s || behind {
                self.online_play.sprint = Sprint::Running;
            } else {
                self.online_play.sprint = Sprint::Armed { go_at_us, lead, arm_us, held_s };
            }
        }
        for e in events {
            self.online_event(e);
        }
        // Left the race some other way (Quit from its pause): the room's race goes on without this player.
        if matches!(self.online_play.sprint, Sprint::Ready { .. } | Sprint::Armed { .. } | Sprint::Running)
            && !matches!(self.mode, Mode::Race(_) | Mode::Menu(_))
        {
            self.online_play.sprint = Sprint::None;
        }
    }

    /// The server's clock at the end of the tick being run: the clock when its frame was measured, less the real
    /// time the tick clock has not given the world yet. A drawn frame runs its ticks one after another (after a
    /// slow frame, or in the harness's long spans, many), so each stands for a moment before the frame began, and
    /// reading "now" inside it would also count the time the ticks before took to run; counting the hold from
    /// either would start the race early.
    pub(crate) fn online_tick_time_us(&self) -> u64 {
        let now = self.online_play.net.as_ref().map_or(0, Net::server_time_us);
        let since_frame_us = u64::try_from(self.pacing.frame_began.elapsed().as_micros()).unwrap_or(u64::MAX);
        let behind_us = self.pacing.cadence.acc.max(0) as u64 * 1_000_000 / ob_core::frame_clock::UNITS as u64;
        now.saturating_sub(since_frame_us).saturating_sub(behind_us)
    }

    /// What this game's own copy of the game data says about each race track, for the server it hosts: the route
    /// length (the shortest believable time) and whether the track runs both ways.
    pub(crate) fn online_track_table(&self) -> TrackTable {
        TrackTable(
            self.game_data
                .career
                .tracks
                .values()
                .map(|t| (u32::from(t.number), TrackRules { length_m: t.length, reversible: t.reversible }))
                .collect(),
        )
    }

    fn online_event(&mut self, e: NetEvent) {
        match e {
            NetEvent::Load { setup } if setup.mode == RaceMode::Sprint => self.online_begin_sprint(setup.track),
            // The other modes come with their own slices (#723, #725, #726): this game does not answer the load, so
            // the server counts it out of that race.
            NetEvent::Load { .. } => self.online_play.note("This game cannot race that mode online yet"),
            NetEvent::Go { go_at_us } => {
                if let Sprint::Ready { lead } = self.online_play.sprint {
                    let arm_us = self.online_tick_time_us();
                    self.online_play.sprint = Sprint::Armed { go_at_us, lead, arm_us, held_s: 0.0 };
                }
            }
            NetEvent::Results { lines, .. } => {
                self.online_play.results = Some((lines, Instant::now()));
                if matches!(self.online_play.sprint, Sprint::Finished { .. }) {
                    self.online_play.sprint = Sprint::None;
                }
            }
            NetEvent::Aborted => {
                self.online_play.note("The race was cancelled");
                if self.online_play.holds_race() || self.online_play.sprint == Sprint::Running {
                    self.online_play.sprint = Sprint::None;
                    self.online_back_to_roam();
                }
            }
            NetEvent::Notice(t) | NetEvent::Closed(t) => self.online_play.note(t),
        }
    }

    /// The host's Online sprint entry: the Quick Race sprint list, to pick from.
    pub(crate) fn online_pick_open(&mut self) {
        let now = self.now();
        match self.quick_track_select(screens::QrMode::Sprint, now) {
            Some(qr) => {
                self.online_play.picking = true;
                self.quick.tracks = Some(qr.clone());
                self.mode = Mode::Menu(Menu::QuickRace(qr));
            }
            None => self.online_play.note("No sprint tracks"),
        }
    }

    /// The host chose the track now in Quick Race's Sprint record.
    pub(crate) fn online_pick_done(&mut self) {
        self.online_play.picking = false;
        let track = self.settings.qr[ob_menus::frontend::quick_race::race_type(screens::QrMode::Sprint)].track;
        if let Some(n) = self.online_play.net.as_ref() {
            n.pick_sprint(u32::from(track));
        }
        self.online_play.note("Sprint picked: loading for everybody");
        let _ = self.back_to_city();
    }

    /// Loads the picked sprint alone (no rivals, no traffic) and says so; the race is then held for the go time.
    fn online_begin_sprint(&mut self, sprint: u32) {
        if self.online_play.sprint != Sprint::None {
            return;
        }
        let mode = screens::QrMode::Sprint;
        let ty = ob_menus::frontend::quick_race::race_type(mode);
        let car = self.sim.drive.as_ref().map(|d| d.car.car_type.name.clone()).or_else(|| self.quick.car.clone());
        let Some(car) = car else {
            self.online_play.note("Start free roam first: no car to race");
            return;
        };
        if self.game_data.career.tracks.get(&(sprint as u16)).is_none() {
            self.online_play.note("This game does not have the picked sprint");
            return;
        }
        self.online_play.back_to = self.here();
        self.online_play.saved_qr = Some(self.settings.qr[ty]);
        {
            let r = &mut self.settings.qr[ty];
            r.track = sprint as u16;
            r.opponents = 0;
            r.traffic = 0;
        }
        let event = self.quick_event(mode);
        self.quick.car = Some(car);
        self.drop_drive();
        if let Err(e) = self.start_race(event, true, false) {
            log::error!("online sprint: {e:#}");
            self.online_play.note("The sprint could not be loaded");
            self.online_end_sprint();
            let _ = self.explore(self.online_play.back_to);
            return;
        }
        let lead = match &self.mode {
            Mode::Race(r) if r.timing.origin < 0.0 => -r.timing.origin,
            _ => crate::sim::race::COUNTDOWN,
        };
        self.online_play.sprint = Sprint::Ready { lead };
        if let Some(n) = self.online_play.net.as_mut() {
            n.bump_epoch();
            n.race_ready();
        }
    }

    fn online_end_sprint(&mut self) {
        if let Some(r) = self.online_play.saved_qr.take() {
            self.settings.qr[ob_menus::frontend::quick_race::race_type(screens::QrMode::Sprint)] = r;
        }
    }

    fn online_back_to_roam(&mut self) {
        self.online_end_sprint();
        let at = self.online_play.back_to.take();
        if let Err(e) = self.explore(at) {
            log::error!("online: back to free roam: {e:#}");
        }
        if let Some(n) = self.online_play.net.as_mut() {
            n.bump_epoch();
        }
    }

    /// `finish_race`'s first step: an online sprint reports the player's time and returns to free roam (the post-race
    /// screens are the single-player game's). `Some` when it took the race over.
    pub(crate) fn online_race_finished(&mut self, time: f32) -> Option<crate::update::Flow> {
        if self.online_play.sprint != Sprint::Running {
            return None;
        }
        let time_ms = (time * 1000.0).round().max(0.0) as u32;
        if let Some(n) = self.online_play.net.as_ref() {
            n.finish(time_ms);
        }
        self.online_play.sprint = Sprint::Finished { time_ms };
        self.online_play.results = None;
        self.online_back_to_roam();
        Some(crate::update::Flow::Stop)
    }

    /// The status, notice, waiting text and results as HUD text (top left), only while online or with something to
    /// say. Placed by pixels like the name labels, so it holds at every size and aspect.
    pub(crate) fn online_hud(&self, size: (u32, u32), out: &mut Vec<Quad>) {
        let p = &self.online_play;
        if size.0 == 0 || size.1 == 0 || !matches!(self.mode, Mode::Explore | Mode::Race(_)) {
            return;
        }
        let Some(font) = self.game_data.assets.fonts.values().find(|f| f.name.contains("tt21i")) else { return };
        let mut lines: Vec<(String, [f32; 4])> = Vec::new();
        const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
        const LIME: [f32; 4] = [0.75, 0.95, 0.3, 0.95];
        if let Some(n) = p.net.as_ref() {
            lines.push((n.status_text(), WHITE));
        }
        if let Some((t, at)) = &p.notice
            && at.elapsed() < NOTICE_SHOWN
        {
            lines.push((t.clone(), LIME));
        }
        match p.sprint {
            Sprint::Ready { .. } => lines.push(("Sprint loaded: waiting for the other players".into(), LIME)),
            Sprint::Armed { go_at_us, .. } => {
                let left = go_at_us.saturating_sub(p.net.as_ref().map_or(0, Net::server_time_us)) as f32 / 1.0e6;
                lines.push((format!("Race starts in {left:.0} s"), LIME));
            }
            Sprint::Finished { time_ms } => {
                lines.push((format!("Your time {} - waiting for the others", fmt_time(time_ms)), LIME));
            }
            _ => {}
        }
        if let Some((res, at)) = &p.results
            && at.elapsed() < RESULTS_SHOWN
        {
            lines.push(("Race results".into(), LIME));
            for r in res {
                let t = match (r.status, r.time_ms) {
                    (FinishStatus::Finished, Some(ms)) => fmt_time(ms),
                    (FinishStatus::TimedOut, _) => "did not finish".to_string(),
                    _ => "left".to_string(),
                };
                lines.push((format!("{}. {}  {}", r.place, r.name, t), WHITE));
            }
        }
        if lines.is_empty() {
            return;
        }
        let frame = UiFrame::new(size);
        let unit = frame.scale.1;
        let step = 15.0 * unit;
        for (i, (text, color)) in lines.iter().enumerate() {
            let px = Vec2::new(14.0 * frame.scale.0, 14.0 * unit + step * i as f32);
            let place = crate::online_presence::label_place(&frame, px);
            let at = frame.from_pixels(px, place);
            let first = out.len();
            text_quads(&self.game_data.assets, font, text, 0, Vec2::splat(0.45), at, *color, 0.0, out);
            for q in &mut out[first..] {
                q.place = place;
            }
        }
    }
}

/// A race time as m:ss.cc.
pub(crate) fn fmt_time(ms: u32) -> String {
    format!("{}:{:02}.{:02}", ms / 60_000, ms / 1000 % 60, ms / 10 % 100)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_read_as_minutes_seconds_hundredths() {
        assert_eq!(fmt_time(62_340), "1:02.34");
        assert_eq!(fmt_time(999), "0:00.99");
    }

    #[test]
    fn without_a_net_nothing_happens() {
        let p = OnlinePlay::default();
        assert!(p.net.is_none() && !p.holds_race() && p.sprint == Sprint::None);
    }
}
