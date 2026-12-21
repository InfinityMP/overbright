//! Internet games in the LAN tab (#764): the client side of the lobby server's game rooms (#762).
//!
//! With a lobby server set up (the launcher's Online page: the join code its operator gives out, `Settings::lobby_server`),
//! the LAN tab also lists that server's open games, Create Game can make a game there ("Play On: Server"), Join Game joins
//! a listed one, and Join code takes the ten-character code the server made (`XXXXX-XXXXX`). Without one nothing here
//! runs and no socket opens: the LAN tab is exactly #747's.
//!
//! **One seam.** Everything that talks to the server goes through [`Route::connect`]: the browse that lists games
//! ([`Browse`]) and the connection a created or joined game lives on (`Net`, `Role::Server`). Today the route is the
//! direct one (QUIC to the server's address, pinned by its certificate or proved by its code); the relay of #763 and
//! any other way to reach a server plugs in here and nowhere else, for both. A failing route is never replaced by
//! another silently: the player is told the server could not be reached.
//!
//! The game's own pieces are reused: a created or joined game is the same `Net` and the same Game Room as a game
//! hosted on this network (the room state, the car, Ready, the countdown on 1/60 s ticks, the race, the chat); the
//! server keeps the room and hands it to the next player when its host leaves.

use ob_net::{Client, ClientEvent, ClientOptions, GameAsk, JoinCode, JoinRequest, NetError};
use ob_net_proto::game_code::GameCode;
use ob_net_proto::{ClientMsg, ErrorCode, GameEntry, GameRefusal, GameTarget, LobbySetup, Profile, RefuseReason, ServerMsg};
use ob_menus::frontend::online_text as tx;
use std::time::{Duration, Instant};

/// How long a browse waits for the server's list (connect, hello, list).
pub(crate) const BROWSE_MS: u64 = 8_000;
/// The most pages of a list one browse reads (32 games a page).
const BROWSE_PAGES: u8 = 4;

/// How this game reaches the lobby server: the one seam (see the module's words).
#[derive(Clone, Copy, Debug)]
pub(crate) struct Route {
    /// The server: its address and how it is known (certificate pin or secret).
    pub(crate) server: JoinCode,
    /// Through a relay instead of straight to the server (#763 sets it; direct today).
    pub(crate) relay: Option<ob_net::RelayVia>,
}

impl Route {
    /// The way to `server` this game uses: direct. **The place #763's relay is chosen.**
    pub(crate) fn to(server: JoinCode) -> Route {
        Route { server, relay: None }
    }

    /// Opens the connection to the server (returns at once; progress comes as `ClientEvent`s). The only place the
    /// game connects to a lobby server.
    pub(crate) fn connect(&self, join: JoinRequest, mut opts: ClientOptions) -> Result<Client, NetError> {
        opts.relay = self.relay;
        Client::connect(&self.server, join, opts)
    }

    /// [`Route::connect`] for the server's shared world (#771): enters a world instance once the server says hello
    /// (`ob_net::Client::connect_world`). The same seam: a relay chosen for the route is used here too.
    pub(crate) fn connect_world(&self, join: ob_net::WorldJoin, mut opts: ClientOptions) -> Result<Client, NetError> {
        opts.relay = self.relay;
        Client::connect_world(&self.server, join, opts)
    }
}

/// What a created or joined game asks the server for.
#[derive(Clone, Debug)]
pub(crate) enum ServerAsk {
    /// Make a game with this setup.
    Create(LobbySetup),
    /// Join an open game of the list, by its number.
    Listed(u32),
    /// Join with the game's join code.
    Code(GameCode),
    /// Take an invite of the Server Lobby (#774): the server joins the game it names.
    Invite(u32),
}

impl ServerAsk {
    pub(crate) fn game_ask(&self) -> GameAsk {
        match self {
            ServerAsk::Create(setup) => GameAsk::Create { setup: setup.clone() },
            ServerAsk::Listed(game) => GameAsk::Join { target: GameTarget::Listed { game: *game } },
            ServerAsk::Code(code) => GameAsk::Join { target: GameTarget::Code { code: code.bits() } },
            ServerAsk::Invite(invite) => GameAsk::Accept { invite: *invite },
        }
    }

    /// Creating a game makes this player its host.
    pub(crate) fn hosts(&self) -> bool {
        matches!(self, ServerAsk::Create(_))
    }
}

/// The words for an invite that is not open any more (it ran out, the inviter left or the game closed).
pub(crate) fn invite_gone_words() -> String {
    tx::get("invite.gone").to_string()
}

/// The words for a server's refusal of a list, a new game or a join.
pub(crate) fn refusal_words(why: GameRefusal) -> String {
    match why {
        GameRefusal::Off => tx::get("internet.off").to_string(),
        GameRefusal::NoSuchGame => tx::get("internet.no_such_game").to_string(),
        GameRefusal::NeedsCode => tx::get("internet.needs_code").to_string(),
        GameRefusal::LockedOut { seconds } => {
            let wait = if seconds >= 120 { format!("{} minutes", seconds.div_ceil(60)) } else { format!("{seconds} seconds") };
            tx::fill("internet.locked_out", &[("wait", &wait)])
        }
        GameRefusal::Busy => tx::get("internet.busy").to_string(),
        GameRefusal::TooFast => tx::get("internet.too_fast").to_string(),
        GameRefusal::TooManyGames => tx::get("internet.too_many_games").to_string(),
        GameRefusal::Setup(e) => {
            let because = match e {
                ErrorCode::TrackNotInstalled => tx::get("create.no_track"),
                ErrorCode::TrackNotForMode => tx::get("create.not_for_mode"),
                ErrorCode::BadLaps => tx::get("create.laps"),
                ErrorCode::TooManyPlayers => tx::get("create.players"),
                _ => tx::get("internet.setup_other"),
            };
            tx::fill("internet.setup", &[("why", because)])
        }
    }
}

/// A refusal of the join itself (the name, the room, the version), as a server's words for the player.
pub(crate) fn refused_words(r: &RefuseReason) -> String {
    match r {
        RefuseReason::VersionMismatch { server } => ob_net_proto::version_words("the server", *server),
        RefuseReason::ServerFull => tx::get("internet.server_full").to_string(),
        RefuseReason::RoomFull => tx::get("internet.room_full").to_string(),
        RefuseReason::NameTaken => tx::get("internet.name_taken").to_string(),
        RefuseReason::BadName => tx::get("internet.bad_name").to_string(),
        RefuseReason::Removed => tx::get("internet.removed").to_string(),
        RefuseReason::BadCar => tx::get("internet.bad_car").to_string(),
        RefuseReason::Protocol | RefuseReason::NoWorld | RefuseReason::NoHub | RefuseReason::Other(_) => {
            tx::get("internet.refused").to_string()
        }
    }
}

/// Where a browse is.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum BrowseState {
    /// Connecting or waiting for the list.
    Listing,
    /// The list is in.
    Done,
    /// The server could not be asked, with the words for the player.
    Failed(String),
}

/// One look at the lobby server's open games: a connection of its own that asks for the list (`GameAsk::List`) and
/// is closed once it has it. Created when the lobby opens or is refreshed with a lobby server set up; dropped with
/// the lobby.
pub(crate) struct Browse {
    client: Client,
    started: Instant,
    /// When the server's hello came: the list's answer time is measured from there.
    hello_at: Option<Instant>,
    pub(crate) state: BrowseState,
    pub(crate) games: Vec<GameEntry>,
    pages: u8,
    /// The answer time of the list, ms (the round trip of its first page).
    pub(crate) answer_ms: Option<u32>,
}

impl Browse {
    /// Starts a browse through `route` as the player `name`. An error is the connection that could not even start.
    pub(crate) fn start(route: Route, name: &str) -> Result<Browse, String> {
        let profile = Profile { name: name.to_string(), car: 0, color: 0 };
        let join = JoinRequest { room: String::new(), profile, resume: None };
        let opts = ClientOptions {
            build: ob_core::build_info::VERSION.to_string(),
            games: Some(GameAsk::List { from: 0 }),
            ..ClientOptions::default()
        };
        let client = route.connect(join, opts).map_err(|e| server_unreachable(&e.to_string()))?;
        Ok(Browse {
            client,
            started: Instant::now(),
            hello_at: None,
            state: BrowseState::Listing,
            games: Vec::new(),
            pages: 1,
            answer_ms: None,
        })
    }

    /// Takes what the server said since the last call (once per front-end tick).
    pub(crate) fn poll(&mut self) {
        for ev in self.client.poll_events() {
            if self.state != BrowseState::Listing {
                continue;
            }
            match ev {
                ClientEvent::Msg(ServerMsg::Hello { .. }) => self.hello_at = Some(Instant::now()),
                ClientEvent::Msg(ServerMsg::GameList { games, more }) => {
                    if self.answer_ms.is_none() {
                        self.answer_ms = self.hello_at.map(|t| t.elapsed().as_millis().min(9_999) as u32);
                    }
                    let next = games.last().map(|g| g.game.saturating_add(1));
                    self.games.extend(games);
                    match next {
                        Some(from) if more && self.pages < BROWSE_PAGES => {
                            self.pages += 1;
                            self.client.send(ClientMsg::ListGames { from });
                        }
                        _ => self.finish(BrowseState::Done),
                    }
                }
                ClientEvent::Msg(ServerMsg::GameRefused(why)) => self.finish(BrowseState::Failed(refusal_words(why))),
                ClientEvent::Msg(ServerMsg::Refused(why)) => self.finish(BrowseState::Failed(refused_words(&why))),
                ClientEvent::Msg(ServerMsg::Kicked(_)) => {
                    self.finish(BrowseState::Failed(tx::get("internet.dropped").to_string()))
                }
                ClientEvent::Closed(why) => self.finish(BrowseState::Failed(server_unreachable(&why))),
                _ => {}
            }
        }
        if self.state == BrowseState::Listing && self.started.elapsed() > Duration::from_millis(BROWSE_MS) + test_credit() {
            self.finish(BrowseState::Failed(tx::get("internet.no_answer").to_string()));
        }
    }

    fn finish(&mut self, state: BrowseState) {
        self.state = state;
        self.client.close();
    }
}

impl Drop for Browse {
    fn drop(&mut self) {
        self.client.close();
    }
}

/// "The server could not be reached" with the transport's own reason.
pub(crate) fn server_unreachable(why: &str) -> String {
    tx::fill("internet.unreachable", &[("why", &ob_net::status::plain_reason(why))])
}

/// The words of a created or joined game that ended before it was in its room: what the server refused (its own
/// sentence), or that it could not be reached; a created game says it was not made anywhere else.
pub(crate) fn start_failed_words(create: bool, refused: bool, why: &str) -> String {
    if refused {
        return why.to_string();
    }
    let lost = server_unreachable(why);
    if create { format!("{lost} {}", tx::get("internet.create_failed")) } else { lost }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_refusal_has_its_words() {
        for r in [
            GameRefusal::Off,
            GameRefusal::NoSuchGame,
            GameRefusal::NeedsCode,
            GameRefusal::LockedOut { seconds: 90 },
            GameRefusal::LockedOut { seconds: 600 },
            GameRefusal::Busy,
            GameRefusal::TooFast,
            GameRefusal::TooManyGames,
            GameRefusal::Setup(ErrorCode::TrackNotInstalled),
            GameRefusal::Setup(ErrorCode::BadRace),
        ] {
            let w = refusal_words(r);
            assert!(!w.starts_with("internet.") && !w.contains('{'), "{r:?}: {w}");
        }
        assert!(refusal_words(GameRefusal::LockedOut { seconds: 600 }).contains("10 minutes"));
        assert!(refusal_words(GameRefusal::LockedOut { seconds: 90 }).contains("90 seconds"));
    }

    #[test]
    fn a_join_that_is_refused_says_which_side_is_older() {
        let w = refused_words(&RefuseReason::VersionMismatch { server: 4 });
        assert!(w.contains("older"), "{w}");
    }

    #[test]
    fn asks_become_the_clients_first_message() {
        let setup = LobbySetup {
            name: "A".into(),
            race: ob_net_proto::RaceSetup { mode: ob_net_proto::RaceMode::Circuit, track: 4021, laps: 2, options: 0 },
            max_players: 4,
            access: ob_net_proto::Access::Open,
        };
        assert!(matches!(ServerAsk::Create(setup).game_ask(), GameAsk::Create { .. }));
        assert_eq!(
            ServerAsk::Listed(7).game_ask(),
            GameAsk::Join { target: GameTarget::Listed { game: 7 } }
        );
        let code = GameCode::new(12345).unwrap();
        assert_eq!(
            ServerAsk::Code(code).game_ask(),
            GameAsk::Join { target: GameTarget::Code { code: 12345 } }
        );
        assert!(!ServerAsk::Listed(1).hosts());
    }
}

/// Tests: the stalls of the test process so far, which a wall-clock wait of the game's does not count against the server.
#[cfg(all(test, feature = "dev-harness"))]
fn test_credit() -> Duration {
    crate::tests::stall_credit()
}

#[cfg(not(all(test, feature = "dev-harness")))]
fn test_credit() -> Duration {
    Duration::ZERO
}
