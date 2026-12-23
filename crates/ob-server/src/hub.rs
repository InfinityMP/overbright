//! The Hub: the server's rules as a state machine.

use crate::outbox::{PoseRoute, Relay};
use crate::race::ActiveRace;
use ob_net_proto::*;
use std::collections::{BTreeMap, HashMap};

/// One connection, as the transport numbers it.
pub type ConnId = u64;

/// What the Hub wants done.
#[derive(Clone, Debug, PartialEq)]
pub enum Out {
    Control(ConnId, ServerMsg),
    Datagram(ConnId, DatagramDown),
    /// Close this connection (after the control messages before it were written).
    Close(ConnId),
}

/// What the server knows about one track.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TrackRules {
    /// One lap's route length in metres.
    pub length_m: u32,
    /// The track runs both ways.
    pub reversible: bool,
    /// The race modes the track runs: bit `mode as u8` of [`RaceMode`] ([`TrackRules::modes_of`] makes it from the
    /// game's track table; [`ALL_MODES`] for a table that does not say).
    pub modes: u8,
}

/// Every [`RaceMode`]'s bit in [`TrackRules::modes`].
pub const ALL_MODES: u8 = (1 << 6) - 1;

/// The native race type (g_RaceOptions +0x00) a mode runs as: 0 Circuit, 1 Sprint, 2 Drag, 3 Drift, 4 URL, 10
/// Street X (the Quick Race mode select, `ob_menus::frontend::quick_race::race_type`).
pub fn native_race_type(mode: RaceMode) -> usize {
    match mode {
        RaceMode::Circuit => 0,
        RaceMode::Sprint => 1,
        RaceMode::Drag => 2,
        RaceMode::Drift => 3,
        RaceMode::Url => 4,
        RaceMode::StreetX => 10,
    }
}

/// A mode's bit in [`TrackRules::modes`].
pub fn mode_bit(mode: RaceMode) -> u8 {
    1 << mode as u8
}

impl TrackRules {
    /// The modes bits of a track of the game's table: the modes whose native race type the track's flags give it
    /// (`runs`: `ob_map`'s `Track::runs_race_type`, the Quick Race list's test 0x4987C0), none for a track the
    /// Quick Race lists hide (+0x88).
    pub fn modes_of(hidden: bool, runs: impl Fn(usize) -> bool) -> u8 {
        if hidden {
            return 0;
        }
        [RaceMode::Sprint, RaceMode::Circuit, RaceMode::Url, RaceMode::StreetX, RaceMode::Drag, RaceMode::Drift]
            .into_iter()
            .filter(|&m| runs(native_race_type(m)))
            .fold(0, |bits, m| bits | mode_bit(m))
    }
}

/// The tracks a server has data for, by the game's track number.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TrackTable(pub BTreeMap<u32, TrackRules>);

impl TrackTable {
    /// A lap cannot be faster than this many metres per second of route: 120 m/s (432 km/h, above any car's top
    /// speed with nitrous), doubled so that a shortcut off the route does not refuse an honest lap.
    pub const FASTEST_LAP_MPS: u32 = 240;

    /// The shortest believable time for this race: laps times the track's minimum lap time. `None` for an unknown
    /// track and for score-ranked modes.
    pub fn min_race_ms(&self, setup: &RaceSetup) -> Option<u32> {
        if setup.mode.scoring() != Scoring::Time {
            return None;
        }
        let lap = u64::from(self.0.get(&setup.track)?.length_m) * 1000 / u64::from(Self::FASTEST_LAP_MPS);
        Some((lap * u64::from(setup.laps)).min(u64::from(u32::MAX)) as u32)
    }

    /// Whether this table's game can run the race: the track is in it ([`ErrorCode::TrackNotInstalled`]), it runs
    /// the mode ([`ErrorCode::TrackNotForMode`]) and, for the reverse option, both ways ([`ErrorCode::BadRace`]). A
    /// game receiving a staged race checks it with its own table the same way.
    pub fn check(&self, setup: &RaceSetup) -> Result<(), ErrorCode> {
        let t = self.0.get(&setup.track).ok_or(ErrorCode::TrackNotInstalled)?;
        if t.modes & mode_bit(setup.mode) == 0 {
            return Err(ErrorCode::TrackNotForMode);
        }
        if setup.options & race_options::REVERSE != 0 && !t.reversible {
            return Err(ErrorCode::BadRace);
        }
        Ok(())
    }
}

/// The default `ServerConfig::max_score_per_s`: the DRIFT trick's points (120 per unit of rate, GLOBALB trick table
/// entry 0) at its top multiplier (5) with every wheel off the road (the off-road factor, up to 4), at 60 m/s with the
/// car 1 rad sideways: the rate is (speed / 8.3333) squared times the slip (0x56C950), 51.84 at those values.
/// 120 x 5 x 4 x 51.84 = 124,416, rounded up. An honest game peaks far below it (about 3,000 a second at level 5 on
/// the road); a test in the game ties this number to the table.
pub const DEFAULT_MAX_SCORE_PER_S: u32 = 125_000;

/// A new player at the door, as a [`Gate`] sees them.
#[derive(Clone, Copy, Debug)]
pub struct GateAsk<'a> {
    /// The hello's build string: the version, then what the client added to prove who it is.
    pub build: &'a str,
    /// The name asked for.
    pub name: &'a str,
    /// The room part of the code the host gives out now (its bits), once known.
    pub room: Option<u32>,
}

/// What a [`Gate`] asks: `Err` turns the player away with these words.
type GateCheck = dyn Fn(&GateAsk<'_>) -> Result<(), String> + Send + Sync;

/// Who may come in as a new player, beyond knowing the room code: a host whose players have accounts checks each one
/// here. With a gate a name is the player's for the whole stay (it cannot be changed, and a slot is only taken back
/// under its own name). It is called between messages, so it must answer at once.
#[derive(Clone)]
pub struct Gate(std::sync::Arc<GateCheck>);

impl Gate {
    pub fn new(check: impl Fn(&GateAsk<'_>) -> Result<(), String> + Send + Sync + 'static) -> Self {
        Gate(std::sync::Arc::new(check))
    }
}

impl std::fmt::Debug for Gate {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Gate")
    }
}

/// The limits and timings. [`ServerConfig::default`] is what `ob-server` runs with.
#[derive(Clone, Debug)]
pub struct ServerConfig {
    pub max_players: usize,
    pub max_rooms: usize,
    pub room_capacity: usize,
    /// Most poses per second the server takes from one client (the hello tells the clients).
    pub pose_hz: u8,
    /// Control messages per second a client may send (with a burst of twice that).
    pub control_per_sec: f64,
    /// Malformed messages tolerated before the client is removed.
    pub max_strikes: u32,
    /// Messages dropped for the rate limit tolerated before the client is removed.
    pub max_overflow: u32,
    /// The step budget of a joiner: how long each step of a join (QUIC handshake, the code's proof, the hello, the join)
    /// may take before the next one is done. Every completed step starts a fresh budget, which also grows by 8 round
    /// trips of the joiner's measured link, so a slow link is not cut off while it keeps making progress and a joiner
    /// that stalls is dropped after about this long. Default 5 s.
    pub hello_timeout_us: u64,
    /// The whole join, from the first packet to being in the room, however well the steps go (so a joiner cannot
    /// keep a slot by progressing a little at a time). Default 30 s.
    pub join_cap_us: u64,
    /// The countdown from "everyone is ready" to go. A game holds its loaded race and plays the start scene and the
    /// countdown (about 11 s for a sprint) so that the green falls on the go time; a shorter countdown leaves no room
    /// for that and the race starts late. Default 14 s.
    pub countdown_us: u64,
    /// How long the racers get to load the sprint.
    pub load_timeout_us: u64,
    /// After the first finish, how long the others get.
    pub straggler_timeout_us: u64,
    /// The longest race.
    pub race_max_us: u64,
    /// The shortest finish time believed, whatever the track.
    pub min_race_ms: u32,
    /// The track data this server has (a game that hosts has its own copy of the game data). With it the server also
    /// refuses a time under laps times the track's minimum lap time, and a track it does not know. `None` (a
    /// standalone `ob-server` until it reads the operator's copy, #729) leaves only the `min_race_ms` check.
    pub tracks: Option<TrackTable>,
    /// How far past the time since go a finish time may reach: the start offset between a client's race clock and the
    /// server's go time (clock sync error, the tick the race was released on) and the network delay.
    pub finish_tolerance_ms: u32,
    /// Extra allowance in parts per thousand of the time since go, for a client clock that runs fast.
    pub finish_drift_permille: u32,
    /// How long a dropped player may take its slot back.
    pub resume_grace_us: u64,
    /// Quick-chat phrases per `say_window_us`.
    pub say_burst: u32,
    pub say_window_us: u64,
    /// Plausibility (#724): the fastest speed believed, in metres per second (a claim above it, or ground covered
    /// faster than it). Far above any car with nitrous (the lap floor above assumes 120).
    pub max_speed_mps: f32,
    /// Plausibility: metres a pose may be ahead of what `max_speed_mps` allows (jitter, a burst after a stall).
    pub jump_slack_m: f32,
    /// Plausibility: how often the reference position moves forward while racing.
    pub watch_window_us: u64,
    /// Plausibility: resets a racer may announce in one race.
    pub max_resets: u32,
    /// Flags (one per incident, at most one per `flag_cooldown_us`) in one stay in a room before the player is
    /// removed from it.
    pub max_flags: u32,
    pub flag_cooldown_us: u64,
    /// With track data: a finish needs at least this part per thousand of laps times the route length driven, as the
    /// positions showed it (inferred: half; a shortcut or a reset takes some off).
    pub progress_permille: u32,
    /// Drift (#726): the most score a racer may report per second since the go: the fastest the original's scoring
    /// can grow with a margin (docs/developing/ob-server.md, "Drift scores"). A reported score above this times the
    /// time since go (plus the same start offset and clock allowance a time gets) is refused as a forged finish.
    pub max_score_per_s: u32,
    /// Prepare the host's handover (#718): name a reachable successor, have its key made in advance and announced to
    /// every player, and pass it the meeting server's handover token. A game that hosts turns this on (the session
    /// must outlive it); a standalone `ob-server` stays up and leaves it off (the default).
    pub prepare_handover: bool,
    /// Who may come in ([`Gate`]); `None` (the default): whoever knows the room code, under any free name.
    pub gate: Option<Gate>,
    /// The host's Start counts down this many 1/60 s ticks before the room loads the race (1 to
    /// `limits::MAX_COUNTDOWN_TICKS`). Default 300 (5 s).
    pub lobby_countdown_ticks: u16,
    /// Lobby messages (`StageSetup`, `SetReady`, `Start`, and the room states of `SetActivity` changes) a player may
    /// send per `lobby_window_us`: each one makes a room state for everybody in the room, so a player toggling ready
    /// or flipping screens cannot flood the others.
    pub lobby_burst: u32,
    pub lobby_window_us: u64,
    /// The server's name as the server-info query (#758) says it, when the operator sets one: native-font text of at
    /// most `limits::ROOM_CHARS` characters (a name that is not is not told). Default none.
    pub name: Option<String>,
    /// Answer the server-info query and offer its feature bit (`features::SERVER_QUERY`). Default on.
    pub server_query: bool,
    /// Offer typed chat ([`features::CHAT`]); `ob-server --no-chat` turns it off.
    pub chat: bool,
    /// Chat lines a player may send per `chat_window_us` (its own allowance, beside the lobby's).
    pub chat_burst: u32,
    pub chat_window_us: u64,
    /// Tuned-car looks ([`ClientMsg::SetLook`], #791) a player may send per `look_window_us` (its own allowance): each
    /// one is told to the whole room, so a player flipping parts in a shop cannot flood the others. Past it the
    /// newest look waits for the allowance.
    pub look_burst: u32,
    pub look_window_us: u64,
    /// Keys the operator banned from chat, by fingerprint (`ob_net::player_key::fingerprint_of`).
    pub chat_bans: Vec<String>,
    /// Typed chat lines one shared world instance relays per second, whoever sends them (#761): a world has many more
    /// players than a room, so the instance holds a burst of four seconds' worth and refuses the rest as `TooFast`.
    pub world_chat_per_sec: u32,
    /// Reports to the operator (#761, `report.rs`): off unless the operator names a file or an address.
    pub reports: crate::report::ReportConfig,
    /// Game rooms (version 5, #762, [`features::GAME_ROOMS`]): hosts create lobby games here with a join code this
    /// server makes and resolves, and the server lists its games. Off by default (a game that hosts runs its one room);
    /// `ob-server --game-rooms` turns it on.
    pub game_rooms: bool,
    /// The limits of game rooms (code guessing, creation floods, lists, rooms per address).
    pub game_limits: crate::games::GameLimits,
    /// Bandwidth per player (#763): bytes a connection may send per second (every control message and datagram its
    /// own rate limit took, at its size on the wire), and the burst it may save up. A message past the allowance is
    /// dropped and counts as an overflow ([`ServerConfig::max_overflow`] of them close the connection). What the server
    /// sends a player is the others' relayed traffic, so it is held by their allowances and the room's capacity. The
    /// default (8 KiB/s, a burst of 16 KiB) is three times an honest game's traffic (30 poses a second of about 80
    /// bytes and two clock pings: under 2.6 kB/s). The per-message limits alone let through about 7 kB/s (the longest chat
    /// lines at the control rate beside the poses); an operator who wants that held sets the allowance lower.
    pub player_bytes_per_sec: u32,
    pub player_burst_bytes: u32,
    /// The longest control message the server takes (#763), in bytes without the frame header: at most
    /// [`MAX_CONTROL`] (the protocol's cap) and at least [`MIN_MESSAGE_CAP`] (the longest message a game sends fits).
    /// A longer one is a malformed message (a strike). Datagrams keep the protocol's [`MAX_DATAGRAM`].
    pub max_message: usize,
    /// A connection the server hears nothing from for this long is closed (#763), whether it is in a room or was taken
    /// out of one: a game sends clock pings twice a second all along, so only a client that holds a place without
    /// playing gets here. 0: off (the default; a game that hosts keeps its players however quiet). `ob-server` runs
    /// with 60 s.
    pub idle_timeout_us: u64,
    /// How long the server waits for a connection it closes to take the last bytes (a kick notice, a refusal) before it
    /// closes it hard. Tests that run the server and its clients in one process on a loaded machine give it seconds.
    pub close_wait_us: u64,
    /// How long the server lets a closing connection's reader take what it was sent after the connection has
    /// acknowledged it, before it closes the connection (an acknowledged stream is lost when the close arrives before the
    /// reader has taken it). Default 100 ms (measured in `refusal_delivered`: the refusal reaches a client that reads late, and the
    /// server's stop and its refusals take that much longer at most); 0: at once. Tests with both ends in one process
    /// give it more.
    pub close_linger_us: u64,
    /// Run the shared world (#759, [`features::WORLD`]): free roam with no host, in instances. A game that hosts has
    /// none (default off); `ob-server --world` runs one.
    pub world: bool,
    /// Players one world instance takes (`ob-server --world-capacity`). No fixed cap in the project; the protocol
    /// carries it as a `u16`. Default 64.
    pub world_capacity: usize,
    /// World instances the server runs at most (`ob-server --world-instances`): when every one is full, the server is
    /// full for world joiners. Default 4. The server's `max_players` counts world players too
    /// ([`ServerConfig::fit_world_players`]).
    pub world_instances: usize,
    /// Interest management in the shared world (#770): how often a player gets far players' poses and its cap.
    pub interest: crate::interest::InterestLimits,
    /// How long a relayed pose may wait in the server's outbox to leave with others for the same player in one
    /// datagram (#795), microseconds; 0: none waits. Only cars past the shared world's far radius wait
    /// ([`crate::outbox::PoseRoute`]). `ob-server --pose-batch-ms`.
    pub pose_batch_us: u64,
    /// Offer compact poses ([`features::COMPACT_POSE`], #795). On; off it is a 0.16 server to every game (the tests' way
    /// to stand one in).
    pub compact_poses: bool,
    /// How rooms and world instances share their traffic (#864, [`features::TRAFFIC`]): `Shared` by default, `Ghost`
    /// (shared cars pass through the players that do not run them), or `Local` (every game its own traffic, as
    /// offline). `ob-server --traffic shared|ghost|local`.
    pub traffic: TrafficMode,
    /// Shared traffic's distances, cadences and allowances.
    pub traffic_limits: crate::traffic::TrafficLimits,
    /// The Server Lobby (#772, [`features::HUB`]): presence, the pushed list of lobby games and invites. Off by
    /// default; `ob-server --hub` turns it on.
    pub hub: bool,
    /// The Server Lobby's limits (pushes, invites).
    pub hub_limits: crate::presence::HubLimits,
    /// Test server (#783): the builds (the hello's build string) this server takes. Empty: any build of its protocol
    /// version. A build not named is refused at the hello with the builds wanted, in words.
    pub accept_builds: Vec<String>,
    /// Test server (#783): a text file read when the server stops; its first line is the notice every connected player's
    /// game shows as the reason it was disconnected (a wipe's "reset" notice). Missing or empty: the usual "the server
    /// stopped".
    pub reset_notice_file: Option<std::path::PathBuf>,
    /// The server's car table (#760, `trust.rs`): the cars a player may drive and each car's top speed, from the
    /// operator's copy of the game (`--game-dir`). `None`: every car number is taken and the poses are held to
    /// `max_speed_mps`.
    pub cars: Option<crate::trust::CarTable>,
    /// Keys banned from the whole server by fingerprint (`ob-server --ban`; the ban file adds to them, #760).
    pub bans: Vec<String>,
    /// Words a player name may not contain (`ob-server --name-filter`, #760), as `trust::parse_name_filter` makes
    /// them. Empty: no filter (the default).
    pub name_filter: Vec<String>,
    /// How long a shared-world player has to prove its key after the join (#760): without one an operator's ban could
    /// not hold. 0: no key needed. Default 10 s.
    pub world_key_wait_us: u64,
    /// How long an operator's kick bars the key from the server (#760). Default 10 minutes.
    pub kick_bar_us: u64,
    /// How long a player taken out of the shared world for flagged poses is barred from it, by name and key (#760).
    /// Default 10 minutes.
    pub world_bar_us: u64,
    /// Resets (pose epochs) a world player may make in a burst; they come back at this many a minute (#760).
    pub world_reset_burst: u32,
    /// The operator's ban file (`ob-server --ban-file`, #760, `trust::Moderation`): read at the start and again
    /// within a few seconds of every change. A file that does not read keeps the last list in force.
    pub ban_file: Option<std::path::PathBuf>,
    /// The lines of `chat-ban-file` (#1079): each fingerprint read from it and its line, so the admin's lists name the
    /// file (`chat_bans` holds them too; a chat ban not here came from the command line).
    pub chat_ban_lines: Vec<(String, u32)>,
    /// Player challenges (version 6, #778, [`features::CHALLENGES`]): a player challenges another of its room or world
    /// instance to a two-player race. Default on (a game that hosts takes them too); `ob-server --no-challenges` turns
    /// it off.
    pub challenges: bool,
    /// How long a challenge waits for its answer before it expires. Default 20 s.
    pub challenge_expiry_us: u64,
    /// A challenge race's result counts only when the server saw both cars race: from each racer, while the race ran,
    /// at least this many poses (taken by the pose rate limit, so the same at any frame rate; default 30, one second
    /// at the default pose rate) ...
    pub challenge_seen_poses: u32,
    /// ... over at least this long (from the first to the last of them; default 5 s, or the racer's whole race when it
    /// was shorter, a drag) ...
    pub challenge_seen_us: u64,
    /// ... covering at least this many metres of checked positions (default 100).
    pub challenge_seen_m: f32,
}

/// The lowest [`ServerConfig::max_message`]: the longest control message a game sends (a hello with the longest build
/// text, a chat line of the most characters, a reach report of the most addresses) fits in it with room to spare.
pub const MIN_MESSAGE_CAP: usize = 1024;

/// The lowest [`ServerConfig::player_bytes_per_sec`] `ob-server` takes: an honest game's traffic at its peak (poses at
/// the server's rate, its clock pings, a lobby's messages) with room to spare.
pub const MIN_PLAYER_BYTES_PER_SEC: u32 = 4 * 1024;

impl ServerConfig {
    /// Test server (#783): `None` when `build` may play here, otherwise the words the refused game shows. They name the
    /// builds wanted (and the refused game's own when it is plain text), within the refusal's 120 characters.
    pub fn build_refusal(&self, build: &str) -> Option<String> {
        if self.accept_builds.is_empty() || self.accept_builds.iter().any(|b| b == build) {
            return None;
        }
        let wanted = self.accept_builds.join(" or ");
        let mut candidates = vec![
            format!("This test server takes only build {wanted} (this game is {build}): install that build."),
            format!("This test server takes only build {wanted}: install that build."),
            "This test server takes only the builds in the testers' note: install one.".to_string(),
        ];
        candidates.retain(|t| ServerMsg::Refused(RefuseReason::Other(t.clone())).validate().is_ok());
        Some(candidates.swap_remove(0))
    }

    /// Test server (#783): the notice a wipe left for the players (the first line of the notice file), if it is text the
    /// game may show; cut to the refusal text's length.
    pub fn reset_notice(&self) -> Option<String> {
        let text = std::fs::read_to_string(self.reset_notice_file.as_ref()?).ok()?;
        let line: String = text.lines().next()?.trim().chars().take(ob_net_proto::limits::TEXT_CHARS).collect();
        let t = line.trim().to_string();
        (!t.is_empty() && ServerMsg::Kicked(KickReason::Other(t.clone())).validate().is_ok()).then_some(t)
    }

    /// The features a server with this configuration offers: its hello and the server-info query's answer say them.
    pub fn offered_features(&self) -> u32 {
        let mut bits = features::THIS_BUILD;
        if !self.compact_poses {
            bits &= !features::COMPACT_POSE;
        }
        if !self.chat {
            bits &= !features::CHAT;
        }
        // Report only where the operator named a place for reports, and only with chat to report (#761).
        if !self.chat || !self.reports.on() {
            bits &= !features::REPORT;
        }
        if !self.server_query {
            bits &= !features::SERVER_QUERY;
        }
        if !self.game_rooms {
            bits &= !features::GAME_ROOMS;
        }
        if !self.world {
            bits &= !features::WORLD;
        }
        if !self.hub {
            bits &= !features::HUB;
        }
        if !self.challenges {
            bits &= !features::CHALLENGES;
        }
        bits
    }

    /// The world players the server holds when every instance is full (`world_capacity` x `world_instances`; 0 with
    /// no world).
    pub fn world_seats(&self) -> usize {
        if self.world { self.world_capacity.saturating_mul(self.world_instances) } else { 0 }
    }

    /// Makes `max_players` (which counts world and room players together) fit the world (#793): an operator who did
    /// not give `--max-players` gets the default rooms' 64 plus every world seat, so a full instance can always send a
    /// new player to the next one. A `--max-players` the operator gave is kept; when it leaves world seats unusable
    /// the returned line says so (the program prints it).
    pub fn fit_world_players(&mut self, max_players_given: bool) -> Option<String> {
        let seats = self.world_seats();
        if seats == 0 {
            return None;
        }
        if !max_players_given {
            self.max_players = self.max_players.max(Self::default().max_players.saturating_add(seats));
            return None;
        }
        (self.max_players < seats).then(|| {
            format!(
                "--max-players {} is below the world's {} seats ({} instances of {}): the server is full before the last \
                 instances are",
                self.max_players, seats, self.world_instances, self.world_capacity
            )
        })
    }
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            max_players: 64,
            max_rooms: 16,
            room_capacity: 8,
            pose_hz: 30,
            control_per_sec: 15.0,
            max_strikes: 8,
            max_overflow: 60,
            hello_timeout_us: 5_000_000,
            join_cap_us: 30_000_000,
            countdown_us: 14_000_000,
            load_timeout_us: 30_000_000,
            straggler_timeout_us: 30_000_000,
            race_max_us: 15 * 60 * 1_000_000,
            min_race_ms: 1000,
            tracks: None,
            finish_tolerance_ms: 2500,
            finish_drift_permille: 20,
            resume_grace_us: 30_000_000,
            say_burst: 4,
            say_window_us: 5_000_000,
            max_speed_mps: 150.0,
            jump_slack_m: 30.0,
            watch_window_us: 1_000_000,
            max_resets: 10,
            max_flags: 3,
            flag_cooldown_us: 1_000_000,
            progress_permille: 500,
            max_score_per_s: DEFAULT_MAX_SCORE_PER_S,
            prepare_handover: false,
            gate: None,
            lobby_countdown_ticks: 300,
            lobby_burst: 8,
            lobby_window_us: 4_000_000,
            name: None,
            server_query: true,
            chat: true,
            chat_burst: 4,
            chat_window_us: 8_000_000,
            look_burst: 3,
            look_window_us: 10_000_000,
            chat_bans: Vec::new(),
            world_chat_per_sec: 2,
            reports: crate::report::ReportConfig::default(),
            game_rooms: false,
            game_limits: crate::games::GameLimits::default(),
            player_bytes_per_sec: 8 * 1024,
            player_burst_bytes: 16 * 1024,
            max_message: MAX_CONTROL,
            idle_timeout_us: 0,
            close_wait_us: 500_000,
            close_linger_us: 100_000,
            world: false,
            world_capacity: 64,
            world_instances: 4,
            interest: crate::interest::InterestLimits::default(),
            pose_batch_us: 20_000,
            compact_poses: true,
            traffic: TrafficMode::Shared,
            traffic_limits: crate::traffic::TrafficLimits::default(),
            hub: false,
            hub_limits: crate::presence::HubLimits::default(),
            accept_builds: Vec::new(),
            reset_notice_file: None,
            cars: None,
            bans: Vec::new(),
            name_filter: Vec::new(),
            world_key_wait_us: 10_000_000,
            kick_bar_us: 600_000_000,
            world_bar_us: 600_000_000,
            world_reset_burst: 10,
            ban_file: None,
            chat_ban_lines: Vec::new(),
            challenges: true,
            challenge_expiry_us: 20_000_000,
            challenge_seen_poses: 30,
            challenge_seen_us: 5_000_000,
            challenge_seen_m: 100.0,
        }
    }
}

/// A token bucket in microseconds.
#[derive(Clone, Debug)]
pub(crate) struct Bucket {
    tokens: f64,
    cap: f64,
    per_us: f64,
    last: u64,
}

impl Bucket {
    pub fn new(cap: f64, per_sec: f64, now: u64) -> Self {
        Self { tokens: cap, cap, per_us: per_sec / 1e6, last: now }
    }
    /// Whether a token is there now, without taking it.
    pub fn peek(&mut self, now: u64) -> bool {
        let dt = now.saturating_sub(self.last) as f64;
        self.last = self.last.max(now);
        self.tokens = (self.tokens + dt * self.per_us).min(self.cap);
        self.tokens >= 1.0
    }
    pub fn take(&mut self, now: u64) -> bool {
        self.take_n(1.0, now)
    }
    /// Takes `n` tokens if they are all there.
    pub fn take_n(&mut self, n: f64, now: u64) -> bool {
        let dt = now.saturating_sub(self.last) as f64;
        self.last = self.last.max(now);
        self.tokens = (self.tokens + dt * self.per_us).min(self.cap);
        if self.tokens >= n {
            self.tokens -= n;
            true
        } else {
            false
        }
    }
}

impl Player {
    /// How a pose travels to this player: compact when its join took the bit and the server offers it.
    pub(crate) fn pose_route(&self, can_wait: bool) -> PoseRoute {
        PoseRoute { compact: self.features & features::COMPACT_POSE != 0, can_wait }
    }
}

/// What one connection sent the server and what of it was dropped for the bandwidth allowance (#763).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Traffic {
    /// Bytes of every message that arrived (on the wire, without QUIC's own).
    pub bytes_in: u64,
    /// Bytes dropped because the allowance was spent.
    pub bytes_dropped: u64,
    /// Messages refused for their size.
    pub oversize: u32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Stage {
    /// Connected, no hello yet.
    New,
    Greeted,
    Joined(u32),
}

pub(crate) struct Conn {
    pub(crate) stage: Stage,
    pub(crate) connected_us: u64,
    /// When the connection started, Unix ms (the admin protocol's `Target::Conn`, #1079).
    pub(crate) since_ms: u64,
    /// When the last step of the join was completed (the connection, the hello).
    progress_us: u64,
    /// What this connection's measured round trips add to the step budget.
    pub(crate) link_us: u64,
    /// Taken out of its room by the server: it may stay connected without joining (the hello timeout is off).
    parked: bool,
    pub(crate) strikes: u32,
    overflow: u32,
    control: Bucket,
    pose: Bucket,
    ping: Bucket,
    /// Poses dropped in the current second, and when the second began.
    pose_drops: (u32, u64),
    /// Bytes it may still send (#763).
    bytes: Bucket,
    /// When the server last heard anything from it (#763, the idle timeout).
    heard_us: u64,
    pub(crate) traffic: Traffic,
    /// The connection was not proven by the room code's secret (a pinned certificate on a server that takes no long
    /// codes): it may only take an old slot back with its resume token.
    resume_only: bool,
    /// The hello's build string, kept for the [`Gate`] until the join (empty without one).
    build: String,
    /// The connection's chat-key binding ([`Hub::bind`]); `None`: no key can be proven on it.
    pub(crate) binding: Option<[u8; 32]>,
    /// The chat key proven on this connection ([`ClientMsg::ChatKey`]).
    pub(crate) key: Option<[u8; 32]>,
}

pub(crate) struct Player {
    pub id: u32,
    pub conn: ConnId,
    pub token: [u8; 16],
    pub profile: Profile,
    pub room: String,
    pub(crate) say: Bucket,
    /// Flags in this stay in the room, and when the last one was.
    pub flags: u32,
    pub last_flag_us: u64,
    /// What the player said about being reachable ([`ClientMsg::Reach`]).
    pub reach: Option<Reach>,
    /// The player's place in the room (0 to 7, unique in the room).
    pub slot: u8,
    /// Marked ready in the lobby.
    pub ready: bool,
    /// Looking at the last race's results (until it marks itself ready or not).
    pub results: bool,
    /// Lobby messages it may still send.
    pub lobby: Bucket,
    /// The features both this player's join and the server have.
    pub features: u32,
    /// Chat lines it may still send.
    pub chat: Bucket,
    /// What it is doing, as its game last said ([`ClientMsg::SetActivity`], #767); free roam until it says.
    pub activity: Activity,
    /// A changed activity waits for the lobby allowance before it goes out in a room state.
    pub activity_unsent: bool,
    /// When the player joined (the world's key wait, #760).
    pub since_us: u64,
    /// The shared world's pose checks for this player (#760; a race keeps its own per race).
    pub watch: crate::plausible::Watch,
    /// Resets it may still make in the shared world.
    pub resets: Bucket,
    /// The tuned car it said it drives ([`ClientMsg::SetLook`], #791), for the car of its profile.
    pub look: Option<CarLook>,
    /// Looks it may still send.
    pub look_allow: Bucket,
    /// A newer look waits for the allowance before it goes out.
    pub look_unsent: bool,
}

/// The handover a room has prepared (#718).
#[derive(Clone, Debug)]
pub struct Handover {
    pub successor: u32,
    /// The successor's key fingerprint, once it made it.
    pub fingerprint: Option<[u8; 16]>,
    /// Players that confirmed they hold the fingerprint (the successor counts as soon as it has sent it).
    pub acked: Vec<u32>,
    /// `HandoverReady` was sent for this fingerprint and these players.
    pub ready_sent: bool,
    /// The roster the successor was last sent (#719), to send it again only when it changed.
    pub roster_sent: Option<HandoverRoster>,
    /// The race the successor was last sent (#720) and when; `None`: nothing sent yet.
    pub carry_sent: Option<(Option<RaceCarry>, u64)>,
}

pub(crate) struct Room {
    pub name: String,
    /// In join order.
    pub players: Vec<u32>,
    pub host: u32,
    pub race: Option<ActiveRace>,
    /// Players the server removed for flags: (lower-case name, connection) until the host lets them in.
    pub barred: Vec<(String, ConnId)>,
    pub handover: Option<Handover>,
    /// The lobby game the host set up (version 4), and the Start's countdown while it runs.
    pub lobby: Option<Lobby>,
    /// The last countdown's number ([`Countdown::number`]).
    pub countdowns: u32,
    /// The host's chat mutes, oldest first: the player's number and the key it chatted under.
    pub muted: Vec<(u32, Option<[u8; 32]>)>,
    /// A shared world instance (#759) by its number: no host, no lobby, no race, no room state.
    pub world: Option<u16>,
    /// A world instance's interest management (#770); unused in a room.
    pub(crate) interest: crate::interest::Interest,
    /// A world instance's typed chat allowance (#761, `ServerConfig::world_chat_per_sec`), made at its first line.
    pub(crate) chat: Option<Bucket>,
    /// When the room opened (hub clock; the admin's session age, #1079).
    pub(crate) opened_us: u64,
}

impl Room {
    pub(crate) fn new(name: String, host: u32) -> Self {
        Room {
            name,
            players: Vec::new(),
            host,
            race: None,
            barred: Vec::new(),
            handover: None,
            lobby: None,
            countdowns: 0,
            muted: Vec::new(),
            world: None,
            interest: Default::default(),
            chat: None,
            opened_us: 0,
        }
    }
}

pub(crate) struct Reservation {
    pub(crate) token: [u8; 16],
    /// `token` is the digest of the real one ([`ob_net::resume_digest`]): the slot came with a handover roster (#719).
    pub(crate) hashed: bool,
    /// The name the slot was held under (a handed-over slot keeps its name against newcomers while it is held).
    pub(crate) name: Option<String>,
    pub(crate) room: String,
    pub(crate) until_us: u64,
}

/// The server's state. See the crate docs.
pub struct Hub {
    pub(crate) cfg: ServerConfig,
    pub(crate) conns: HashMap<ConnId, Conn>,
    pub(crate) players: HashMap<u32, Player>,
    pub(crate) rooms: BTreeMap<String, Room>,
    pub(crate) reservations: HashMap<u32, Reservation>,
    pub(crate) pending_advance: Vec<String>,
    /// The meeting server's handover token for the room part this server registered (the room part's bits, the
    /// token), as the server reports it; passed to a room's successor only.
    pub(crate) handover_token: Option<(u32, [u8; 16])>,
    /// The room code's room part and secret, as the server reports it; passed to a room's successor only (#719).
    pub(crate) handover_code: Option<(u32, u32)>,
    /// A seeded hub: the player that is the room's host once it is back (#719).
    pub(crate) seed_host: Option<u32>,
    /// A seeded hub: the race that was running (#720), put back with the room.
    pub(crate) seed_race: Option<RaceCarry>,
    /// Names the previous host had removed for flags (#720), barred again when the room is back.
    pub(crate) seed_barred: Vec<String>,
    /// Flags the previous host's players held (#720), for the ones that are not back yet.
    pub(crate) carried_flags: HashMap<u32, u32>,
    /// The server is stopping.
    pub(crate) closing: bool,
    pub(crate) next_player: u32,
    /// Game rooms (version 5, `games.rs`).
    pub(crate) games: crate::games::GameRooms,
    /// Shared traffic (#864, `traffic.rs`).
    pub(crate) traffic: crate::traffic::TrafficState,
    /// The time of the event being handled, for the traffic state.
    pub(crate) traffic_now: u64,
    /// The Server Lobby (version 5, `presence.rs`).
    pub(crate) hubs: crate::presence::HubState,
    /// Bans, kicks and bars (#760, `trust.rs`).
    pub(crate) moderation: crate::trust::Mod,
    /// Chat reports to the operator (#761, `report.rs`).
    pub(crate) reports: crate::report::Reports,
    /// Player challenges (version 6, `challenge.rs`).
    pub(crate) challenges: crate::challenge::Challenges,
    /// The admin's moderation state (#1079, `admin/`).
    pub(crate) admin: crate::admin::Admin,
    out: Vec<Out>,
    /// Poses to pass on ([`Hub::take_relays`]).
    relays: Vec<Relay>,
}

fn fresh_token() -> [u8; 16] {
    let mut t = [0u8; 16];
    if getrandom::fill(&mut t).is_err() {
        // No randomness: a token nobody can guess is not possible, so refuse resuming by making it unusable.
        t = [0; 16];
    }
    t
}

impl Hub {
    pub fn new(cfg: ServerConfig) -> Self {
        Self {
            moderation: crate::trust::Mod::new(&cfg.bans),
            cfg,
            conns: HashMap::new(),
            players: HashMap::new(),
            rooms: BTreeMap::new(),
            reservations: HashMap::new(),
            pending_advance: Vec::new(),
            handover_token: None,
            handover_code: None,
            seed_host: None,
            seed_race: None,
            seed_barred: Vec::new(),
            carried_flags: HashMap::new(),
            closing: false,
            next_player: 1,
            games: crate::games::GameRooms::new(),
            traffic: Default::default(),
            traffic_now: 0,
            hubs: crate::presence::HubState::new(),
            reports: crate::report::Reports::new(),
            challenges: crate::challenge::Challenges::default(),
            admin: crate::admin::Admin::default(),
            out: Vec::new(),
            relays: Vec::new(),
        }
    }

    pub fn config(&self) -> &ServerConfig {
        &self.cfg
    }

    /// What to send now; empties the queue.
    pub fn drain(&mut self) -> Vec<Out> {
        let mut out = std::mem::take(&mut self.out);
        for r in self.relays.drain(..) {
            out.extend(r.to.iter().map(|t| Out::Datagram(t.0, DatagramDown::Pose { player: r.player, pose: r.pose })));
        }
        out
    }

    /// The poses to pass on since the last call, one entry per pose with all its receivers, for the pose outbox
    /// ([`crate::outbox::PoseOutbox`]). What is not taken here comes as single datagrams with [`Hub::drain`].
    pub fn take_relays(&mut self) -> Vec<crate::outbox::Relay> {
        std::mem::take(&mut self.relays)
    }

    pub fn player_count(&self) -> usize {
        self.players.len()
    }

    pub fn room_count(&self) -> usize {
        self.rooms.len()
    }

    /// Rooms that count against `max_rooms`: every room but the shared world's instances (#759), which have a cap of
    /// their own (`world_instances`).
    pub(crate) fn named_rooms(&self) -> usize {
        self.rooms.values().filter(|r| r.world.is_none()).count()
    }

    pub fn conn_count(&self) -> usize {
        self.conns.len()
    }

    pub(crate) fn send(&mut self, to: ConnId, m: ServerMsg) {
        self.out.push(Out::Control(to, m));
    }

    pub(crate) fn push_out(&mut self, o: Out) {
        self.out.push(o);
    }

    /// A new connection.
    pub fn connect(&mut self, cid: ConnId, now: u64) {
        self.connect_with_rtt(cid, now, 0);
    }

    /// [`Hub::connect`] for a connection whose round trip time is known: each step of its join may take 8 of them more.
    pub fn connect_with_rtt(&mut self, cid: ConnId, now: u64, rtt_us: u64) {
        let since_ms = self.unix_ms(now);
        let c = &self.cfg;
        let conn = Conn {
            stage: Stage::New,
            connected_us: now,
            since_ms,
            progress_us: now,
            link_us: rtt_us.min(c.join_cap_us / 8).saturating_mul(8),
            parked: false,
            strikes: 0,
            overflow: 0,
            control: Bucket::new(c.control_per_sec * 2.0, c.control_per_sec, now),
            pose: Bucket::new(4.0, c.pose_hz as f64 * 1.25, now),
            ping: Bucket::new(20.0, 10.0, now),
            pose_drops: (0, now),
            bytes: Bucket::new(f64::from(c.player_burst_bytes), f64::from(c.player_bytes_per_sec), now),
            heard_us: now,
            traffic: Traffic::default(),
            resume_only: false,
            build: String::new(),
            binding: None,
            key: None,
        };
        self.conns.insert(cid, conn);
    }

    /// A new connection that may only take an old slot back ([`ClientMsg::Join`] with a valid resume token).
    pub fn connect_resume_only(&mut self, cid: ConnId, now: u64, rtt_us: u64) {
        self.connect_with_rtt(cid, now, rtt_us);
        if let Some(c) = self.conns.get_mut(&cid) {
            c.resume_only = true;
        }
    }

    /// The connection's chat-key binding (`ob_net::player_key::room_binding`): a [`ClientMsg::ChatKey`] must sign it.
    /// The transport sets it right after [`Hub::connect_with_rtt`]; a connection without one proves no key.
    pub fn bind(&mut self, cid: ConnId, binding: [u8; 32]) {
        if let Some(c) = self.conns.get_mut(&cid) {
            c.binding = Some(binding);
        }
    }

    /// The features this server offers in its hello.
    pub fn offered_features(&self) -> u32 {
        self.cfg.offered_features()
    }

    /// The connection is gone (closed, lost, or removed by [`Out::Close`]).
    pub fn disconnect(&mut self, cid: ConnId, now: u64) {
        self.remove_conn(cid, now, true);
    }

    fn remove_conn(&mut self, cid: ConnId, now: u64, reserve: bool) {
        let Some(conn) = self.conns.remove(&cid) else { return };
        let t = conn.traffic;
        let secs = now.saturating_sub(conn.connected_us) / 1_000_000;
        log::info!(
            "conn {cid} gone: {} bytes in {secs} s ({} B/s), {} dropped for the bandwidth, {} too long",
            t.bytes_in,
            t.bytes_in / secs.max(1),
            t.bytes_dropped,
            t.oversize
        );
        self.games.conn_gone(cid);
        if let Stage::Joined(pid) = conn.stage {
            self.remove_player(pid, now, reserve);
        }
        self.hub_conn_gone(cid);
    }

    /// Tells the client why and closes it.
    pub(crate) fn kick(&mut self, cid: ConnId, reason: KickReason, now: u64) {
        if !self.conns.contains_key(&cid) {
            return;
        }
        log::info!("kick conn {cid}: {reason:?}");
        self.send(cid, ServerMsg::Kicked(reason));
        self.out.push(Out::Close(cid));
        self.remove_conn(cid, now, true);
    }

    pub(crate) fn refuse_conn(&mut self, cid: ConnId, why: RefuseReason, now: u64) {
        self.refuse(cid, why, now)
    }

    pub(crate) fn conn_resume_only(&self, cid: ConnId) -> bool {
        self.conns.get(&cid).is_some_and(|c| c.resume_only)
    }

    pub(crate) fn set_joined(&mut self, cid: ConnId, pid: u32) {
        if let Some(c) = self.conns.get_mut(&cid) {
            c.stage = Stage::Joined(pid);
        }
    }

    /// A new player with fresh allowances and token.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn new_player(&mut self, id: u32, cid: ConnId, profile: Profile, room: String, slot: u8, features: u32, now: u64) -> Player {
        let c = &self.cfg;
        let say = Bucket::new(c.say_burst as f64, c.say_burst as f64 * 1e6 / c.say_window_us as f64, now);
        let lobby = Bucket::new(c.lobby_burst as f64, c.lobby_burst as f64 * 1e6 / c.lobby_window_us.max(1) as f64, now);
        let chat = Bucket::new(c.chat_burst as f64, c.chat_burst as f64 * 1e6 / c.chat_window_us.max(1) as f64, now);
        let look_allow =
            Bucket::new(c.look_burst as f64, c.look_burst as f64 * 1e6 / c.look_window_us.max(1) as f64, now);
        Player {
            id,
            conn: cid,
            token: fresh_token(),
            profile,
            room,
            say,
            flags: self.carried_flags.remove(&id).unwrap_or(0),
            last_flag_us: 0,
            reach: None,
            slot,
            ready: false,
            results: false,
            lobby,
            features,
            chat,
            activity: Activity::FreeRoam,
            activity_unsent: false,
            since_us: now,
            watch: crate::plausible::Watch::default(),
            resets: Bucket::new(f64::from(c.world_reset_burst), f64::from(c.world_reset_burst) / 60.0, now),
            look: None,
            look_allow,
            look_unsent: false,
        }
    }

    fn refuse(&mut self, cid: ConnId, why: RefuseReason, now: u64) {
        self.send(cid, ServerMsg::Refused(why));
        self.out.push(Out::Close(cid));
        self.remove_conn(cid, now, false);
    }

    /// A message that did not decode (or a stream that cannot be cut into frames: `fatal`).
    pub fn malformed(&mut self, cid: ConnId, fatal: bool, now: u64) {
        let Some(c) = self.conns.get_mut(&cid) else { return };
        c.strikes += if fatal { self.cfg.max_strikes } else { 1 };
        if c.strikes >= self.cfg.max_strikes {
            self.kick(cid, KickReason::Malformed, now);
        }
    }

    fn strike(&mut self, cid: ConnId, now: u64) {
        self.malformed(cid, false, now);
    }

    /// Timeouts: clients that never joined, expired reservations, races that run out of time.
    pub fn tick(&mut self, now: u64) {
        let late: Vec<ConnId> = self
            .conns
            .iter()
            .filter(|(id, c)| {
                // A member of the Server Lobby (#772) waits there greeted on purpose: no join timeout.
                !c.parked
                    && !self.hubs.members.contains_key(id)
                    && !matches!(c.stage, Stage::Joined(_))
                    && (now.saturating_sub(c.progress_us) > self.cfg.hello_timeout_us.saturating_add(c.link_us)
                        || now.saturating_sub(c.connected_us) > self.cfg.join_cap_us)
            })
            .map(|(&id, _)| id)
            .collect();
        for cid in late {
            self.kick(cid, KickReason::Timeout, now);
        }
        if self.cfg.idle_timeout_us > 0 {
            let idle: Vec<ConnId> = self
                .conns
                .iter()
                .filter(|(_, c)| (c.parked || matches!(c.stage, Stage::Joined(_))) && now.saturating_sub(c.heard_us) > self.cfg.idle_timeout_us)
                .map(|(&id, _)| id)
                .collect();
            for cid in idle {
                log::info!("conn {cid}: nothing heard for {} s", self.cfg.idle_timeout_us / 1_000_000);
                self.kick(cid, KickReason::Timeout, now);
            }
        }
        self.reservations.retain(|_, r| r.until_us > now);
        self.trust_tick(now);
        self.flush_activities(now);
        self.flush_looks(now);
        self.release_countdowns(now);
        self.advance_races(now);
        self.challenge_tick(now);
        self.carry_tick(now);
        self.traffic_tick(now);
        self.hub_tick(now);
        self.reports.tick(now);
        self.admin_expire(now);
    }

    /// Closes everything politely.
    pub fn shutdown(&mut self, now: u64) {
        // The room is going away with the server: the successor stays named, players need it to carry on (#719).
        self.closing = true;
        let all: Vec<ConnId> = self.conns.keys().copied().collect();
        let why = self.cfg.reset_notice().map(KickReason::Other).unwrap_or(KickReason::ServerClosing);
        for cid in all {
            self.kick(cid, why.clone(), now);
        }
    }

    /// What a connection sent so far (#763); `None` for one the server does not hold.
    pub fn traffic(&self, cid: ConnId) -> Option<Traffic> {
        self.conns.get(&cid).map(|c| c.traffic)
    }

    /// A message of `len` bytes arrived: the idle clock starts again, then the size cap (#763). `false`: the message is
    /// dropped.
    fn admit(&mut self, cid: ConnId, len: usize, cap: usize, now: u64) -> bool {
        let Some(c) = self.conns.get_mut(&cid) else { return false };
        c.heard_us = now;
        c.traffic.bytes_in += len as u64;
        if len > cap {
            c.traffic.oversize += 1;
            self.strike(cid, now);
            return false;
        }
        true
    }

    /// The bandwidth allowance (#763), for a message its own rate limit took (a pose, a ping or a control message past
    /// its rate is dropped by that limit and costs nothing here, so a game whose frame rate is above the pose rate
    /// loses nothing to it). `false`: dropped, an overflow.
    fn charge(&mut self, cid: ConnId, len: usize, now: u64) -> bool {
        let max_overflow = self.cfg.max_overflow;
        let Some(c) = self.conns.get_mut(&cid) else { return false };
        if !c.bytes.take_n(len as f64, now) {
            c.traffic.bytes_dropped += len as u64;
            c.overflow += 1;
            if c.overflow >= max_overflow {
                log::info!("conn {cid}: over its bandwidth ({} bytes dropped)", c.traffic.bytes_dropped);
                self.kick(cid, KickReason::RateLimit, now);
            }
            return false;
        }
        true
    }

    /// A datagram from a client (its size taken as encoded; the transport gives the size on the wire with
    /// [`Hub::datagram_sized`]).
    pub fn datagram(&mut self, cid: ConnId, msg: DatagramUp, now: u64) {
        let len = ob_net_proto::codec::encode_datagram(&msg).map_or(MAX_DATAGRAM + 1, |b| b.len());
        self.datagram_sized(cid, msg, len, now);
    }

    /// A datagram of `len` bytes from a client.
    pub fn datagram_sized(&mut self, cid: ConnId, msg: DatagramUp, len: usize, now: u64) {
        if !self.admit(cid, len, MAX_DATAGRAM.min(self.cfg.max_message), now) {
            return;
        }
        let ping_ok = matches!(msg, DatagramUp::ClockPing { .. }) && self.conns.get_mut(&cid).is_some_and(|c| c.ping.take(now));
        if ping_ok && !self.charge(cid, len, now) {
            return;
        }
        let Some(conn) = self.conns.get_mut(&cid) else { return };
        // A compact pose is the pose it stands for from here on: the checks, the interest management and
        // the relay see what every receiver will see.
        let msg = match msg {
            DatagramUp::PoseQ(p) => match p.unpack() {
                Some(pose) => DatagramUp::Pose(pose),
                None => return,
            },
            m => m,
        };
        match msg {
            DatagramUp::PoseQ(_) => {}
            DatagramUp::ClockPing { id, client_us } => {
                if ping_ok {
                    self.out.push(Out::Datagram(cid, DatagramDown::ClockPong { id, client_us, server_us: now }));
                }
            }
            DatagramUp::Pose(pose) => {
                let Stage::Joined(pid) = conn.stage else { return };
                if !conn.pose.take(now) {
                    let (n, since) = &mut conn.pose_drops;
                    if now.saturating_sub(*since) > 1_000_000 {
                        *n = 0;
                        *since = now;
                    }
                    *n += 1;
                    // A client that sends several times the allowed rate for a second is flooding, not lagging.
                    if *n > self.cfg.pose_hz as u32 * 8 {
                        self.kick(cid, KickReason::RateLimit, now);
                    }
                    return;
                }
                if !self.charge(cid, len, now) {
                    return;
                }
                self.watch_pose(pid, &pose, now);
                self.traffic_now = now;
                self.traffic_pose(pid, &pose);
                let Some(p) = self.players.get(&pid) else { return };
                // A world player's pose is checked before anybody sees it (#760): a flagged one is not relayed.
                let room = p.room.clone();
                if self.rooms.get(&room).is_some_and(|r| r.world.is_some()) && !self.world_pose(pid, &pose, now) {
                    return;
                }
                let Some(p) = self.players.get(&pid) else { return };
                // Every pose is relayed, also one that overtook a newer one on a jittery link: the receiver orders
                // by time and uses what is still useful (the rate cap above is what bounds the traffic).
                let room = p.room.clone();
                let Some(r) = self.rooms.get(&room) else { return };
                // A world instance passes poses on by distance, under a cap per receiver (#770, interest.rs).
                if r.world.is_some() {
                    let to = self.world_pose_targets(pid, &room, &pose, now);
                    self.relays.push(Relay { player: pid, pose, to });
                    return;
                }
                let others = r.players.iter().filter(|o| **o != pid).filter_map(|o| self.players.get(o));
                let to = others.map(|o| (o.conn, o.pose_route(false))).collect();
                self.relays.push(Relay { player: pid, pose, to });
            }
            DatagramUp::Traffic(batch) => {
                let Stage::Joined(pid) = conn.stage else { return };
                if self.players.get(&pid).is_some_and(|p| p.features & features::TRAFFIC != 0) {
                    self.traffic_batch(pid, batch, now);
                }
            }
        }
    }

    /// A control message from a client (its size taken as encoded; the transport gives the frame's size with
    /// [`Hub::control_sized`]).
    pub fn control(&mut self, cid: ConnId, msg: ClientMsg, now: u64) {
        // The frame's payload: the encoded frame less its 2-byte length.
        let len = ob_net_proto::codec::encode_control(&msg).map_or(MAX_CONTROL + 1, |b| b.len() - 2);
        self.control_sized(cid, msg, len, now);
    }

    /// A control message whose frame payload was `len` bytes.
    pub fn control_sized(&mut self, cid: ConnId, msg: ClientMsg, len: usize, now: u64) {
        if !self.admit(cid, len, self.cfg.max_message.min(MAX_CONTROL), now) {
            return;
        }
        let Some(conn) = self.conns.get_mut(&cid) else { return };
        if !conn.control.take(now) {
            conn.overflow += 1;
            if conn.overflow >= self.cfg.max_overflow {
                self.kick(cid, KickReason::RateLimit, now);
            }
            return;
        }
        let stage = conn.stage;
        if !self.charge(cid, len, now) {
            return;
        }
        match (stage, msg) {
            (Stage::New, ClientMsg::Hello { version, build }) => {
                if version != PROTOCOL_VERSION {
                    self.refuse(cid, RefuseReason::VersionMismatch { server: PROTOCOL_VERSION }, now);
                    return;
                }
                let gated = self.cfg.gate.is_some();
                if let Some(why) = self.cfg.build_refusal(&build) {
                    log::info!("conn {cid}: build {build:?} is not one of the builds under test");
                    self.refuse(cid, RefuseReason::Other(why), now);
                    return;
                }
                if let Some(c) = self.conns.get_mut(&cid) {
                    if gated {
                        c.build = build;
                    }
                    c.stage = Stage::Greeted;
                    c.progress_us = now;
                }
                let pose_hz = self.cfg.pose_hz;
                let features = self.offered_features();
                self.send(cid, ServerMsg::Hello { version: PROTOCOL_VERSION, server_time_us: now, pose_hz, features });
            }
            (Stage::New, _) | (Stage::Greeted | Stage::Joined(_), ClientMsg::Hello { .. }) => {
                self.refuse(cid, RefuseReason::Protocol, now);
            }
            (Stage::Greeted, ClientMsg::Join { room, profile, resume, features }) => {
                self.join(cid, room, profile, resume, features & self.offered_features(), now)
            }
            (Stage::Joined(_), ClientMsg::Join { .. } | ClientMsg::JoinWorld { .. } | ClientMsg::EnterHub { .. }) => {
                self.refuse(cid, RefuseReason::Protocol, now)
            }
            // Game rooms (version 5, games.rs): made and joined from outside a room; listed from anywhere.
            (Stage::Greeted, ClientMsg::CreateGame { profile, setup, features }) => {
                self.create_game(cid, profile, setup, features, now)
            }
            (Stage::Greeted, ClientMsg::JoinGame { target, profile, features }) => {
                self.join_game(cid, target, profile, features, now)
            }
            (Stage::Joined(_), ClientMsg::CreateGame { .. } | ClientMsg::JoinGame { .. }) => {
                self.refuse(cid, RefuseReason::Protocol, now)
            }
            (Stage::Greeted | Stage::Joined(_), ClientMsg::ListGames { from }) => self.list_games(cid, from, now),
            // The shared world (version 5, world.rs): entered from outside a room; its list from anywhere.
            (Stage::Greeted, ClientMsg::JoinWorld { profile, resume, instance, features }) => {
                self.join_world(cid, profile, resume, instance, features & self.offered_features(), now)
            }
            (Stage::Greeted, ClientMsg::WorldList) => self.world_list(cid),
            // The Server Lobby (version 5, presence.rs): entered from outside a room; invites from anywhere.
            (Stage::Greeted, ClientMsg::EnterHub { profile, features }) => self.enter_hub(cid, profile, features, now),
            (Stage::Greeted | Stage::Joined(_), ClientMsg::Invite { player }) => self.invite(cid, player, now),
            (Stage::Greeted | Stage::Joined(_), ClientMsg::AnswerInvite { invite, accept }) => {
                self.answer_invite(cid, invite, accept, now)
            }
            // Leave in the Server Lobby leaves it (nothing for a connection that is not in it).
            (Stage::Greeted, ClientMsg::Leave) => self.leave_hub(cid),
            // Chat in the Server Lobby (#774): the lobby's own channel; a member's mute is its own, never the server's.
            (Stage::Greeted, ClientMsg::Chat { text }) => self.hub_chat(cid, text, now),
            (Stage::Greeted, ClientMsg::ChatKey(proof)) => self.hub_chat_key(cid, proof, now),
            // A chat report (#761, report.rs): from a room, a world instance or the Server Lobby alike. Never answered:
            // a refused report is dropped without a word, so a reporter learns nothing from it.
            (Stage::Greeted | Stage::Joined(_), ClientMsg::ChatReport { player }) => {
                let outcome = self.report_chat(cid, player, now);
                log::debug!("conn {cid}: chat report: {outcome:?}");
            }
            (Stage::Greeted, _) => self.send(cid, ServerMsg::Error(ErrorCode::NotInRoom)),
            (Stage::Joined(pid), m) => self.joined_msg(cid, pid, m, now),
        }
    }

    pub(crate) fn join(&mut self, cid: ConnId, room: String, profile: Profile, resume: Option<Resume>, features: u32, now: u64) {
        if profile.name.trim() != profile.name || profile.name.is_empty() {
            return self.refuse_join(cid, RefuseReason::BadName, now);
        }
        if let Some(why) = self.profile_refusal(&profile) {
            return self.refuse(cid, why, now);
        }
        // Taking a slot back: the token must match a reservation, or a player still held by a dead connection.
        let lower = profile.name.to_lowercase();
        // With a gate a slot is its player's: it is not taken back under another name.
        let gated = self.cfg.gate.is_some();
        let mut reuse_id = None;
        if let Some(r) = resume {
            let held = self.players.get(&r.player).map(|p| (p.token, p.conn, p.profile.name.to_lowercase()));
            if let Some((tok, old_conn, name)) = held {
                if gated && name != lower {
                    return self.refuse(cid, RefuseReason::BadName, now);
                }
                if tok == r.token && tok != [0; 16] {
                    self.kick(old_conn, KickReason::Replaced, now);
                    reuse_id = Some(r.player);
                }
            } else if let Some(res) = self.reservations.get(&r.player) {
                if gated && res.name.as_ref() != Some(&lower) {
                    return self.refuse(cid, RefuseReason::BadName, now);
                }
                let presented = if res.hashed { ob_net::resume_digest(&r.token) } else { r.token };
                if res.token == presented && res.token != [0; 16] && res.until_us > now {
                    reuse_id = Some(r.player);
                }
            }
            if reuse_id.is_some() {
                self.reservations.remove(&r.player);
            }
        }
        // A game's room (version 5) takes newcomers through its list entry or its code only.
        if reuse_id.is_none() && !self.games.admits(cid, &room) {
            return self.refuse_join(cid, RefuseReason::Other("join this game from the game list or with its code".into()), now);
        }
        if reuse_id.is_none() && self.conns.get(&cid).is_some_and(|c| c.resume_only) {
            return self.refuse_join(cid, RefuseReason::Other("this host takes new players only with its room code".into()), now);
        }
        if reuse_id.is_none()
            && let Some(gate) = self.cfg.gate.clone()
        {
            let build = self.conns.get(&cid).map(|c| c.build.clone()).unwrap_or_default();
            let ask = GateAsk { build: &build, name: &profile.name, room: self.handover_code.map(|c| c.0) };
            if let Err(why) = (gate.0)(&ask) {
                return self.refuse(cid, RefuseReason::Other(why), now);
            }
            // The name is proven: a slot held for it is this player's old one (a host that left and comes back).
            self.reservations.retain(|_, res| res.room != room || res.name.as_ref() != Some(&lower));
        }
        // A name a handed-over slot holds is not for a newcomer while the slot is held.
        if reuse_id.is_none() {
            let held = self.reservations.iter().any(|(id, res)| {
                res.hashed && res.until_us > now && res.room == room && res.name.as_ref().is_some_and(|n| *n == lower) && Some(*id) != resume.map(|r| r.player)
            });
            if held {
                return self.refuse_join(cid, RefuseReason::NameTaken, now);
            }
        }
        // Lobby members waiting in the Server Lobby count too (#772).
        if self.occupancy(cid) >= self.cfg.max_players {
            return self.refuse_join(cid, RefuseReason::ServerFull, now);
        }
        let exists = self.rooms.contains_key(&room);
        if !exists && self.named_rooms() >= self.cfg.max_rooms {
            return self.refuse_join(cid, RefuseReason::ServerFull, now);
        }
        // A server with game rooms holds every address to its rooms (#763), named rooms a legacy join opens too.
        if !exists && self.cfg.game_rooms && self.games.rooms_held(cid) >= self.cfg.game_limits.per_addr {
            return self.refuse(cid, RefuseReason::Other("this address has opened all the rooms it may".into()), now);
        }
        if let Some(r) = self.rooms.get(&room) {
            if r.players.len() >= self.capacity(r) {
                return self.refuse_join(cid, RefuseReason::RoomFull, now);
            }
            if r.players.iter().any(|p| self.players.get(p).is_some_and(|p| p.profile.name.to_lowercase() == lower)) {
                return self.refuse_join(cid, RefuseReason::NameTaken, now);
            }
            if r.barred.iter().any(|(n, c)| *n == lower || *c == cid) {
                return self.refuse_join(cid, RefuseReason::Removed, now);
            }
        }
        // A member of the Server Lobby plays under its presence number (#772).
        let id = reuse_id.or_else(|| self.member_player_id(cid)).unwrap_or_else(|| {
            let id = self.next_player;
            self.next_player += 1;
            id
        });
        let slot = self.free_slot(&room);
        let player = self.new_player(id, cid, profile, room.clone(), slot, features, now);
        let token = player.token;
        self.players.insert(id, player);
        // The features it takes ([`ClientMsg::Join`]); the server-info query (`SERVER_QUERY`) is asked outside the
        // join and needs nothing kept: a feature that works inside the room (chat, #756) keeps the bits it needs.
        // The features both have: what the join took of what this server offers.
        log::debug!("player {id} takes features {features:#x}");
        if let Some(c) = self.conns.get_mut(&cid) {
            c.stage = Stage::Joined(id);
        }
        let made_lobby = if exists { None } else { self.games.take_pending(&room) };
        if !exists {
            self.games.room_opened(&room, cid);
        }
        let r = self.rooms.entry(room.clone()).or_insert_with(|| Room { lobby: made_lobby, opened_us: now, ..Room::new(room.clone(), id) });
        r.players.push(id);
        if self.seed_host == Some(id) {
            r.host = id;
            self.seed_host = None;
        }
        if !exists {
            let barred = std::mem::take(&mut self.seed_barred);
            if let Some(r) = self.rooms.get_mut(&room) {
                // Connection 0 is none: only the name keeps them out.
                r.barred.extend(barred.into_iter().map(|n| (n, 0)));
            }
            self.attach_carried_race(&room, now);
        }
        self.send(cid, ServerMsg::Joined { player: id, token });
        self.send_room(&room);
        self.chat_joined(&room, id);
        self.look_joined(&room, id);
        self.handover_joined(&room, id, cid);
    }

    pub(crate) fn room_state(&self, room: &str) -> Option<RoomState> {
        let r = self.rooms.get(room)?;
        // A world instance has no room state: its players go out as world updates (#759).
        if r.world.is_some() {
            return None;
        }
        Some(RoomState {
            room: r.name.clone(),
            host: r.host,
            players: r
                .players
                .iter()
                .filter_map(|id| self.players.get(id))
                .map(|p| PlayerInfo {
                    id: p.id,
                    profile: p.profile.clone(),
                    slot: p.slot,
                    state: Self::lobby_state(r, p),
                    activity: p.activity,
                })
                .collect(),
            race: r.race.as_ref().map(|x| x.phase()).unwrap_or_default(),
            lobby: r.lobby.clone(),
        })
    }

    pub(crate) fn send_room(&mut self, room: &str) {
        let Some(st) = self.room_state(room) else { return };
        let conns: Vec<ConnId> =
            self.rooms[room].players.iter().filter_map(|id| self.players.get(id)).map(|p| p.conn).collect();
        for c in conns {
            self.send(c, ServerMsg::Room(st.clone()));
        }
    }

    pub(crate) fn send_to_room(&mut self, room: &str, m: ServerMsg) {
        let Some(r) = self.rooms.get(room) else { return };
        let conns: Vec<ConnId> = r.players.iter().filter_map(|id| self.players.get(id)).map(|p| p.conn).collect();
        for c in conns {
            self.send(c, m.clone());
        }
    }

    fn joined_msg(&mut self, cid: ConnId, pid: u32, msg: ClientMsg, now: u64) {
        let Some(room) = self.players.get(&pid).map(|p| p.room.clone()) else { return };
        match msg {
            ClientMsg::Hello { .. }
            | ClientMsg::Join { .. }
            | ClientMsg::ListGames { .. }
            | ClientMsg::CreateGame { .. }
            | ClientMsg::JoinGame { .. }
            | ClientMsg::JoinWorld { .. }
            | ClientMsg::EnterHub { .. }
            | ClientMsg::Invite { .. }
            | ClientMsg::AnswerInvite { .. }
            | ClientMsg::ChatReport { .. } => unreachable!("handled by the stage match"),
            ClientMsg::Leave => {
                self.remove_player(pid, now, false);
                if let Some(c) = self.conns.get_mut(&cid) {
                    c.stage = Stage::Greeted;
                }
                self.back_in_hub(cid);
            }
            // Shared traffic (#864), in a room or a world instance alike.
            ClientMsg::TrafficTake { car, .. } => self.traffic_take(pid, car, now),
            ClientMsg::TrafficGive { cars, .. } => self.traffic_give(pid, cars, now),
            // Player challenges (version 6, challenge.rs): in a room and in the world alike, and the race messages of
            // a player in a challenge race go to that race.
            m @ (ClientMsg::Challenge { .. } | ClientMsg::ChallengeAnswer { .. } | ClientMsg::ChallengeWithdraw { .. }) => {
                self.challenge_msg(cid, pid, &room, m, now)
            }
            m @ (ClientMsg::RaceReady | ClientMsg::FinishReport(_) | ClientMsg::DidNotFinish)
                if self.challenges.racing(pid).is_some() =>
            {
                self.challenge_race_msg(cid, pid, m, now)
            }
            m if self.rooms.get(&room).is_some_and(|r| r.world.is_some()) => self.world_msg(cid, pid, &room, m, now),
            ClientMsg::WorldList => self.world_list(cid),
            ClientMsg::SetProfile(profile) => {
                let lower = profile.name.to_lowercase();
                let taken = self.rooms.get(&room).is_some_and(|r| {
                    r.players.iter().any(|&o| {
                        o != pid && self.players.get(&o).is_some_and(|p| p.profile.name.to_lowercase() == lower)
                    })
                });
                let renamed = self.cfg.gate.is_some() && self.players.get(&pid).is_some_and(|p| p.profile.name != profile.name);
                if profile.name.trim() != profile.name || taken || renamed {
                    return self.send(cid, ServerMsg::Error(ErrorCode::NameTaken));
                }
                if let Some(e) = self.profile_error(&profile) {
                    return self.send(cid, ServerMsg::Error(e));
                }
                if let Some(p) = self.players.get_mut(&pid) {
                    // A look is for one car: another car has none until its game says (#791).
                    if p.look.as_ref().is_some_and(|l| l.car != profile.car) {
                        p.look = None;
                        p.look_unsent = false;
                    }
                    p.profile = profile;
                }
                self.send_room(&room);
                self.send_roster(&room);
            }
            ClientMsg::Say { phrase } => {
                let ok = self.players.get_mut(&pid).is_some_and(|p| p.say.take(now));
                if ok {
                    self.send_to_room(&room, ServerMsg::Said { player: pid, phrase });
                } else {
                    self.send(cid, ServerMsg::Error(ErrorCode::SayTooFast));
                }
            }
            ClientMsg::PickRace(setup) => self.pick_race(cid, pid, &room, setup, None, now),
            ClientMsg::PickCareerRace { setup, event } => self.pick_race(cid, pid, &room, setup, Some(event), now),
            ClientMsg::RaceReady => self.race_ready(cid, pid, &room, now),
            ClientMsg::FinishReport(value) => self.finish_report(cid, pid, &room, value, now),
            ClientMsg::DidNotFinish => self.did_not_finish(cid, pid, &room, now),
            ClientMsg::AbortRace => self.abort_race(cid, pid, &room, now),
            ClientMsg::LetRejoin { name } => self.let_rejoin(cid, pid, &room, &name),
            ClientMsg::Reach(r) => self.reach(pid, &room, r),
            ClientMsg::SuccessorKey { fingerprint } => self.successor_key(cid, pid, &room, fingerprint),
            ClientMsg::SuccessorAck { fingerprint } => self.successor_ack(pid, &room, fingerprint),
            ClientMsg::StageSetup(setup) => self.stage_setup(cid, pid, &room, setup, now),
            ClientMsg::SetReady(ready) => self.set_ready(cid, pid, &room, ready, now),
            ClientMsg::Start => self.lobby_start(cid, pid, &room, now),
            ClientMsg::Chat { text } => self.chat(cid, pid, &room, text, now),
            ClientMsg::ChatKey(proof) => self.chat_key(cid, pid, &room, proof, now),
            ClientMsg::ChatMute { player, muted } => self.chat_mute(cid, pid, &room, player, muted, now),
            ClientMsg::SetActivity(a) => self.set_activity(cid, pid, &room, a, now),
            ClientMsg::SetLook(look) => self.set_look(pid, &room, look, now),
            ClientMsg::Kick { player } => self.host_kick(cid, pid, &room, player, now),
        }
    }

    /// A removed player's connection goes back to "greeted": it may join another room, not this one.
    pub(crate) fn greeted_again(&mut self, cid: ConnId) {
        if let Some(c) = self.conns.get_mut(&cid) {
            c.stage = Stage::Greeted;
            c.parked = true;
        }
        self.back_in_hub(cid);
    }

    pub(crate) fn strike_conn(&mut self, cid: ConnId, now: u64) {
        self.strike(cid, now);
    }

    /// Takes a player out of its room (a leave, a drop or a kick). With `reserve` its slot can be taken back.
    pub(crate) fn remove_player(&mut self, pid: u32, now: u64, reserve: bool) {
        let Some(p) = self.players.remove(&pid) else { return };
        if reserve && p.token != [0; 16] {
            self.reservations.insert(
                pid,
                Reservation {
                    token: p.token,
                    hashed: false,
                    name: Some(p.profile.name.to_lowercase()),
                    room: p.room.clone(),
                    until_us: now + self.cfg.resume_grace_us,
                },
            );
        }
        let room = p.room;
        self.traffic_gone(pid, now);
        self.challenge_player_gone(pid, now);
        self.player_left_race(&room, pid, now);
        let Some(r) = self.rooms.get_mut(&room) else { return };
        r.players.retain(|&x| x != pid);
        r.interest.left(pid);
        if r.players.is_empty() {
            if let Some(w) = r.world {
                log::info!("world {w} is empty");
            }
            self.rooms.remove(&room);
            self.games.room_closed(&room);
            return;
        }
        if r.world.is_some() {
            return self.world_left(&room, pid);
        }
        if r.host == pid {
            r.host = r.players[0];
            // The new host did not press Start.
            if let Some(l) = r.lobby.as_mut() {
                l.countdown = None;
            }
        }
        self.send_room(&room);
        self.handover_plan(&room);
    }

    /// The connection may only take an old slot back (see [`Hub::connect_resume_only`]).
    pub(crate) fn resume_only(&self, cid: ConnId) -> bool {
        self.conns.get(&cid).is_some_and(|c| c.resume_only)
    }

    /// The room the connection's player is in.
    pub(crate) fn joined_room(&self, cid: ConnId) -> Option<String> {
        let Stage::Joined(pid) = self.conns.get(&cid)?.stage else { return None };
        self.players.get(&pid).map(|p| p.room.clone())
    }

    /// The room a reservation was for (for tests and logs).
    pub fn reserved_room(&self, player: u32) -> Option<&str> {
        self.reservations.get(&player).map(|r| r.room.as_str())
    }
}
