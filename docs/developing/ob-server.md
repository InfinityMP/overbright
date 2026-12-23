# Running ob-server

`ob-server` is Overbright's online server as a program of its own (crate `crates/ob-server`). A game that hosts
runs the same server inside its own process, so players do not need this program. It is for developers and
for anyone who wants a server that stays up without a game running beside it. Players' side:
[Online play](../playing/online.md).

## Build and start

```
cargo build --release -p ob-server
target/release/ob-server --advertise 203.0.113.7 --identity server.id
```

It prints the address it listens on, the short **join code**, the **room code** (for players on the same network)
and the 0.10.0 long code. After five wrong tries it makes a new code and prints `code renewed (n failed tries)` with
the new codes. Players paste a code on the launcher's Online page
in **Join a game** mode. The first player in the room is its host: that game's free-roam pause menu offers
**Online Race**. Stop the server with Ctrl-C (or SIGTERM).

| Option | Default | What it does |
|---|---|---|
| `--port N` | 27020 | The UDP port it listens on. |
| `--bind ADDR` | 0.0.0.0 | The local address it listens on. |
| `--advertise IP` | the bind address (127.0.0.1 for 0.0.0.0) | The address the join code names: the one players reach the server at. |
| `--game-dir DIR` | none (or `OVERBRIGHT_SERVER_GAME_DIR`) | The folder of your own copy of the game: the server then has track data ([The server's game data](operator-data.md)). A bad folder is a plain error and the server does not start. |
| `--identity FILE` | none | Keeps the server's key and certificate in FILE (made if missing) and the room code (room part and secret) in `FILE.secret`, so the codes stay the same across restarts (a renewed code is written there). Without it every start makes a new key and a new code. |
| `--no-long-codes` | off | A long code (pinned certificate) then only takes a dropped player's slot back with its resume token. Without this option long codes join as new players without the secret, so anybody who can reach the server can join; use it when the room code's secret should protect the server. |
| `--name TEXT` | none | The server's name in the answer to the server-info query (up to 24 characters the game's font draws: Latin letters with accents, digits, punctuation; no space at either end). The query says nothing else about you. |
| `--no-query` | off | Do not answer the server-info query and do not offer its feature bit. Players' Servers screen then shows "no answer" for this server until they join. |
| `--max-players N` | 64 (with `--world`: 64 plus the world's seats) | Most players connected at once. |
| `--room-capacity N` | 8 | Most players in a room. 8 is also the highest: a race grid has eight slots, so the server refuses a larger value at start and a room never takes a ninth player (the joining game says "the room is full (8 players at most)"). `--max-players` counts all rooms together. |
| `--countdown SECS` | 14 | Seconds from "everyone is ready" to the green. A game plays the sprint's start scene and countdown (about 11 s) before the green, so a value under about 12 starts the race late. Range 1 to 120. |
| `--no-chat` | off | Offer no typed chat: the hello leaves the `CHAT` feature bit out and every chat line is refused. With chat on, a room's host can mute players; the server relays a line and keeps none ([room protocol, Chat](room-protocol.md#chat-version-4-the-chat-feature-bit)). |
| `--no-challenges` | off | Offer no player challenges (protocol version 6, #778; a config switch too: `no-challenges`): the hello leaves the `CHALLENGES` feature bit out and every challenge is refused ([room protocol, Player challenges](room-protocol.md#player-challenges-version-6-the-challenges-feature-bit-778)). |
| `--chat-ban FINGERPRINT` | none | Refuse chat from the key with this fingerprint (four groups of four hex digits, as the log writes it when the key tries to chat or is muted); repeat for more keys. The player can still race. A player with a new key is a new player. |
| `--game-rooms` | off | Game rooms (protocol version 5, #762): hosts create lobby games on this server, each with a ten-character join code the server makes and resolves (nowhere else), and players see the server's list of games. Wrong codes lock an address out (5 within 10 minutes: 10 minutes), the whole server takes at most a burst of 20 wrong codes and then one every 2 seconds, an address holds at most 2 games, and a game's code ends when its room closes ([room protocol, Game rooms](room-protocol.md#game-rooms-version-5-the-game_rooms-feature-bit)). Without it the server offers no `GAME_ROOMS` feature bit. |
| `--max-games N` | 16 | With `--game-rooms`: most rooms at once (game rooms and named rooms together). |
| `--rooms-per-address N` | 2 | With `--game-rooms`: most rooms one address holds open (the games it created and the named rooms it opened; an IPv6 address counts by its /64). |
| `--player-bandwidth KIB` | 8 | KiB per second each connection may send, every message its rate limits take counted at its size on the wire, with a burst of twice that (at least 4; an honest game sends under 2.6). Past it messages are dropped, and after 60 the connection is closed. Each connection's bytes are logged when it goes. The server relays all lobby and race traffic of its rooms, so what it sends is the players' traffic times the others in their rooms. |
| `--max-message BYTES` | 4096 | The longest control message taken (1024 to 4096; the longest a game sends is under 512). A longer one counts as malformed. |
| `--idle-timeout SECS` | 60 | Close a connection the server heard nothing from for this long (0: never; otherwise at least 10). A game pings twice a second, so this only ends clients that hold a place without playing. A game that hosts has no idle timeout. |
| `--world` | off | The shared world (protocol version 5, #759): players can enter a free roam the server keeps, with no host ([room protocol, The shared world](room-protocol.md#the-shared-world-version-5-the-world-feature-bit-759)). Without it the hello leaves the `WORLD` feature bit out and a world join is refused (`NoWorld`); a game that hosts never runs one. |
| `--world-capacity N` | 64 | With `--world`: most players in one world instance (1 to 65535; no fixed cap in the project: the bandwidth and CPU it takes are the operator's to judge; 256 players in one instance are measured in [online-test-network.md](online-test-network.md#the-256-player-measure-793)). |
| `--world-pose-cap N` | 240 | With `--world`: most poses a second one player is sent (interest management, #770): near players come at the full rate, far ones slower, and a crowd is cut to this many, nearest first ([room protocol, The shared world](room-protocol.md#the-shared-world-version-5-the-world-feature-bit-759)). 0: no cap. The download it allows per player is measured in [online-test-network.md](online-test-network.md#the-shared-world-measure-759). |
| `--pose-batch-ms N` | 20 | With `--world`: milliseconds (0 to 200) the pose of a car more than 1 km away may wait to leave with others for the same player in one datagram (#795, [room protocol, Compact poses](room-protocol.md#compact-poses-the-compact_pose-feature-bit-795)). Nearer cars, and every car of a room, are never held. 0: nothing waits. |
| `--world-instances N` | 4 | With `--world`: most world instances. A new player goes into the lowest-numbered instance with room; when every running one is full a new one starts; when all are running and full, the server is full for world players. `--max-players` counts world and room players together: left out, it becomes 64 plus every world seat (capacity x instances), so every instance can fill; given smaller than the world's seats, it is kept and the server says at start that the last instances cannot fill (#793). |
| `--traffic MODE` | `shared` | Free roam's traffic for players driving near each other (protocol version 5, #864; [room protocol, Shared traffic](room-protocol.md#shared-traffic-version-5-the-traffic-feature-bit-864)): `shared`, the same cars for all of a group, one game running them; `ghost`, shared, but players' cars go through them; `local`, every player runs its own, as offline. Rooms and the shared world alike. |
| `--hub` | off | The Server Lobby (protocol version 5, #772): who is on the server and what each is doing (in the lobby, in a game, racing, in the shared world), the lobby games pushed to the lobby, and invites into lobby games ([room protocol, The Server Lobby](room-protocol.md#the-server-lobby-version-5-the-hub-feature-bit-772)). Only players that entered the lobby are listed. Invites are held to 3 at once and 6 a minute per player, 8 open per player each way, and a 2-minute pause after a decline. Lobby members count against `--max-players`. Without it the hello leaves the `HUB` feature bit out; a game that hosts never runs one. |
| `--world-key-wait SECS` | 10 | With `--world`: how long a player has to prove its player key after entering the world (`KickReason::NoKey` after it). 0: no key is asked, and then no ban by key holds in the world. See [Trust model](#trust-model-and-moderation-760). |
| `--ban FINGERPRINT` | none | Take the key with this fingerprint off the server (rooms, game rooms and the world) whenever it proves itself (`KickReason::Banned`); repeat for more. Unlike `--chat-ban`, the player cannot stay to race. |
| `--ban-file FILE` | none | The ban file, read at the start (a mistake stops the start with its line) and again within 2 s of every change: `FINGERPRINT [note]` bans a key, `kick FINGERPRINT [note]` takes the key off the server once, when the line is new, and bars it for 10 minutes (`KickReason::Barred`); `#` starts a comment. A file that does not read later keeps the last list in force and says so in the log. |
| `--name-filter FILE` | none | Words a player name may not contain, one per line, `#` comments. Case, spaces, punctuation and anything but letters and digits are ignored on both sides ("R.u.d-e" contains "rude"). A join is refused (`BadName`), a name change answered `Error(BadName)`. |

Every 10 seconds while players are on, the server prints `traffic: P players in R rooms, X B/s in, Y B/s out`: the
messages it took and relayed (without QUIC's own bytes); when a connection goes, its log line says its bytes, its
rate and what was dropped for the bandwidth or the size. The limits and how a game room is relayed:
[room protocol, Game rooms](room-protocol.md#game-rooms-version-5-the-game_rooms-feature-bit).

Every option below can also be written in a config file (`--config FILE`, checked with `--check-config`, plus the rate-limit
settings, `--chat-ban-file` and the chat limits that only the file and these flags carry): see
[Running a lobby and world server](../running-a-lobby-server.md).

Nothing is stored except the identity file (a verified-play server also keeps its store, below). Logging follows `RUST_LOG` (default `info`).

## Trust model and moderation (#760)

Nothing is checked on the client. The server takes what a game says (its name, car number and colour, its poses, its
finish report) as a claim and checks it with its own clock and its own data; the game's own checks are only there to
spare an honest player a refusal. What this does and does not give:

- **A profile is identity and look only.** It carries a name, a car number and a colour. Money, owned cars and
  upgrades stay on the player's machine; the server never asks for them and never believes a performance figure from
  a client. What a car can do is the server's **car table** (`ob_server::CarTable`), made with `--game-dir` from the
  operator's own copy of the game: every car a player can own (the car lots' cars and SUVs; no traffic car), each with
  its fastest believable speed: its drag-limited top speed (where the drag passes the acceleration curve, 0x5B5940)
  with every performance package fitted at level 3, or stock if higher (`OperatorData::car_top_speeds`; 91 to 101
  m/s for the 31 ownable cars of the PC copy), plus a quarter and 10 m/s for nitrous, downhill runs, slipstream and
  bumps (`CarTable::believable`: 124 to 136 m/s; the margin is **inferred**, no honest drive was measured against
  it). A join or a profile change with a car not in the table
  is refused (`RefuseReason::BadCar`, `ErrorCode::BadCar`); every pose of the player, in a race and in the world, is
  held to its car's speed (never above `max_speed_mps`, 150 m/s). Without game data the server knows no car: every
  car number is taken and the server-wide limit holds.
- **Poses** are range checked on decoding (finite, coordinates within 100 km, speeds within 1000 m/s, rpm, spin; a
  pose that fails is a malformed message) and on the server: in the shared world, steering outside -1..1, pedals
  outside 0..1 (the game clamps both before it sends) or an orientation that is not a unit quaternion
  (`Violation::Range`), a speed above the car's, a jump farther than the speed allows in the time since on the
  server's clock (a teleport), and more than `world_reset_burst` resets (10, back at 10 a minute) are flagged. A
  flagged world pose is not relayed. Flags count at most once per `flag_cooldown_us` (1 s), so a burst of glitches is
  one flag; at `max_flags` (3) the player is taken out of the world (`Removed(Flagged)`) and its name and key are
  barred from the world for `world_bar_us` (10 minutes; `Refused(Removed)`, `Kicked(Barred)`). Races keep their own
  checks ([Fair play](../playing/online.md#fair-play)): there a flagged pose is still relayed and the result is marked.
- **Rates.** Every connection has its own limits: control messages (15 a second, a burst of 30; 60 over the limit is
  a kick), poses (the hello's rate and a little more; eight times the rate for a second is a kick), clock pings,
  lobby messages, quick chat and chat lines. Joins have a step budget and a cap, addresses a handshake and a try
  limit (three join-code tries under way or wrong from one address lock it out for 10 minutes), game codes a lockout.
- **Results** come from the server's clock and its view of the race: the go time is the server's, a finish time is
  held to the time since go (`finish_tolerance_ms`, `finish_drift_permille`), to the track's minimum lap time and the
  distance the positions covered, a drift score to `max_score_per_s`. Boards built from them are this server's only,
  not verified worldwide (verified play is a different thing: [Verified-play server](#verified-play-server---verified)).
- **Keys.** A game proves a player key on its connection by signing the connection's TLS binding
  (`ClientMsg::ChatKey`; one key per connection, a second proof is ignored, a proof for another connection is a
  strike). Rooms see a key when chat is on; the shared world asks every player for one within `--world-key-wait`.
  A key on the ban list (`--ban`, the ban file) is taken off the server as soon as it proves itself, and at once when
  it is banned while connected; a kicked key is barred for `kick_bar_us` (10 minutes). **A new key is a new player**:
  a ban stops a key, not a person, and a player who makes a new key comes back as a stranger. A room's host keeps
  its own tools (kick, mute, let back in); the operator's work on the whole server.
- **Names** pass the remote-text rule (the native font's characters) and, with `--name-filter`, the operator's word
  list. A name is not an identity: two servers, or one server on two days, can see the same name for two people.

`crates/ob-server/tests/trust.rs` holds these rules: out-of-range poses, teleports and removal with the bar, a burst
of bad poses as one flag, speeds against the car table, the reset rate, pose and message floods, the car table and the
name filter on every way in, bans from the config, the ban file's bans and kicks while the server runs, the world's
key wait and one key per connection. `crates/ob-operator/tests/time_trial.rs` builds the car table from a real copy.

## Network

- UDP only (QUIC). Open or forward the chosen port; nothing else is needed. The same port also answers the server-info query (a single padded UDP packet, rate limited per address, never answered with more bytes than it was asked with: [the room protocol](room-protocol.md#the-server-info-query-version-4-feature-server_query)); `--no-query` turns that off.
- The certificate is self-signed. A short code proves the server by a secret (SPAKE2 whose confirmations cover the TLS session's exported key and the certificate: `crates/ob-net/src/pake.rs`; new connections are rate-limited per address, 3 wrong tries per address, and after 5 wrong tries in all the code is renewed while the players in stay; see [How the code keeps the wrong host out](../playing/online.md#how-the-code-keeps-the-wrong-host-out)); a 0.10.0 long code carries the certificate's fingerprint and the client accepts only that one. UDP port 27021 answers the local network's "who hosts room R" broadcast with the listening port, for the current room part only, and the lobby query with the room's lobby game (name, mode, track, racers, state; #744); both answers go to private addresses only, are rate limited and never larger than the question ([room-protocol.md](room-protocol.md#the-local-networks-questions-port-27021)).
- A join has a step budget, not one fixed time: `ServerConfig::hello_timeout_us` (default 5 s) is how long each step (QUIC handshake, the code's proof, the hello and join) may take, plus 8 round trips of the joiner's measured link; each completed step starts a fresh budget, so a slow or lossy link that keeps progressing is not cut off, while a joiner that stalls is dropped after about one step. The QUIC handshake, whose link is not measured yet, gets three steps. `ServerConfig::join_cap_us` (default 30 s) caps the whole join however well the steps go. Per-address handshake limits are unchanged. The client waits to match: `ClientOptions::connect_timeout` defaults to `ob_net::CONNECT_TIMEOUT` (30 s, the cap) for each wait while the link keeps progressing, a host that does not answer at all is given up on after QUIC's idle timeout (6 s) with "could not reach the host", and dropping the client while it connects cancels at once. The game's host (`ServerConfig::default()`) uses the same numbers; the meeting server and relay forward packets or answer lookups and have their own limits.
- A connection that has said hello but not joined is cut by the join budget above even if it only asks `ListGames`, so a client must not park one. The game's lobby (`online_internet.rs`, `Browse`) opens a new connection for each look-up (the list opening and each Refresh), takes the answer, pages up to four pages and closes it, so no browse outlives a few seconds (each look-up is one handshake of the address's budget, 8 at once and 12 a minute by default, so a Refresh pressed in quick succession is refused with the server's "refused to accept a new connection" and the lobby says the list could not be loaded); the test `a_lobby_browsing_for_over_thirty_seconds_keeps_listing` refreshes for 35 s against a real server.
- The server keeps its own clock; clients sync to it, and the sprint's go time and finish times are on it. A
  finish is accepted when its reported time is within a drift allowance of the server's own measure
  (`ServerConfig::finish_tolerance_ms`, `finish_drift_permille`).
- The race protocol (version 3) is the same for every mode: the host picks a mode, a track, laps and options
  (`PickRace`); a finish report carries a time (lowest wins) or, for Drift, a score (highest wins); the results
  list is ordered by that value. Every server refuses a time under `min_race_ms` and one longer than has passed
  since the go. A server that has track data (`ServerConfig::tracks`: a hosting game fills it from its own copy of the
  game data) also refuses a time under laps times the track's minimum lap time (the route length at 240 m/s) and
  picks of tracks it does not have. A standalone `ob-server` has track data from `--game-dir` (the operator's own copy,
  [operator-data.md](operator-data.md)); without it it applies only the `min_race_ms` and time-since-go checks, accepts any track number and says so at its start.
  `ob-server prepare --game-dir DIR` checks a copy and prints what it found.
  A racer's game that ends its race without a finish (a blown engine in a drag, or a false start forced by the test
  driver) sends `DidNotFinish`: accepted from the countdown on, once per racer, and listed as `FinishStatus::DidNotFinish`
  with no value, after the finishers in the order the reports came. With everybody out before the green and a
  `DidNotFinish` among them the room gets results; with only leavers it is cancelled as before.
  A build speaking another protocol version is refused at the hello with the server's version; the game's dialog says
  which side is older.
- The lobby (protocol version 4, #743; the full rules in [the room protocol](room-protocol.md#the-lobby-version-4)):
  the host stages a game (`StageSetup`: name, race, 2 to 8 players, open or by code), players mark themselves ready
  (`SetReady`), the host's `Start` counts down in 1/60 s ticks (`lobby_countdown_ticks`, default 300) and then loads
  the staged race for the ready players. The room state carries each player's slot (0 to 7) and lobby state (not
  ready, ready, loading, racing, results). With track data the staged track must be one the server has and one that
  runs the mode (the Quick Race list's flags). Lobby messages share a per-player allowance (`lobby_burst`,
  `lobby_window_us`). A host's handover does not carry the lobby: a successor's room comes back without it (#751).
- Plausibility checks (#724) run on the poses a racer sends while a race runs, on the server's own clock (the
  moment a pose arrived), and need no track data. A pose claiming more than `max_speed_mps` (150) is flagged; so is a
  car farther from its reference position than `max_speed_mps` times the time passed plus `jump_slack_m` (30 m)
  allows (a teleport; the reference moves on once a second, so the slack cannot be spent with every pose); so are
  more than `max_resets` (10) announced resets (an epoch change) in one race. A refused finish is flagged too, and,
  where the server has the track's length, a finish that the positions did not cover half of laps times the route
  length for (inferred value). A flag marks the racer's entry in the results (`ResultEntry::flagged`); the entry
  stays in its place. After `max_flags` (3) flags in one stay (at most one per second) the server takes the player
  out of the room (`ServerMsg::Removed`, the connection stays) and the host gets the list of removed names
  (`ServerMsg::Barred`); that name or connection cannot rejoin the room until the host sends `LetRejoin`. Nothing is
  banned. The room-logic tests (`tests/hub.rs`) cover teleport, speed, resets, removal and rejoin, and drive honest
  racers in every mode at 30, 60 and 200 fps on a 40 ms / 10 ms jitter / 2 % loss link without a flag. The host's pause menu has
  **Let Player Back In** while somebody is removed (`Net::let_rejoin`).

## Verified-play server (`--verified`)

A lobby or world server given `--store FILE` instead of `--verified` offers verified play on its own socket (#991,
[running a lobby server](../running-a-lobby-server.md#challenges-and-rankings-on-the-same-address)): the endpoint
also answers the ALPN `overbright-vp/1` (`ob_net::answer_verified_too`), and `server.rs` hands each such connection,
after verified play's own admission (`VerifiedDoor::admit`), to `VerifiedServer::start_beside`'s thread; the lobby's
handshake token is given back only then. Everything below holds for it too; `--game-dir` turns the trials on.

`ob-server --verified --store FILE [--identity FILE] [--port N] [--bind ADDR] [--max-run BYTES] [--retain-days N]` runs a server for
verified time trials (#689): players sign in with a key of their own and submit run files. With `--game-dir DIR` it
also offers time trials and a daily run, re-simulates each submitted attempt in the verify worker and keeps boards and
ghosts (#733; options, flow and threat model: [trials.md](trials.md)). The game contains no address of one.

- **The player's key.** One Ed25519 key per server, made on the player's PC the first time they use that server
  (`ob_net::player_key::KeyStore`): no account, no password, no e-mail. The game keeps it in its own data folder,
  one file per server named by the server certificate's fingerprint; on Unix the folder is 0700 and each file 0600
  (a key file others can read is set back to 0600 when loaded); on Windows it inherits the per-user folder's access
  list. A damaged key file is reported and left alone, never replaced. The short fingerprint a player reads out to
  an operator is four groups of hex digits (`3f2a-9c01-77de-4b10`). Ed25519 comes from `ring`, the library rustls
  already uses: there is no second crypto stack.
- **Sign-in.** Its own QUIC protocol (ALPN `overbright-vp/1`, version 2; `ob_net_proto::verified`; written down in [the protocol spec](verified-protocol.md)): the client says
  hello, the server sends a fresh 32-byte nonce, the client signs the TLS session's exported key material
  (label `EXPORTER-overbright-vp-sign-in`), the server certificate's SHA-256, the nonce and its public key, behind a
  fixed domain string. The signature therefore holds on that one connection to that one server: replayed on another
  connection, or passed on by a server in the middle (which has another certificate and another TLS session), it
  does not verify. The client may pin the certificate's fingerprint; without a pin, a different server's certificate
  simply gets a different key, so a planted server learns nothing it could use elsewhere.
- **Submissions.** A run is announced with its size, SHA-256 and the player's signature over the server's
  certificate hash, the run's hash and its size; the server checks the size cap and the signature before it takes
  any bytes, then receives the bytes in parts of at most 3072 bytes, checks the hash and that they are a run file
  (UTF-8 text starting with the `OBSIM` header, no NUL; docs/modding/asset-format/runs.md), and stores it. A refused
  run leaves the connection usable; a refused sign-in or a broken message closes it.
- **Witnessed runs** (#732, [the spec](verified-protocol.md#witnessed-runs)): a trial's inputs streamed live while it is
  driven are stamped with the server's clock; a stream whose lag (arrival minus the run's own time) moves by no more
  than 3 s plus 0.5 % of the run's time (`VpConfig::witness`), and whose lines are exactly the submitted run's, gives
  the run the mark "witnessed" once it verifies. The store keeps only that mark (`attempts.witnessed`); the arrival
  times and the stream itself are held in memory while it lasts.
- **The store** (`--store FILE`, SQLite in WAL mode, made 0600 on Unix, `secure_delete` on): players (key, display name, first
  and last sign-in), runs by content hash (each set of bytes kept once), submissions (which key sent which run, with
  its signature and time, so the first submitter can be credited) and results (the verify worker's verdict). No
  addresses, no e-mail and nothing from the game's files. Caps: 100 000 players, 1 000 runs per player, 4 GiB of
  runs in all; a full store refuses and never drops data by itself; retention (`--retain-days`, default 365: players not seen for that long and a player's older submissions are deleted at the start and every hour), the ban list and the `players`, `export`, `delete`, `ban`, `unban`, `bans`, `prune` and `backup` commands are the operator kit ([running a server](../running-a-server.md), `crates/ob-server/src/kit.rs`). A banned key's sign-in is refused (`VpRefusal::Banned`) and its times leave the boards.
- **Limits** (`VpConfig`): every message costs a token. Per address (after QUIC proved it with a retry): 10
  connections in a burst, then 30 a minute; 8 open at once; 1024 open in all. Per connection: 40 control messages in
  a burst, then 240 a minute (over it: refused and closed), and apart from them 200 `Inputs` of a witnessed stream in a
burst, then 1,800 a minute. Per key: 10 submissions in a burst, then 60 an hour, and
  64 MiB of run bytes an hour with a burst of two of the largest runs. A run is at most 4 MiB (`--max-run`; the
  protocol's own cap is 16 MiB); at most 32 runs are received at once in all, so held bytes stay bounded. The hello
  and the sign-in must come within 10 s; a signed-in connection silent for 60 s is closed.
- **Launcher.** The Online page lists servers and drives `ob_net::verified::probe` (connect, pin, sign in) on a worker only when the player presses Test; `KeyStore::export` and `delete` back the page's Export and Delete.
- **Game, Online tab (#768).** The Servers screen's Connect hands a row to `Game::online_server_connect`
  (`crates/ob-game/src/menus/online_server.rs`): one `ob_net::verified::probe` without sign-in on a worker, then
  `ob_net::server_choice::key_check` against the pin in force (the launcher's `@CERT`, or the game's own pin from
  `online-choices.txt` while the launcher still passes the pin it replaced). A changed key is a blocking dialog (Connect
  anyway / Back, Back focused); Choose profile follows `server_choice::profile_step`; then `KeyStore::key_for` and the
  hand-over `Game::online_server_entered` (the Server Lobby, #769). The launcher applies the game's pins when it reads
  `online.txt` (`online::apply_game_pins`).
- **Online off.** Nothing of this runs in the game: the game links `ob-server` without its `store` feature, opens no
  verified-play connection and reads or makes no key (`ob_net::player_key::key_store_uses()`, checked by the game's
  Online-off tests beside `network_attempts()`).

The program prints its address, the certificate's fingerprint (in groups of four, as the launcher shows it), the store's path and the retention. Keep `--identity`: a player's key
belongs to the server's certificate, so a new certificate makes every player new.

The first start on a new store prints the **first-run text** (`ob_server::kit::first_run_text`): what the store keeps, that the
operator is responsible, the retention in force and where the notice template is (`docs/server-privacy.md`). It is shown when the
store file did not exist before the start, never again for that file.

The **container image** is `deploy/server/Containerfile` (a build stage from the source or a `prebuilt` folder of the two
programs; the image is Debian slim with `ob-server` and `ob-verify-worker`, user 10001, `/data` for the state, an empty `/game` for
the operator's own copy, no game file ever copied in). Its entrypoint is the verified-play server on UDP 27040 with `--store
/data/runs.sqlite --identity /data/server.id`; `OVERBRIGHT_SERVER_GAME_DIR=/game` turns trials on. The service unit files are
`deploy/server/ob-server.service` (system service) and `ob-server-container.service` (rootless podman user service).
`ob-server sandbox-check [--worker PATH] [--game-dir DIR]` starts the worker as the server does and exits 1 unless Landlock and
the allowlist are both in force; the per-address limits use the address QUIC proved (`remote_address()` of a retried connection),
so the image runs with `--network=pasta`. `scripts/checks/server_image.sh` is the check ([checks.md](checks.md#the-server-image-server_imagesh-in-full-735)); its test client
is `crates/ob-server/examples/test_client.rs`.

Tests: `crates/ob-server/tests/verified.rs` (loopback QUIC: sign-in with a key from a key store, a forged signature,
a signature replayed on another connection and one made for another server refused, a duplicate run stored once, the
size cap, the rate limits on messages, submissions and connections, a wrong pin, a silent client dropped), the
session and store unit tests in `crates/ob-server/src/verified.rs` and `run_store.rs`, the key store tests in
`crates/ob-net/src/player_key.rs`, and every verified-play message in `crates/ob-net-proto/tests/fuzz.rs` with golden
bytes in `tests/vectors.rs`.

## Host handover, prepared (#718)

A game that hosts runs the server inside itself (`ServerConfig::prepare_handover`, on in the game; off for a standalone
`ob-server`, which stays up). While everybody is still connected the Hub prepares what the session needs to survive
the host (#719 uses it, below):

- **A reachable successor.** Players say how the others could reach them (`ClientMsg::Reach`: `Mapped` port, `Public`
  address, `Rendezvous` registration, or `Unreachable`, with up to four addresses). A game that joined through a meeting
  server reports `Rendezvous` on its own (`ClientOptions::reach` sets another; `Client::report_reach` changes it). The
  successor is the first player in join order other than the host that is not `Unreachable`, not simply the first
  joiner. It stays the successor while it is in the room and reachable; when it leaves or says it is unreachable, the next
  one is chosen (the old key is withdrawn with `Successor(None)` first). The server does not probe the claim: a false
  one costs the session its successor, not a player's secret (a fingerprint can only be taken by a host that holds
  that key and, for a short code, proves the room secret).
- **A key made in advance, known to everybody.** The server asks the successor (`BeSuccessor`) to make its server key
  now; the client does that itself (`ServerIdentity::generate`, kept in `Client::successor_identity`) and answers with
  the fingerprint (`SuccessorKey`). The server announces it to the whole room (`Successor`, with the successor's
  address list), each client keeps it (`Client::successor`) and confirms (`SuccessorAck`); a player that joins later is
  told on joining. When every player in the room has confirmed, the room gets `HandoverReady` (`Client::handover_ready`):
  from then on the host may leave. A key from anybody but the current successor is refused (`ErrorCode::NotSuccessor`).
- **The meeting server's token, to the successor alone.** With a meeting server, the server reports the host's
  registration (`RvStatus::Registered`'s room part and handover token) to the Hub (`Hub::set_handover_token`); once the
  successor's key is announced the token goes to its connection only (`HandoverToken`, over its authenticated session;
  `Client::handover_token`), and again when the registration is renewed. Nobody else is sent it, and no broadcast
  carries it, so a meeting server refuses everybody else's `Mode::Takeover` (`BadToken`), including a successor that
  lost the race to an old token after the first takeover renewed it.

What it does not do: the successor does not listen before the host is gone, so the reported reachability is a claim, not
a measurement (#719 starts the server and the others check the pinned fingerprint). Without a meeting server nothing is
sent but the key and its fingerprint.

Tests: `crates/ob-server/tests/handover.rs` (the Hub: the first reachable player rather than the first joiner, never the
host, a withdrawn key, ready only after every ack, late joiners, the token to the successor alone, bad reports),
`tests/handover_e2e.rs` (real QUIC on loopback with a meeting server: three players, the unreachable first joiner is
passed over, all hold the successor's fingerprint, only the successor holds the token, the meeting server refuses a
takeover without it and lets the successor take the room part over with the key everybody holds) and the golden bytes in
`crates/ob-net-proto/tests/handover_vectors.rs`. 

## The session survives the host (#719)

`ob_server::failover::run(Request)` (blocking; the game runs it on a thread of its own) carries a player on when the
host is gone. The game starts it when the connection ended or the server was silent for two seconds
(`Client::silent_for`: no message, pose or clock answer; the clock ping now runs twice a second all through the
session), and the host named a successor. A race in progress is carried on too (below).

- **The successor** (its own key is the announced one, `failover::is_successor`) starts a `Server` in its process with that
  key, the room code from the roster (`ServerMsg::Roster`: room part and secret, sent to the successor alone and kept
  current), `accept_long_codes = false`, and the roster as the seed: `Hub::seed` holds each player's number and name for
  `resume_grace_us`, to be taken back with the player's resume token. The roster carries `ob_net::resume_digest(token)`,
  never the token, so what the successor holds cannot take a slot at the old host. With a meeting server it takes the
  room part over (`Server::takeover`, `Mode::Takeover` with the token only it was given) and registers from its listening
  socket. It joins its own server first and is the room's host (`Hub::seed`'s host).
- **Everybody else** reconnects pinned (`ClientOptions::pin`): direct to the addresses the successor reported, then
  through the meeting server (direct, punch, relay as at the first join), repeating with growing patience, with the
  slot it held (`JoinRequest::resume`). A short or room code proves the room secret again; a pinned long-code player
  presents its token. Both check the host's certificate fingerprint against the announced one before a message is
  sent.
- **Reach.** A game that hosts is never a successor. A joiner through a meeting server reports `Rendezvous`; a joiner on a
  local network reports `Lan` (appended to `ReachKind`) with its network address and a port it keeps free. A joiner on the
  internet without a meeting server reports its LAN address too, which others on the internet cannot reach: they
  stay out of the session (the game opens no port mapping for the successor's port).
- **What a malicious player could do.** A player knows the room secret, so it can run a server that passes the secret's
  proof: the pin on the announced fingerprint refuses it (test `a_fake_successor_with_another_key_is_refused`: it never
  sees a join). A player cannot claim to be the successor (`NotSuccessor`) or take the meeting server's room part (no
  token: `BadToken`, see the #718 test). The successor itself is trusted with the room: it learns the room secret and
  the roster, so a malicious successor can run the room as it likes (it could also have done so as host); it cannot use
  what it holds against the old host (digests, not tokens). A newcomer cannot take a held name or number while the slot
  is held. A false "reachable" claim costs the session its successor; a false silence (a lagging player) makes that
  player leave a living host alone, or, for the successor, start a server nobody else joins and take the meeting
  server's room part (new joiners then find it; the others on the old host keep playing).
- **What it does not do.** The successor's server listens only from the moment the host is gone, so whether it can be reached is a claim until then.

Tests: `tests/failover_e2e.rs` (real QUIC on loopback; the host's server is killed without a word, or stops; direct with a
long-code player, through a meeting server, and stopping with a hand-over; both ways three players are back in the same
room with the same names and numbers inside ten seconds, the successor is host and registered at the meeting server
with the key everybody held; a fake successor is refused; a player that is not the successor holds no token, roster or
key), `tests/handover.rs` (the roster to the successor alone, no tokens in it, a seeded hub: a held name, no slot for a
digest).

## The race survives the host (#720)

While a race runs the host's Hub tells the successor, and only the successor, over its own authenticated connection, how
the race stands (`ServerMsg::RaceCarry(Option<RaceCarry>)`, appended at the end of the version 3 server messages; `None`
says there is no race). It is sent when anything changes (a racer loaded, finished or dropped, the stage moved, a flag
was counted) and about once a second while the race runs (`Hub::carry_tick`), so it costs a few hundred bytes a second
for a room of eight. It holds what a server needs to carry on:

| In the carry | Why |
|---|---|
| the setup, the stage (loading with its deadline, countdown or running with the go time and when the first finish was accepted) | the room's phase and every later check |
| each racer: loaded, outcome (finished with its value and when, timed out, left), flagged, the flags the player holds | results and strikes survive; a flagged racer cannot start clean at the new host |
| each racer's checked progress: the last checked point and when, the metres driven, the resets, the epoch | the plausibility checks (jump, speed, "a finish needs the ground covered") go on from where the old host left them |
| the host's player number | its car is not driven any more |

What is **not** in it: resume tokens (the roster has digests only, #719), the cars (every game drives its own), the
removed-players list (the roster carries it, so a removed player stays barred at the new host, by name only), and the
connections' message counters (a new connection starts clean).

**The clock.** Every time in the carry is on the old host's clock. The successor's game reads that clock from the clock
sync it runs with the old host (`HandoverState::host_clock_us`) and starts its server with it (`Server::clock_base_us`):
the new server's clock goes on from the old host's, a few milliseconds off (the sync error). So the go time the racers
hold, every report ("milliseconds since go") and every check against the server's own clock mean the same at the new host,
and nothing has to be converted. A game's race clock is its simulation's ticks (the race is released by ticks, not by the clock
of a drawn frame), so the frame rate never enters: the same race at 30, 60, 120 or 200 fps reports the
same time, and the new host judges it against `now - go`, exactly as the old one did. Waits that the outage would eat
are given a fresh start: the loading deadline and the stragglers' time-out run from the moment the successor holds the
race, at the earliest.

**Putting the race back.** The successor's Hub keeps the carry (`Hub::seed_race`) and attaches the race to the room when
its first player is back (the successor itself, #719). Racers take their slots back with their resume tokens; poses of
the new connections are numbered from zero again, so the carried watch accepts the first pose whatever its sequence number
says and holds it against the carried point with the time that passed: the gap of the outage is neither free (a finish
still needs the ground covered) nor a jump. Racers that are not back within the resume grace are out (`Left`); until
then the race waits for them.

**The old host's car.** It is not driven any more: it did not finish (`Left`, at the moment the successor took the race
up), unless it had finished before. A finish the old host's Hub reported to the successor is the old host's word only,
and the successor cannot check it; it stays in the results and is flagged (`ResultEntry::flagged`) until its owner says
the same thing, which an absent host cannot.

**Forgery.** The successor holds the race, so it could write anything into it. What stops that is that every outcome
it took over is *carried*: a racer's own report after it came back settles it.

- A carried finish the owner reports again with the same value is confirmed (no flag).
- A carried outcome (a finish, or "left") the owner contradicts by a finish report of its own is replaced by the owner's
  value, if that value is believable against the server's own clock (the usual checks), and the result is flagged:
  the player and the host disagreed, and the list says so.
- A carried finish whose owner is back is waited for before results go out (up to the resume grace): a forged early
  finish cannot end the race before its owner has answered.
- A carried finish whose owner never confirms (it is gone) is in the results, flagged.
- A racer the successor wrote off (`Left`) is back in the race when its game says it is still in (`RaceReady` after
  the carry, which a game sends again after reconnecting); it cannot be written off for good.
- The game says what it told the room about its own race again after a handover: that it loaded, and its finish value if
  it finished. That is the confirmation above. It is not a new kind of message.

What a successor can still do: change the result of a racer that is gone, drop or keep flags and strikes of racers (a
flag is not visible to the racer), and decide who is waited for. It cannot make a present racer's result worse than the
racer's own report, make a result better without the racer's report, or forge a result without it being flagged
(a flagged result is shown as doubted). That is the same trust as any host has, plus the flags above. The old host also
could have written anything; the players' protection is that they pinned the successor's key in advance (#719) and that
their own report settles their own entry.

**Merge notes (protocol version 3, shared with #725, #718, #719).** One server message variant is appended at the end of
`ServerMsg` (after `Roster`): `RaceCarry`. New types: `RaceCarry`, `CarryStage`, `CarryOutcome`, `CarryWatch`,
`CarryRacer`. The golden bytes are in `handover_vectors.rs` (`race-carry`, `race-carry-none`); a branch that appends
another variant before it moves the number: regenerate with `PRINT_VECTORS=1`. `ClientMsg` gained `DidNotFinish` (#725) before the handover variants, so the handover `ClientMsg` numbers are one higher; `CarryOutcome` ends with `DidNotFinish` so a racer's own did-not-finish report survives a handover. Rust API:
`Server::race_seed`, `Server::clock_base_us`, `HandoverState::{race, host_clock_us}`, `Hub::seed_race`, `Hub::race_carry`.

Tests: `tests/race_handover.rs` (the Hubs with a fake clock: only the successor is told; changes go at once and progress
once a second; the carried progress and flags; the first poses at the new host; the old host's car; racers that never
return; a forged finish replaced and flagged; a confirmed finish not flagged; a written-off racer back in; a race still
loading or counting down), `tests/failover_e2e.rs` (real QUIC on loopback: the host's server is killed in a sprint and in
a three-lap circuit, the two others finish on the successor's server, one results list, in order, the host's car `Left`,
the times within 250 ms of the new server's measure; a finish the host reported before leaving; a forged finish and a
written-off racer), and the game's `the_sprint_goes_on_when_the_host_game_dies_mid_race`. Without the clock base
(`clock_base_us = 0`) the sprint test fails: the results never come.

## Drift scores (#726)

A Drift race ranks by score (`RaceValue::Score`, highest first). Each game scores itself with the offline code
(`ob_sim::drift`, run on the fixed simulation tick, so any display rate gives the same score) and reports its
`StyleManager` total, never negative, at its finish. The server does not re-derive it. Why:

- The server has no simulation: a client sends poses at 30 Hz and its control messages, not its inputs, and re-running
  the drift scoring needs the car's slip angle, yaw rate, wheel surfaces and hits every 1/60 s, which the poses do not
  carry. Making the server run each car would be a lockstep or replay design (every input sent and the physics run
  server side), a different project from this race flow, where every client drives itself (see the module doc of
  `race.rs`).
- Poses do bound the score from outside, but only loosely (the speed and a path, not the slip), so the server uses
  its own clock for a ceiling instead: `ServerConfig::max_score_per_s` (default 125,000) times the time since go, plus the
  start offset and the clock-drift part a time gets (`finish_tolerance_ms`, `finish_drift_permille`). The default is the
  DRIFT trick's points (120 per unit of rate) at its top multiplier 5 with the off-road factor 4, at 60 m/s with 1 rad
  of slip (rate 51.84, 0x56C950), rounded up; the style total of a drift race is that trick's banked points only (the
  other tricks of the table are not in the drift mask or are never fed there). An honest game is far under it, so
  nothing honest is refused; a forged score above it is refused with `BadFinish`, flagged and counted as a strike,
  as a forged time is. The cap needs no track data, so a standalone server applies it too.
- A score under the ceiling is believed. The results lists therefore say "score not checked" (the game derives
  that from the mode, `RaceMode::scoring`, so the wire format has no new field). A tighter bound needs the server to run
  the car, which is out of scope until online has verified runs (#689).

Wire format: Drift adds no message of its own (the protocol is version 3 since the host handover, #718). `RaceMode::lapped()` now includes Drift (Quick Race's Drift has a Laps row
on its laps tracks), so a pick with `laps > 1` is allowed for Drift.

## Meeting server (`--rendezvous`)

`ob-server --rendezvous [--port N] [--bind ADDR] [--identity FILE] [--max-rooms N]` runs a meeting server with no rooms of
its own. Anyone can run one for their group; the game contains no address of one (the player types it).

- A host registers the room part of its code (the first part of a room code) with the game's own server endpoint, so the
  meeting server sees the address and port the host listens on (the router's mapped address behind a router). The
  connection is the registration: it ends when the host leaves, after 24 hours, or when a successor takes the room part
  over. A host whose code was renewed registers again under the new room part. A room part already taken is replaced by
  a free one, and the host's code follows (`AttemptGuard::adopt_room`).
- A joiner's lookup returns the registered addresses (IPv4 first, then IPv6) and the host's certificate fingerprint as a
  hint. The secret part of a code is in no message: the meeting server can neither join a room nor pose as its host, and a
  planted one that names its own address only costs the joiner a refused join (the secret is proven to whoever answers).
- Registering returns a handover token. With it the same host adds another address of its own (an IPv6 one), or a
  successor takes the room part over (its addresses replace the old ones, the token is renewed, the old connections are
  cut off). The host's handover (below) passes it to the successor.
- Limits per address (defaults in `RvConfig`): 10 lookups at once then 30 a minute, 4 registrations at once then 10 a
  minute, 20 connections at once then 60 a minute, 4 room parts held, 4096 in all. A connection's address is proven (QUIC
  retry) before anything is done for it. Nothing is stored on disk but the identity file.
- The protocol is `crates/ob-net/src/rendezvous.rs` (ALPN `overbright-rv/1`; a game's server does not answer it and a
  meeting server answers no game); the server side is `crates/ob-server/src/rendezvous.rs`. A hosting
  `ob_server::Server` takes `rendezvous: Vec<SocketAddr>` and reports `rendezvous_status()`; the launcher's Online page has the field (`OVERBRIGHT_ONLINE_RENDEZVOUS` in the game).
- Tests: `crates/ob-server/tests/rendezvous.rs` (over loopback) and the test network's `rendezvous` case, which uses
  `ob-rv-probe` (a test tool in the same crate, not part of the game).

## Relay (`--relay`)

`ob-server --relay [--max-channels N] [--channels-per-address N]` is a meeting server that also forwards the packets of
players who cannot reach their host directly (both behind routers that rewrite ports per destination, where hole
punching cannot work). Nothing is built into the game: players type the address of one they or their community run.

- It forwards only what the games already encrypt (QUIC, with the room's secret proven inside it), so it cannot read a
  join or take one over, and it never sees the secret. Nothing is stored.
- The relay shares the meeting server's UDP port. A relay message's first byte is below 0x40; the endpoints here switch
  off QUIC's "grease the fixed bit" so a QUIC packet never starts that low (`ob_net::relay::endpoint_config`).
- A host keeps itself known to the relay with a hello every few seconds that carries its registration token (so only the
  room's registrant is the host). A joiner opens a channel, which the relay grants only to an address that looked the
  room up at this server in the last two minutes, and only to that room's host. Packets then carry a TURN-like header
  (`[0x10][channel][packet]`).
- The game side is a QUIC socket layer (`ob_net::relay::RelaySocket`): the host's server shows every channel as an
  address of its own (198.18.x.y, the benchmark range), so its per-address limit (default 8) counts relayed players one
  by one instead of treating them all as the relay's address; direct connections to the same socket still work.
  `Server::relay` turns it on for a hosting server, `ClientOptions::relay` for a joining client; a room-code join
  through a meeting server falls back to it on its own (below). The launcher's Online page has the switch for it (`OVERBRIGHT_ONLINE_RELAY=off`).
- Caps (`RelayConfig`): 1024 channels, 8 per address, 16 per room; 96 kB/s per channel and direction with a 64 kB burst
  (a full room's position updates are about 48 kB/s); a channel idle for 30 s ends, a host silent for 20 s is forgotten,
  and channels end with their room.
- No amplification: every control request is exactly 48 bytes and no answer is longer. An address that has not echoed
  its cookie (a hash of its address under a key made at start) only gets the 17-byte cookie, never a channel; short or
  unknown packets get no answer.
- Tests: `RelayState` unit tests in `crates/ob-server/src/relay.rs` (every cap, idle expiry, no larger answer, no
  channel without a lookup), `crates/ob-server/tests/relay.rs` (real QUIC on loopback: three relayed joiners to a host
  that allows one connection per address, a client joining and syncing its clock) and the test network's `relay` case,
  with the host and the joiners behind symmetric routers.

## Hole punching and the fallback order

A game that joins by room code through a meeting server (`ob_net::connect_room`, `ClientOptions::meet`; in the game
`OVERBRIGHT_ONLINE_RENDEZVOUS=IP:PORT` beside the room code) uses one UDP socket for everything, so its router maps the
same port for the meeting server, the host and the relay:

1. **Direct**: it looks the room up and tries each host address for 1.5 s (a host on the internet, or behind a router
   that forwards its port).
2. **Punched**: it asks the meeting server for a meeting (`Request::Meet`). The meeting server hands it and the host the
   same random punch id and tells the host, over the host's registration connection, the joiner's address as it saw it
   (`PunchNotice`). Both send 17-byte punches (`ob_net::punch`) from their game sockets every 50 ms for up to 4 s; the
   joiner connects to the host address whose punch or answer came first. A meeting is a lookup for the rate limit and the
   relay grant, and the address the host punches is the one QUIC proved, so a meeting cannot aim a host at a third party.
3. **Relayed**: a channel at the relay on the meeting server's port.

The room's secret is proven over whichever path came up; a host that turns the secret down ends the join (it is not
retried through the relay). The punching layer (`PunchSocket`) sits under the relay layer and QUIC on both sides and
takes out every datagram whose first byte is 0x20..=0x2F (a QUIC packet's first byte is never below 0x40, a relay
message's never in that range), so neither ever sees a punch. A punch is answered only for an id the meeting server
announced and only from the addresses it named, and the answer is as long as the punch.

Routers that keep a game's port for every destination ("cone") let the punch through; routers that pick a new port per
destination ("symmetric", and carrier-grade NAT) defeat it, and those players go through the relay. A hosting game
with a meeting server set prints the room code once registered (the meeting server may grant another room part); with
the relay on, `ob-server` prints a `relay:` line with what it carried whenever that changed.

Tests: `ob_net::punch` unit tests (the wire, a punch answered only when expected, nothing passed on to QUIC),
`crates/ob-server/tests/punch.rs` (loopback: a direct room-code join with nothing relayed, a wrong secret not retried
through the relay, the host punching from its listening socket after a meeting) and the router test network's cases
`nat-cone-punch`, `relay-cone-symmetric`, `relay-symmetric`, `punch-wine` and `lan-short-code`.

## Running a rendezvous for your group

A rendezvous (the meeting server above, `ob-server --relay` to include the relay) lets your friends join each other
without anybody forwarding a port. Overbright ships no address of one: you run it on a machine with a public address
(a small rented server, or a home computer with one forwarded UDP port), and give its `IP:PORT` to the players, who type
it into the launcher's **Online** page under **Meeting server**.

```
target/release/ob-server --relay --port 27030 --identity rendezvous.id
```

Open UDP port 27030 (or the port you chose) and nothing else. Without `--relay` it only introduces the games to each
other (direct and punched connections); with it, players whose routers cannot be punched go through the relay.

**What the rendezvous can see:** who meets whom. For a host: the public address and port its game registers from, the
room part of its code (4 characters) and that it is alive. For a joiner: the address it looks up from and which room
part it asked for. With the relay on it also sees the sizes and timing of the packets that pass through it, and the
addresses on both ends. It keeps this only in memory while the room is registered; nothing about players is written to disk, and the
program prints only its own start and stop lines and, with the relay on, a count of forwarded packets.

**What it cannot see or do:** the room's secret (the second part of the code) is never sent to it, so it cannot join a
room, take one over or pose as a host: a joiner proves the secret to whoever answers, and a planted server naming
another address only makes the join fail. Everything that passes through the relay is already encrypted between the
two games, so the relay cannot read the game, the names or the positions, and cannot change them without the games
noticing. It cannot make a player join a room it was not given the code of.

**What it cannot prevent:** it can refuse to help (so players fall back to a direct connection or fail), and, if you
run the relay, the people using it use your bandwidth: the relay caps each channel (96 kB/s) and the number of channels
per address and in all ([Relay](#relay---relay)). Pick the machine and the port accordingly, and tell your group which
address is yours.

The launcher's **Connection** line tells a player whether the room was found and how they are connected
([The connection status](../playing/online.md#the-connection-status)).

## Tests

```
cargo test --release -p ob-net-proto -p ob-net -p ob-server -p ob-presence   # ob-server's default `store` feature includes the verified-play tests
```

`crates/ob-server/tests/hub.rs` drives the room logic without a network; `tests/network.rs` runs real
connections on loopback, including a lossy link. The game's end-to-end tests are in
`crates/ob-game-dev/src/tests/online_e2e.rs`, and `scripts/checks/online_two_hosts.sh` races games on a test network of
containers and routers (docs/developing/online-test-network.md).

- `--accept-build B` (repeatable, #783): a test server takes only build B (the hello's build string); another build is refused with `Refused(Other(words))` naming the builds wanted. `--reset-notice-file F`: on stop, the first line of F is sent as `Kicked(Other(text))` in place of `ServerClosing`. Config keys `accept-build` and `reset-notice-file`; `ob-rv-probe smoke JOIN_CODE [BUILD]` is the smoke case ([running a test server](../testing-an-online-test-server.md)).
