//! Online play in the game (experimental): the connection's tick, the status text, and the race the host picks.
//!
//! Everything here returns at once while `Game::online_play.net` is `None` (the default, and always with Online off).
//! The race flow: the host picks a mode (Sprint, Circuit, URL, Street X or Drag), a track and, for the lapped modes, the laps
//! (pause menu, "Online Race", through the Quick Race screens) -> the server tells everybody to load it -> each game
//! starts that race alone on the track, on its own grid slot (no rivals, no traffic: the other players are
//! render-only ghosts, never in the simulation) and says it is ready -> the server names the go time -> the race is
//! held until its start scene and countdown, which take `lead` seconds, end at that moment -> the race is driven
//! as any race (laps counted by the game's own lap code) while a live order of the racers, worked out from the poses
//! the others send, is shown -> each game reports its own finish time and goes back to free roam, where the results
//! list appears once the server has everybody's time (or the time-outs); the results are the final order.

use ob_online::net::{LocalCar, Net, NetEvent, OnlineConfig, PoseSeen, ResultLine};
use ob_net_proto::{RaceMode, RaceSetup, RaceValue, Scoring, race_options};
use ob_server::{TrackRules, TrackTable};
use crate::*;
use ob_world::progress::Progress;
use ob_net_proto::{Activity, FinishStatus};
use ob_render::render::display::Place;
use std::collections::BTreeMap;
use std::time::{Duration, Instant};

/// How far past its go time (server microseconds) a held race is released by the wall clock when ticks lag.
const STALL_US: u64 = 50_000;
/// How long the results list stays on screen.
const RESULTS_SHOWN: Duration = Duration::from_secs(30);
/// How long a notice stays.
const NOTICE_SHOWN: Duration = Duration::from_secs(6);

/// Where this game is in the room's sprint.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Stage {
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
    /// The race ended without a finish for this player (a blown or totaled car, or a forced false start) and the
    /// room was told; waiting for the results.
    DidNotFinish,
}

/// What a player in the room is doing (`Game::online_doing`). Only free roam and its pause can be loaded into the
/// room's race; every other activity is busy, and a busy player sits the race out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Doing {
    /// Driving free roam.
    FreeRoam,
    /// Free roam's own pause, its World Map or its statistics: free roam is held under it.
    Paused,
    /// In the room's own race.
    OnlineRace,
    /// A race of its own (a career event, a challenge), its pause, results and reward.
    CareerRace,
    /// A shop, the garage or a car lot, and their screens.
    Shop,
    /// A scene: a shop's drive-in, a story scene, a movie, a magazine shoot.
    Scene,
    /// Any other screen (a dialog, a message, the front end).
    Menus,
}

impl Doing {
    /// Busy: a load of the room's race is not answered. The room's own race is not busy (a second load is ignored by
    /// the race itself).
    pub fn busy(self) -> bool {
        !matches!(self, Doing::FreeRoam | Doing::Paused | Doing::OnlineRace)
    }

    /// The words for a note: "you are {words}".
    pub fn words(self) -> &'static str {
        match self {
            Doing::FreeRoam => "in free roam",
            Doing::Paused => "paused",
            Doing::OnlineRace => "in the online race",
            Doing::CareerRace => "in a career race",
            Doing::Shop => "in a shop",
            Doing::Scene => "in a scene",
            Doing::Menus => "in the menus",
        }
    }

    /// What the room is told (#767): the room's own race is `Racing`, the rest one for one.
    pub fn activity(self) -> Activity {
        match self {
            Doing::FreeRoam => Activity::FreeRoam,
            Doing::Paused => Activity::Paused,
            Doing::OnlineRace => Activity::Racing,
            Doing::CareerRace => Activity::CareerRace,
            Doing::Shop => Activity::Shop,
            Doing::Scene => Activity::Scene,
            Doing::Menus => Activity::Menus,
        }
    }

    /// What a player of the room is doing, from the activity it told (the words of a note about it).
    pub fn of_activity(a: Activity) -> Doing {
        match a {
            Activity::FreeRoam => Doing::FreeRoam,
            Activity::Paused => Doing::Paused,
            Activity::Racing => Doing::OnlineRace,
            Activity::CareerRace => Doing::CareerRace,
            Activity::Shop => Doing::Shop,
            Activity::Scene => Doing::Scene,
            Activity::Menus => Doing::Menus,
        }
    }
}

/// The online part of the game (a field of [`Game`]).
#[derive(Default)]
pub struct OnlinePlay {
    /// The first-use privacy notice was confirmed in this run (the profile's mark is on disk, #746; with no profile
    /// loaded this is all there is).
    pub notice_seen: bool,
    pub net: Option<Net>,
    pub stage: Stage,
    /// The host is choosing a race through the Quick Race screens.
    pub picking: bool,
    pub results: Option<(Vec<ResultLine>, Instant)>,
    /// The go time of the race being run (server microseconds).
    pub go_at_us: Option<u64>,
    notice: Option<(String, Instant)>,
    /// What the status line said last and since when: it leaves the screen once it has been read ([`NOTICE_SHOWN`]).
    pub(crate) status_seen: Option<(String, Instant)>,
    /// This free roam was in a server's shared world and the server was lost: the HUD says that the player drives
    /// offline until free roam is left.
    pub offline: bool,
    /// The record Quick Race keeps for the picked mode (its race type), put back after the online race.
    saved_qr: Option<(usize, ob_menus::frontend::quick_race::QrRecord)>,
    /// The race being run: its setup and the racers' ids in the server's order (a racer's index is its grid slot).
    pub setup: Option<RaceSetup>,
    /// The last race's setup (kept after it ends, for the harness's report).
    pub last_setup: Option<RaceSetup>,
    racers: Vec<u32>,
    /// The other racers' runs on the track (worked out here from their poses) and the live order.
    pub order: RaceOrder,
    /// Where free roam was when the sprint began.
    pub(crate) back_to: Option<(Vec3, f32)>,
    /// The last car index told to the room.
    car: Option<u16>,
    /// The drift score this game reported at its finish (score races only), for the HUD's line.
    pub reported_score: Option<u32>,
    /// The race time this game reported at its finish (ms), kept for the harness's report: the results may arrive in
    /// the frame after the report (the last finisher's, over a fast link), before a tick shows `Stage::Finished`.
    pub reported_time_ms: Option<u32>,
    /// The player is in the lobby (#751): the room's race may also be loaded from the lobby's screens in the front end
    /// (`Game::online_lobby_screen`), not only from free roam. Set by `Game::online_lobby_enter` (the Game Room calls
    /// it when it opens, #749), cleared by `online_lobby_exit` and when the session ends. Off by default.
    pub lobby: bool,
    /// The race being run was loaded from the lobby's screens: it ends back in the lobby (`online_after_race`), and it
    /// shows the Waiting panel while held.
    pub from_lobby: bool,
    /// The player left the held race before its go time was known: the room is told when it comes (#751).
    pub left_unsaid: bool,
    /// The lobby's Start countdown as this game runs it (#751): released on a simulation tick.
    pub lobby_countdown: Option<crate::online_lobby::LobbyCountdown>,
    /// What the player chose for online play, when Online is on (the launcher's Online page sets it; `None`, the
    /// default, with Online off: the LAN tab is the original's and nothing opens). A session starts only when the
    /// player acts: the launcher's Play with a room chosen, or Host Game / Join Game in the LAN tab.
    pub settings: Option<ob_net::session::Settings>,
    /// The one session this game holds ([`crate::online_session`]).
    pub(crate) hold: Option<crate::online_session::SessionHold>,
    /// When the session file was last refreshed.
    pub(crate) last_beat: Option<Instant>,
    /// What the race on screen means for this player's career (#787): set when the room says it is a career event
    /// of the host's, `None` for every other race. Shown on the loading line.
    pub career_line: Option<career::online::CareerLine>,
    /// The race on screen counts for this player's career (#788): the event's hash and the room's setup, kept from the
    /// room's word until its results apply it (`Game::online_career_apply`). `None` for a plain race.
    pub career_pick: Option<(u32, RaceSetup)>,
    /// What the last counted race did to the career, for the results' HUD lines.
    pub career_note: Option<String>,
    /// A counted win with save prompts on: the native post-race save point runs once the player is back in free roam.
    pub career_save_due: bool,
    /// The simulation tick the last counted result was applied on (`pacing.clocks.tick`).
    pub career_applied_at: Option<u64>,
    /// The host left during the race on screen and the room was carried on (#790): what this game knows of it. Cleared
    /// by the next race's load.
    pub takeover: Option<Takeover>,
    /// Tests: room events handed in on a given simulation tick, as if the connection had brought them then.
    #[cfg(feature = "test-hooks")]
    pub test_events: Vec<(u64, NetEvent)>,
    /// Tests without a connection: this game's player id in the room.
    #[cfg(feature = "test-hooks")]
    pub test_me: Option<u32>,
    /// The other players that sat the last picked race out, as the note says them (#767).
    sat_out: Vec<String>,
    /// The same players as the results screen lists them (#752's Event Results after a lobby race).
    pub(crate) sat_out_lines: Vec<crate::menus::lobby_results::SatOutLine>,
    /// The LAN lobby's search running (#747): one lobby query on a thread of its own, its games or why it failed.
    /// The Servers screen's Refresh running (#766): one question per listed server, answers still to come.
    /// The Server Lobby screen's connection (#773), while the screen is up.
    pub hub: Option<crate::menus::server_lobby::HubSession>,
    /// The players the Server Lobby's Invite asked for (number, name): invited once the lobby it makes is open (#774).
    pub(crate) pending_invite: Vec<(u32, String)>,
    /// The friend whose lobby Join friend is joining (name), for the words of a failure (#774).
    pub(crate) friend: Option<String>,
    /// The mode and rows of the last lobby this run made or joined from the Server Lobby (what Quick match goes by, #776).
    pub quick_last: Option<(ob_menus::frontend::screens::LobbyMode, ob_menus::frontend::screens::qr_options::LobbyRows)>,
    /// The words Quick match shows on the status dialog of the game it starts.
    pub(crate) quick_note: Option<String>,
    pub servers_refresh: Option<crate::menus::servers::RefreshRun>,
    /// The LAN lobby's search running (#747): one lobby query on a thread of its own, its games or why it failed.
    pub lan_search: Option<std::sync::mpsc::Receiver<Result<Vec<ob_net::discovery::FoundGame>, String>>>,
    /// The lobby server's games being looked up for the LAN lobby's list (#764); `None` without a lobby server and
    /// once the list is in.
    pub browse: Option<ob_online::internet::Browse>,
    /// What the last network search and the last server look-up gave, as list rows (kept apart so each can come first).
    pub(crate) lan_rows: Vec<ob_menus::frontend::screens::LobbyRow>,
    pub(crate) server_rows: Vec<ob_menus::frontend::screens::LobbyRow>,
    /// Why the lobby server's games are not in the list (shown over it).
    pub server_failed: Option<String>,
    /// The lobby game Create Game set up, waiting for the hosted room to name this game the host (#747).
    pub(crate) lobby_setup: Option<ob_net_proto::LobbySetup>,
    /// The Game Room the car select was opened from (#749): the select's pick or Back returns to it.
    pub(crate) room_car: Option<Box<screens::GameRoom>>,
    /// A fixed room and the player it is shown to, for a Game Room drawn with no session (the shots).
    pub room_shot: Option<(ob_net_proto::RoomState, u32)>,
    /// The join code a shot's room shows (#764).
    pub room_shot_code: Option<String>,
    /// Create Game's screens are up (#748): the name, the options' own rows, the lobby to return to.
    pub create: Option<crate::menus::lan_create::CreateGame>,
    /// The Game Room's chat box and what goes with it (#757).
    pub chat: crate::menus::room_chat::GameChat,
    /// The host took this player out of the room (#750): the room says so over the lobby when the session is gone.
    pub kicked: bool,
    /// A visit to a server's shared world (#771), from its entry until the player leaves or the server is lost.
    pub world: Option<crate::online_world::WorldVisit>,
    /// Player challenges (#779).
    pub challenges: crate::online_challenge::Challenges,
    /// The Report question that is up (#761): sent only when its own dialog is answered Report.
    pub report_ask: Option<crate::online_report::ReportAsk>,
    /// A shot draws Report as a server that takes reports would (no session).
    pub report_shot: bool,
}

/// What a game knows of a takeover of its room after the host left (#790): only a taken-over race whose results this game
/// can tell came from the room, not from a room of its own, counts for the career.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Takeover {
    /// The host's server said it was stopping: it is the host that left, not this game's own link.
    pub(crate) goodbye: bool,
    /// The takeover is done; this game hosts the room now.
    pub(crate) hosting: bool,
    /// The takeover is done and another player of the room is in it with this game (a game that joined the successor
    /// has it: the successor's server is the room).
    pub others_back: bool,
    /// The player that was the host.
    pub(crate) host: Option<u32>,
    /// When the takeover was done.
    pub(crate) carried_on: Option<Instant>,
}

impl Takeover {
    /// This game may have lost the room rather than the room its host: the host only went quiet, and this game, the
    /// successor, hosts a room nobody else came back to (a player only slow to answer splits the room so, see
    /// docs/playing/online.md, "When the host leaves"). The others' race went on at the old host.
    pub(crate) fn alone(&self) -> bool {
        !self.goodbye && !self.others_back
    }

    /// Whether `player`, not in the carried-on room (yet), may still come back to it: anybody while the takeover runs,
    /// then everybody but the old host for as long as another game's own takeover may take.
    pub fn may_return(&self, player: u32) -> bool {
        self.carried_on.is_none_or(|t| self.host != Some(player) && t.elapsed() < ob_server::failover::DEADLINE)
    }

    /// A takeover done `ago` whose old host was `host` (`None`: still running).
    #[cfg(feature = "test-hooks")]
    pub fn for_test(host: u32, ago: Option<Duration>) -> Self {
        Self { host: Some(host), carried_on: ago.map(|a| Instant::now() - a), ..Self::default() }
    }
}

impl OnlinePlay {
    /// The notice now on screen, if any.
    pub fn notice_text(&self) -> Option<String> {
        self.notice.as_ref().map(|(t, _)| t.clone())
    }

    /// Whether the status line is up: while it is not a working link, and for a moment after each change.
    fn status_up(&self, n: &Net) -> bool {
        n.status_lasts() || self.status_seen.as_ref().is_none_or(|(k, at)| at.elapsed() < NOTICE_SHOWN || *k != n.status_key())
    }

    pub(crate) fn note(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now()));
    }

    /// A note for a shot (#775): stamped an hour ahead, so a slow render does not outlast its six seconds.
    #[cfg(feature = "dev-harness")]
    pub fn note_for_shot(&mut self, text: impl Into<String>) {
        self.notice = Some((text.into(), Instant::now() + Duration::from_secs(3600)));
    }

    /// The notice on screen now (its text), if any.
    pub fn notice(&self) -> Option<&str> {
        self.notice.as_ref().filter(|n| n.1.elapsed() < NOTICE_SHOWN).map(|n| n.0.as_str())
    }

    /// The racers' ids of the race being run, in the server's order (a racer's index is its grid slot).
    pub(crate) fn racers(&self) -> &[u32] {
        &self.racers
    }

    /// The race is held on its grid until the go time is near.
    pub fn holds_race(&self) -> bool {
        matches!(self.stage, Stage::Ready { .. } | Stage::Armed { .. })
    }
}

impl Game {
    /// Online play from the environment (the launcher's Online page sets it): connects, or hosts and connects. A
    /// failure is a notice on screen; the game plays on, offline. Does nothing unless asked.
    pub fn online_net_start(&mut self) {
        self.online_play.settings = ob_net::session::Settings::from_vars(|k| std::env::var(k).ok());
        match OnlineConfig::from_env() {
            None => {}
            Some(Ok(cfg)) => {
                let entry = match std::env::var(ob_net::session::env::ENTRY).as_deref() {
                    Ok("launcher") => ob_net::session::Entry::Launcher,
                    _ => ob_net::session::Entry::Game,
                };
                if let Err(e) = self.online_session_begin(entry, cfg) {
                    log::error!("{e}");
                    self.online_play.note(e.to_string());
                }
            }
            Some(Err(e)) => {
                log::error!("{e}");
                ob_online::net::write_start_failure(ob_online::net::connection_file_from_env().as_deref(), false, &e);
                self.online_play.note(e);
            }
        }
    }

    pub fn online_net_begin(&mut self, cfg: OnlineConfig) {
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

    /// Puts a started connection in: its players' cars and events are the game's from the next tick on.
    pub fn online_net_take(&mut self, net: Net, rx: std::sync::mpsc::Receiver<ob_presence::Feed>) {
        self.online.attach(rx);
        self.online_play.car = None;
        self.online_play.net = Some(net);
    }

    /// Leaves the room, if there is one: the others' cars go at once, the goodbye (a host's handover first) is said on a
    /// thread of its own.
    pub fn online_net_leave(&mut self) {
        let Some(net) = self.online_play.net.take() else { return };
        self.online.detach();
        self.lan_room_chat_reset();
        self.online_play.results = None;
        self.online_play.picking = false;
        self.online_play.lobby = false;
        self.online_play.from_lobby = false;
        self.online_play.left_unsaid = false;
        self.online_play.lobby_countdown = None;
        // A LAN lobby left this way gives its claim back too (online_session.rs).
        self.online_play.hold = None;
        self.online_play.last_beat = None;
        let left = std::thread::Builder::new().name("ob-leave".into()).spawn(move || net.close());
        if let Err(e) = left {
            log::warn!("online: the room was left without a goodbye: {e}");
        }
    }

    pub fn local_car_index(&self) -> Option<u16> {
        let name = self.sim.drive.as_ref().map(|d| d.car.car_type.name.clone()).or_else(|| self.quick.car.clone())?;
        self.game_data.car_types.iter().position(|t| t.name == name).map(|i| i as u16)
    }

    /// How the local player's tuned car looks, for the room (#791): the car the game builds and draws for it
    /// (`player_car`, the one `drive_in` loads), as numbers of the game's tables. None without a car.
    pub fn local_look(&self, idx: Option<u16>) -> Option<ob_net_proto::CarLook> {
        let car = idx?;
        let (name, installed, perf) = self.player_car();
        // The car in the drive is the one the room was told; while another is being loaded there is no look to give.
        if self.game_data.car_types.get(usize::from(car))?.name != name {
            return None;
        }
        let perf = self.with_uniques(&perf);
        Some(ob_online::look::encode(car, &installed, &perf))
    }

    /// The local car for the pose, with the world it is in.
    fn local_car(&self) -> Option<LocalCar> {
        let d = self.sim.drive.as_ref()?;
        let s = &d.state;
        // The same activity the room is told (#767); the receivers do not blend across a change.
        let activity = self.online_activity();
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
        #[cfg(feature = "test-hooks")]
        self.online_test_events();
        self.online_career_save_point();
        if self.online_play.offline && (self.online_play.net.is_some() || matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main)))) {
            self.online_play.offline = false;
        }
        if self.online_play.net.is_none() {
            return;
        }
        self.online_session_beat();
        let car = self.local_car();
        let idx = self.local_car_index();
        let doing = self.online_activity();
        // The tuned car's look (#791), looked at a few times a second and only when the server takes it.
        let look_due = self.online_play.net.as_mut().is_some_and(|net| net.look_check_due());
        let look = if look_due { self.local_look(idx) } else { None };
        let events = {
            let net = self.online_play.net.as_mut().expect("checked");
            net.set_activity(doing);
            if let Some(i) = idx.filter(|i| Some(*i) != self.online_play.car) {
                net.set_car(i);
                self.online_play.car = Some(i);
            }
            if let Some(look) = look {
                net.set_look(look);
            }
            let events = net.poll();
            net.tick(car.as_ref());
            let key = net.status_key();
            if self.online_play.status_seen.as_ref().is_none_or(|(k, _)| *k != key) {
                self.online_play.status_seen = Some((key, Instant::now()));
            }
            events
        };
        // The go time near: the held race starts. Stepped before this tick's events, so the tick a go time arrives
        // in is not counted as held (the wait starts at that tick's end).
        if let Stage::Armed { go_at_us, lead, arm_us, held_s } = self.online_play.stage {
            let now = self.online_tick_time_us();
            // The simulation's ticks are the clock: a drawn frame holds 0, 1 or more of them, and the clock read per
            // tick would put the release on a different tick at each frame rate. The wall clock only steps in when
            // the ticks have fallen behind it (a stall), so the race is never held past its go time.
            let need_s = (go_at_us as f64 - f64::from(lead) * 1.0e6 - arm_us as f64) / 1.0e6;
            let held_s = held_s + f64::from(self.pacing.clocks.dt);
            let behind = now + (lead * 1.0e6) as u64 >= go_at_us + STALL_US;
            if held_s >= need_s || behind {
                self.online_play.stage = Stage::Running;
            } else {
                self.online_play.stage = Stage::Armed { go_at_us, lead, arm_us, held_s };
            }
        }
        for e in events {
            self.online_event(e);
        }
        // A new host's room: somebody else came back to it (#790).
        if let Some(t) = self.online_play.takeover.as_mut()
            && t.hosting
            && !t.others_back
            && self.online_play.net.as_ref().is_some_and(|n| n.player_count() >= 2)
        {
            t.others_back = true;
        }
        self.lan_room_chat_take();
        self.online_challenge_tick();
        // Create Game's lobby game goes to the room once the room names this game the host (#747).
        if let Some(setup) = self.online_play.lobby_setup.clone()
            && self.online_play.net.as_ref().is_some_and(|n| n.stage_lobby(setup))
        {
            self.online_play.lobby_setup = None;
        }
        self.online_lobby_tick();
        self.online_traffic_tick();
        self.online_lobby_load_timeout_tick();
        if self.online_play.setup.is_some() {
            self.online_order_tick();
        }
        // Left the race some other way (Quit from its pause): the room's race goes on without this player.
        if self.online_left_race() {
            self.online_race_left();
        }
    }

    /// The race is still held or running but the player is not in it any more: free roam, or a front-end screen with
    /// no world loaded and no race paused under it (a Quit to Main Menu from the race's pause, #751; before it only
    /// the first was seen, so a quit to the front end left the stage running and the room was never told). A race's
    /// own pause, its photo mode and its menus keep the race (`sim.paused_race`) or the drive.
    pub fn online_left_race(&self) -> bool {
        if !matches!(self.online_play.stage, Stage::Ready { .. } | Stage::Armed { .. } | Stage::Running) {
            return false;
        }
        match &self.mode {
            Mode::Race(_) => false,
            Mode::Menu(_) => self.sim.drive.is_none() && self.sim.paused_race.is_none(),
            _ => true,
        }
    }

    /// The player left the room's race: the room is told it did not finish (at once once the go time is known; the
    /// server takes the report from its countdown on, so a leave while loading is said when the go time comes), and the
    /// race is over for this game. The player stays where it went.
    fn online_race_left(&mut self) {
        let told = matches!(self.online_play.stage, Stage::Armed { .. } | Stage::Running);
        if let Some(n) = self.online_play.net.as_ref()
            && told
        {
            n.did_not_finish();
        }
        self.online_play.left_unsaid = !told;
        self.online_play.stage = Stage::None;
        self.online_play.from_lobby = false;
        self.online_end_race();
    }

    /// The room is gone (the connection ended, nobody carried it on): a race from free roam that this game still holds or
    /// runs is over and the player is back in free roam where the race was picked, as after a cancelled race; one the
    /// player already finished or dropped out of waits for no results any more. Nothing is applied (#790). A lobby race
    /// keeps what the lobby does.
    fn online_race_gone(&mut self) {
        self.online_play.takeover = None;
        if self.online_play.from_lobby {
            return;
        }
        match self.online_play.stage {
            Stage::Ready { .. } | Stage::Armed { .. } | Stage::Running => {
                self.online_play.stage = Stage::None;
                self.online_after_race();
            }
            Stage::Finished { .. } | Stage::DidNotFinish => self.online_play.stage = Stage::None,
            Stage::None => {}
        }
    }

    /// The server's clock at the end of the tick being run: the clock when its frame was measured, less the real
    /// time the tick clock has not given the world yet. A drawn frame runs its ticks one after another (after a
    /// slow frame, or in the harness's long spans, many), so each stands for a moment before the frame began, and
    /// reading "now" inside it would also count the time the ticks before took to run; counting the hold from
    /// either would start the race early.
    pub fn online_tick_time_us(&self) -> u64 {
        let now = self.online_play.net.as_ref().map_or(0, Net::server_time_us);
        let since_frame_us = u64::try_from(self.pacing.frame_began.elapsed().as_micros()).unwrap_or(u64::MAX);
        let behind_us = self.pacing.cadence.acc.max(0) as u64 * 1_000_000 / ob_core::frame_clock::UNITS as u64;
        now.saturating_sub(since_frame_us).saturating_sub(behind_us)
    }

    /// What this game's own copy of the game data says about each race track, for the server it hosts: the route
    /// length (the shortest believable time) and whether the track runs both ways.
    pub fn online_track_table(&self) -> TrackTable {
        TrackTable(
            self.game_data
                .career
                .tracks
                .values()
                .map(|t| {
                    let modes = TrackRules::modes_of(t.hidden, |rt| t.runs_race_type(rt));
                    (u32::from(t.number), TrackRules { length_m: t.length, reversible: t.reversible, modes })
                })
                .collect(),
        )
    }

    /// Whether this game is in free roam (or its own pause / map / statistics over it) and so can be loaded into an
    /// online race. A career or Quick Race, a shop and its scenes, the garage, a dialog, a movie, a message and
    /// every other screen are busy: loading would throw that away (`online_doing`).
    pub fn online_free_roam(&self) -> bool {
        // The lobby's screens in the front end, no world loaded: the load is Quick Race's own from its car select.
        if self.online_lobby_screen() {
            return true;
        }
        // Already in the room's race: `online_begin_race` ignores a second load itself.
        !self.online_doing().busy()
    }

    /// What the room is told this player is doing (#767): `online_doing`'s activity, except that the lobby's screens
    /// count as free roam (`online_lobby_screen`), so the server loads a ready player there as the game's own check
    /// does. Inside protocol 4: no new activity.
    pub fn online_activity(&self) -> Activity {
        let doing = self.online_doing();
        if doing.busy() && self.online_free_roam() { Activity::FreeRoam } else { doing.activity() }
    }

    /// What this player is doing, as the room's busy rule and the notes name it. Reads the mode and the screen only:
    /// nothing of the simulation is changed or read for it beyond what is shown.
    pub fn online_doing(&self) -> Doing {
        if self.online_play.stage != Stage::None {
            return Doing::OnlineRace;
        }
        match &self.mode {
            Mode::Explore if self.sim.scene.is_some() || self.scenes.audio_tail.is_some() => Doing::Scene,
            Mode::Explore => Doing::FreeRoam,
            Mode::Race(_) => Doing::CareerRace,
            Mode::Menu(m) => match m {
                Menu::Icons(_, MenuKind::ExplorePause | MenuKind::PauseOptions(false))
                | Menu::InGameMap(_)
                | Menu::Status(_) => Doing::Paused,
                // The challenge popup (#779) holds free roam (or its pause) under it, as the pause does; so the
                // server can load an accepted challenge.
                Menu::PlayerChallenge(..) => Doing::Paused,
                Menu::Icons(_, MenuKind::ChallengePlayers | MenuKind::ReportPlayers) => Doing::Paused,
                // Event Results after the room's own race (#752): still the room's race until Continue.
                Menu::LobbyResults(_) => Doing::OnlineRace,
                _ if self.sim.scene.is_some() => Doing::Scene,
                Menu::Movie(_) | Menu::Cover(_) | Menu::Showcase(_) => Doing::Scene,
                // A race's pause, its results, the reward and the statistics after it: the race is not over for the
                // player until the post-race menu is left.
                Menu::Icons(_, MenuKind::RacePause | MenuKind::PostRace | MenuKind::PauseOptions(true))
                | Menu::Results(..)
                | Menu::Reward(_)
                | Menu::Stats(_) => Doing::CareerRace,
                _ if self.sim.paused_race.is_some() => Doing::CareerRace,
                // The garage, the car lots, the shops and their screens.
                Menu::Icons(
                    _,
                    MenuKind::Crib
                    | MenuKind::Graphics
                    | MenuKind::VinylLayer
                    | MenuKind::RimBrand
                    | MenuKind::PerfCategory
                    | MenuKind::PerfPackage
                    | MenuKind::Dyno
                    | MenuKind::Tuning
                    | MenuKind::TuneMode
                    | MenuKind::CustomizeCategory,
                )
                | Menu::CarLot(_)
                | Menu::LotDeal(_)
                | Menu::Parts(_)
                | Menu::Paint(_)
                | Menu::ChooseHud(_)
                | Menu::DynoChart(_)
                | Menu::TuneGraph(_)
                | Menu::DynoResults(_)
                | Menu::TuneSliders(_)
                | Menu::BrandSelect(..) => Doing::Shop,
                _ => Doing::Menus,
            },
        }
    }

    pub fn online_event(&mut self, e: NetEvent) {
        match e {
            // A player busy in a career race, a shop, the garage or a scene is never pulled in: the game does not
            // answer the load, the server counts it out after the load time-out as any non-loader, and the results
            // list shows who sat out. Back in free roam the player joins the next race.
            NetEvent::Load { .. } if !self.online_free_roam() => {
                self.online_play.sat_out.clear();
                self.online_play.sat_out_lines.clear();
                let doing = self.online_doing().words();
                self.online_play.note(format!("A race was picked: you are {doing}, so you sit this one out"));
            }
            // The server left this player out (it had it as busy): nothing to load.
            NetEvent::Load { ref racers, .. }
                if self.online_play.net.as_ref().and_then(|n| n.me).is_some_and(|me| !racers.contains(&me)) =>
            {
                self.online_play.sat_out.clear();
                self.online_play.sat_out_lines.clear();
            }
            NetEvent::Load { setup, racers } if qr_mode(setup.mode).is_some() => {
                self.online_play.sat_out.clear();
                self.online_play.sat_out_lines.clear();
                self.online_begin_race(setup, racers);
            }
            // The race just loaded is a career event of the host's (#787): this game works out for itself what it is in
            // its own save. A game that did not load the race (busy, left out) has no setup and says nothing.
            NetEvent::CareerEvent { event } => {
                if let Some(setup) = self.online_play.setup {
                    self.online_play.career_line = self.online_career_line(event, setup);
                    self.online_play.career_pick =
                        (self.online_play.career_line == Some(career::online::CareerLine::Counts)).then_some((event, setup));
                }
            }
            // Another player sits the picked race out (#767): "Mia is in a career race", every busy player of the
            // pick in one note.
            NetEvent::SatOut { name, car, activity } => {
                self.online_play.sat_out_lines.push(crate::menus::lobby_results::SatOutLine { name: name.clone(), car, activity });
                let words = Doing::of_activity(activity).words();
                self.online_play.sat_out.push(format!("{name} is {words}"));
                let text = self.online_play.sat_out.join(", ");
                self.online_play.note(text);
            }
            // Another mode comes with its own slice: this game does not answer the load, so the server counts it out
            // of that race.
            NetEvent::Load { .. } => self.online_play.note("This game cannot race that mode online yet"),
            NetEvent::Go { .. } if std::mem::take(&mut self.online_play.left_unsaid) => {
                if let Some(n) = self.online_play.net.as_ref() {
                    n.did_not_finish();
                }
            }
            NetEvent::Go { go_at_us } => {
                if let Stage::Ready { lead } = self.online_play.stage {
                    self.online_play.go_at_us = Some(go_at_us);
                    let arm_us = self.online_tick_time_us();
                    self.online_play.stage = Stage::Armed { go_at_us, lead, arm_us, held_s: 0.0 };
                }
            }
            // A race the room started from the lobby ends on the original's Event Results (#752) instead of the HUD
            // list, with the players that sat it out; the player waited on the race for them
            // (`online_lobby_results`).
            NetEvent::Results { lines, .. } if self.online_lobby_waits_for_results() => {
                self.online_play.left_unsaid = false;
                self.infinity_results(&lines);
                self.online_lobby_results(lines);
            }
            NetEvent::Results { lines, .. } => {
                self.infinity_results(&lines);
                self.online_play.left_unsaid = false;
                // A race that counts for the career: its result goes through the career's own post-race path (#788).
                self.online_career_apply(&lines);
                self.online_play.results = Some((lines, Instant::now()));
                if matches!(self.online_play.stage, Stage::Finished { .. } | Stage::DidNotFinish) {
                    self.online_play.stage = Stage::None;
                    self.online_play.from_lobby = false;
                }
            }
            NetEvent::Aborted => {
                // No results: nothing is applied to the career (#788).
                self.online_play.career_pick = None;
                self.online_play.note("The race was cancelled");
                self.online_play.left_unsaid = false;
                // A lobby racer waiting on its race for the results goes back to the lobby too.
                if self.online_lobby_waits_for_results() {
                    self.online_play.stage = Stage::None;
                    self.online_play.from_lobby = false;
                    self.online_lobby_home();
                } else if self.online_play.holds_race() || self.online_play.stage == Stage::Running {
                    self.online_play.stage = Stage::None;
                    self.online_after_race();
                }
            }
            NetEvent::Notice(t) => self.online_play.note(t),
            // The host left and the room is carried on (#790): a race on screen goes on, and counts for the career as
            // before when its results come from the room (`Game::online_career_apply`).
            NetEvent::HostLeft { goodbye } => {
                if self.online_play.setup.is_some() || self.online_play.stage != Stage::None {
                    let host = self.online_play.net.as_ref().and_then(|n| n.room.as_ref()).map(|r| r.host);
                    self.online_play.takeover = Some(Takeover { goodbye, host, ..Takeover::default() });
                }
            }
            NetEvent::CarriedOn { hosting } => {
                if let Some(t) = self.online_play.takeover.as_mut() {
                    t.hosting = hosting;
                    t.carried_on = Some(Instant::now());
                    // At the successor's server the successor is there too; a new host waits for somebody to come back.
                    t.others_back = !hosting || self.online_play.net.as_ref().is_some_and(|n| n.player_count() >= 2);
                }
            }
            NetEvent::Challenge(ev) => self.online_challenge_event(ev),
            // The connection ended and nobody carries the room on (a takeover keeps the feed): the session is over,
            // the remote players' feed with it, so the player plays on offline (#786). The room's race is gone with it
            // and counts for nothing (#790): the player is back in free roam.
            // A lobby race (held, running or waiting for the results) ends at the LAN Lobby with a dialog (#754): the
            // original's "connection has been lost", as the loading or the race itself.
            NetEvent::Closed(_) if self.online_play.from_lobby => self.online_lobby_lost(),
            // The shared world (#771): a refused entry stops at its words, a lost server leaves the player offline.
            NetEvent::Closed(t) if self.online_play.world.is_some() => {
                self.online_world_closed(&t);
            }
            NetEvent::Closed(t) => {
                self.online_play.career_pick = None;
                self.online_play.note(t);
                self.online.detach();
                self.online_race_gone();
            }
            // Kicked by the host (#750): the session is over as for a closed connection, and the room says why.
            NetEvent::Kicked if self.online_play.world.is_some() => {
                self.online_world_closed(ob_online::net::KICKED_WORDS);
            }
            NetEvent::Kicked => {
                self.online_play.career_pick = None;
                self.online_play.kicked = true;
                self.online_play.note(ob_online::net::KICKED_WORDS);
                self.online.detach();
                self.online_race_gone();
            }
        }
    }

    /// The host's Online Race entry: the Quick Race mode strip, cut to the modes that race online; the track list, and
    /// the options (laps, direction) follow as in Quick Race.
    pub(crate) fn online_pick_open(&mut self) {
        self.online_play.picking = true;
        self.online_play.create = None;
        self.mode = self.icon_menu(MenuKind::QrMode);
    }

    /// The host's open career events the room can race (#787): the World Map's list of the host's stage, the open ones,
    /// the modes that race online, and only those whose track this game's room can run. Event indices, record order.
    pub fn online_career_list(&self) -> Vec<usize> {
        let Some(p) = self.profile.as_ref() else { return Vec::new() };
        let career = &self.game_data.career;
        let root = &self.game_data.root;
        let table = self.online_track_table();
        career
            .online_events(
                p,
                |e| career.tracks.get(&e.track).is_some_and(|t| career::route_path(root, t).exists()),
                |r| self.online_career_setup(r).is_some_and(|s| table.check(&s).is_ok()),
            )
            .iter()
            .map(|e| e.index)
            .collect()
    }

    /// The room's race setup for a career event's race: its mode, track, laps and (on a track that runs both ways) its
    /// direction. `None` where the room has no such mode.
    pub fn online_career_setup(&self, r: &career::online::OnlineRace) -> Option<RaceSetup> {
        use career::online::OnlineKind;
        let mode = match r.kind {
            OnlineKind::Sprint => RaceMode::Sprint,
            OnlineKind::Circuit => RaceMode::Circuit,
            OnlineKind::Url => RaceMode::Url,
            OnlineKind::StreetX => RaceMode::StreetX,
            OnlineKind::Drag => RaceMode::Drag,
            OnlineKind::Drift => RaceMode::Drift,
        };
        let reversible = self.game_data.career.tracks.get(&r.track).is_some_and(|t| t.reversible);
        Some(RaceSetup {
            mode,
            track: u32::from(r.track),
            laps: if mode.lapped() { r.laps.clamp(1, 10) } else { 1 },
            options: if r.reversed && reversible { race_options::REVERSE } else { 0 },
        })
    }

    /// The strip of the host's career events: each titled with its kind and track, with its mode's icon.
    pub fn online_career_menu(&self) -> Mode {
        let list = self.online_career_list();
        if list.is_empty() {
            return self.icon_menu(MenuKind::QrMode);
        }
        let career = &self.game_data.career;
        let mut names = Vec::new();
        let mut modes = Vec::new();
        for &i in &list {
            let e = &career.events[i];
            let r = career::online::OnlineRace::of_event(e).expect("listed events have a race");
            let (label, mode) = match r.kind {
                career::online::OnlineKind::Sprint => ("Sprint", screens::QrMode::Sprint),
                career::online::OnlineKind::Circuit => ("Circuit", screens::QrMode::Circuit),
                career::online::OnlineKind::Url => ("URL", screens::QrMode::Url),
                career::online::OnlineKind::StreetX => ("Street X", screens::QrMode::StreetX),
                career::online::OnlineKind::Drag => ("Drag", screens::QrMode::Drag),
                career::online::OnlineKind::Drift => ("Drift", screens::QrMode::Drift),
            };
            names.push(format!("{label}: {}", career.track_title(e.track)));
            modes.push(mode);
        }
        let (options, extra) = screens::online_career_menu(&names, &modes);
        let mut m = IconMenu::new(MenuKind::OnlineCareer.package(), None, options, self.now());
        m.extra = extra;
        Mode::Menu(Menu::Icons(m, MenuKind::OnlineCareer))
    }

    /// The host picked the nth career event of the list: the room loads its race and hears the event.
    pub(crate) fn online_pick_career(&mut self, i: usize) {
        self.online_play.picking = false;
        let event = self.online_career_list().get(i).copied().map(|e| &self.game_data.career.events[e]);
        let setup = event.and_then(|e| career::online::OnlineRace::of_event(e)).and_then(|r| self.online_career_setup(&r));
        let (Some(event), Some(setup)) = (event, setup) else {
            self.online_play.note("That event is not open any more");
            let _ = self.back_to_city();
            return;
        };
        let hash = event.unlock;
        if let Some(n) = self.online_play.net.as_ref() {
            n.pick_career_race(setup, hash);
        }
        self.online_play.note("Race picked: loading for everybody");
        let _ = self.back_to_city();
    }

    /// What the loaded race, a career event of the host's, is for this player (see `career::online::career_line`).
    pub fn online_career_line(&self, event: u32, setup: RaceSetup) -> Option<career::online::CareerLine> {
        use career::online::OnlineKind;
        let kind = match setup.mode {
            RaceMode::Sprint => OnlineKind::Sprint,
            RaceMode::Circuit => OnlineKind::Circuit,
            RaceMode::Url => OnlineKind::Url,
            RaceMode::StreetX => OnlineKind::StreetX,
            RaceMode::Drag => OnlineKind::Drag,
            RaceMode::Drift => OnlineKind::Drift,
        };
        let race = career::online::OnlineRace {
            kind,
            track: u16::try_from(setup.track).ok()?,
            laps: setup.laps,
            reversed: setup.options & race_options::REVERSE != 0,
        };
        let on = self.online_play.settings.as_ref().is_some_and(|s| s.career_counts);
        let tracks = &self.game_data.career.tracks;
        Some(career::online::career_line(&self.game_data.career, self.profile.as_ref(), on, event, &race, |t| {
            tracks.get(&t).is_some_and(|t| t.reversible)
        }))
    }

    /// The strip of removed players, in the Quick Race mode screen's package.
    pub(crate) fn removed_players_menu(&self) -> Mode {
        let names: Vec<String> = self.online_play.net.as_ref().map(|n| n.barred().to_vec()).unwrap_or_default();
        if names.is_empty() {
            return self.icon_menu(MenuKind::ExplorePause);
        }
        let (options, extra) = screens::removed_players_menu(&names);
        let mut m = IconMenu::new(MenuKind::RemovedPlayers.package(), None, options, self.now());
        m.extra = extra;
        Mode::Menu(Menu::Icons(m, MenuKind::RemovedPlayers))
    }

    /// The host picked the nth removed player: the server lets that player join again. Back to the pause menu.
    pub(crate) fn online_let_back_in(&mut self, i: usize) {
        let name = self.online_play.net.as_ref().and_then(|n| n.barred().get(i).cloned());
        if let Some(name) = name {
            if let Some(n) = self.online_play.net.as_ref() {
                n.let_rejoin(&name);
            }
            self.online_play.note(format!("{name} can join again"));
        }
        self.mode = self.icon_menu(MenuKind::ExplorePause);
    }

    /// The host's pick is complete (the track chosen, and the options of a lapped or two-way race): tells the room.
    pub fn online_pick_done(&mut self, mode: screens::QrMode) {
        self.online_play.picking = false;
        // A challenge's race (#779): it goes to the one player, not the room.
        if let Some(to) = self.online_play.challenges.picking_for.take() {
            self.online_challenge_send(to, mode);
            return;
        }
        let Some(setup) = self.online_setup(mode) else {
            self.online_play.note("That mode does not race online");
            let _ = self.back_to_city();
            return;
        };
        if let Some(n) = self.online_play.net.as_ref() {
            n.pick_race(setup);
        }
        self.online_play.note("Race picked: loading for everybody");
        let _ = self.back_to_city();
    }

    /// The race the mode's Quick Race record asks for, as the room runs it.
    pub(crate) fn online_setup(&self, mode: screens::QrMode) -> Option<RaceSetup> {
        let r = self.settings.qr[ob_menus::frontend::quick_race::race_type(mode)];
        let kind = race_mode(mode)?;
        let track = self.game_data.career.tracks.get(&r.track)?;
        Some(RaceSetup {
            mode: kind,
            track: u32::from(r.track),
            laps: if kind.lapped() { r.laps.clamp(1, 10) as u8 } else { 1 },
            options: if r.reversed && track.reversible { race_options::REVERSE } else { 0 },
        })
    }

    /// Loads the picked race alone (no rivals, no traffic) on this player's grid slot and says so; the race is then
    /// held for the go time.
    fn online_begin_race(&mut self, setup: RaceSetup, racers: Vec<u32>) {
        if self.online_play.stage != Stage::None {
            return;
        }
        let Some(mode) = qr_mode(setup.mode) else { return };
        let ty = ob_menus::frontend::quick_race::race_type(mode);
        let car = self.sim.drive.as_ref().map(|d| d.car.car_type.name.clone()).or_else(|| self.quick.car.clone());
        let Some(car) = car else {
            self.online_play.note("Start free roam first: no car to race");
            return;
        };
        let Some(track) = self.game_data.career.tracks.get(&(setup.track as u16)) else {
            self.online_play.note("This game does not have the picked track");
            return;
        };
        let reversed = setup.options & race_options::REVERSE != 0 && track.reversible;
        self.online_play.from_lobby = self.online_lobby_screen();
        self.online_play.left_unsaid = false;
        self.online_play.back_to = self.here();
        self.online_play.saved_qr = Some((ty, self.settings.qr[ty]));
        {
            let r = &mut self.settings.qr[ty];
            r.track = setup.track as u16;
            r.opponents = 0;
            r.traffic = 0;
            r.lap_ko = false;
            r.reversed = reversed;
            if setup.mode.lapped() {
                r.laps = u16::from(setup.laps);
            }
        }
        let event = self.quick_event(mode);
        self.quick.car = Some(car);
        self.drop_drive();
        if let Err(e) = self.start_race(event, true, false) {
            log::error!("online race: {e:#}");
            self.online_play.note("The race could not be loaded");
            self.online_after_race();
            return;
        }
        let lead = match &self.mode {
            Mode::Race(r) if r.timing.origin < 0.0 => -r.timing.origin,
            _ => ob_world::race::COUNTDOWN,
        };
        // The game's own grid slots: each racer on the slot its place in the server's list says (the humans in
        // racer order, as the original numbers them: 0x5264B0).
        let me = self.online_play.net.as_ref().and_then(|n| n.me);
        let slot = racers.iter().position(|&p| Some(p) == me).unwrap_or(0);
        self.online_take_slot(slot);
        self.online_play.setup = Some(setup);
        self.online_play.last_setup = Some(setup);
        self.online_play.racers = racers;
        self.online_play.order = RaceOrder::default();
        self.online_play.reported_score = None;
        self.online_play.reported_time_ms = None;
        self.online_play.career_line = None;
        self.online_play.career_pick = None;
        self.online_play.career_note = None;
        self.online_play.takeover = None;
        self.online_play.stage = Stage::Ready { lead };
        if let Some(n) = self.online_play.net.as_mut() {
            n.bump_epoch();
            n.race_ready();
        }
    }

    /// Puts the player's car on grid slot `slot` of the loaded race (a track with fewer slots wraps).
    fn online_take_slot(&mut self, slot: usize) {
        let (Mode::Race(race), Some(d)) = (&mut self.mode, self.sim.drive.as_mut()) else { return };
        let n = race.route.grid.len();
        if n == 0 {
            return;
        }
        let slot = slot % n;
        race.grid_slot = slot;
        if slot == 0 {
            return;
        }
        let (at, heading) = race.route.grid[slot];
        let z = d.world.grid_height(at);
        d.place(Vec3::new(at.x, at.y, z), heading);
        d.state.held = true;
        race.racers.me = Progress::default();
        race.racers.me.place_on_road(&race.route, at.truncate());
    }

    pub(crate) fn online_end_race(&mut self) {
        if let Some((ty, r)) = self.online_play.saved_qr.take() {
            self.settings.qr[ty] = r;
        }
        self.online_play.setup = None;
    }

    pub(crate) fn online_back_to_roam(&mut self) {
        self.online_end_race();
        let at = self.online_play.back_to.take();
        if let Err(e) = self.explore(at) {
            log::error!("online: back to free roam: {e:#}");
        }
        if let Some(n) = self.online_play.net.as_mut() {
            n.bump_epoch();
        }
    }

    /// Once per tick in an online race: the others' poses move their runs along the track (laps counted by the
    /// game's own lap code, each pose at the moment its sender took it, on the race clock), and the live order of the
    /// racers follows. Nothing here touches the simulation.
    fn online_order_tick(&mut self) {
        let Some(setup) = self.online_play.setup else { return };
        let Some(go_at_us) = self.online_play.go_at_us else { return };
        let seen = self.online_play.net.as_mut().map(Net::take_seen).unwrap_or_default();
        let me = self.online_play.net.as_ref().and_then(|n| n.me);
        // Who is in the room now, and who may still come back to one that is carried on after its host left (#790).
        let takeover = self.online_play.takeover;
        let all = self.online_play.racers.clone();
        let here: Option<Vec<u32>> = (self.online_play.net.as_ref())
            .and_then(|n| n.room.as_ref())
            .map(|r| {
                let back = all.iter().copied().filter(|&p| takeover.is_some_and(|t| t.may_return(p)));
                r.players.iter().map(|p| p.id).chain(back).collect()
            });
        let racers: Vec<u32> = self.online_play.racers.iter().copied().filter(|p| Some(*p) != me).collect();
        let present = self.online_play.order.still_counted(&racers, here.as_deref());
        let Mode::Race(race) = &self.mode else { return };
        let order = &mut self.online_play.order;
        for s in seen.into_iter().filter(|s| present.contains(&s.player)) {
            order.pose(&race.route, race.laps, go_at_us, &s);
        }
        let names: Vec<(u32, String)> = match self.online_play.net.as_ref() {
            // A racer that finished and left keeps the name it had: the room no longer knows it.
            Some(n) => present.iter().map(|&p| (p, self.online_play.order.name_kept(p, here.as_deref()).unwrap_or_else(|| n.name_of(p)))).collect(),
            None => Vec::new(),
        };
        self.online_play.order.names = names;
        let mine = (race.racers.me.progress(), race.racers.me.finished);
        let lap = race.racers.me.lap().1;
        let order = &mut self.online_play.order;
        order.rank(mine);
        order.lap = (lap + 1).clamp(1, i32::from(setup.laps)) as u8;
        // The line: the place the display gave this game the moment it crossed.
        if mine.1.is_some() && order.at_line.is_none() {
            order.at_line = order.me_place;
        }
    }

    /// `finish_race`'s first step: an online race reports the player's time and returns to free roam (the post-race
    /// screens are the single-player game's). `Some` when it took the race over.
    pub fn online_race_finished(&mut self, time: f32) -> Option<crate::update::Flow> {
        // A lobby race already reported stands at its end until the room's results (never the offline post-race screens).
        if self.online_lobby_waits_for_results() {
            return Some(crate::update::Flow::Stop);
        }
        if self.online_play.stage != Stage::Running {
            return None;
        }
        // A car that blew its engine or was totaled is out of the race (the original's racer status 8 or 9, which keeps
        // no finish time): the room lists it as "did not finish", not with the clock it stopped at.
        if matches!(&self.mode, Mode::Race(r) if r.racers.me.dropped.is_some()) {
            return Some(self.online_report_did_not_finish());
        }
        let time_ms = (time * 1000.0).round().max(0.0) as u32;
        // A score race reports the game's own drift score, worked out by the offline scoring code on the fixed
        // simulation tick (so it does not depend on the display rate); the server holds it to a cap, nothing more
        // (docs/developing/ob-server.md, "Drift scores").
        let score = match (&self.mode, self.online_play.setup) {
            (Mode::Race(r), Some(s)) if s.mode.scoring() == Scoring::Score => Some(drift_score(r.score())),
            _ => None,
        };
        self.online_play.reported_score = score;
        self.online_play.reported_time_ms = Some(time_ms);
        if let Some(n) = self.online_play.net.as_ref() {
            match score {
                Some(points) => n.finish_value(RaceValue::Score(points)),
                None => n.finish(time_ms),
            }
        }
        self.online_play.stage = Stage::Finished { time_ms };
        self.online_play.results = None;
        self.online_after_race();
        Some(crate::update::Flow::Stop)
    }

    /// Tells the room this player's race ended without a finish and returns to free roam to wait for the results.
    pub fn online_report_did_not_finish(&mut self) -> crate::update::Flow {
        self.infinity_race(None);
        if let Some(n) = self.online_play.net.as_ref() {
            n.did_not_finish();
        }
        self.online_play.stage = Stage::DidNotFinish;
        self.online_play.results = None;
        self.online_after_race();
        crate::update::Flow::Stop
    }

    /// The status, notice, waiting text and results as HUD text (top left), only while online or with something to
    /// say. In the HUD's top-left corner ([`HUD_PLACE`]) at every size and aspect.
    pub fn online_hud(&self, size: (u32, u32), out: &mut Vec<Quad>) {
        let p = &self.online_play;
        if size.0 == 0 || size.1 == 0 || !matches!(self.mode, Mode::Explore | Mode::Race(_)) {
            return;
        }
        let Some(font) = self.game_data.assets.tt21i_font() else { return };
        self.online_waiting_quads(out);
        let mut lines: Vec<(String, [f32; 4])> = Vec::new();
        const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
        const LIME: [f32; 4] = [0.75, 0.95, 0.3, 0.95];
        if let Some(n) = p.net.as_ref().filter(|n| p.status_up(n)) {
            lines.push((n.status_text(), WHITE));
        }
        if p.offline {
            lines.push((ob_menus::frontend::online_text::get("world.offline").to_string(), WHITE));
        }
        if let Some((t, at)) = &p.notice
            && at.elapsed() < NOTICE_SHOWN
        {
            lines.push((t.clone(), LIME));
        }
        match p.stage {
            // A lobby race shows the Waiting panel instead (`online_waiting_quads`).
            Stage::Ready { .. } | Stage::Armed { .. } if p.from_lobby => {}
            Stage::Ready { .. } => {
                lines.push(("Race loaded: waiting for the other players".into(), LIME));
                lines.extend(p.career_line.map(|l| (l.words().to_string(), LIME)));
            }
            Stage::Armed { go_at_us, .. } => {
                let left = go_at_us.saturating_sub(p.net.as_ref().map_or(0, Net::server_time_us)) as f32 / 1.0e6;
                lines.push((format!("Race starts in {left:.0} s"), LIME));
                lines.extend(p.career_line.map(|l| (l.words().to_string(), LIME)));
            }
            // A lobby race waits on the race for the room's results (the original's line, observed: lan-online-flow.md
            // screen 9).
            Stage::Finished { .. } | Stage::DidNotFinish if p.from_lobby => {
                lines.push(("Waiting for final race results...".into(), LIME))
            }
            Stage::Finished { .. } if p.reported_score.is_some() => {
                let score = p.reported_score.unwrap_or(0);
                lines.push((format!("Your score {score} - waiting for the others"), LIME));
            }
            Stage::Finished { time_ms } => {
                let place = p.order.at_line.map(|n| format!(" - {} at the line", ordinal(n))).unwrap_or_default();
                lines.push((format!("Your time {}{place} - waiting for the others", fmt_time(time_ms)), LIME));
            }
            Stage::DidNotFinish => lines.push(("Did not finish - waiting for the others".into(), LIME)),
            Stage::Running if matches!(self.mode, Mode::Race(_)) => lines.extend(p.order.hud_lines(p.setup)),
            _ => {}
        }
        if let Some((res, at)) = &p.results
            && at.elapsed() < RESULTS_SHOWN
        {
            lines.push((results_title(res).into(), LIME));
            for r in res {
                let t = match (r.status, r.value, r.time_ms) {
                    (FinishStatus::Finished, Some(RaceValue::Score(points)), _) => format!("{points} points"),
                    (FinishStatus::Finished, _, Some(ms)) => fmt_time(ms),
                    (FinishStatus::TimedOut | FinishStatus::DidNotFinish, ..) => "did not finish".to_string(),
                    _ => "left".to_string(),
                };
                let mark = if r.flagged { "  (flagged)" } else { "" };
                lines.push((format!("{}. {}  {}{}", r.place, r.name, t, mark), WHITE));
            }
            // What the race did to the career, when it counted (#788).
            lines.extend(p.career_note.as_ref().map(|n| (n.clone(), LIME)));
        }
        // The shared world's chat strip under the lines (#761, `online_world_chat`).
        lines.extend(self.world_chat_rows());
        if lines.is_empty() {
            return;
        }
        for (i, (text, color)) in lines.iter().enumerate() {
            let at = Vec2::new(14.0, 14.0 + 15.0 * i as f32);
            let first = out.len();
            text_quads(&self.game_data.assets, font, text, 0, Vec2::splat(0.45), at, *color, 0.0, out);
            for q in &mut out[first..] {
                q.place = HUD_PLACE;
            }
        }
    }
}

/// Where the online lines stand: the HUD's top-left corner, as the game's own HUD parts at that side. On a screen wider
/// than 16:9 that is the 16:9 safe area's corner, or the screen's with HUD Layout Full Width; the HUD draws nothing
/// farther out (its canvas is what a quad is cut to).
pub const HUD_PLACE: Place = Place::hud(-1, -1);

/// The Quick Race mode an online race mode is run as (`None` for the modes that do not race online yet).
pub(crate) fn qr_mode(mode: RaceMode) -> Option<screens::QrMode> {
    match mode {
        RaceMode::Sprint => Some(screens::QrMode::Sprint),
        RaceMode::Circuit => Some(screens::QrMode::Circuit),
        RaceMode::Url => Some(screens::QrMode::Url),
        RaceMode::StreetX => Some(screens::QrMode::StreetX),
        RaceMode::Drift => Some(screens::QrMode::Drift),
        RaceMode::Drag => Some(screens::QrMode::Drag),
    }
}

/// The online race mode of a Quick Race mode.
pub fn race_mode(mode: screens::QrMode) -> Option<RaceMode> {
    match mode {
        screens::QrMode::Sprint => Some(RaceMode::Sprint),
        screens::QrMode::Circuit => Some(RaceMode::Circuit),
        screens::QrMode::Url => Some(RaceMode::Url),
        screens::QrMode::StreetX => Some(RaceMode::StreetX),
        screens::QrMode::Drift => Some(RaceMode::Drift),
        screens::QrMode::Drag => Some(RaceMode::Drag),
        screens::QrMode::FreeRun => None,
    }
}

/// 1st, 2nd, 3rd ...
pub fn ordinal(n: u8) -> String {
    let suffix = match (n % 100, n % 10) {
        (11..=13, _) => "th",
        (_, 1) => "st",
        (_, 2) => "nd",
        (_, 3) => "rd",
        _ => "th",
    };
    format!("{n}{suffix}")
}

/// The racers in order, first to last: the ones across the line first by their time at it, then the rest by how
/// far round they are. Each entry is (id, progress in laps, the race time at the line).
pub fn rank_racers(runs: &[(u32, f32, Option<f32>)]) -> Vec<u32> {
    let mut v: Vec<&(u32, f32, Option<f32>)> = runs.iter().collect();
    v.sort_by(|a, b| match (a.2, b.2) {
        (Some(x), Some(y)) => x.total_cmp(&y),
        (Some(_), None) => std::cmp::Ordering::Less,
        (None, Some(_)) => std::cmp::Ordering::Greater,
        (None, None) => b.1.total_cmp(&a.1),
    });
    v.into_iter().map(|r| r.0).collect()
}

/// The id the live order gives this game's own player.
pub const ME: u32 = u32::MAX;

/// The others' runs on the track and the live order, kept from their poses (the order a player sees; the final
/// order is the server's results).
#[derive(Default)]
pub struct RaceOrder {
    pub runs: BTreeMap<u32, Progress>,
    pub(crate) names: Vec<(u32, String)>,
    /// The order now, first to last ([`ME`] for this game's player).
    pub order: Vec<u32>,
    /// This game's place now (1-based), and the place it had the moment it crossed the line.
    pub me_place: Option<u8>,
    pub at_line: Option<u8>,
    /// The lap this game's player is on.
    pub(crate) lap: u8,
}

impl RaceOrder {
    /// A pose of another racer: it moves that racer's run along the road. `sent_us` is the sender's clock (the
    /// server's, modulo 2^32 microseconds), the race clock its distance from the go time.
    fn pose(&mut self, route: &career::Route, laps: u32, go_at_us: u64, s: &PoseSeen) {
        let at = Vec2::new(s.position[0], s.position[1]);
        let run = self.runs.entry(s.player).or_insert_with(|| {
            let mut p = Progress::default();
            p.place_on_road(route, at);
            p
        });
        let diff = i64::from(s.sent_us.wrapping_sub(go_at_us as u32) as i32);
        run.update(route, laps, diff as f32 / 1.0e6, at);
    }

    /// The other racers the order still counts: the ones in the room (`here`; `None`: not known, nobody is dropped) and
    /// the ones that left after they crossed the line. One that left on the road is out, as the results have it.
    pub fn still_counted(&self, racers: &[u32], here: Option<&[u32]>) -> Vec<u32> {
        let finished = |p: &u32| self.runs.get(p).is_some_and(|r| r.finished.is_some());
        racers.iter().copied().filter(|p| here.is_none_or(|h| h.contains(p)) || finished(p)).collect()
    }

    /// The name a racer had, once it is no longer in the room.
    fn name_kept(&self, id: u32, here: Option<&[u32]>) -> Option<String> {
        if here.is_none_or(|h| h.contains(&id)) {
            return None;
        }
        self.names.iter().find(|n| n.0 == id).map(|n| n.1.clone())
    }

    /// The order with this game's own progress (laps and the race time at its line, once across).
    fn rank(&mut self, me: (f32, Option<f32>)) {
        let mut runs: Vec<(u32, f32, Option<f32>)> = vec![(ME, me.0, me.1)];
        runs.extend(self.runs.iter().filter(|(id, _)| self.names.iter().any(|n| n.0 == **id)).map(|(&id, p)| (id, p.progress(), p.finished)));
        self.order = rank_racers(&runs);
        self.me_place = self.order.iter().position(|&i| i == ME).map(|i| i as u8 + 1);
    }

    /// The HUD's lines: the place and lap, then each racer in order.
    fn hud_lines(&self, setup: Option<RaceSetup>) -> Vec<(String, [f32; 4])> {
        const WHITE: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
        const LIME: [f32; 4] = [0.75, 0.95, 0.3, 0.95];
        let Some(place) = self.me_place else { return Vec::new() };
        let laps = setup.filter(|s| s.mode.lapped()).map(|s| s.laps);
        let lap = laps.map(|l| format!("  -  Lap {}/{l}", self.lap.min(l))).unwrap_or_default();
        // A score race has no order on the road: the others' scores arrive only in the results.
        if setup.is_some_and(|s| s.mode.scoring() == Scoring::Score) {
            return vec![(format!("Drift{lap}"), LIME)];
        }
        let mut v = vec![(format!("Position {place}/{}{lap}", self.order.len()), LIME)];
        for (i, id) in self.order.iter().enumerate() {
            let name = if *id == ME {
                "You".to_string()
            } else {
                self.names.iter().find(|n| n.0 == *id).map(|n| n.1.clone()).unwrap_or_default()
            };
            v.push((format!("{}. {name}", i + 1), if *id == ME { LIME } else { WHITE }));
        }
        v
    }
}

/// The results list's heading: a score race's scores come from each game and are held only to a ceiling, and the
/// heading says so.
pub fn results_title(lines: &[ResultLine]) -> &'static str {
    if lines.iter().any(|r| matches!(r.value, Some(RaceValue::Score(_)))) {
        "Race results - score not checked"
    } else {
        "Race results"
    }
}

/// A drift score for the finish report: the style manager's total (what the offline results list shows), never
/// negative (a wall hit can take the total below 0).
pub fn drift_score(total: Option<i32>) -> u32 {
    total.unwrap_or(0).max(0) as u32
}

/// A race time as m:ss.cc.
pub fn fmt_time(ms: u32) -> String {
    format!("{}:{:02}.{:02}", ms / 60_000, ms / 1000 % 60, ms / 10 % 100)
}
