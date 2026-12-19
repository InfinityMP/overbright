//! The race from the lobby (#751): the room's race started from the lobby's screens in the front end, not only from
//! free roam.
//!
//! Everything here returns at once while `Game::online_play.net` is `None` (the default, and always with Online off).
//! The flow, on the room protocol's lobby (version 4, docs/developing/room-protocol.md, "The lobby"):
//!
//! 1. The Game Room opens: [`Game::online_lobby_enter`]. From then on the lobby's screens
//!    ([`Game::online_lobby_screen`]) count as free roam for the room (`Game::online_activity`), so the server loads a
//!    ready player there, and the game's own busy rule (#767) takes the load there too. Every other front-end screen
//!    stays busy.
//! 2. The host stages the race ([`Game::online_lobby_stage`]), the others mark themselves ready
//!    ([`Game::online_lobby_ready`]), the host presses Start: [`Game::online_lobby_start`], **the entry point the Game
//!    Room's Start button calls (#749/#750)**.
//! 3. The server counts the Start's countdown down; this game follows it on its own simulation ticks
//!    ([`Game::online_lobby_tick`], [`LobbyCountdown`]), so it ends on the same tick at every display rate.
//! 4. The server loads the staged race for the ready players: the same `NetEvent::Load` as a free-roam pick, run by
//!    `online_begin_race` through Quick Race's own loader from the front end (no rivals, no traffic, the car of
//!    `quick.car` / `quick.parts`, as the Game Room's car select leaves them). The race is held on its grid with the
//!    Waiting panel over it ([`Game::online_waiting_quads`]) until the go time, released on a tick as from free roam.
//! 5. The race ends (a finish, did not finish, cancelled, or a load that failed) in one call:
//!    [`Game::online_after_race`], which takes a lobby race back to the lobby ([`Game::online_lobby_home`]). The
//!    results screen of #752 goes there.

use crate::online_race::Stage;
use crate::*;
use ob_net_proto::{LobbySetup, LobbyState, ticks_us};
use ob_render::render::display::Place;

/// The lobby's Start countdown as this game runs it: taken from the room state, released on the first simulation tick
/// at or after its end on the server clock (`Countdown::release_us`), so on the same tick at 30, 60, 120 or 200 fps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct LobbyCountdown {
    /// The room's number for this countdown (a repeated room state never restarts it).
    pub(crate) number: u32,
    /// When it ends, server clock microseconds.
    pub(crate) release_us: u64,
    /// Whole 1/60 s ticks left at the last tick (0 once released).
    pub(crate) ticks_left: u32,
    /// The tick it was released on has passed.
    pub(crate) released: bool,
}

impl LobbyCountdown {
    /// The seconds to show ("Race Countdown: %d", rounded up; 0 once released).
    pub(crate) fn seconds(&self) -> u32 {
        self.ticks_left.div_ceil(60)
    }
}

/// One row of the Waiting panel (UI_OLPreRaceStart): the racer's number (its grid slot + 1), name, car and status.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct WaitingRow {
    pub(crate) number: u8,
    pub(crate) name: String,
    pub(crate) car: String,
    pub(crate) status: WaitStatus,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum WaitStatus {
    /// Loading the race (has not said it is ready).
    Loading,
    /// Loaded and on its grid.
    Ready,
    /// Not in the room any more.
    Left,
}

impl WaitStatus {
    pub(crate) fn words(self) -> &'static str {
        match self {
            WaitStatus::Loading => "Loading",
            WaitStatus::Ready => "Ready",
            WaitStatus::Left => "Left",
        }
    }
}

impl Game {
    /// The Game Room opened (#749 calls this): the room's race may now be loaded from the lobby's screens. Needs a car
    /// for the race in `quick.car` (the Game Room's car select, as Quick Race's leaves it).
    pub(crate) fn online_lobby_enter(&mut self) {
        if self.online_play.net.is_some() {
            self.online_play.lobby = true;
        }
    }

    /// The lobby was left (back out of the Game Room, or the session ended): the front end is busy again.
    pub(crate) fn online_lobby_exit(&mut self) {
        self.online_play.lobby = false;
        self.online_play.lobby_countdown = None;
    }

    /// Whether the player is on one of the lobby's screens in the front end, with no world loaded: the room's race may
    /// be loaded from here. Today the LAN tab's online screen stands for the lobby; the Game Room (#749) and the LAN
    /// Lobby list (#747) add their own screens here.
    pub(crate) fn online_lobby_screen(&self) -> bool {
        self.online_play.lobby
            && self.online_play.stage == Stage::None
            && self.sim.drive.is_none()
            && self.sim.paused_race.is_none()
            && matches!(self.mode, Mode::Menu(Menu::LanOnline(_) | Menu::LanRoom(_)))
    }

    /// Host: sets up or edits the lobby's game (the Game Room's settings). Sent as Create Game's is (#747): at once
    /// when the room names this game the host, else on the tick it does.
    #[allow(dead_code, reason = "the Game Room (#749/#750) calls it; until then only the tests do")]
    pub(crate) fn online_lobby_stage(&mut self, setup: LobbySetup) {
        if !self.online_play.net.as_ref().is_some_and(|n| n.stage_lobby(setup.clone())) {
            self.online_play.lobby_setup = Some(setup);
        }
    }

    /// This player's Ready mark (the Game Room's Ready / Cancel Ready).
    pub(crate) fn online_lobby_ready(&mut self, ready: bool) {
        if let Some(n) = self.online_play.net.as_ref() {
            n.set_ready(ready);
        }
    }

    /// **The Game Room's Start (#749/#750 call this).** The host starts the staged race: the server checks that every
    /// other player is ready, counts its countdown down, then loads the race for the ready players; this game loads it
    /// from the lobby's screen (`online_begin_race`). A refusal comes back as a notice (`NotAllReady`,
    /// `CountdownRunning`, `NotHost`).
    pub(crate) fn online_lobby_start(&mut self) {
        if let Some(n) = self.online_play.net.as_ref() {
            n.lobby_start();
        }
    }

    /// The lobby's countdown now (`None` when none runs).
    pub(crate) fn online_lobby_countdown(&self) -> Option<LobbyCountdown> {
        self.online_play.lobby_countdown
    }

    /// Once per simulation tick (`online_net_tick`): the room's Start countdown followed on the tick clock. A new
    /// countdown number starts it; it is released on the first tick whose server time is at or after its end; a cancel
    /// (the room idle without it) ends it at once.
    pub(crate) fn online_lobby_tick(&mut self) {
        let room = self.online_play.net.as_ref().and_then(|n| n.room.as_ref());
        let in_room =
            room.and_then(|r| r.lobby.as_ref()).and_then(|l| l.countdown).map(|c| (c.number, c.release_us(), c.ticks));
        // The server ends the countdown on its own tick and loads the race at once: the room state that drops it can
        // come before this game's tick reaches the end, so a countdown the room ended by loading its race (not a
        // cancel, which leaves the room idle) is run out here on the ticks.
        let racing = room.is_some_and(|r| r.race != ob_net_proto::RacePhase::Idle);
        let (number, release_us, ticks) = match (in_room, self.online_play.lobby_countdown) {
            (Some(c), _) => c,
            (None, Some(cd)) if !cd.released && racing => (cd.number, cd.release_us, 0),
            _ => {
                self.online_play.lobby_countdown = None;
                return;
            }
        };
        let now = self.online_tick_time_us();
        let mut cd = match self.online_play.lobby_countdown {
            Some(cd) if cd.number == number => cd,
            _ => LobbyCountdown { number, release_us, ticks_left: u32::from(ticks), released: false },
        };
        cd.release_us = release_us;
        if !cd.released {
            let left_us = release_us.saturating_sub(now);
            cd.ticks_left = left_us.div_ceil(ticks_us(1).max(1)) as u32;
            cd.released = now >= release_us;
        }
        self.online_play.lobby_countdown = Some(cd);
    }

    /// **The race-end hook.** Every end of the room's race in this game (a finish reported, did not finish, the race
    /// cancelled, a load that failed) comes here once. A race from the lobby that this player finished or is out of
    /// waits on the race for the room's results ("Waiting for final race results...", the original's), which open
    /// Event Results (#752, [`Game::online_lobby_results`]); a cancelled or failed one goes back to the lobby
    /// ([`Game::online_lobby_home`]). A race from free roam goes back to free roam, as before.
    pub(crate) fn online_after_race(&mut self) {
        if !self.online_play.from_lobby {
            self.online_back_to_roam();
        } else if !matches!(self.online_play.stage, Stage::Finished { .. } | Stage::DidNotFinish) {
            self.online_play.from_lobby = false;
            self.online_lobby_home();
        }
    }

    /// A lobby race this player finished (or is out of) and still stands on: the room's results open Event Results.
    pub(crate) fn online_lobby_waits_for_results(&self) -> bool {
        self.online_play.from_lobby
            && matches!(self.online_play.stage, Stage::Finished { .. } | Stage::DidNotFinish)
            && self.sim.drive.is_some()
    }

    /// The room's results of the lobby race came: the race is over for this game, its world goes, and the original's
    /// Event Results opens (`lobby_results_open`, #752) with the racers and the players that sat it out. Continue there
    /// leaves for the LAN lobby. The race world is not kept behind the screen (it is drawn on black, as #752's shots).
    pub(crate) fn online_lobby_results(&mut self, lines: Vec<crate::online_net::ResultLine>) {
        self.online_play.stage = Stage::None;
        self.online_play.from_lobby = false;
        self.online_end_race();
        self.online_play.back_to = None;
        self.drop_drive();
        self.sim.paused_race = None;
        let sat_out = std::mem::take(&mut self.online_play.sat_out_lines);
        let now = self.now();
        self.lobby_results_open(&lines, &sat_out, now);
        self.online_play.results = Some((lines, std::time::Instant::now()));
        if let Some(n) = self.online_play.net.as_mut() {
            n.bump_epoch();
        }
    }

    /// Back to the lobby after a race that was cancelled or did not load: the race and its world go, the car of the
    /// lobby stays (`quick.car`), the session is left and the LAN Lobby opens with the reason on its list, as the
    /// original's Quit to LAN Main Menu and a lost connection end at the LAN Lobby (docs/notes/front-end/
    /// lan-online-flow.md, screen 8; that a cancel ends there too is **inferred**). A race that ran to its results
    /// leaves the room for the LAN Lobby from Event Results instead (#752, observed).
    pub(crate) fn online_lobby_home(&mut self) {
        self.online_end_race();
        self.online_play.back_to = None;
        self.drop_drive();
        self.sim.paused_race = None;
        let notice = self.online_play.notice().map(str::to_string);
        if self.infinity_holds_room() {
            // The room may be racing on without this game (its load failed): it is told at the go time.
            let net = self.online_play.net.as_mut();
            self.online_play.left_unsaid = net.is_some_and(|n| {
                n.bump_epoch();
                n.racing()
            });
            self.infinity_after_race(notice);
            return;
        }
        self.online_session_leave();
        let now = self.now();
        self.mode = self.lan_lobby_open(now);
        if let (Some(n), Mode::Menu(Menu::LanLobby(l))) = (notice, &mut self.mode) {
            l.notice = Some(n);
        }
    }

    /// The Waiting panel's rows (UI_OLPreRaceStart, observed: NAME, Car, Status): every racer of the race in grid
    /// order, from the room state the server keeps (`LobbyState::Loading` is loading; loaded, counting down or driving
    /// is ready); a racer no longer in the room has left.
    pub(crate) fn online_waiting_rows(&self) -> Vec<WaitingRow> {
        let Some(n) = self.online_play.net.as_ref() else { return Vec::new() };
        let room = n.room.as_ref();
        self.online_play
            .racers()
            .iter()
            .enumerate()
            .map(|(slot, &id)| {
                let p = room.and_then(|r| r.players.iter().find(|p| p.id == id));
                let status = match p.map(|p| p.state) {
                    None => WaitStatus::Left,
                    Some(LobbyState::Loading) => WaitStatus::Loading,
                    Some(_) => WaitStatus::Ready,
                };
                let car = p
                    .and_then(|p| self.game_data.car_types.get(usize::from(p.profile.car)))
                    .map(|t| t.name.clone())
                    .unwrap_or_default();
                WaitingRow { number: slot as u8 + 1, name: n.name_of(id), car, status }
            })
            .collect()
    }

    /// The Waiting panel over the held grid of a lobby race (observed in the original: a panel titled "Waiting" with
    /// the columns NAME, Car and Status, a row per racer, until the race starts; the package's own source was not
    /// found, docs/notes/front-end/lan-online-flow.md screen 7, so its look is drawn here after the observed frame,
    /// inferred). Placed on the 4:3 canvas, centred, so it holds at every size and aspect.
    pub(crate) fn online_waiting_quads(&self, out: &mut Vec<Quad>) {
        let p = &self.online_play;
        if !(p.from_lobby && p.holds_race() && matches!(self.mode, Mode::Race(_))) {
            return;
        }
        let Some(font) = self.game_data.assets.fonts.values().find(|f| f.name.contains("tt21i")) else { return };
        const TITLE: [f32; 4] = [0.75, 0.95, 0.3, 0.95];
        const TEXT: [f32; 4] = [1.0, 1.0, 1.0, 0.9];
        const FRAME: [f32; 4] = [0.75, 0.9, 0.55, 0.8];
        const FILL: [f32; 4] = [0.0, 0.0, 0.0, 0.55];
        const BAND: [f32; 4] = [0.15, 0.15, 0.15, 0.6];
        let rect = |a: Vec2, b: Vec2, color: [f32; 4], z: f32, out: &mut Vec<Quad>| {
            out.push(Quad {
                texture: None,
                rect: [a, b],
                uv: [Vec2::ZERO, Vec2::ONE],
                color,
                z,
                angle: 0.0,
                place: Place::CENTRE,
            });
        };
        // The panel: 25..615 x 50..430 of the 640x480 canvas, a 1.5 px frame, the header band.
        let (a, b) = (Vec2::new(25.0, 50.0), Vec2::new(615.0, 430.0));
        let w = 1.5;
        rect(a, b, FILL, 2.0, out);
        rect(a, Vec2::new(b.x, a.y + w), FRAME, 1.0, out);
        rect(Vec2::new(a.x, b.y - w), b, FRAME, 1.0, out);
        rect(a, Vec2::new(a.x + w, b.y), FRAME, 1.0, out);
        rect(Vec2::new(b.x - w, a.y), b, FRAME, 1.0, out);
        rect(Vec2::new(a.x + 10.0, 88.0), Vec2::new(b.x - 10.0, 128.0), BAND, 1.5, out);
        let assets = &self.game_data.assets;
        let text = |s: &str, x: f32, y: f32, color: [f32; 4], out: &mut Vec<Quad>| {
            let first = out.len();
            text_quads(assets, font, s, 0, Vec2::splat(0.55), Vec2::new(x, y), color, 0.0, out);
            for q in &mut out[first..] {
                q.place = Place::CENTRE;
            }
        };
        text("Waiting", 35.0, 60.0, TITLE, out);
        let (num, name, car, status) = (50.0, 85.0, 370.0, 495.0);
        text("NAME", name, 100.0, TEXT, out);
        text("Car", car, 100.0, TEXT, out);
        text("Status", status, 100.0, TEXT, out);
        for (i, r) in self.online_waiting_rows().iter().enumerate() {
            let y = 150.0 + 40.0 * i as f32;
            text(&r.number.to_string(), num, y, TEXT, out);
            text(&r.name, name, y, TEXT, out);
            text(&r.car, car, y, TEXT, out);
            text(r.status.words(), status, y, TEXT, out);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_countdown_shows_whole_seconds_rounded_up() {
        let c = |t| LobbyCountdown { number: 1, release_us: 0, ticks_left: t, released: t == 0 };
        assert_eq!(
            (c(300).seconds(), c(241).seconds(), c(240).seconds(), c(1).seconds(), c(0).seconds()),
            (5, 5, 4, 1, 0)
        );
    }

    #[test]
    fn without_a_net_the_lobby_stays_shut() {
        let p = crate::online_race::OnlinePlay::default();
        assert!(!p.lobby && !p.from_lobby && p.lobby_countdown.is_none());
    }
}
