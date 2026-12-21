# Starting an online race from the front end (spike #741)

The question: can the room's race be loaded from the game's front end (the LAN tab's lobby screens, no world loaded)
and not only from free roam, on the existing online code paths, with no rivals and no traffic?

## Result: yes, with named limits

The race loader the online race uses is the one Quick Race calls from its own car select in the front end, so it
needs nothing new to run there. The only thing that stops it today is the online flow's own "busy" rule, which
counts every front-end screen as busy. With that rule opened for the lobby, a hosted room's pick loads the race from
the main menu, holds it on the grid and releases it on the go time as from free roam. What is missing is around the
load, not in it (see "What is missing").

## The code path

Front-end Quick Race (native path, unchanged):
`menus/keys/car_lot.rs` (car select Accept) → `Game::start_race(event, quick = true, from_map = false)`
(`flow/race_setup.rs`) → `start_race_from` → `start_round`. It runs with `sim.drive == None` and the mode a
front-end menu; it builds the track, the car and the race itself.

Online race (`crates/ob-game/src/online_race.rs`):

1. `online_net_tick` (once per simulation tick from `update::update_end`; it runs in the front end too) polls the
   connection and hands each event to `online_event`.
2. `online_event(NetEvent::Load { setup, racers })` asks `online_free_roam()` first. Today that is true only in free
   roam or its pause, map and statistics screens (`online_doing()` names the activity: free roam, paused, the room's
   race, a career race, a shop, a scene or other menus; `Doing::busy` is the rule, and the busy player's note names
   the activity, #767). Each game also tells the server what it is doing (`SetActivity`, `Doing::activity`); the
   server loads a pick only for players in free roam or its pause and sends the room a `SatOut` note for each other
   one (docs/developing/room-protocol.md, "Busy players"), so in the front end (`Menus`) the player is left out of
   the load at once; with the lobby's opt-in (`from_front_end`) the game tells `FreeRoam` there instead
   (`Game::online_activity`), so the server loads it as the game's own check does. A game whose activity had not reached the server yet still ignores the load, and the server
   counts it out after its load time-out (`ob-server` `load_timeout_us`, 30 s), as before.
3. `online_begin_race` writes the pick into the mode's Quick Race record (track, laps, direction; `opponents = 0`,
   `traffic = 0`, no lap knock-out), builds the event with `quick_event`, takes the car from the drive or, with no
   drive, from `quick.car`, drops the drive and calls `start_race(event, true, false)`: the same call as above.
4. `online_take_slot` puts the car on its grid slot; the stage becomes `Ready { lead }` and `Net::race_ready` tells
   the server.
5. `NetEvent::Go` arms the hold (`Stage::Armed`), counted in simulation ticks; `Stage::Running` releases it.
6. `online_race_finished` (from `flow/race_end_impl.rs`, `finish_race`) reports the time or score and calls
   `online_back_to_roam`, which goes to free roam (`explore`), where the results list appears as HUD text.

## The proof of concept

On branch `spike/741-frontend-race`:

- `OnlinePlay::from_front_end` (default `false`; nothing sets it but the test). When set, `online_free_roam()` also
  accepts a front-end menu with no world loaded. With online off there is no `Net`, so nothing of this runs.
- `crates/ob-game-dev/src/tests/online_front_end.rs` (needs the player's game files):
  - `without_the_opt_in_the_front_end_sits_the_race_out`: a game hosting from the main menu with a bot guest; the
    pick reaches it and it stays in the menu, stage `None` (today's rule).
  - `the_front_end_loads_the_rooms_race_and_starts_it_on_the_go_time`: the same with the opt-in; the Circuit pick
    loads from the main menu (about 0.08 s on the development machine), no rivals, the record's opponents and
    traffic 0, stage `Ready`, then `Armed` after the guest is ready, then `Running`; the finish is reported; the
    game then goes to free roam.

Both pass. The held start after `Ready` is the same code for both start paths, so it is the same at every display
rate (inferred from the code; #751's own test at 30, 60, 120 and 200 fps checks it).

## Career with a room attached (#784)

`crates/ob-game-dev/src/tests/online_career.rs` runs the career segment (`dev::playthrough::career_segment`: the career bot's
fixed path from Start New Career with autosave on, until it has raced a circuit, sprint, drag, drift, Street X and URL
event and an outrun, bought a part, been in the garage and a car lot, signed a sponsor, seen a scene, an SMS and a
magazine shoot, and raced from the World Map) twice per rate, at 30, 60, 120 and 200 fps: offline, and joined to a
loopback room whose two other players drive circles round the guest's car (both drawn in nearly every frame). Every
tick's state hashes (root, legacy and v2 columns) and every file of the data folder must be the same; the offline run
makes no network attempt. A planted read of the remote cars in the world update fails it at the first tick it
changes. About 60 s. The same segment is `--flow career`: the sim gate runs it base against new at each rate (online
off against master, save bytes included), and `online_two_hosts.sh socket-trace` traces it for socket calls.

The bot's actions fall on its own 1/30 s steps, so 30 fps (one frame a step) and the faster rates (a 0.25 s race step
is 7.5 frames at 30 fps) differ in when a teleport lands; 60, 120 and 200 fps give the same run. That is the bot's
timing, not the game's (the rate gate covers the game across rates).

## The save when the connection fails (#786)

`crates/ob-game-dev/src/tests/online_save_safety.rs` runs the same segment (`online_career::segment_with`) offline, then in a
room with the guest's connection cut at the worst moments the offline run shows: the middle of the first career race,
the middle of the first shop visit, the tick right before the first save after that race (the autosave falls in the
cut) and free roam after it. The guest joins through a UDP wire the test cuts (`online_career::Wire`: every packet both
ways dropped, the sockets left open), so the real QUIC stack sees the silence. Three cuts:

- a network kill: dropped for good; the guest's game gives up (QUIC idle time-out, 6 s), shows the reason as its note
  and plays on offline; the test then joins it again for the next cut;
- a socket stalled for 10 s: dropped for 10 s, then carried again (the connection has ended by then, as with a kill);
- the host's game dying with its server inside (`Lobby::hosted`): each time the room carries on at the next
  successor's (#719), with the guest in it.
- once, the room's server stopping right before the autosave (`ServerMsg::Kicked(ServerClosing)`, no successor).

Each faulted run must equal its offline run tick for tick (state hashes and the activity, so the game never left its
mode), write the save at the same ticks, each write whole when the next tick looks (it parses, no temporary file
beside it), and leave every file of the data folder byte for byte the same. The autosave after the cut is written in
the very next tick, while the cut is still on and the connection still open: the save never waits for the network.
Kill and stall run with Durable Saves off at 30 fps and on at 120 fps, the host's death with it on and the server's
stop with it off at 60 fps. About 3 minutes in all.

Why it holds: the career's save is written on the game thread (`Profile::save`, `profiles::write`: a temporary file
renamed over the old one) and nothing online is on that path; the connection runs on its own thread
(`ob_net::Client`) and the game only polls its queue once a tick. A connection that ends leaves `Net` in
`Link::Closed` with its reason as the note and the status line; nothing of the career is touched.

What the server-stop run found: a guest the room had made its host (the room's host left before the server stopped)
kept `Net::is_host` after its connection ended, so its free-roam pause menu still offered **Online Race** for a room
that was gone: the menu had one entry more than offline. `Net::is_host` and `Net::barred` now answer for a live
session only (`Net::live`: not `Link::Closed`), so a game whose connection ended has the offline menus.

A connection that ends with nobody carrying the room on (`NetEvent::Closed`) also drops the remote players' feed
(`online.detach()`; a takeover keeps it), and `update_world` holds Free Nitrous Purge and Outrun Road Gap off for a
live session only (`Net::live`), so the player's own choice of both is back in the next ticks
(`the_opt_ins_held_off_online_come_back_when_the_connection_ends`).

## The lobby race start (#751)

Built on the spike (`crates/ob-game/src/online_lobby.rs`); the protocol is version 4's lobby as it was (no change, the
digest is unchanged):

- `OnlinePlay::lobby` replaces the spike's `from_front_end`. `Game::online_lobby_enter` sets it (the Game Room calls
  it when it opens, #749), `online_lobby_exit` and the session's end clear it. `Game::online_lobby_screen` is the
  rule: in the lobby, no race stage, no world, no paused race, on a lobby screen. Today that screen is the LAN tab's
  online screen (`Menu::LanOnline`); the Game Room and the LAN Lobby list add theirs there. Every other front-end
  screen stays busy (the main menu after a quit too). The room is told `FreeRoam` there (`online_activity`), inside
  protocol 4's activities, so the server's lobby countdown loads the ready player.
- Entry points for the Game Room (#749/#750): `online_lobby_stage(LobbySetup)` (host), `online_lobby_ready(bool)`,
  and **`online_lobby_start()`, the Start button**. The server checks every other player is ready, counts its countdown
  down and loads the race; `online_lobby_tick` follows that countdown on the simulation ticks
  (`online_lobby_countdown()`: ticks left, seconds to show, released on the first tick at or after its end).
- The load is the spike's (`online_begin_race`, Quick Race's loader, `quick.car`); `OnlinePlay::from_lobby` marks the
  race. While it is held (`Ready`, `Armed`) the Waiting panel (`online_waiting_quads`, rows from
  `online_waiting_rows`: number = grid slot + 1, name, car, status Loading / Ready / Left from the room state) is
  drawn over the grid in place of the free-roam race's waiting line. Its look follows the observed frame (title
  "Waiting", NAME, Car, Status); the package's own source was not found (inferred).
- **The race-end hook: `Game::online_after_race`.** Every end of the room's race (finish, did not finish, cancelled,
  a failed load) calls it once. A lobby race this player finished or is out of waits on its race with the original's
  "Waiting for final race results..." line (`online_lobby_waits_for_results`; a repeated finish of the world returns
  at once, never the offline post-race screens); the room's results then open #752's Event Results
  (`online_lobby_results` → `lobby_results_open`, the racers and the players that sat out, as `SatOutLine`s from
  `NetEvent::SatOut`), and its Continue leaves the room for the LAN lobby. A cancelled race (also while waiting) or a
  failed load goes to `online_lobby_home` (the race and world dropped, `quick.car` kept, the lobby's screen). A
  free-roam race goes to free roam as before.
- Leave detection: `online_left_race` is true while a stage is held or running and the game is in free roam, or in
  a front-end screen with no drive and no paused race (a Quit to Main Menu from the race's pause). The race's own
  pause, photo mode and menus keep the race. The room is told "did not finish" (`online_race_left`): at once from
  the go time on, otherwise when the go time comes (the server takes the report from its countdown on). This holds
  for free-roam races too: before, a quit to the front end left the stage running and the room was never told.
- Tests (`crates/ob-game-dev/src/tests/online_lobby_race.rs`, need the game files): the lobby race from a room set up by code
  (stage, guest ready, Start, countdown, load, Waiting rows, held, released) starts as the free-roam race at 30, 60,
  120 and 200 fps (`check_starts`, the same checks as the free-roam rate tests) with the countdown released on its
  tick; a quit while running and a quit while loading both reach the results as "did not finish"; the race's end
  waits on the race, opens Event Results with both racers when the room's results come, and Continue lands on the
  LAN lobby out of the room; a cancel goes back to the lobby's screen with the car kept; outside the lobby the same
  screen stays busy.

## What is missing

Left for after the Game Room (#749/#750) and with #752:

- The Game Room calls `online_lobby_enter` when it opens and adds its screen to `online_lobby_screen`; its Start calls
  `online_lobby_start`, its Ready `online_lobby_ready`, its settings `online_lobby_stage`; it shows
  `online_lobby_countdown()`.
- `online_lobby_home` opens the Game Room or the LAN Lobby list (native: the LAN Lobby, screens 8 and 9 of
  docs/notes/front-end/lan-online-flow.md) instead of the LAN tab's screen.
- The race pause's single "Quit to LAN Main Menu" of the original (screen 8) for a lobby race.
- Event Results' host Restart (`RESTART_WIRED` stays false): the original restarts the same race for everybody
  still in the room, but the server's Start needs every other player's ready mark, which a race clears; it needs a
  restart rule in the protocol or the Game Room's ready flow (#750).
- The race world behind Event Results: the race's world is dropped when the screen opens, so it is drawn on black
  (as #752's shots).

The spike's list, as it was:

- The lobby sets `from_front_end` while the player is in the Game Room (or the rule names the lobby screens), not a
  test flag; any other front-end screen stays busy.
- The car from the Game Room's pick: `quick.car` and `quick.parts`, as Quick Race's car select leaves them.
- Leaving the race: `online_net_tick` treats any `Mode::Menu` as still in the race, so a Quit to Main Menu from the
  race pause (front end, no drive) leaves the stage at `Running` and the room is never told. Needs a "no drive and a
  front-end screen" test.
- A cancelled race (`NetEvent::Aborted`) and a failed load go to free roam (`online_back_to_roam`, `explore`); from
  the lobby they must go back to the Game Room.
- The Waiting screen (UI_OLPreRaceStart) while `Ready` and `Armed`.
- `online_hud` draws only in free roam and races: notices sent while the player is in the front end are not shown.

For the lobby race end (#752): built ahead of #751, waiting for it at the places marked `HOOK(#751)`:

- The screen: `screens::OnlineResults` (crates/ob-menus, `online_results.rs`) draws the original's Event Results,
  UI_PostRaceResults in its online form (traced, [lan-online-flow.md](../notes/front-end/lan-online-flow.md) screen
  9). `Menu::LobbyResults` holds it; `menus/lobby_results.rs` fills it from the room's results (`NetEvent::Results`,
  each line with its player and car) and the players that sat the race out (`NetEvent::SatOut`, #767): the racers by
  place, then the sat-out players with no place and what they were doing. Left reads "Disconnected"; a race that
  timed out or ended without a finish reads "--:--.--" (the protocol carries no reason, so the original's drag
  "Blown Engine" / "Totaled" cannot be told). The package has six rows: with more players the local player's row
  takes the sixth line when it is lower.
- Continue (Accept, the help bar's Continue) leaves the room's session and opens what UI_Main's LAN opens
  (`Action::Lan`): the LAN tab's lobby, never the game room (observed in the original). The screen counts as the
  room's race for the busy rule (`Doing::OnlineRace`) until then. No Back.
- Wired by #751 (see "The lobby race start" above): the results arm, the wait on the race and the "Waiting for
  final race results..." line. Still open: the host's Restart (`RESTART_WIRED`, hidden until then: the original
  restarts the same race for the room, "The host has requested to restart the race."); the race world behind the
  screen (the shots draw it on black, as the offline `results` shot).
- Tests: `tests/lobby_results.rs` (the protocol's results from an in-process server and three bots fill the rows;
  Continue at 30, 60, 120 and 200 fps; with online play on a host's Continue ends its room and lands on #747's lobby), `menus/lobby_results.rs` and `online_results.rs` unit tests. Shots
  `lobby_results_host`, `_client`, `_full`, `_eight` in the resolution matrix.

## Drag and Drift in the lobby (#753)

Nothing of the race flow changed: `lan_create::lobby_mode` now says "every mode that races online"
(`online_race::race_mode(mode).is_some()`), so Create Game's Race Mode Select offers Circuit, Sprint, Drag, Drift,
Street X and URL (the original's strip order, without Free Run; Outrun has no online race here). The track list and
options are Quick Race's own for the mode (no Laps row for Drag, as the original shows); the room shows the mode's
own label (`LobbyMode::label`, the original's strings) and "N/A" laps for the unlapped modes. A lobby race loads,
starts and ends exactly as a Sprint does: `online_begin_race` for the mode, Drag with its staging and the common
countdown, Drift reporting the game's own score (`online_race_finished`), and Event Results in the order the room
sends: by time, or by score (highest first, with the Score column) for Drift. Tests: `tests/online_lobby_race.rs`
(`the_lobby_drag_starts...`, `the_lobby_drift_starts...` at 30/60/120/200 fps, `a_lobby_drift_race_ends_on_event_results_in_score_order`,
`a_lobby_drag_race_lists_a_blown_engine...`), `tests/lan_create.rs` (the strip, a lobby game for every mode).
Traced: the original's strip lists Drag and Drift (lan-online-flow.md screen 5, observed). Inferred: their Track Select
and options. Open: a Drag racer's reason ("Blown Engine" / "Totaled") reaches the results screen only if the protocol
carries it (it does not today), so the host's own blown engine reads as no time.

Native behaviour: not traced here. Which loader the original's own LAN start calls is part of #740.

## Estimates

- #751: about 7 hours (was 9). The loader needs no work and the load rule is one condition; the leave check above
  is added to the slice.
- #752: unchanged, about 8 hours.
