//! Entering the server's shared world from the Online Main Menu (#771): a free roam with no host in one of the
//! server's world instances (ob-server `world.rs`, #759, #770, #793), with the other players' cars (`online_presence`)
//! and shared traffic (`online_traffic`, #864).
//!
//! - **The entry** ([`Game::enter_shared_world`], also the Server Lobby's Free roam, #773): with a profile whose career
//!   is under way (from its first free roam on, the D-Day prologue included), the career's free roam
//!   ([`WorldKind::Career`], the strip's "Career"); else, or when the player picks it, Quick Race's Free Run
//!   ([`WorldKind::FreeRun`], "Free Run", no career). The one online session is claimed and the connection goes to
//!   the server the Servers screen entered, pinned by the key it proved, with the player's key for that server
//!   (`Role::World`). A dialog says it is entering (Cancel goes back); free roam starts on the first
//!   simulation tick after the server let the player in and answered the question asked after the join (so a banned
//!   key's removal comes before the entry, as a refusal). A refusal (no world on the server, full, the name, the car or
//!   the key not allowed) stops at the server's own words over the Online Main Menu, and nothing is loaded.
//! - **Leaving**: the pause menu's Quit to Main Menu, its question answered, ends at the Online Main Menu of the same
//!   server instead of the main menu; the session ends and nothing of the world stays.
//! - **Losing the server** while in it: the player keeps driving, offline, from the same place on the same tick (the
//!   connection never moves the car), with a note. Nothing the server owns stays: the other players' cars go, shared
//!   traffic becomes the game's own (the cars it drew from others go, `shared::drop_shared`), the session ends. The
//!   Online Main Menu is not shown again (its server is gone): Quit to Main Menu then goes to the main menu.
//! - **The save**: nothing here writes the profile. Free roam is the career's own (its save points as offline); what
//!   the connection brings (other players, traffic, the instance) is never in the career's state.
//!
//! - **The place** (`online_spawn`): the start of free roam; with other players in the world, a free place beside it.
//!
//! With online off none of this is reachable (the Online Main Menu is not), nothing here runs and no socket opens.
//! **Inferred** (no original to observe: the original has no shared free roam): the entering dialog, the Quit's way
//! back to the Online Main Menu and the loss note's wording; the note uses the online notice line of #786.

use crate::menus::online_main::OnlineMainState;
use ob_online::net::{Link, OnlineConfig, Role};
use crate::*;
use ob_menus::frontend::online_text as tx;
use std::time::{Duration, Instant};

/// How long the entry waits for the server's answer (connect, hello, entry) before it gives up.
pub(crate) const ENTER_WAIT: Duration = Duration::from_secs(15);

/// Which free roam the shared world is entered in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WorldKind {
    /// The loaded profile's career free roam (its car, its place, its events), as Resume Career's.
    Career,
    /// Quick Race's Free Run: free roam with no career.
    FreeRun,
}

/// A visit to the shared world: from the entry until the player leaves or the server is lost.
#[derive(Clone, Debug)]
pub struct WorldVisit {
    pub kind: WorldKind,
    /// The Online Main Menu the player came from, shown again on leaving.
    pub(crate) home: OnlineMainState,
    /// The server let the player in and free roam started; `false` while the entry waits.
    pub entered: bool,
    /// When the entry was asked (its wait is on the wall clock: it is a network answer, no simulation runs).
    pub(crate) asked: Instant,
    /// The simulation tick free roam started on (tests and logs).
    pub entered_tick: Option<u64>,
    /// Where the car stood when free roam started, and since when: until the others' cars are known it may stand in one.
    pub(crate) placed: Option<(Vec3, Instant)>,
}

impl Game {
    /// The loaded profile's career is under way, so the Online Main Menu offers its free roam: from the career's first
    /// free roam on, the point where Resume Career offline goes to the city instead of the opening movie (the movie
    /// played, career +0x873C, `intro_played`: the D-Day prologue in Rachel's car, the car lot to find), and any
    /// career past the D-Day intro with a car of its own.
    pub fn shared_world_career(&self) -> bool {
        self.profile.as_ref().is_some_and(|p| {
            p.intro_played || (!p.car.is_empty() && p.won(&self.game_data.career, career::DDAY_EVENT_B))
        })
    }

    /// The free roam an entry with no choice takes (the Server Lobby's one Free roam button, #773): the career's when
    /// it is under way, else Free Run.
    pub fn shared_world_default(&self) -> WorldKind {
        if self.shared_world_career() { WorldKind::Career } else { WorldKind::FreeRun }
    }

    /// Enters the server's shared world from the Online Main Menu (or the Server Lobby, #773): returns the screen to
    /// show now, the entering dialog over the Online Main Menu, or the reason it cannot start. Free roam follows on the
    /// tick the server's yes arrives ([`Game::online_world_tick`]).
    pub fn enter_shared_world(&mut self, kind: WorldKind) -> Mode {
        let Some(home) = self.fe.online_main.clone() else {
            let text = tx::get("world.no_server").to_string();
            return self.dialog(&text, self.icon_menu(MenuKind::Main));
        };
        let back = self.icon_menu(MenuKind::OnlineMain);
        let failed = |g: &Game, why: &str| {
            let text = tx::fill("world.failed", &[("server", &home.server), ("why", why)]);
            g.dialog(&text, g.icon_menu(MenuKind::OnlineMain))
        };
        let Some(link) = home.link.clone() else { return failed(self, tx::get("world.no_server")) };
        let Some(settings) = self.online_play.settings.clone() else {
            return failed(self, "Online play is off. Switch it on in the launcher.");
        };
        // One name on one server (#768): the profile brought to it, as the Server Lobby and its lobbies use. Only a
        // server entered with no profile name falls back to the online name, which then has to be a valid one.
        let name = self.hub_name();
        if home.profile.trim().is_empty()
            && let Some(why) = settings.name_problem()
        {
            return failed(self, &why);
        }
        let kind = if kind == WorldKind::Career && !self.shared_world_career() { WorldKind::FreeRun } else { kind };
        let server = ob_net::JoinCode { addr: link.addr, auth: ob_net::Auth::Fingerprint(link.pin()) };
        let cfg = OnlineConfig {
            name,
            role: Role::World {
                route: ob_online::internet::Route::to(server),
                instance: None,
                key: link.key.clone(),
            },
            rendezvous: None,
            relay: false,
            connection_file: Some(settings.connection.clone()),
            pass: None,
        };
        if let Err(e) = self.online_session_begin(ob_net::session::Entry::Game, cfg) {
            return failed(self, &e.to_string());
        }
        log::info!("online: entering the shared world on {} ({kind:?})", home.server);
        self.online_play.world =
            Some(WorldVisit { kind, home: home.clone(), entered: false, asked: Instant::now(), entered_tick: None, placed: None });
        let text = tx::fill("world.entering", &[("server", &home.server)]);
        let package = screens::dialog_package(&self.game_data.assets, &text);
        let mut d = Dialog::new(package, &text, &[tx::get("world.cancel")], self.now());
        // The Online Main Menu stays drawn under it (Cancel's outcome).
        d.under = Some(0);
        Mode::Menu(Menu::Dialog(d, vec![back]))
    }

    /// Once per simulation tick, after the connection's: the entry's answer, a Cancel, and leaving by Quit to Main
    /// Menu. Returns at once without a visit (always with online off).
    pub(crate) fn online_world_tick(&mut self) {
        let Some(v) = self.online_play.world.as_ref() else { return };
        if !v.entered {
            let link = self
                .online_play
                .net
                .as_ref()
                .map(|n| (n.link.clone(), n.me.is_some() && n.world.is_some_and(|w| w.settled)));
            let waited = v.asked.elapsed() > ENTER_WAIT + test_credit();
            match link {
                // Cancel answered the entering dialog: the Online Main Menu is back, the entry is dropped.
                _ if matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::OnlineMain))) => {
                    log::info!("online: the shared world's entry was cancelled");
                    self.online_world_end();
                }
                Some((Link::Online, true)) => self.online_world_begin(),
                // A refusal or a failure comes as the connection's Closed event (`online_world_closed`).
                Some((Link::Closed(_), _)) => {}
                None => self.online_world_end(),
                Some(_) if waited => self.online_world_failed(tx::get("world.no_answer").to_string()),
                Some(_) => {}
            }
            return;
        }
        // Quit to Main Menu (its question answered): the Online Main Menu of this server instead.
        if matches!(self.mode, Mode::Menu(Menu::Icons(_, MenuKind::Main))) {
            let home = v.home.clone();
            log::info!("online: left the shared world");
            self.online_world_end();
            self.race_flow.game_mode = 8;
            self.mode = self.online_main_enter(home);
            return;
        }
        self.online_world_unstack();
    }

    /// The server let the player in: free roam, the career's or Free Run's, on this tick.
    fn online_world_begin(&mut self) {
        let Some(v) = self.online_play.world.as_mut() else { return };
        v.entered = true;
        // The status is news again on the road, not only under the loading screen.
        self.online_play.status_seen = None;
        v.entered_tick = Some(self.pacing.clocks.tick);
        let kind = v.kind;
        // The Online Main Menu is left: its state goes with the visit and comes back on leaving.
        self.fe.online_main = None;
        let started = match kind {
            // As Resume Career (0x495A30, `act_profile`): game mode 1, no Quick Race car, the profile Choose profile
            // loaded (#768, its save upgraded there) with its career started. A career still in the D-Day intro goes
            // on in the city as Resume's does (`career_intro`: career +0x8744 set, DDAY_EVENT_A's hints, the city):
            // its car lot and garage are shops as offline.
            WorldKind::Career => {
                self.race_flow.game_mode = 1;
                self.quick.car = None;
                self.quick.parts = None;
                self.race_flow.quick_free_run = false;
                let intro = self.profile.as_mut().is_some_and(|p| {
                    p.start_career(&self.game_data.career);
                    p.intro.is_some()
                });
                if intro { self.career_intro() } else { self.explore(None) }
            }
            // Quick Race's Free Run: no career (the profile's car when no Quick Race car was picked).
            WorldKind::FreeRun => {
                self.race_flow.quick_free_run = true;
                self.explore(None)
            }
        };
        if let Err(e) = started {
            log::error!("online: free roam did not start: {e:#}");
            self.online_world_failed(format!("{e}"));
            return;
        }
        self.online_world_spread();
        let at = self.sim.drive.as_ref().map(|d| (d.state.position, Instant::now()));
        if let Some(v) = self.online_play.world.as_mut() {
            v.placed = at;
        }
        log::info!("online: in the shared world ({kind:?})");
    }

    /// The entry did not go through: its words over the Online Main Menu, the session ended.
    fn online_world_failed(&mut self, why: String) {
        let Some(v) = self.online_play.world.as_ref() else { return };
        let home = v.home.clone();
        let text = tx::fill("world.failed", &[("server", &home.server), ("why", &why)]);
        self.online_world_end();
        self.mode = self.online_main_enter(home);
        self.mode = self.dialog(&text, self.icon_menu(MenuKind::OnlineMain));
    }

    /// The connection ended (`online_event`'s Closed or Kicked) during a visit: a refused or failed entry stops at its
    /// words; in free roam the player drives on offline with a note. Returns `false` without a visit.
    pub(crate) fn online_world_closed(&mut self, why: &str) -> bool {
        let Some(v) = self.online_play.world.as_ref() else { return false };
        if !v.entered {
            let refused = self.online_play.net.as_ref().is_some_and(|n| n.refused || n.server_said);
            let words = if refused { why.to_string() } else { ob_net::status::plain_reason(why) };
            self.online_world_failed(words);
            return true;
        }
        let server = v.home.server.clone();
        log::warn!("online: the shared world's server was lost ({why}); driving on offline");
        self.online_world_end();
        self.online_play.note(tx::fill("world.lost", &[("server", &server)]));
        self.online_play.offline = true;
        true
    }

    /// The visit ends: the session closes, the other players' cars go and shared traffic becomes the game's own (the
    /// cars drawn from others go). The car, its place and the simulation's state are not touched.
    fn online_world_end(&mut self) {
        self.online_play.world = None;
        self.online_session_leave();
        if let Some(t) = self.sim.traffic.as_mut() {
            ob_world::traffic::shared::drop_shared(t);
        }
    }
}

/// Tests: the stalls of the test process so far, which a wall-clock wait of the game's does not count against the server.
#[cfg(any(all(test, feature = "dev-harness"), feature = "test-hooks"))]
fn test_credit() -> Duration {
    ob_online::test_net::stall_credit()
}

#[cfg(not(any(all(test, feature = "dev-harness"), feature = "test-hooks")))]
fn test_credit() -> Duration {
    Duration::ZERO
}
