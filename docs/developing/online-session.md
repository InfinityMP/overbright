# One online session, two entries (#745)

A player starts online play from the launcher (Settings → Advanced → Online, then Play) or from the game's LAN tab
(Host Game, Join Game). Both reach the same code and share one session, so a game is never in two lobbies.

## The pieces

- `ob_net::session` (`crates/ob-net/src/session.rs`), no socket in it:
  - `Settings`: what the player chose once (name, meeting server, relay, router mapping, address, and the three files:
    server identity, session file, connection status). `Settings::to_env(room)` makes the variables the game reads
    (`OVERBRIGHT_ONLINE_ON=1`, the name, the files, and with a `Room::Host` / `Room::Join(code)` the room to start);
    `Settings::from_vars` reads them back and is `None` unless `OVERBRIGHT_ONLINE_ON=1`. `Settings::problem(room)` is
    the check both entries show the player.
  - `SessionFile` (`online-session.txt` beside the identity): who holds the one session (`entry` launcher or game,
    `kind` host or join, pid, state, last beat). `claim` takes it (create-new, so two starts cannot both win) and is
    refused with `Busy(holder)`; a launcher claims `pending` for the game it is about to start and the game `adopt`s it
    with its own pid; the holder `beat`s every 2 s and `release`s on leaving; a claim that stopped beating (10 s; a
    pending one 120 s) is stale and can be taken over, so a crash does not lock the session.
- The launcher (`ob-launcher` `online.rs`): `game_env` is `Settings::to_env`; `start_env` is what Play calls: it
  claims the session for the game (with a usable room) and adds `OVERBRIGHT_ONLINE_ENTRY=launcher`, or, when another
  entry holds it, starts the game without a room and returns the holder. The Online page reads the session file (a
  "Session" line) beside the connection status.
- The game (`crates/ob-game/src/online_session.rs`): `Game::online_session_begin(entry, cfg)` is the one start: it claims or
  adopts the session, then `online_net_begin` connects; a failure gives the claim back. `online_net_start` (the
  launcher's variables, at the game's start) and `online_session_start(room)` (the LAN tab) both end there; the LAN
  tab builds its variables from `Settings` and parses them with the same `OnlineConfig::from_vars` the launcher's go
  through. `online_session_leave` closes the connection and gives the session back; `SessionHold`'s drop does too, so
  quitting releases it. `online_net_tick` beats while the connection lives.
- The LAN tab (`crates/ob-game/src/menus/lan_online.rs`, `Menu::LanOnline`): with `settings` set (Online on), Accept on the
  finished server list opens a dialog in the game's own dialog look over the same screen (Host Game / Join Game; the
  join code box with `TextRules::JOIN_CODE`; Leave Game while in a session). Paste, Tab, a pad's Select and the mouse
  open the on-screen keys only with the "On-Screen Keys and Paste" setting on, exactly as the profile name box does.

## What opens when

Online off (no `OVERBRIGHT_ONLINE_*` variables): `Settings` is `None`, the LAN tab never opens the dialog, `net` stays
`None`, `online_net_tick` returns at once and the launcher passes nothing. Online on without a room: the game knows the
settings, and no socket, file or thread is made until the player presses Host Game or Join Game (or the launcher's Play
started the game with a room, as before #745). The session file is written only by a start.

## Tests

- `ob-net` `session::tests`: the variables round-trip, a second claim is refused and names the holder, a launcher's
  claim is adopted, a stale claim is taken over.
- `ob-launcher` `online::tests::play_claims_the_one_session_…`.
- `crates/ob-game-dev/src/tests/online_session.rs` (needs the game files): online off leaves the LAN tab alone and opens no socket
  (`network_attempts_here`); no socket until the player acts; the game menu hosts, the launcher's `start_env` is refused
  and names it, a second game-menu start is refused, Leave frees it, the launcher's claim is shown in the menu and adopted
  by the game; join by a typed code; the code box's paste and keys follow the setting; the privacy notice (#746) holds the
  first Host Game / Join of a profile back, once per profile, with online off never due and nothing stored.
- Shots at the resolution matrix: `lan_online_choose`, `lan_online_code`, `lan_online_code_keys`, `lan_online_busy`, `lan_online_notice` (#746), `lan_online_in_game` and `lan_lobby_refused` (#754);
  the lobby (#747): `lan_lobby` (searching), `lan_lobby_empty`, `lan_lobby_list`, `lan_lobby_join`, `lan_lobby_code`, `lan_lobby_quick`;
  Create Game (#748): `lan_create_name`, `lan_create_name_keys`, `lan_create_mode`, `lan_create_track`, `lan_create_options`, `lan_create_options_server` (#764), `lan_lobby_connecting` (#764), `lan_room_code` (#764),
  `lan_create_refused`.
- The Servers screen (#766, `crates/ob-game/src/menus/servers.rs`, `screens::Servers`; it reuses the lobby's package PC_OL_Lobby: Type = version mark,
  Racers = players, Course = address, Connection = answer time): shots `servers_empty`, `servers_list`, `servers_add`, `servers_add_keys`,
  `servers_add_refused`, `servers_remove` at the resolution matrix; tests in `crates/ob-game-dev/src/tests/servers.rs` (online off: the original's
  connect screen and no socket; add/remove/persist with no socket; Refresh asks once per row against loopback servers; keyboard, pad, mouse).
  The list is read from and written to `online.txt` beside the identity file, other lines kept. Connect calls #768's `online_server_connect` (a test checks it reaches the key check and that Back returns to the list); `online_servers_back` opens the list with `last_server` preselected.
- `crates/ob-game-dev/src/tests/lan_lobby.rs` (#747, needs the game files): online off, UI_Main's LAN is the original's list and
  opens nothing; online on, the tab is the lobby and asks once; a created game is listed in a second game (the real
  query over loopback), joined from the list and by Join code, the host's list counts both and names no joiner; tracks
  the game lacks are not listed; every button and the list answer keyboard, pad and mouse.
- `crates/ob-game-dev/src/tests/lan_create.rs` (#748, needs the game files): Create Game's screens in order (the notice, the name
  box, Race Mode Select with the lobby modes only, Track Select, Race Mode Options) and each Back; a lobby game hosted
  with each mode and the room holding what was picked; an empty name, a track the game lacks and a track that does not run
  the mode refused with a dialog and nothing hosted; the name box's keyboard, pad and mouse with the text entry setting
  on and off; online off leaves the Quick Race screens as they were.
- `scripts/checks/online_two_hosts.sh OUT lan-lobby`: the same between two game processes (`--flow lan-lobby`); the host
  goes through Create Game's screens (`OB_LOBBY_CREATE`, here a Sprint for six by join code) and the other game's list
  shows that game with its lock. The case uses ports of its own (`OB_LOBBY_ROOM_PORT`, `OB_LOBBY_DISCOVERY_PORT`, read by
  dev-harness builds only), never 27020/27021, and a wrong code is tried before the right one (refused, no session).
  After the lobby checks the games race (`OB_LOBBY_RACES=2`, host 30 fps and guest 200 fps): the guest's Ready, the host's
  Start Race, an AI-driven race in both processes, Event Results, Continue to the LAN Lobby, Create Game and Join code again,
  and the second race ("race again"); go times, held ticks, the green, the crossing and the results list agree in both
  games. `lan-lobby-three` runs three games through the same screens (`OB_LOBBY_SCENARIO=race`), twice: host 30 and guests
  120 and 200 fps, then host 200 and guests 60 and 30 fps, every game's results list the same.
- `crates/ob-game-dev/src/tests/lan_lobby_checks.rs` (#754, needs the game files): the failure cases through the lobby's screens
  over loopback: a malformed code and a wrong secret join nothing and the right code then joins; a room of two refuses the
  third with "full" words; a host that quit is no longer listed and its code joins nothing.
- `crates/ob-game-dev/src/tests/lan_lobby_failures.rs` (#754, from #752; needs the game files): the failures of a session that was up,
  driven through the screens (a real game joins by Join code, readies in the Game Room, races, reaches Event Results; the
  host is a bot with a server of the test's configuration). Each ends at the LAN Lobby under a one-button OK dialog of its
  own (`menus/lan_failure.rs`): **version mismatch** (a host that answers the join with another online version: the
  words that say which side is older), **server lost** in the room and mid-race (no successor: "The connection has been
  lost", the original's words, observed), a **disconnect while loading** (the grid held for a host that never loaded: "The
  connection was lost while the race was loading."), a **load timeout** (the server's wait for loads ended before this game
  loaded: "The race started without you: your game took too long to load it."). A **host gone mid-race** that the room
  carries on without (a successor is named and every player holds its key, #719/#720) is no failure: no dialog, the race goes
  on, and Event Results lists the host as "Disconnected". A refusal on the way in (a wrong code, a full room) stays a note on
  the lobby's list. The dialogs' wording is Overbright's except the lost connection's; the original's string id for it was not
  found.

## Not in this slice

The Game Room (#749–#752),
and a lobby server's list (#762–#764). The join code box and Create Game's name box are the text boxes wired here (the server
address waits for its screen).

## The first-use privacy notice (#746)

Before a profile's first Host Game or Join (the join's code is kept), the LAN tab's dialog shows what others can see: the
text of `ob_net::privacy::WHAT_OTHERS_CAN_SEE`, the same words as the online guide's "What others can see" (a test of
ob-net keeps the two equal). **Continue** goes on and writes a mark for the profile, `<name>.online-notice` beside the
save sidecars (`NFS Underground 2 Mods`, never inside the profiles' folder); **Back** returns to the choice or the code and
stores nothing. With no profile loaded the notice shows once per run. With online off the dialog is not reachable and
nothing is stored. The launcher's Play (which starts the game with a room) does not show it; the Online page carries the
short hint `ob_net::privacy::HINT` next to the switch instead. Shot: `lan_online_notice`.

## Internet lobbies in the LAN tab (#764)

The client side of the server's game rooms (#762). Code: `crates/ob-game/src/online_internet.rs` (the route, the look-up of the
list, the words of the server's refusals), `menus/lan_internet.rs` (the screens' flow), `Role::Server` in `online_net.rs`
and `ob_net::ClientOptions::games` (`GameAsk`: the client sends `ListGames`, `CreateGame` or `JoinGame` in place of the
room `Join` once the hello is in).

- **Setting.** `Settings::lobby_server` (`OVERBRIGHT_ONLINE_LOBBY_SERVER`, the launcher's Online page): a join code naming
  the server (its address and certificate, as `ob-server` prints). Empty: none. `Settings::lobby_server_code` says what
  is wrong with it. A room code is not a server.
- **One seam.** `Route::connect` is the only place the game connects to a lobby server, for the browse that lists games
  (`Browse`) and for the connection a created or joined game lives on (`Net`, `Role::Server`). It is direct today;
  `Route::relay` is where the relay of #763 plugs in, for both at once. A failing route is not replaced by another
  silently.
- **The list.** `lan_lobby_open` and Refresh start one `Browse` next to the network search; `lan_lobby_poll` merges the
  rows (network first, then the server's, each with `LobbyRow::game`). A server that fails leaves `server_failed` shown as
  the lobby's notice. Entries whose track this game lacks, or whose text the font does not draw, are not listed.
- **Create / Join.** Create Game's "Play On" row (`LobbyRows::server_offered` / `on_server`, only with a server set up
  and not when a host edits its room's game), a listed open game, and a typed ten-character code (`GameCode::parse`)
  end in `lan_server_go`: the first-use notice when due, `online_session_start_server` (the one session, #745), the
  status dialog (`LanPage::Server`), then the Game Room when the room state is in (`lan_server_tick`). A refusal, a
  version mismatch or a connection that ended shows a dialog over the lobby (`start_failed_words`); a created game's says
  no game was made on this network instead. The server's code comes with `GameCreated` and is shown in the room
  (`RoomView::join_code`).
- **No failover on a server game.** `Net::on_server` turns the host-handover takeover (#719) off: the server hands the
  room to the next player itself.
- **Tests.** `crates/ob-game-dev/src/tests/lan_internet.rs` (needs the game files; a real `ob-server` with game rooms on loopback):
  no lobby server leaves the tab and Create Game's rows as #748's and opens nothing; a game created on the server, listed,
  joined from the list and by code, left, the code's end, a typo caught before sending, a wrong code told, the countdown
  the server's on both games; an unreachable server told with nothing made elsewhere. `ob-net` `session::tests` (the
  setting), `ob-launcher` `the_lobby_server_is_kept_passed_on_and_checked`, `online_internet::tests` (the words).

