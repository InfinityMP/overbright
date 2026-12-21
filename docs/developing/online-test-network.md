# The online test network

`scripts/checks/online_two_hosts.sh OUTDIR [CASE...]` proves the online code without people at real PCs. It needs
only rootless podman (no root, no sudo): the networks, routers and games are containers, the routers are nftables
rules inside a container with two interfaces.

```
 public 10.NB.0.0/24 (the "internet")
   .10 host game        .20 meeting server (rendezvous case) / relay slot / UDP echo      .30 a game placed directly on it
   .41 router of client 1   .42 router of client 2   .43 router of the host
 lan-c1 10.NB.1.0/24   router .2, client 1 .10      (internal networks: no way out but the router)
 lan-c2 10.NB.2.0/24   router .2, client 2 .10
 lan-h  10.NB.3.0/24   router .2, the host .10       (host behind a router: cases nat-blocked, nat-forwarded)
```

`NB` is 77 (`NET_BASE` changes it). Networks and containers are named `ob-online-<pid>-...` and are removed at the end.

## Routers

- cone: rewrites the source address and keeps the game's own port for every destination.
- symmetric: picks a new random port for each destination (`masquerade random`); this defeats hole punching.
- Both answer only the destination a game wrote to first, drop everything else from outside, and forward a UDP port to
  a game inside only when asked to (`nat-forwarded`).

## Cases

| case | what it proves |
|---|---|
| `linux-60-144`, `linux-30-200`, `linux-netem`, `three-games` | a race to the results with each client behind a router; the third game is a second client |
| `circuit-30-200`, `url-60-144`, `streetx-60-120` | a lapped race of three games (the host and two clients, each in another car so the finishes are well apart): every game ran the mode and counted its laps, the games took different grid slots, the live order's place at the line is the results' place (unless two finishes are within 400 ms), and the green falls on the go time at 30, 60, 120 and 200 fps |
| `drift-30-200` | a Drift race of three games (host 30 fps, clients 200 and 60 fps, each in another car): every game scored itself, the score a game reported is its line of the results, the list is ordered by score, the laps counted, and the games took different grid slots. The live order is not shown for a score race, so there is no place-at-the line check (#726) |
| `drag-60-144` | a Drag race (no laps) of two games, host 60 fps and a client behind a cone router at 144 fps; the client's game jumps the light (`OB_ONLINE_FALSE_START=1`, the test driver's way: the original has no false-start rule) and reports "did not finish". Both results lists show it as `DidNotFinish` with no time, the host's game finishes, and the green of the finisher falls on the go time |
| `host-leaves` | three games on one network (host 60 fps, two clients at 60 fps); once both clients log `online: handover ready` the host's container is killed with SIGKILL (no goodbye: the others notice its silence). Within 10 s both clients are back in the room (`OB_ONLINE_ROAM=1`: the test flow stays in free roam and reports when it was back), one of them hosts under the old room code, both see the names `Guest,Guest2`, two players, and take 20 or more poses from the new server in 6 s (#719). Not covered here: the variant through the meeting server, and a successor with another key (in-process tests: `crates/ob-server/tests/handover.rs`, `failover_e2e.rs`) |
| `host-leaves-mid-race` | the same three games (clients at 30 and 200 fps), a sprint; 8 s after both cars were released the host's container is killed. Both clients finish, both show the same results list with both guests `Finished` and the host's line `Left` (the game has no name for a player that left the room, so it reads `Player 1`), each game's reported time is its crossing's, and the crossing on the new server's clock agrees with the race time within 250 ms (#720) |
| `career-host-leaves` | `host-leaves-mid-race` with a career in every game (`OB_ONLINE_CAREER=1`: a fresh career past the intro, held in memory, "Online races count for my career" on); the host picks the first open career Sprint. Both clients show "Counts for your career", finish at the successor, and both results are counted: the note starts "Counted for your career", the career's progress changed, and the guest placed first was paid (#790) |
| `career-no-successor` | the host and one client that offers itself to nobody (`OB_ONLINE_UNREACHABLE=1`, a dev-harness switch), a counted career Sprint; 8 s after the client's car was released the host's container is killed. Nobody takes over: the client reports the room gone, is back in free roam with its career loaded and no race held, counted nothing, got no results, and its career's progress (cash, reputation, stage, events won, filed and tried, races entered, open events) is as it was (#790) |
| `wine-60-144` | the Windows client under Wine in its own container, behind a cone router like the Linux clients; the host is on the public network. Wine is not Windows: the real Windows run is tracked in #691 |
| `nat-blocked` | a host behind a router without a forwarded port cannot be reached: the client fails with a connection error, no race (a passing negative check) |
| `nat-forwarded` | the same topology with the port forwarded: the race is played, so `nat-blocked` fails only because of the router |
| `rendezvous` | `ob-server --rendezvous` on the public network: a host behind a router that forwards its port registers from its listening socket, the returned address is the router's mapped address, a joiner behind another router finds it and proves the room's secret, a planted meeting server naming an attacker is refused, lookups are rate limited, the room part is gone after the host left, and behind a symmetric router the address seen has the router's port for this destination (#712) |
| `relay` | `ob-server --relay` on the public network, host and joiners each behind a symmetric router (nothing forwarded): a direct join fails, a joiner that did not look the room up is refused a channel, and three players join through the relay and sync their clocks with the host (#713; the race itself through the relay comes with #714) |
| `room-relay` | `ob-server --game-rooms` on the public network with low limits (4 KiB/s per player, 1024-byte messages, a 10 s idle timeout, one room per address); its players are `ob-rv-probe room-*` (the room protocol as the game speaks it, poses paced as the game's client paces them). The host behind a cone router (30 fps) creates a game, three players join it with its code (60 fps behind a symmetric router, 120 fps behind another cone router, 200 fps on the public network) and all race 30 s with everything relayed by the server: each gets the three others' poses and the server's log shows nothing of theirs dropped for the bandwidth. A second room from the host's address is refused, a flooder in the room (a full pose every 5 ms and the longest chat line every 70 ms: about 6.5 kB/s the message limits let through) is closed for the rate while the others race on, a silent player is closed by the idle timeout, and the server prints its traffic lines (#763) |
| `nat-cone-punch` | `ob-server --relay` on the public network, host and client each behind a cone router that forwards nothing: the client joins by room code through the meeting server, the direct try fails, both punch, and a full race runs on the punched path (report `path=punched`) while the relay forwards nothing (#714) |
| `relay-cone-symmetric` | the same with the client behind a symmetric router: the punch cannot come through, the race runs through the relay (`path=relayed`, the relay forwarded packets) |
| `relay-symmetric` | host and client both behind symmetric routers, host 30 fps, client 200 fps: a full race through the relay |
| `punch-wine` | `nat-cone-punch` with the Windows client under Wine (#709's container): punched, nothing relayed |
| `lan-short-code` | host and client on one network, no meeting server: the client joins with the room code alone (the host answers the local "who hosts here" question) and races (`path=direct`) |
| `nat-upnp` | the host behind a router with no forwarded port; the router container runs miniupnpd (UPnP and NAT-PMP, nftables build, rootless). The game with port mapping on asks, the join code takes the router's reported address, a client races it, the router holds the mapping while the host runs and none after it quits. Run once per protocol (`nat-upnp-upnp`, `nat-upnp-natpmp`; the game is forced to one protocol with `OVERBRIGHT_ONLINE_PORTMAP=upnp\|natpmp`). The test network has only private addresses, so the game is told (`OVERBRIGHT_ONLINE_PORTMAP_PRIVATE_OK=1`, tests only) to accept one as the router's public one |
| `nat-upnp-off` | a router without such a service and the port forwarded by hand: the game says "port not opened automatically" and the hand-made join code still races |
| `world-16` | `ob-server` with its shared world (#759, `--world --world-capacity 16`) on the public network; 16 simulated players (`ob-rv-probe world`: real QUIC clients, no game) enter it, 8 behind each of two cone routers, and drive circles sending their pose at the server's rate for 20 s (`WORLD_SECS`). Every player is in instance 1, sees all 16 in its world updates and takes poses from the 15 others; the case reports the server's CPU and peak memory and each player's bandwidth (below) |
| `server-world` | the Online tab on a server (#775): `ob-server --world --game-rooms` on the public network and four native games (`--flow server-world`, `crates/ob-game-dev/src/dev/flow/server_world.rs`, keyed as a player keys it) in containers: game 1 behind a cone router (30 fps), game 2 behind a symmetric router (60 fps, a career profile, so it enters with Career), game 3 behind another cone router (120 fps) and game 4 on the public network (200 fps). Each opens Online, types the test network's address into Add server, Refreshes (the row must read the server's name), Connects (the key question, Choose profile), enters the shared world (the entering dialog, then free roam), opens the Server Lobby (game 1 creates "Friday Sprint", game 2 joins it from the list, both chat, ready up and race; games 3 and 4 see it listed with its racers, the players "in a game" and "racing", and the lobby go), takes the lobby's Free roam into the world, sees the three others by name in instance 1 for 10 s while driving, takes Quit to Main Menu back to the Online Main Menu of the same server (the session over), and logs off to the main menu. Game 4 stays; once games 1 to 3 are done the server is stopped, and game 4 must show the note, keep driving offline (it moves), have no other cars left, and reach the main menu through Quit. The server's log counts four entries and an empty world. Nothing in the player's own folders changes |
| `server-challenge` | challenges and boards on one server (#781, #991): a single `ob-server --world --hub --store --game-dir --worker --weak-sandbox` on the public network (the lobby, the world, the trials and the boards on one address; the store holds three times seeded by `ob-rv-probe seed-board`, the verify worker's own re-drive has its end-to-end test) and four native games (`--flow server-world` with `OB_SW_CHALLENGE=1`): game 1 behind a cone router (30 fps), game 2 behind a symmetric router (200 fps), game 3 behind another cone router (60 fps), game 4 on the public network (120 fps). Each opens Online, adds the server, enters the Online Main Menu and from its strip reads Challenges (the trial list: the daily run and the seeded trial) and Rankings (the seeded trial's board in the Rankings screen with its label "This server only, not verified worldwide", the three rows the same in all four games, none marked as the player's own; another trial's empty board gives its "Nobody" dialog), then enters the world and plays a player challenge with its partner (1 with 2, 3 with 4): the challenger's pause menu offers Challenge, the first challenge is declined by the partner's popup (the challenger gets the note), the second is accepted, both drive the Sprint with the AI racer, and the server's verdict (one winner, named alike by both games) ends it in free roam. The server's log counts two verdicts, none not counted. Nothing in the player's own folders changes |
| `server-traffic` | shared traffic with four real games (#864): `ob-server --world --traffic shared` on the public network and four games (`--flow server-world` with `OB_SW_TRAFFIC=scenario`, same routers and rates as `server-world`: 30, 60, 120 and 200 fps) entering the world one after the other (game 1 first, so the owner; game 4 25 s late). Each game writes `trace.txt` (the traffic cars it sent and received, and what it drew on a 100 ms grid of the server's clock) and `scripts/checks/traffic_trace.py` sets the four side by side: every received car is, to the bit, the car some game sent at that send time; the cars drawn at the same grid time are the same to the bit in every game; the owner leaves and another game is the owner within 3 s; the late game has cars the owner sent before it came within 3 s; game 3, put 4 km away, is alone within 2 s and receives nothing, and is in the group again within 3 s of being put back; never two owners of one group at once. Also: no send lists a car twice; every car of the old owner's that the new owner had received and that was within 250 m of a game still there is sent on by the new owner; every car sent is within 600 m of a player of the group (`pos` lines). `server-traffic-ghost` runs the same scenario with `--traffic ghost` (no car is taken) |
| `traffic-measure` | the bandwidth and CPU with the traffic off (`--traffic local`) and on (`ghost` and `shared`), four games per run, 40 s after 8 s, per game and for the server, against the protocol's budget; report-only (numbers below, "The server-traffic case") |
| `routers` | the cone router keeps port 5555 for two destinations, the symmetric one does not, an unsolicited datagram from another port of the echo is dropped |
| `lan-lobby` | two native games on this machine (no containers, loopback, ports of their own) through the LAN lobby's screens: Create Game, the list, Join code, car and Ready, chat, countdown, Kick Player, and two races: Start Race, an AI-driven race in both games (host 30 fps, guest 200 fps), Event Results, Continue to the LAN Lobby, Create Game and Join code again, race again; results lists, go times, held ticks and green agree (#747-#752, #754) |
| `lan-lobby-three` | three native games through the same screens, two runs: host 30 and guests 120 and 200 fps, then host 200 and guests 60 and 30 fps, each guest in another car; every game's results list is the same and each green falls on the go time (#754) |
| `lan-discovery` | the lobby's question on machines with several adapters (#754): two internal dual-stack (IPv4 + IPv6) networks; the game (`ob-rv-probe lan-host`, the game's own answer function) on both or on one, the asking machine (`ob-rv-probe lan-find`) with two adapters and its default route out of the other one, or with a VPN-like interface (`vpn0`) holding the default route: each lists the game once at its IPv4 address. The question goes to every up network's own broadcast address as well as 255.255.255.255 (`ob_net::discovery::local_broadcasts`, Linux and other Unix). On Windows the same list comes from `GetAdaptersAddresses` (up adapters, not loopback, tunnel or PPP; the pure part is unit-tested, the listing is run under Wine). **Not covered:** a real Windows PC with a VPN or two adapters (no such machine in the test network) |
| `socket-trace` | online off: the game under gdb makes no `socket`/`socketpair` call, in the explore shot and in the career segment (`--flow career`); the check passes only if a planted socket and the game with online on are seen by the same tracer |

The test flow takes the race mode from `OB_ONLINE_MODE` (`sprint`, `circuit`, `url`, `streetx`, `drift` or `drag`; another value is an
error, so a case naming a mode the room cannot play yet fails instead of racing a sprint) and the laps of a lapped mode
from `OB_ONLINE_LAPS` (default 2). `OB_ONLINE_CAR` picks each game's car.

## The shared world measure (#759)

`scripts/checks/online_two_hosts.sh OUT world-16` (only `ob-server` and `ob-rv-probe` are built, in the container). The
probes measure each simulated player's traffic over the 20 s after a 3 s warm-up, from the client's own byte counters
(QUIC payload and headers both ways); the server's CPU time is read from its container's process over the whole probe
run (joins included).

Recorded 2026-12-18 (16 players in one instance, 20 s, two probes of 8 behind cone routers; the containers share one
desktop PC with other work running, so the CPU figure is an upper bound):

| Measure | Value |
|---|---|
| Players, instance | 16 in instance 1 (capacity 16), every one saw 16 in its updates |
| Poses in, per player | 429.5 a second (15 others x about 28.6) |
| Download per player | about 44.1 KB/s (353 kbit/s) |
| Upload per player | about 6.9 KB/s (55 kbit/s) |
| Server CPU | 4.2 % of one core over the 30 s run, joins included (about 0.26 % per player) |
| Server peak memory | 10.6 MB |

A second run on the same day, after game rooms (#762) joined version 5, gave the same picture: 16 of 16 seen,
about 424 poses in and 43.3 KB/s down and 7.0 KB/s up per player, the server at 2.9 % of one core over 37 s and
8.5 MB at its peak.

The probes enter their players one after another: the server counts each try of its code's secret per address while
it runs, and more than three tries under way from one address lock that address out for a while (`ob_net::pake`), so
16 players behind one router entering at the same moment would not all get in. A game enters one player per
address, so this concerns big groups behind one address (#760 and #782 look at the limits a world server needs).

These figures were taken before interest management (#770, below): every pose then went to every other player of the
instance, so a player's download grew with the instance: about (players - 1) x 30 poses a second x the pose datagram.

## Interest management measure (#770)

Since #770 a world player gets near players' poses at the full rate and far ones slower, at most `--world-pose-cap`
poses a second (default 240; the rules are in [room protocol, The shared world](room-protocol.md#the-shared-world-version-5-the-world-feature-bit-759)).
Two measures:

- **On the Hub** (`cargo test -p ob-server --test interest`, deterministic, no network): 64 simulated players for
  20 s, spread over eight meeting points 1.2 km apart and all in one 35 m square. The test checks every player's
  poses a second against the cap and its pose datagrams against the cap times the largest pose datagram, and that
  every player still gets every other one.
- **Over real QUIC on one machine** (`ob-rv-probe world-local N SECONDS SPACING_M POSE_CAP`: its own world server on
  loopback, N players, one lane each, lanes SPACING_M apart, measured from the clients' own byte counters, QUIC headers
  and acknowledgements included, over SECONDS after a 3 s warm-up).

Recorded 2026-12-18 on one desktop PC with other work running (64 players, 20 s each):

| Case | Poses in per player a second (mean, most) | Download per player (mean, most) | Upload per player |
|---|---|---|---|
| Crowd (lanes 2 m apart), cap 240 | 230.8, 232.1 | 23.7 KB/s, 24.1 KB/s | 5.2 KB/s |
| Spread (lanes 40 m apart, 2.5 km wide), cap 240 | 231.8, 235.4 | 23.4 KB/s, 24.5 KB/s | 5.1 KB/s |
| Crowd, no cap (`0`: all near, as every pose went before #770) | 1319.1, 1343.7 | 120.6 KB/s, 122.9 KB/s | 6.6 KB/s |

A pose costs a player about 102 bytes of download on the wire, so the default cap holds a player's download at about
24.5 KB/s (about 200 kbit/s) however many players its instance holds. Without the cap the 64 players' sends did not even
reach the full 30 a second each on the one machine (about 1320 of 1890 a second came in), so the uncapped figure is a lower
bound. The 256-player case and the server's CPU per player are below.

## The 256-player measure (#793)

The target is at least 256 players in one world instance on a small server with 2 vCPUs. Two measures:

- **On the Hub** (`cargo test -p ob-server --test interest a_256_player_world`, deterministic, no network): 256
  players for 12 s, all in one 80 m square and spread over eight meeting points 1.2 km apart. Every player stays
  within the cap and its byte bound, hears every one of the 255 others, and never waits 2.5 s for a pose of any of
  them (a game stops drawing a car after 3 s). One pose a second from 255 others would pass the default cap of 240,
  so the floor is stretched to one every 1.063 s instead of dropping the farthest (room protocol, The shared world).
  `cargo test -p ob-server --test world full_256_player_instances` fills two instances of 256: the 257th player opens
  instance 2, the 513th is told the server is full, a freed seat in instance 1 is filled first.
- **Over real QUIC on one machine** (`ob-rv-probe world-local N SECONDS SPACING_M POSE_CAP [CAPACITY [INSTANCES]]`:
  the probe and its world server in one process on loopback). Besides the `WORLD` line it prints `WORLD-CPU`: the
  server thread's CPU time (user and system, from `/proc`) over the measured seconds as a share of one core, the same
  per player, and the machine's load average. The server runs every room, world and its network on that one
  thread, so one core of a 2-vCPU server is what it can use (the other is left to the system and its network
  stack); the case passes with `WORLD-OK` and the server thread under three quarters of one core.

Recorded 2026-12-19, 20 s each after a 3 s warm-up, default pose cap 240. The machines were shared with other work
(builds and test gates), so the CPU figures are upper bounds; the load average is the one at the end of each run.

| Case | Machine (load) | Poses in per player a second (mean, most) | Download per player (mean, most) | Upload per player | Server thread, share of one core | Server CPU per player |
|---|---|---|---|---|---|---|
| 256 in one instance, crowd (lanes 2 m apart) | 16-thread desktop (load 159) | 239.9, 242.4 | 23.9 KB/s, 24.5 KB/s | 4.8 KB/s | 48.1 % | 0.19 % (1.9 ms a second) |
| 256 in one instance, spread (lanes 40 m apart, 10 km wide) | 16-thread desktop (load 149) | 240.1, 242.5 | 23.7 KB/s, 24.2 KB/s | 4.7 KB/s | 51.4 % | 0.20 % (2.0 ms a second) |
| 256 in two instances of 128 | 16-thread desktop (load 138) | 227.5, 230.4 | 22.6 KB/s, 23.4 KB/s | 4.8 KB/s | 46.2 % | 0.18 % (1.8 ms a second) |
| 300: instance 1 full at 256, 44 sent to instance 2 | 16-thread desktop (load 85) | 234.9, 242.3 | 23.3 KB/s, 24.6 KB/s | 4.6 KB/s | 58.7 % | 0.20 % (2.0 ms a second) |
| 256 in one instance, crowd (lanes 2 m apart) | 12-thread machine, shared with other builds (load 33) | 239.2, 240.2 | 24.4 KB/s, 24.9 KB/s | 5.2 KB/s | 63.9 % | 0.25 % (2.5 ms a second) |
Every run ended with `WORLD-OK`: every player knew every other player of its instance and had poses from each.
For comparison, 64 and 128 players on the same desktop took 11.2 % and 20.6 % of one core: about 0.16 to 0.20 % of
a core per player, growing a little faster than the player count (each plan sorts every player's neighbours).
A player's download stays at about 24 KB/s (about 200 kbit/s) whatever the instance's size, so a 256-player
instance sends about 6.1 MB/s (49 Mbit/s) and takes about 1.2 MB/s (10 Mbit/s); the operator's uplink, not the
CPU, is the first limit on a small server.

What the measure found and fixed:

- **Players vanishing past 240.** With the default cap, one pose a second from each of 255 others did not fit, so
  the 15 farthest got nothing and their cars would have disappeared. The floor now stretches (above).
- **The server's socket overflowing.** All players' poses and acknowledgements come in on one socket, about 40 000
  datagrams a second at 300 players; the system's usual 208 KB receive buffer overflowed (some 190 000 datagrams
  dropped on the server's socket in 40 s), and joins past about 240 players timed out in three of four 300-player
  runs. Servers now ask for 4 MB each way (`ob_net::SERVER_SOCKET_BUFFER`; Linux caps it at `net.core.rmem_max`
  and `wmem_max`, and the server logs what it got at `RUST_LOG=ob_net=info`); the next three 300-player runs all
  passed. On a busy machine the socket still drops some datagrams when the server thread is not scheduled for a
  while; an operator can raise `net.core.rmem_max` for more room.
- **A full queue.** A connection whose control messages back up past its queue is dropped as before; the server now
  logs it (`connection N dropped: it does not take its control messages`) instead of doing it silently.

## The server-world case (#775)

`online_two_hosts.sh OUT server-world` runs the walk of [the player's guide](../playing/online.md#the-online-tab-a-walk-through)
on the test network with the real screens. Each game writes a report (`OB_SW_REPORT`, key=value lines) that the case reads:
`servers_screen`, `listed` (the address typed), `row` (what Refresh showed), `profile_chosen`, `status` (the Online Main Menu's
line), `career`, `entering_dialog`, `entered`, `others` (names in the feed), `world_players`, `instance`, `drove_m`,
`back_on_online_main`, `session_ended`, `logoff_question`, `logoff`; game 4 reports `lost_note`, `lost_others`,
`lost_still_driving`, `lost_moved_m` and `left_to_main` instead of the last four. `SW_HOLD` (seconds in the world, default 10) and
`SW_TIMEOUT` (default 900) tune the run. Before the world every game opens the Server Lobby (`ob-server --hub`, `OB_SW_HUB=1`): report keys `hub_entered`, `hub_players` (all four names),
game 1's `lobby_room`, `chat_ok` and `r1_*` (the race's keys, as `--flow lan-lobby`'s), game 2's `hub_row` and `lobby_joined`, games 3 and 4's
`hub_saw_in_game`, `hub_saw_racing`, `hub_lobby_racers`, then `hub_all_back` and `free_roam_from_hub` (the lobby's Free roam button is how
the world is entered). Every game also says a line in the Server Lobby's chat (with a control character and a `^` typed into it) and must show the three others' lines cleaned (`hub_chat_ok`); invitations and Join friend are checked by the in-process tests, not here.

The Online tab's screens are in the resolution matrix at every size and aspect ratio ([resolutions](../notes/graphics/resolutions.md)):
the Servers screen (empty, listed, the address box with its on-screen keys, its refusal, Remove), the key question, a changed
key, Choose profile and its load question, the key that could not be made, the Online Main Menu, its Logoff question and
the lost-server screen, the world's entering and refused dialogs and the free-roam note after a lost server
(`online_world_note`). With online off, `online_off.sh` also traces `--flow server-world` with `OB_SW_OFF=1`: the Online tab is the
original's EA login, no Servers screen opens, and the run makes no socket call.

## The server-challenge case (#781, #991)

`online_two_hosts.sh OUT server-challenge` is the one-server check for challenges and boards: ONE `ob-server` answers the lobby,
the world, the trials and the boards on one address (`--world --hub --store FILE --game-dir DIR --worker PATH --weak-sandbox`; the
weak sandbox because a rootless container cannot lock the worker down further, the real lockdown has its own check in
`server_image.sh`). Before the server starts, `ob-rv-probe seed-board STORE TRIAL NAME:MS[:w]...` puts three times in its store as a
verified run leaves them (the verify worker's re-drive of a recorded run has its own end-to-end test; this case needs rows to read,
the same rows for four games). The games are `--flow server-world` with `OB_SW_CHALLENGE=1` (`boards_phase`, `challenge_phase`);
`OB_SW_BOARD_TRIAL` names the seeded trial. Report keys: `strip_challenges`, `strip_rankings`, `challenges_trials`,
`challenges_daily`, `challenges_has_trial`, `board_label`, `board_rows` (`place|name|ms|mark;...`), `board_mine`, `empty_board`,
`boards_back_on_online_main`, `challenge_partner`, the challenger's `challenge_offered` and `challenge_tries`, the other
game's `popup_1_from`, `popup_1_rows`, `popup_2_*`, and for both `challenge_notes` (every note the game showed: the decline, the
acceptance, the verdict), `challenge_seconds`, `challenge_back_in_free_roam`. The challenge races run at 30/200 and 60/120 fps
(each pair across two display rates); the starts, countdowns and results are released by the simulation's ticks, so the pair
agrees at any rate (the in-process two-player tests are `crates/ob-game-dev/src/tests/server_boards.rs` and `online_e2e.rs`). `SW_HOLD`
(seconds in the world after the verdict, default 8) and `SW_TIMEOUT` tune the run.

## The server-traffic case (#864)

`online_two_hosts.sh OUT server-traffic-ghost` (and `server-traffic`) runs the scenario of `traffic_phase`
(`crates/ob-game-dev/src/dev/flow/server_world.rs`, `OB_SW_TRAFFIC=scenario`) with the four games of the server-world case: games enter
the world at `OB_TW_WAIT` seconds (0, 4, 8, 25), game 1 leaves 10 s after game 4 came, then game 3 is put on the shop trigger farthest
from the group (4147 m here) for 10 s and back. The games drive nothing. `dev::traffic_tap` (the hooks `traffic_out` and
`traffic_in` in `dev_hooks.rs`; stubs in the shipped game) writes `trace.txt`: `S` lines for the cars a game sent, `R` for the
cars it received, each with the send's server time, the car's identity and a hash of its wire fields; `D` lines for the cars it drew at
a 100 ms grid time of the server's clock within 140 m of its own car; `E` lines for its role (alone, owner or member of a group) and what its
traffic holds, and `pos` lines with its player's place (every second and when it was put elsewhere). `traffic_trace.py` judges them (rules in its header) and prints the numbers.
At 30, 60, 120 and 200 fps the same sends reach every game bit for bit (2842 cars received, none differing, 603 cars drawn in two games at the
same grid time, none differing; 2026-12-20).

**Found by the case and fixed** (the rules `once`, `takeover` and `near` of the judge hold them; in-process tests in
`test_city_shared_traffic.rs`):

- With `--traffic shared`, a member that hit a shared car could run it twice: a role the server sent before it had the
  take listed the car under nobody, the game forgot its take, drew the owner's copy again and took that one too on the
  next contact. Both copies went out in every send; the server refused the batches (`car twice`) and removed the game
  ("removed for bad messages"). A take now stays the game's until a role lists it under it or under another member, and
  a game never draws a car it runs (`a_take_the_server_has_not_answered_yet_is_one_car`).
- When the owner left, the new owner parked the cars it adopted where no lane runs their way (resting after a hit), so
  they vanished for the others after 1.5 s; they now keep a lane and are sent on
  (`a_new_owner_sends_on_every_car_it_drew_a_resting_hit_one_too`).
- A game that became a member gave the owner its own placed cars wherever they were (the owner sent cars 4 km from its
  group after game 3 came back); it now hands over only the cars within 250 m of the group's players
  (`a_new_member_hands_over_only_the_cars_near_the_group`).

## The traffic measure (#864)

`online_two_hosts.sh OUT traffic-measure` runs the four games (30, 60, 120, 200 fps, all at the spawn, no driving) three times, with the server's
traffic `local` (nothing shared on the wire), `ghost` and `shared`, 8 s warm-up and a 40 s window. Each game counts its own CPU time and its
container's network bytes (IP packets with their QUIC headers) over the window; the server's CPU is read from its `/proc/1/stat` over the same seconds and its byte rates
from its own `traffic:` lines. The budget is the protocol's: a member's allowance is 250 cars a second and the owner's sends 120 a second, a car about 50.7
bytes on the wire (456 bytes for nine), so at most 12.4 KB/s more download for a member and 5.9 KB/s more upload for the owner, and the server thread under three
quarters of one core (as the 256-player measure). Recorded 2026-12-20 on the 16-thread desktop, shared with other work (load 15 to 23; the games run headless, so
their CPU is the game's own, no drawing):

| Game (fps) | Download off, on | Upload off, on | CPU off, on (share of one core) |
|---|---|---|---|
| 1, the owner (30) | 11.8, 11.9 KB/s (+0.1) | 6.7, 8.8 KB/s (+2.2) | 1.4 %, 1.6 % |
| 2, member (60) | 11.7, 12.5 KB/s (+0.9) | 6.7, 6.9 KB/s (+0.2) | 1.5 %, 1.5 % |
| 3, member (120) | 11.7, 12.5 KB/s (+0.8) | 6.7, 6.9 KB/s (+0.2) | 1.6 %, 1.6 % |
| 4, member (200) | 13.3, 13.8 KB/s (+0.6) | 5.9, 6.1 KB/s (+0.2) | 1.6 %, 1.6 % |
| Server, four players | 8.3, 11.7 KB/s in | | 0.6 %, 0.7 % of one core; out 25.0, 26.5 KB/s |

Within the budget everywhere: the owner's +2.2 KB/s upload against 5.9, a member's at most +0.9 KB/s download against 12.4, the server at 0.7 % of a core.
The rest of the bytes (about 12 KB/s down and 6.7 KB/s up in every row) are the players' own poses and acknowledgements, and the same with the traffic off. What the
numbers do not show: the free-roam traffic around four players at the spawn is a few cars (the pool holds about 3 per game), so the traffic uses only a small
share of its allowance; the allowance itself, 250 cars a second to a member, is the worst case and is within the budget by its definition. A run with
`shared` (takes on) loses games 2 and 4 within the window (the finding above), so it has no numbers.

## The wine image

`wine-*` cases run the Windows dev-harness `game.exe` in `localhost/overbright-online-wine:<hash>`: the host image plus
WineHQ (`WINE_PACKAGE`, default `winehq-stable`, from WineHQ's repository because Ubuntu 22.04's own Wine is too old)
and Xvfb. It is built on the first run and kept. The container starts its own Xvfb on `:99`, makes a prefix in its work
folder (sound drivers off) and runs the game; nothing of it touches the machine's Wine, display or home folder.

## No skips

A case that cannot run (no `tc netem` in the container, no gdb, no Wine or no Xvfb in the container, the wine image not building, no free network range, a router that did
not start) is reported as `FAIL (reason)` and fails the run: a skipped network case proves nothing.
