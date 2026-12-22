# The room protocol

The wire protocol between a game and the server of a room it joins: the server a game runs when it hosts, or a
standalone `ob-server`. Players, rooms, the lobby, races, the host's handover and the car poses. It is written from the
code (`crates/ob-net-proto/src/msg.rs`, `validate.rs`, `codec.rs`, `lib.rs`; the client in `crates/ob-net/src/client.rs`;
the server in `crates/ob-server/src/hub.rs`, `lobby.rs`, `chat.rs`, `race.rs`, `handover.rs`) and tested against it:
`crates/ob-net-proto/tests/room_spec.rs` holds a golden vector for every message, a second encoder written from the
rules below that must give the same bytes, the check that fails when a message changes without a version bump, and
the schema check. `tests/fuzz.rs` throws random, mutated and cut bytes at every decoder and holds the lobby's fuzz
cases; `crates/ob-server/tests/lobby.rs` holds the lobby's rules and `crates/ob-server/tests/chat.rs` the chat's. Verified play is a different protocol with its own
version: [verified-protocol.md](verified-protocol.md). The room code's join exchange (before the first message below)
is `crates/ob-net/src/pake.rs`.

## Version rules

| Version | Built in | ALPN | Digest of the vectors |
|---|---|---|---|
| 1 | 0.10.0 | `overbright/1` | (before this spec) |
| 2 | 0.11 | `overbright/1` | (before this spec) |
| 3 | 0.12 | `overbright/1` | (before this spec; its kept vectors are `tests/vectors.rs` and `tests/handover_vectors.rs`) |
| 4 | 0.13 | `overbright/1` | sha256:eeb5d153f09c422e14da4e5613c412267ca50cda480bd904c25b4c8db0cdb769 |
| 5 | 0.14 | `overbright/1` | sha256:1c8ddd7d120e38bfc50ced19242e49f9379da36764ea4e6411dd2f9389ee6faf |
| 6 | 0.15 | `overbright/1` | sha256:c21d01eb210d4e94be0492604055452f8b655f944d4152f011dbc6046e910933 |
| 6 + `COMPACT_POSE` | 0.17 | `overbright/1` | sha256:263c6ea769682f7598d449a8eeb8442317577456f41e2c6e7691e14f7427090c |

Version 5 is 0.14's (released): game rooms on a server (#762), the shared world room (#759), shared traffic (#864), the
Server Lobby (#772) and trust and moderation (#760); the hub and lobby servers of 0.14 ride on its feature bits.
Version 6 is 0.15's, and 0.16 and 0.17 speak it too: its blocks are appended after version 5's in the order they landed (a career event as the picked
race, #787; tuned cars, #791; player challenges, #778; chat reports, #761). The vectors of every earlier version keep their bytes: `version_4_vectors_are_byte_identical` and
`version_5_vectors_are_byte_identical` and `version_6_vectors_are_byte_identical` check their digests against their rows. 0.17 adds
compact poses (#795, "Compact poses" below) to version 6 behind a feature bit; their vectors have the row of their own.

The row of the current version is the one the test reads: a row starts with `| <version> |` and carries `sha256:` and
the digest of the golden vectors (the SHA-256 of every vector's name, a zero byte, its length as a `u32` little-endian
and its bytes, in the test's order).

- **`PROTOCOL_VERSION` is a single number** (a `u16`). Client and server must speak the same one. One change per
  milestone: a release bumps it at most once.
- **The hello and the version refusal never change.** `ClientMsg::Hello { version, build }` (variant 0) and
  `ServerMsg::Refused(RefuseReason::VersionMismatch { server })` (variant 2, reason 0) have the same bytes in every
  version, and the hello's text rule stays "any text without control characters". So a build of any version reaches
  the version check: the server refuses another version with its own, and the game's dialog says which side is older
  (`ob_net_proto::version_words`): "This game is older than the server (online version 4 here, 5 there): update
  Overbright to play with it." or "The server is older than this game (online version 3 there, 4 here): it needs an
  update to Overbright's current version." The room code's exchange starts with the version too (two bytes,
  little-endian); a host with another version answers status 1 and its version, and the joiner's message says which
  side is older the same way. Builds before version 4 show their own, older words.
- **Feature bits ride on a version.** The server's hello offers its bits, the join says the client's; a feature is
  used only when both have its bit, and a bit a side does not know is ignored (a later build of the same version).
  No bit is reused across versions.
- **The variant order of every enum is the wire format.** A new variant goes at the end; a changed field, a reordered
  variant or a changed limit that alters an encoding bumps the version, adds a row with the new digest (the old row
  stays) and gets new vectors. A release that shipped a version never changes its vectors.
- **The ALPN names the transport, not the layout**: `overbright/1` stays across versions, so an older build reaches
  the hello and is refused with words instead of failing the handshake.

### Feature bits (version 4 on)

| Bit | Value | What both sides then do |
|---|---|---|
| `SERVER_QUERY` | 1 | the server answers the unauthenticated server-info query (#758) |
| `CHAT` | 2 | typed chat in the room, with the server's limits (#756) |
| `GAME_ROOMS` | 4 | version 5: the server lists its lobby games, makes one for a host with a join code of its own and resolves the code for a joiner (#762) |
| `WORLD` | 8 | version 5: the server runs a shared world (#759, below) |
| `TRAFFIC` | 16 | version 5: shared traffic in free roam (#864, below) |
| `HUB` | 32 | version 5: the Server Lobby: presence, the pushed list of lobby games and invites (#772, below) |
| `CAR_LOOK` | 64 | version 6: each player says how its tuned car looks and the room is told (#791) |
| `CHALLENGES` | 128 | version 6: players challenge each other to two-player races (#778, below) |
| `REPORT` | 256 | version 6: the server's operator takes chat reports (#761, "Chat reports" below) |
| `COMPACT_POSE` | 512 | version 6, since 0.17: poses travel compact and several to a datagram (#795, "Compact poses" below); 0.15 and 0.16 do not know the bit and get full poses |

`features::THIS_BUILD` is the bits this build has: `SERVER_QUERY`, `CHAT`, `GAME_ROOMS`, `WORLD`, `TRAFFIC`, `HUB`,
`CAR_LOOK`, `CHALLENGES`, `REPORT` and `COMPACT_POSE`; each feature's change sets its bit. A server offers `REPORT` only when its
operator named a place for reports (`report-log` or `report-url`) and chat is on; a client takes it whenever it is
offered (it only shows Report). A server offers `CHALLENGES` unless its operator turns
it off (`ServerConfig::challenges`, `ob-server --no-challenges`); a client takes it only when its game asks
(`ClientOptions::challenges`, off by default; the game asks since its challenge popup, #779). A server offers `GAME_ROOMS` only when its operator turns game rooms on (`ServerConfig::game_rooms`,
`ob-server --game-rooms`), and `WORLD` only when it runs the shared world (`ServerConfig::world`, `ob-server --world`); a
game that hosts offers neither. The server-info query's answer says the bits the server offers. A server run
with `--no-query` does not offer `SERVER_QUERY` and does not answer the query. A server offers chat unless its operator turned it off
(`ServerConfig::chat`, `ob-server --no-chat`); a client takes it when its game asks for it (`ClientOptions::chat`).
The client keeps the server's bits from the hello (`Client::server_features`) and the bits both sides have
(`Client::features`, `Client::chat_on`); the server keeps each player's.

### What changed in version 4 (0.13, the lobby)

- `ClientMsg::StageSetup(LobbySetup)` (14), `SetReady(bool)` (15), `Start` (16), appended.
- `ErrorCode`: `NoLobby`, `NotAllReady`, `CountdownRunning`, `TrackNotInstalled`, `TrackNotForMode`, `BadLaps`,
  `TooManyPlayers`, `TooFast`, appended.
- `ClientMsg::Join` gains `features: u32` at its end; `ServerMsg::Hello` gains `features: u32` at its end.
- `RoomState` gains `lobby: Option<Lobby>` at its end; `PlayerInfo` drops `in_race` for `slot: u8` and
  `state: LobbyState` (`in_race()` is now Loading or Racing).
- All remote text follows the native font's rule (below); a room state, a race's load and its results hold at most
  `MAX_ROOM_PLAYERS`.
- Typed chat behind the `CHAT` bit (#756): `ClientMsg::Chat { text }` (17), `ChatKey(KeyProof)` (18),
  `ChatMute { player, muted }` (19); `ServerMsg::Chat { player, text }` (16), `ChatRefused(ChatRefusal)` (17),
  `ChatMuted { players }` (18); all appended.
- What each player is doing (#767): `Activity` gains `CareerRace` (3), `Shop` (4), `Scene` (5), `Menus` (6);
  `ClientMsg::SetActivity(Activity)` (20) and `RaceEvent::SatOut { player, activity }` (4), appended; `PlayerInfo`
  gains `activity: Activity` at its end (below, "Busy players").
- The host's Kick (#750): `ClientMsg::Kick { player }` (21) and `RemovedReason::Kicked` (1), appended (below, "The
  lobby").

### What changed in version 5 (0.14, game rooms and the shared world)

- `ClientMsg::ListGames { from }` (22), `CreateGame { profile, setup, features }` (23), `JoinGame { target, profile,
  features }` (24); `ServerMsg::GameList { games, more }` (19), `GameCreated { game, code }` (20),
  `GameRefused(GameRefusal)` (21); the types `GameTarget`, `GameEntry`, `GamePhase`, `GameRefusal`. All appended;
  every version 4 message keeps its bytes. Rules: "Game rooms" below.
- `ClientMsg::JoinWorld { profile, resume, instance, features }` (25) and `WorldList` (26), appended.
- `ServerMsg::World(WorldUpdate)` (22) and `Worlds { capacity, instances }` (23), appended.
- `RefuseReason::NoWorld` (8); `ErrorCode::InWorld` (17) and `NoWorld` (18), appended.
- Limits `WORLD_BATCH` and `MAX_WORLD_LIST`; the feature bit `WORLD` (8). Rules: "The shared world" below.
- Shared traffic (#864), after the world's: `ClientMsg::TrafficTake { epoch, car }` (27) and `TrafficGive { epoch,
  cars }` (28); `ServerMsg::Traffic(TrafficRole)` (24) and `TrafficCars { epoch, cars }` (25); the datagrams
  `DatagramUp::Traffic(TrafficBatch)` and `DatagramDown::Traffic(TrafficBatch)` (2 both); the types `TrafficMode`,
  `TrafficRole`, `TrafficHold`, `SharedCar`, `TrafficBatch` and the flags `car_flags`. Limits `TRAFFIC_BATCH`,
  `MAX_TRAFFIC_CARS`, `TRAFFIC_GIVE`, `MAX_TRAFFIC_GROUP`, `MAX_TRAFFIC_HELD`; the feature bit `TRAFFIC` (16). The
  datagram enums are no longer `Copy` (a batch holds a list). Rules: "Shared traffic" below.
- The Server Lobby (#772): `ClientMsg::EnterHub { profile, features }` (29), `Invite { player }` (30),
  `AnswerInvite { invite, accept }` (31); `ServerMsg::HubEntered { player }` (26), `Presence(PresenceUpdate)` (27),
  `Lobbies(LobbyUpdate)` (28), `Invited(InviteInfo)` (29), `InviteSent { invite, to }` (30),
  `InviteEnded { invite, why }` (31), `InviteRefused(InviteRefusal)` (32), `HubRefused(RefuseReason)` (33);
  `RefuseReason::NoHub` (9); the types `PresenceState`, `PresenceEntry`, `PresenceUpdate`, `LobbyUpdate`,
  `InviteInfo`, `InviteEnd`, `InviteRefusal`; the limit `HUB_BATCH`; the feature bit `HUB` (32). All appended after shared traffic's.
  Rules: "The Server Lobby" below.
- Trust and moderation (#760), appended after the Server Lobby's: `RefuseReason::BadCar` (10); `KickReason::Banned` (6), `Barred { secs: u32 }`
  (7), `NoKey` (8); `ErrorCode::BadName` (19), `BadCar` (20). Rules: "Trust and moderation" below.
- A version 4 build (0.13) is refused at the hello with the version refusal every version keeps, so its own dialog says "This game is older than the server (online version 4
  here, 5 there): update Overbright to play with it."; this build at a version 4 server says "The server is older
  than this game (online version 4 there, 5 here): it needs an update to Overbright's current version." The room
  code's exchange and the server-info query carry the version too and say the same.

### What changed in version 6 (0.15)

- `ClientMsg::PickCareerRace { setup, event }` (32) and `RaceEvent::CareerEvent { event }` (5), appended; every version 4
  and 5 message keeps its bytes (`RaceSetup` has the same layout). Rules: "Career events" below.
- Tuned cars (#791), after the career event's: `ClientMsg::SetLook(CarLook)` (33), `ServerMsg::Look { player, look }`
  (34); the types `CarLook` and `LookPart`; the limits `MAX_LOOK_PARTS` and `MAX_PERF_ID`; the feature bit `CAR_LOOK`
  (64). Rules: "Tuned cars" below.
- Player challenges (#778), after the tuned cars': `ClientMsg::Challenge { to, race }` (34), `ChallengeAnswer {
  challenge, accept }` (35), `ChallengeWithdraw { challenge }` (36); `ServerMsg::Challenge(ChallengeEvent)` (35); the types `ChallengeRace`, `Direction`,
  `ChallengeEvent`, `ChallengeRefusal`, `ChallengeEnd`, `ChallengeVerdict`, `NotCounted`; the feature bit
  `CHALLENGES` (128). All appended after version 5's last variants; every version 5 message keeps its bytes. Rules:
  "Player challenges" below.
- Chat reports (#761), after the challenges': `ClientMsg::ChatReport { player }` (37) and the feature bit `REPORT`
  (256). Never answered. Rules: "Chat reports" below.
- A version 5 build (0.14) is refused at the hello with the version refusal every version keeps: "This game is older
  than the server (online version 5 here, 6 there): update Overbright to play with it."; this build at a version 5
  server says "The server is older than this game (online version 5 there, 6 here): ...".

### What 0.17 added to version 6

- Compact poses (#795): `DatagramUp::PoseQ(PackedPose)` (3) and `DatagramDown::PoseBatch(PoseBatch)` (3), appended after
  the traffic datagrams (2); the types `PackedPose`, `BatchedPose`, `PoseBatch`; the constants `PACKED_LEN` (40) and
  `MAX_POSE_BATCH` (10); the feature bit `COMPACT_POSE` (512). The version stays 6 and every shipped message keeps its
  bytes. Rules: "Compact poses" below.
- What meets what: a 0.15 or 0.16 game at a 0.17 server joins as before (it does not take the bit): it sends full poses
  and gets full poses, also of the players that send compact ones. A 0.17 game at a 0.15 or 0.16 server or host joins as
  before (the bit is not offered) and sends and gets full poses. Both kinds share a room, a race and the world.

### Numbers reserved for version 6

Branches built on other masters pick "the next free" numbers and collide when they land. These numbers are held for
changes that have not landed yet; a change takes exactly its reserved numbers, and nothing else may use them
(`reserved_numbers_are_free` in `tests/room_spec.rs` checks that no variant or feature bit of this build is one of
them; when a change lands, its rows leave this table and its numbers move to the list above).

| Reserved | Number | For |
|---|---|---|

None at present: every reserved number has landed.

## Transport and framing

- QUIC with TLS 1.3, ALPN `overbright/1`. A joiner with a room code proves the code's secret first (`pake.rs`); a
  joiner with a long code pins the host's certificate.
- A server with challenges and rankings (#991, `store`) also offers the verified-play ALPN `overbright-vp/1` on the
  same socket; such a connection never reaches the room ([verified-protocol.md](verified-protocol.md)). No message
  or feature bit of this protocol is involved.
- One **bidirectional stream**, opened by the client, carries the control messages both ways as **frames**: a `u16`
  little-endian length, then that many bytes of one message. A frame announcing more than `MAX_CONTROL` bytes ends the
  stream; the header is not counted in the cap.
- **Datagrams** carry what may be lost (poses, clock sync): one message per datagram, at most `MAX_DATAGRAM` bytes.
- A decoded message must consume its frame or datagram exactly, be well formed, and pass the validators below. The
  server counts a message that fails as a strike and removes a client after `max_strikes`; a frame header past the
  cap ends the connection at once.

### How values are encoded (the second encoder's rules)

[postcard](https://docs.rs/postcard) version 1:

| Type | Bytes |
|---|---|
| `u8`, `i8` | one byte (`i8` two's complement) |
| `u16`, `u32`, `u64` | LEB128 varint, 7 bits a byte, low bits first, the high bit set while more follow |
| `f32` | 4 bytes, IEEE 754 little-endian |
| `bool` | one byte, 0 or 1 (anything else is malformed) |
| `String`, `Vec<T>` | the length as a varint, then the UTF-8 bytes, or the items one after another |
| `[u8; N]` | exactly N bytes, no length |
| `Option<T>` | 0, or 1 followed by the value |
| `(A, B)`, struct | the fields in order, no names, no padding |
| enum | the variant's index (declaration order, from 0) as a varint, then its fields |
| `SocketAddr` | 0 then the 4 IPv4 bytes, or 1 then the 16 IPv6 bytes; then the port as a varint |

## Limits

Protocol limits: a sender keeps to them, a receiver refuses what is past them. The test checks this table against the
constants.

| Constant | Value | What it caps |
|---|---|---|
| `MAX_CONTROL` | 4096 | bytes of one control message (a frame's payload) |
| `MAX_DATAGRAM` | 512 | bytes of one datagram |
| `NAME_CHARS` | 24 | a player's name, characters |
| `ROOM_CHARS` | 24 | a room's name, characters |
| `GAME_NAME_CHARS` | 24 | a lobby game's name, characters |
| `TEXT_CHARS` | 120 | a reason's text, the client's build |
| `MAX_ROOM_PLAYERS` | 8 | players in a room, a race's load and its results (a race grid has eight slots) |
| `MAX_PLAYERS` | 16 | players in a handover roster, names in a barred list |
| `MAX_REACH_ADDRS` | 4 | addresses a player gives for a handover |
| `MAX_PHRASE` | 1023 | the highest quick-chat phrase |
| `MAX_LAPS` | 50 | laps of a picked race |
| `LOBBY_MAX_LAPS` | 10 | laps of a lobby's staged race (the native Quick Race's Laps row, 1 to 10) |
| `MAX_COUNTDOWN_TICKS` | 1800 | the Start's countdown, 1/60 s ticks (30 s) |
| `MAX_RACE_MS` | 3600000 | a reported finish time |
| `MAX_SCORE` | 100000000 | a reported score |
| `CHAT_CHARS` | 120 | a chat line, characters |
| `MAX_MUTED` | 8 | players a room's mute list names |
| `MAX_LISTED_GAMES` | 32 | games in one game list (version 5) |
| `MAX_GAME_CODE` | 35184372088831 | a game's join code, 45 bits (version 5) |
| `WORLD_BATCH` | 32 | players one world update names, new or changed and left each (version 5) |
| `MAX_WORLD_LIST` | 64 | world instances one `Worlds` answer lists (version 5) |
| `TRAFFIC_BATCH` | 9 | shared traffic cars in one datagram (version 5; the largest such datagram is 456 bytes) |
| `MAX_TRAFFIC_CARS` | 64 | cars one `TrafficCars` hands over (version 5) |
| `TRAFFIC_GIVE` | 16 | cars one `TrafficGive` gives back (version 5) |
| `MAX_TRAFFIC_GROUP` | 32 | players one traffic group lists (version 5) |
| `MAX_TRAFFIC_HELD` | 16 | cars of a group held by members (version 5) |
| `HUB_BATCH` | 32 | players one Server Lobby presence update names, new or changed and left each (version 5) |
| `MAX_LOOK_PARTS` | 170 | parts in one car look (the part slots, 0 to 0xA9; version 6) |
| `MAX_PERF_ID` | 67 | the highest performance part number of a car look (0x43; version 6) |

The largest room state (eight players with the longest names in two-byte characters, a full lobby and a countdown)
is 657 bytes (`tests/fuzz.rs` measures it).

### Remote text (version 4)

Every text that crosses the network in this protocol (player, room and game names, the names of the barred list and of
`LetRejoin`, the reasons of `Refused(Other)` and `Kicked(Other)`) holds only characters the native front-end fonts
draw: U+0020 to U+007E and U+00A1 to U+00FF without U+00AD. Traced from the shipped fonts (LANGUAGES/English.bin, chunk
0x30201: font_arial, conduitmditc_tt14i and font_conduitmditctt38bi have glyphs for U+0020 to U+007E and U+00A0 to
U+00FF). The no-break space and the soft hyphen are left out (a name made of them could pass for another). `^` is left
out too: the front end's string drawing (0x51C110) starts a new line at `^` as at a line break, so a name holding one
would break the line wherever it is drawn (traced: the original's own entry filter, 0x4FF310, takes no `^` in any box
kind, so no native name holds one). One rule for every remote text, chat included. No control
characters, no line breaks, no direction overrides, no zero-width characters, nothing outside Latin-1. Names are not
empty and have no space at either end. A receiver draws remote text as text only: never a link, a command or markup.
The hello's build string keeps the old rule (no control characters), because a build of another version must reach the
version check.

### No game data

No message carries game data or a pointer to it: tracks and cars are named by the game's own numbers (the track
number of the career table, the car type number), and a receiver refuses a number its own game data does not have.
The schema check (`no_message_carries_a_blob_url_or_path`) reads the message source and fails on a byte blob
(`Vec<u8>` and the like), a path or URL type, a text field named like a file, path, URL, texture or image, a byte
array past 32 bytes (keys, tokens and fingerprints are 16 or 32), and on any text field not in its reviewed list.

## A session

1. The client opens the stream and sends `Hello { version, build }`.
2. The server answers `Hello { version, server_time_us, pose_hz, features }`, or `Refused(VersionMismatch { server })`
   and closes.
3. The client sends `Join { room, profile, resume, features }`. The server answers `Joined { player, token }` and
   the room state, or `Refused(..)` (full, name taken, bad name, removed) and closes. The first player in a room is its
   host; when the host leaves, the next in join order is.
4. In the room: profile changes, quick chat, typed chat (a chat game proves its key first, `ChatKey`), the lobby,
   races, the handover messages; poses and clock pings as datagrams. `Leave` goes back to step 3 on the same connection.

## The lobby (version 4)

A room becomes a lobby game when its host stages one. The server keeps every rule; a game shows what the room state
says.

- **Staging.** `StageSetup(LobbySetup { name, race, max_players, access })`, from the host only (`NotHost`), not while
  a race runs (`RaceBusy`). The decoder checks the ranges: a name of 1 to 24 native characters; laps 1 to 10 for the
  lapped modes (Circuit, URL, Street X, Drift) and exactly 1 for Sprint and Drag; the race options' known bits only;
  2 to 8 players. A server with track data (a game that hosts, or `ob-server --game-dir`) also checks the track: one
  it does not have is `TrackNotInstalled`, one whose flags do not give it the mode (the Quick Race list's test,
  0x4987C0) is `TrackNotForMode`, reverse on a one-way track is `BadRace`. A size below the players already in the
  room is `TooManyPlayers`. A changed race takes every ready mark back and stops a countdown; a changed name, size or
  access does not. `access` is `Open` (anyone who finds the game) or `Code` (only with the join code).
- **Slots.** Every player holds a slot 0 to 7, unique in the room, the lowest free one when it joins: the grid slot it
  starts from and the row the Game Room shows it on. A room takes at most the server's room size, eight, and the
  game's size; one more is `Refused(RoomFull)`.
- **Ready.** `SetReady(bool)` is always the sender's own mark: the message names no player, so a ready flag for another
  slot cannot be sent (bytes after it make the frame `Trailing`). Without a lobby game: `NoLobby`; while the sender
  races: `RaceBusy`. Not ready while the countdown runs stops it; the host's own "not ready" is its cancel.
- **Start.** `Start` from the host only, when every other player is ready (`NotAllReady`); the host counts as ready.
  The server puts a `Countdown { number, from_us, ticks }` in the room's lobby (`ticks` from the server's
  `lobby_countdown_ticks`, default 300 = 5 s; inferred: the native waiting screen UI_OLPreRaceStart is traced in #740). A Start while one
  counts down is `CountdownRunning` and does not restart it; a new countdown has a new `number`, so a repeated room
  state never restarts what a game shows. The host leaving stops it.
- **Tick release.** The countdown ends at `release_us = from_us + ticks × 1,000,000 / 60` (rounded down; 60 ticks are
  exactly 1 s) on the server clock. A game releases it on the first tick of its fixed 1/60 s step whose server time is
  at or after `release_us`, so it ends on the same tick at 30, 60, 120 and 200 fps. The server, on its first tick at
  or after it, loads the staged race for the players that are ready (`RaceEvent::Load`); a player who came in during
  the countdown waits in the room for the next race. From there the race runs as every online race does: load,
  `RaceReady`, the server's `Countdown { go_at_us }`, finish reports, `Results`.
- **Lobby states.** Each player's `state` in the room state: `NotReady`, `Ready`, `Loading` (the race is loading and
  its game has not said `RaceReady`), `Racing` (loaded, counting down or driving), `Results` (its race ended; it stays
  there until it marks itself ready or not ready). After a race every racer's ready mark is cleared.
- **Rate.** `StageSetup`, `SetReady` and `Start` share an allowance per player (`lobby_burst` 8 per `lobby_window_us`
  4 s): each makes a room state for everybody, so toggling ready cannot flood the room. Past it: `TooFast`. The room
  states of `SetActivity` take from the same allowance (below). All
  control messages are also under the connection's general limit (15 a second, a burst of 30).
- **Kick.** `Kick { player }` from the host only (`NotHost`), for another player of the room (the host itself, or a
  player not in the room, is ignored); it takes from the host's lobby allowance. The server sends the player
  `Removed(Kicked)`, takes it out of the room (its connection may join another room; in a running race its result is
  "left", as for any leave), and refuses it in this room by its name (any case) and its connection
  (`Refused(Removed)`) for the rest of the room's life: the same list as a removal for flagged results, which the host
  gets as `Barred { names }` (at most `MAX_PLAYERS` names, the oldest goes) and can lift with `LetRejoin { name }`.
  A running countdown runs on for the players that are still ready. The bar holds the name, not a key: a kicked player
  that comes back under another name and a new connection is a new player (the join code is still needed).

## Busy players (version 4, #767)

A host's race pick never pulls a player out of what it is doing: only players in free roam are loaded.

- **Activity.** Each game says what its player is doing with `SetActivity(Activity)` on the control stream, once after
  the join and whenever it changes (the pose carries it too, for drawing): `FreeRoam`; `Racing` (in the room's own
  race); `Paused` (free roam's own pause, its map or statistics); `CareerRace` (a race of its own: a career event, a
  challenge, Quick Race, with its pause, results and reward); `Shop` (a shop, the garage, a car lot and their
  screens); `Scene` (a shop's drive-in, a story scene, a movie, a magazine shoot); `Menus` (any other screen). The
  server keeps the newest value and shows it in the room state (`PlayerInfo::activity`); a player is `FreeRoam` until
  it says otherwise. A game sends a change at most every 15 ticks of its 1/60 s step (a quarter second), the newest
  value, so it is the same at any frame rate.
- **The pick.** When a race is loaded (the host's `PickRace`, or a lobby countdown that ran out), only the players in
  `FreeRoam` or `Paused` are in `Load.racers`. Right after the load the whole room gets `RaceEvent::SatOut { player,
  activity }` once for each other one; the race does not wait for them (no load time-out) and the results do not
  list them. With nobody left to load there is no race; the room still gets the `SatOut` notes. A game that is busy
  when a load comes does not answer it either (its own check), and says so to its player.
- **No `FinishStatus` for it.** A player that sat out is not a racer, so it has no line in the results (it is never
  shown as "left"); the `SatOut` note is where the room learns why.
- **Rate.** The value is kept at once, every time. The room state a change makes for everybody takes from the
  player's lobby allowance (`lobby_burst`, shared with `StageSetup`, `SetReady` and `Start`); past it the value goes
  out with the next room state, at the latest when the allowance has a message again. No error is sent. A repeat of
  the value it has makes nothing. All control messages are also under the connection's general limit.
- **Trust.** The activity is the player's claim about itself: a wrong one only costs that player the race (it sits
  out) or a load its game does not answer (counted out after the load time-out, as before). It cannot make anybody
  else sit out. A game shows a `SatOut` note only for a player in its room state, with the words of a known activity.

## Career events as the picked race (version 6, #787)

The host's pick can be a career event of its own career. `PickCareerRace { setup, event }` is `PickRace` with the event's
hash (the `unlock` hash of the game's career event, never 0; a zero is malformed). The server runs it exactly as a plain
pick (host only, no race running, the same checks of `setup`) and, right after the `Load` and before any `SatOut`, sends
the whole room `RaceEvent::CareerEvent { event }`. A plain pick and a lobby start send none.

- **The server keeps nothing of it.** It is not in the room state, in `RaceCarry` or in the results, so a host that leaves
  takes it with it (a counted race surviving a host's leaving is #790). It is the host's word: a game uses it only to
  say what the race is for its own career, never to change a result.
- **Each game decides for itself.** A game looks the hash up in its own career data and compares the event's record with
  `setup` (mode, track, laps, direction). Same record and open in its own save (or won on a stage the World Map lists)
  and the player's setting "Online races count for my career" on: "Counts for your career". Anything else, a modded
  career whose record differs included: "Plain online race". A race that counts is applied by the game alone from the
  room's `Results` (#788): its place among the finishers without the `flagged` ones goes through the career's own
  post-race path; nothing new travels on the wire for it.

## The local network's questions (port 27021)

Not part of the room protocol's stream: plain UDP datagrams on `DISCOVERY_PORT` (27021), answered by a server that
has discovery on (a game that hosts; `Server::discovery`). Written from `crates/ob-net/src/discovery.rs` and tested
there (sizes, the private-address rule, floods, fuzz) and in `crates/ob-server/tests/network.rs` and `lobby.rs`.
The original game's LAN search (UDP 9999, 384-byte packets, [lan-online-flow.md](../notes/front-end/lan-online-flow.md))
is a different format on a different port; the two never answer each other.

| Datagram | Bytes |
|---|---|
| Room-part question | `OBJ?2`, nonce (4), room part (3, big-endian): exactly 12 |
| Room-part answer | `OBJ!2`, the question's nonce (4), listening port (`u16` big-endian): 11 |
| Lobby query (#744) | `OBL?4`, nonce (4), zeros to exactly 64 bytes |
| Lobby answer | `OBL!4`, the query's nonce (4), listening port (`u16` BE), state (1), mode (1), track (`u32` BE), racers (1), size (1), name length (1), the name (one byte a character, Latin-1): 20 to 44 |

- **State byte**: bits 0-1 the phase (0 waiting in the room, 1 the Start's countdown, 2 a race loading or running;
  3 is malformed), bit 7 set when joining needs the join code (`Access::Code`); any other bit is malformed. **Mode**:
  `RaceMode`'s order (0 Sprint, 1 Circuit, 2 URL, 3 Street X, 4 Drag, 5 Drift); anything else is malformed.
- **What is said**: the first room (by name) with a lobby game and at least one player: its name, mode, track,
  racers (players in the room) and size (the lobby's size within the server's own cap), the phase and the access.
  Nothing about the players. Without a lobby game the query has no answer; the server updates what it answers every
  tick (50 ms).
- **Sizes**: a question of another length (truncated or oversized, by even one byte) is not a question; the query's
  padding must be zero. The longest lobby answer is 44 bytes, the query 64: an answer is never larger than its
  question (a compile-time check, and a test with the longest name).
- **Who is answered**: private addresses only (IPv4 10/8, 172.16/12, 192.168/16, loopback, link-local; IPv6
  unique-local, link-local, loopback; port not 0). Both questions share one limiter: per address a burst of 4 and
  then 1 a second, in all a burst of 32 and 16 a second, at most 64 addresses remembered (one quiet for 10 s is
  forgotten). A datagram that is not a question uses no allowance.
- **The asker** (`find_games`) opens one socket (counted by `ob_net::network_attempts`), sends the one query to the
  broadcast address and to this machine, and keeps answers only from private addresses, with its nonce, that pass
  every check: the name follows the remote-text rule (as `LobbySetup`'s validator checks it), the size is 2 to 8,
  racers 1 to the size, the port not 0, and the length matches the name's. One game per address and port, at most
  32. The game drops a game whose track its own data does not have.

## Chat (version 4, the `CHAT` feature bit)

Typed chat in a room, and in a shared world instance (#761: the same messages, unchanged; a world has no host, so
`ChatMute` there is `Error(InWorld)`, and the instance has an allowance of its own, `world_chat_per_sec`, past which
a line is `ChatRefused(TooFast)`). A server that keeps lines for operator reports (#761, `report.rs`) takes a player's
Report as `ChatReport` (version 6, "Chat reports" below). Every rule is the server's (a game's own server when it hosts, and `ob-server`, run the same
code: `crates/ob-server/src/chat.rs`); a sender is never trusted with rate, size, mutes or bans.

- **Both sides.** Chat is used only when the server's hello and the player's join both have `CHAT`. A player without it
  never receives a chat line or a mute list, and its `Chat` is refused (`ChatRefused(Off)`); so is every `Chat` on a
  server that offers no chat.
- **The line.** `Chat { text }`: 1 to `CHAT_CHARS` (120) characters, each one the native font draws and not `^` (the
  remote text rule above, which is the same for every text): one line of text, no codes. No space at either end, no two spaces in a row. The decoder
  refuses anything else (a malformed message: a strike, and `max_strikes` of them remove the client), so the server
  relays only clean lines. A game cleans what its player typed before sending (`ob_net_proto::chat_clean`: control
  characters, line breaks, direction marks, zero-width and other characters the font does not draw are dropped, runs
  of spaces made one, the line cut to 120 characters); a receiver never cleans for the sender, it refuses. A line is
  drawn as text only: never a link, a command, an image or markup.
- **The key.** Mutes and bans hold a key, not a name (a name can change). After `Joined`, a game that takes chat sends
  `ChatKey(KeyProof { key, sig_r, sig_s })`: an Ed25519 public key and its signature (R, S) of the connection's
  binding, `"overbright room chat key v4"`, a zero byte and 32 bytes the TLS exporter of this QUIC connection gives
  for the label `EXPORTER-overbright-room-chat-key` (`ob_net::player_key::prove_room_key`). Only an end of this
  connection can make that signature, so a key cannot be replayed on another connection or claimed for somebody
  else (a stolen key could otherwise take over the real holder's mutes, or get the real holder banned). A bad signature is a strike;
  a second, different key on the same connection is ignored. Until a key is proven, `Chat` is
  `ChatRefused(NoKey)`. The key is never shown to the other players (`Chat` names the sender by its player number),
  so it does not follow a player from room to room. A game may make a new key per connection or keep one per server
  (the verified-play key store); a player with a new key is a new player to bans and mutes.
- **Rate.** Each player has a chat allowance of its own (`chat_burst` 4 lines per `chat_window_us` 8 s, refilling
  evenly): past it, `ChatRefused(TooFast)`. It is separate from the lobby's allowance, so chatting never takes a
  ready mark's or a Start's turn, and chat is also under the connection's general limit (15 control messages a
  second, a burst of 30; a client that keeps sending past it is removed).
- **Mute.** `ChatMute { player, muted }` from the host only (`Error(NotHost)`), for another player of the room. The
  server holds the mute by the player's number and its key (a muted player that leaves and comes back under the same
  key stays muted); a muted player's lines are refused (`ChatRefused(Muted)`) and reach nobody. The room's chat
  players get `ChatMuted { players }` (the muted players now in the room) when it changes; a joiner gets it when it
  is not empty. A room keeps at most 32 muted keys (the oldest goes); mutes end with the room and do not move with a
  handover. Hiding another player's lines for oneself only is the receiving game's business, not the server's.
- **Ban.** The server's operator bans keys from chat (`ServerConfig::chat_bans`, `ob-server --chat-ban
  FINGERPRINT`, the fingerprint as `ob_net::player_key::fingerprint_of` writes it): a banned key's lines are refused
  (`ChatRefused(Banned)`) and reach nobody; the player can still race.
- **Privacy.** The server keeps no chat line: it relays it and forgets it. It logs the key fingerprint a player chats under,
  mutes and ban hits (player number and key fingerprint: what an operator bans by), never the text.
- **The game's chat box (#757).** The game asks for `CHAT` always (`ClientOptions::chat`) and shows the box only when the
  join took it (`Client::chat_on`). A line from the connection is cleaned again before it is drawn
  (`online_net::clean_remote_chat`, `ob_menus::frontend::screens::chat_safe`: native-font characters, no `^`, 120 / 24
  characters); join and leave lines come from the room state's player list; the host's mute is `ChatMute`, a guest's
  mute is a local hide. The optional chat log is `ob_net::chat_log` (the launcher's "Keep chat log",
  `OVERBRIGHT_ONLINE_CHAT_LOG=on`): created at the first line, nothing at all when off.

## Tuned cars (version 6, the `CAR_LOOK` feature bit, #791)

How a player's tuned car looks, so the others draw it as built and not as a stock car. The server holds and relays
numbers; it reads no game file. The server's part is `crates/ob-server/src/look.rs`, its tests
`crates/ob-server/tests/look.rs`; the decoder's checks are in `validate.rs` (`CarLook`), fuzzed by
`looks_are_capped_validated_and_fit_a_frame` in `tests/fuzz.rs`; the game's side is `crates/ob-game/src/online_look.rs`.

- **The look.** `CarLook { car, parts, perf }`: `car` the car number of the sender's profile the look is for; `parts` the
  fitted parts that are not the stock ones, each `LookPart { slot, hash }` (the slot of the game's part table, 0 to
  0xA9, and the part's hash in it: body kit, paint, vinyls and their colours, decals, rims, neon and the rest), in
  rising slot order, each slot once, at most `MAX_LOOK_PARTS`; `perf` the fitted performance part numbers 0 to
  `MAX_PERF_ID` as a bit set (number `n` is bit `n % 32` of word `n / 32`), of which the engine bay, the brakes and the
  camber show on the car. Nothing else: no file, picture, model or name. The fullest look is 6 bytes a part and 13 bytes
  more: well inside `MAX_CONTROL` (the fuzz test measures it).
- **Both sides.** Used only when the server's hello and the player's join both have `CAR_LOOK`; a player without it
  neither sends nor hears looks (a `SetLook` from it is ignored). The decoder refuses a look with a slot twice, out of
  order or past the table, more than `MAX_LOOK_PARTS` parts, or a performance number past `MAX_PERF_ID`: a strike
  for a sender, a failed message for a receiver, so the server and the game never see one.
- **What the server does.** `SetLook(look)` from a player in a room: dropped when `look.car` is not the car of the
  player's profile (the profile and the look go in order on one stream, so a game that changes cars sends the profile
  first); a repeat of the held look makes nothing; else the server keeps it and tells every other player of the room
  that has the feature `Look { player, look }`, never the sender. A joiner gets one `Look` for each other player that
  has said one (after the room state). `SetProfile` with another car clears the player's held look. The server keeps
  looks in memory only, with the player, and forgets them when it leaves.
- **Rate.** Each player has an allowance of its own (`look_burst` 3 per `look_window_us` 10 s). Past it the server keeps
  the newest look and sends it when the allowance has a message again (each tick), so a player flipping parts in a
  shop costs the room at most three looks in a burst and one every 3.3 s; no error is sent, the sender did nothing
  wrong. The game itself looks at its car a quarter second apart (15 ticks) and sends the newest look at most once a
  second (60 ticks), and once after every join, so it is the same at any frame rate.
- **What the receiving game does.** It keeps a look only for the car of that player's profile (a `Look` of another car
  is not shown) and builds the car from its own game files, with the same `Car::load_tuned` that builds the local car:
  each part the game's part table has for that car in that slot is fitted, anything else (an unknown number, a part of
  another slot, a part of an add-on pack, a slot the table does not have) is the stock part, and the rest of the look
  still applies. The sender leaves its own add-on parts out. A car whose look is loading is drawn as before until
  the new one is ready. A player without a look is the stock car as before.
- **Trust.** The look is the player's claim about its own car: a wrong one can only make that player's car look odd
  on the others' screens. It cannot name a file, make a game load one, or reach past the part table, and a flood of
  looks is held by the allowance and by the game's one-model-at-a-time loading.

## Game rooms (version 5, the `GAME_ROOMS` feature bit)

Lobby games that hosts create on a server players run (`ob-server --game-rooms`), each with a join code that this
server makes and that only it resolves, and the server's list of games for the LAN tab. The code is
`crates/ob-server/src/games.rs`; the tests are `crates/ob-server/tests/games.rs` (create, join, list, the lockout, the
server's miss allowance, a day of guessing, a flood of creations, the code's end) and the vectors below.

- **Both sides.** Used only when the server offers `GAME_ROOMS` and the request's `features` take it; else
  `GameRefused(Off)`. A connection that may only take an old slot back (a pinned one on a server without long codes)
  makes and joins no game (`Off`). `CreateGame` and `JoinGame` come from a connection that is not in a room (from one
  in a room they are `Refused(Protocol)`, as a second `Join` is); `ListGames` from either.
- **Create.** `CreateGame { profile, setup, features }`: the server checks the setup as `StageSetup` does (with track
  data: `GameRefused(Setup(TrackNotInstalled))`, `Setup(TrackNotForMode)`, `Setup(BadRace)`), makes a room named
  `game N` (N counts up from 1 and is not reused while the server runs) with the setup staged and the creator as its
  host, and answers as a join does (`Joined`, the room state, the chat and handover messages), then
  `GameCreated { game, code }` to the host alone. From there the room is a lobby like any other (staging, ready,
  Start, races, chat).
- **The code.** 45 bits from the system's randomness, none an open game has; never made without randomness
  (`Busy`). Its text (`ob_net_proto::game_code`): nine characters of Crockford's base32 (`0-9 A-Z` without I, L, O,
  U; a reader takes O as 0 and I or L as 1, any case) and one check character, `XXXXX-XXXXX`. The check is the
  sum over GF(32) of each character times x^(position + 1): every single wrong character and every swap of two
  neighbours is caught before anything is sent, so a typo costs no try. Ten characters: a room code has eleven.
  The wire carries the 45 bits only.
- **Join.** `JoinGame { target, profile, features }`: `Listed { game }` for an open game of the list (a code game:
  `NeedsCode`, no such number: `NoSuchGame`), `Code { code }` for any game. A found game is joined as a `Join` is
  (`Refused(RoomFull)`, `NameTaken`, `Removed` as there). A `Join` that names a game's room is refused
  (`Refused(Other)`) unless it takes a dropped slot back with its resume token: the room's name does not go around
  the code.
- **Lockout.** A code no open game has is a miss against the asker's address (IPv4 whole, IPv6 by its /64). 5 misses
  within 10 minutes lock the address out for 10 minutes: `GameRefused(LockedOut { seconds })` with the seconds
  left, for every code, the right one too, from every connection of that address. The connection stays.
- **The server's allowance.** All misses together: a burst of 20, then one every 2 seconds. While it is empty no code
  is looked up for anybody (`Busy`, the right one too); a right code costs nothing. So many addresses cannot share
  the guessing: at most about 43,000 lookups a day, and with 16 open games (the default room cap) the chance that a
  day of guessing finds one is about 2 in 100,000 (45 bits, 3.5 × 10^13 codes; a year of it about 1 in 140). The
  operator can lower the allowance (`ServerConfig::game_limits`) where that is too much.
- **Floods of games.** An address holds at most 2 open rooms (the games it created and named rooms it opened, #763), and makes at most 3 at once and
  3 more a minute; the whole server makes at most 16 at once and 1 more a second; and it holds at most
  `max_rooms` rooms (`ob-server --max-games`, default 16). Past a hold or the room cap: `TooManyGames`; past a
  rate: `TooFast`. At most 4096 addresses are remembered (a full table forgets idle ones; it refuses new ones, never
  forgets locked ones).
- **Expiry.** A game ends when its room closes (its last player left; a host that leaves hands the room to the next
  player and the game and its code stay). Its code resolves no more, its number is no longer listed or joinable,
  and a new game gets a new number and a freshly drawn code.
- **The list.** `ListGames { from }`: `GameList { games, more }`, the open games from number `from` on, by number, at
  most `MAX_LISTED_GAMES` (32); `more` when there are more (ask again from the last number + 1). Each entry: the
  number, the staged setup (name, race, size, access: a code game shows its lock, never its code), the players in
  it and the phase (`Waiting`, `Countdown`, `Racing`). Nothing about the players. The largest list (32 entries with
  24 two-byte characters) fits a control message (the test measures it). Each connection may ask 4 times at once and
  once more every 2 seconds (`TooFast`).
- **No game data.** Tracks by the game's number; the schema check covers the new messages.
- **Privacy.** The server logs a game's number when it is made and closed, and a lockout (without the address);
  never a code.
- **Relay and limits (#763).** Everything of a game room goes through the server: the lobby (room states, ready marks,
  the countdown, chat) to everybody in the room, and each racer's poses to every other racer; players never need to
  reach each other. The server decodes every message and sends its own, so only the room protocol's typed messages
  cross it (no byte blobs: the schema check above; a whole game room's traffic held against the game's files:
  `no_message_of_a_game_room_carries_game_data` in `crates/ob-server/tests/room_limits.rs`). The limits, each the
  operator's to set (`ob-server` options in [Running ob-server](ob-server.md)), each with a test in that file:
  - *Rooms per address* (default 2, `--rooms-per-address`): the games an address created and the named rooms its
    `Join`s opened, together; past it `GameRefused(TooManyGames)` or `Refused(Other)`. Only with game rooms on.
  - *Rooms in all* (`--max-games`, default 16): `TooManyGames` or `Refused(ServerFull)`.
  - *Players per room*: the game's own size (2 to 8) and the server's `--room-capacity`, the smaller one;
    `Refused(RoomFull)`.
  - *Bandwidth per player* (`--player-bandwidth`, default 8 KiB/s with a burst of twice that, at least 4 KiB/s):
    every message a connection sends that its own rate limit took (poses, pings, control messages) counts at its size
    on the wire; one past the allowance is dropped and counts as an overflow, and 60 overflows close the connection
    (`Kicked(RateLimit)`). The per-message limits alone let about 7 kB/s through (the longest chat lines at the control
    rate beside the poses); an honest game sends under 2.6 kB/s (30 poses a second of about 83 bytes, 41 compact, two clock
    pings), also when its frame rate is far above the pose rate (the poses past the rate are dropped by the pose limit
    and cost nothing here). What a player receives is the others' relayed traffic, held by their allowances and the
    room's size.
  - *Message size* (`--max-message`, default and highest 4096 bytes, at least 1024): a longer control message is a
    malformed one (a strike; 8 close the connection, `Kicked(Malformed)`). The longest message a game sends is under
    half the lowest value (the test builds the longest of each kind). Datagrams keep the protocol's 512.
  - *Idle timeout* (`--idle-timeout`, default 60 s for `ob-server`, off in a game that hosts): a connection in a room
    (or taken out of one) that sends nothing for that long is closed (`Kicked(Timeout)`); a game pings twice a second
    all along, so only a client that holds a place without playing gets there. Its slot is held for a resume like any
    dropped player's.
  A race through the server gives every pose to every other racer, in order, with nothing dropped, and the same
  results at 30, 60, 120 and 200 frames per second, also at the lowest allowance (the client paces its poses to the
  server's rate whatever the frame rate).

## The shared world (version 5, the `WORLD` feature bit, #759)

A free roam for many players that belongs to the server: no player hosts it, so it does not end when one player's game
closes. Code: `crates/ob-server/src/world.rs`; tests: `crates/ob-server/tests/world.rs` (the Hub),
`crates/ob-server/tests/world_e2e.rs` (QUIC on loopback); the measure is the test network's `world-16` case
([online-test-network.md](online-test-network.md)).

- **Entering.** After the hello, `JoinWorld { profile, resume, instance, features }` instead of `Join`. The server
  answers `Joined { player, token }` (the token takes the place back after a drop, as in a room) and the instance's
  players, or `Refused`: `NoWorld` (the server runs none), `RoomFull` (the picked instance is full or past the
  server's instances), `NameTaken`, `BadName`, `ServerFull` (every instance full, or the server's `max_players`).
  `instance` 0 is malformed. `Leave` takes the player out; the connection stays greeted.
- **Instances.** Each instance takes the operator's capacity (`ob-server --world-capacity`, default 64; no fixed cap
  in the project, the wire carries a `u16`), and the server runs at most `--world-instances` (default 4) of them.
  Without a pick, a joiner goes to the lowest-numbered running instance that has room and no player of its name
  (names are unique within an instance, ignoring case); when none has, a new instance starts at the lowest free
  number; when the server runs all it may, `ServerFull`. A pick (a friend's instance) is taken or refused, never
  moved. A player taking its place back returns to its instance when it has room. An instance ends with its last
  player. The server's `max_players` counts world and room players together.
- **No host.** A world has no host, no lobby game, no race, no handover and no mute list: `PickRace`, `RaceReady`,
  `FinishReport`, `AbortRace`, `DidNotFinish`, `LetRejoin`, `SuccessorKey`, `SuccessorAck`, `StageSetup`,
  `SetReady`, `Start` and `ChatMute` are `Error(InWorld)`. `Reach` is taken and ignored (a game sends it after any
  join); `ChatKey` proves the player's key (below). Typed chat in the world comes with #761: until then `Chat` is `ChatRefused(Off)`. Quick chat
  (`Say`) reaches the instance, under the same allowance as in a room.
- **What a player is told.** Never a room state (an instance has more players than a race grid has slots). Right
  after `Joined`, the joiner gets the whole instance as `World(WorldUpdate)` messages of at most `WORLD_BATCH`
  players, itself first; each other player of the instance gets one update naming the joiner. Then one update per
  change: a player that left (`left`), a changed name, car or colour, or activity (`players`: a known number replaces
  what the receiver had). Every update says the instance's number, its player count now and its capacity: what the
  lobby shows. The longest update (32 players with the longest names in two-byte characters and the largest numbers,
  and 32 left) is 2156 bytes, below `MAX_CONTROL` (`tests/fuzz.rs` measures it).
- **The lobby's list.** `WorldList`, joined or not (after the hello): `Worlds { capacity, instances }`, every running
  instance with its player count, ascending by number, at most `MAX_WORLD_LIST`. A server without a world answers
  `Error(NoWorld)`.
- **Poses** go to the other players of the instance by distance (interest management, #770, no wire change; code:
  `crates/ob-server/src/interest.rs`, tests: `crates/ob-server/tests/interest.rs`). Each receiver sorts the others by
  their ground distance (X and Y of the last pose; Z is up): within 150 m every pose goes on (30 a second), within
  400 m one every 100 ms, within 1 km one every 250 ms, farther one a second (the operator can turn the farthest
  off). A receiver takes at most `--world-pose-cap` poses a second (default 240): everybody first gets one a second,
  nearest first, so nobody vanishes from a crowd (a game hides a car after 3 s of nothing), then the nearest are raised
  to their tier's rate while the cap allows. When one a second for everybody would pass the cap (more than 240 others
  at the default), that floor is stretched to the slowest cadence that fits, in whole milliseconds, but never slower
  than one every 1.5 s (#793): a 256-player instance keeps every car drawn under the default cap (one every 1.063 s),
  and only past 360 others at the default cap do the farthest go without (#796: those past 1 km are not measured or sorted, a spatial grid of 1 km cells finds the nearer ones, so
  at that point the lowest numbers are kept rather than the nearest). A player with no pose yet counts as farthest. The plan is made again every
  quarter second and on a leave; a player's first pose adds that player's links only (what it is sent, and what each receiver gets of it at its tier's cadence), from the event times alone: the same poses in give
  the same poses out. A receiver cannot tell a thinned sender from a slow one; the game's interpolation already takes
  updates as sparse as 250 ms (its longest delay is 350 ms). Rooms keep passing every pose on. The 64- and
  256-player measures are in [online-test-network.md](online-test-network.md#the-256-player-measure-793).
- **Rate.** A changed activity or profile makes an update for everybody in the instance, so it takes from the player's
  lobby allowance (as a room state would); past it the value is kept and goes out when the allowance has a message
  again. All control messages are under the connection's general limit.
- **Validation.** A receiver refuses an update with instance 0, a capacity of 0, a count above the capacity, more than
  `WORLD_BATCH` players or left, a number twice, or a name outside the remote-text rule; a `Worlds` answer with a
  capacity of 0, more than `MAX_WORLD_LIST` instances, instances not ascending or a count above the capacity.
- **Trust and moderation (#760).** The client proves a player key (`ChatKey`) right after every world join, whether
  or not chat is on; a player that proves none within the operator's wait (default 10 s) is `Kicked(NoKey)`. Every
  pose is checked before it is relayed (ranges, the car's speed, teleports, resets per minute); a flagged one is not
  relayed, and repeated flags end in `Removed(Flagged)` and a bar from the world (`Refused(Removed)` by name,
  `Kicked(Barred { secs })` by key). A car the server's car table does not have is `Refused(BadCar)` (rooms too) and
  a profile change to one `Error(BadCar)`; a name the operator's filter refuses is `Refused(BadName)` or
  `Error(BadName)`. A key on the operator's ban list is `Kicked(Banned)` in any room; one the operator kicked
  `Kicked(Barred { secs })` with the seconds left. The rules: [ob-server.md, Trust model](ob-server.md#trust-model-and-moderation-760).
- **Keys.** A world is kept in the server under a name no client room can have (it starts with a control character,
  which the remote-text rule refuses in a room name), so `Join` never reaches a world.

## The Server Lobby (version 5, the `HUB` feature bit, #772)

The server's own lobby: who is on the server and what each is doing, the lobby games, and invites. The screen is
#773 and #774; this is the server's part. Code: `crates/ob-server/src/presence.rs`; tests:
`crates/ob-server/tests/presence.rs` (the Hub) and the vectors and fuzz cases below.

- **Both sides.** Used only when the server offers `HUB` (`ob-server --hub`; a game's own server never does) and the
  entry's `features` take it; else `HubRefused(NoHub)`.
- **Entering.** From a greeted connection in no room: `EnterHub { profile, features }`. The server answers
  `HubEntered { player }` (the member's number in the presence list), then the whole presence list as
  `Presence(PresenceUpdate)` messages of at most `HUB_BATCH` players and the whole list of lobby games as
  `Lobbies(LobbyUpdate)` messages of at most `MAX_LISTED_GAMES` games. Names are unique in the lobby, ignoring case
  (`HubRefused(NameTaken)`); a name outside the name rule is `HubRefused(BadName)`; members waiting in the lobby count
  against the server's `max_players` with the players in rooms and the world (`HubRefused(ServerFull)`). A second
  `EnterHub` in the lobby changes the look and keeps the number. `Leave` in the lobby leaves it; so does the
  connection's end.
- **One number.** A member plays under its presence number in the games and the world it enters from the lobby
  (`Joined { player }` names it), so an invite, a friend's entry and the room state all name the same player.
- **Who is listed.** Members only: a player that joined a room any other way (the LAN tab, a game's own server) is
  never shown. Each entry: the number, the profile (the one it plays under where it is), and the state:
  `InHub`; `InGame { game }` (the game's number, `None` for a room that is not a listed game); `Racing { game }`
  (loading or driving its room's race); `FreeRoam { instance }`.
- **Pushes.** A member in the lobby screen (greeted, not in a room) gets the whole lists when it enters and when it
  comes back from a game or the world (`Leave`, or taken out of a room); then the changes: new or changed entries
  (`players`, `games`; a known number replaces what the receiver had) and the gone ones (`left`, `closed`), with the
  whole count, at most one round per second (`HubLimits::push_us`). A round larger than a batch goes out as several
  updates. A member in a game or the world gets no pushes. The list of games is the one `ListGames` answers (a code
  game shows its lock, never its code).
- **Invites.** A member in a lobby game sends `Invite { player }` with a member's number. The server answers
  `InviteSent { invite, to }`, and the invited member gets `Invited { invite, from, game }` wherever it is (the game
  as the list shows it). `AnswerInvite { invite, accept }`: a decline from anywhere; an accept from the lobby screen
  only (`InviteRefused(NotInHub)`), and it joins the game as `JoinGame` does, a code game too: the invite is the
  admission, the room's other rules (full, a name taken there, removed) still hold. `InviteEnded { invite, why }`
  tells the sides that are still there, but not the one that answered: `Accepted` or `NotJoined` (the accept's join
  was refused) and `Declined` go to the inviter; `Expired` (60 s), `Left` (the inviter left its game, or either side
  the lobby or the server) and `GameClosed` to both sides still in the lobby's list.
- **Chat in the lobby (#774).** The lobby has a chat channel of its own, with no new message: `ClientMsg::Chat` and
  `ChatKey` from a member in the lobby screen (greeted, not in a room) are the room's messages with the room's rules
  (`chat.rs`): both sides must have `CHAT` (the entry's `features`), a key must be proven first (`ChatKey` on the
  connection; the game sends it after `HubEntered` as it does after `Joined`, and the one key holds in the room it joins
  later), the operator's bans hold, and a member's allowance is its own (`chat_burst` lines per `chat_window_us`, kept per
  member in `Member::chat`). A line goes to every member in the lobby screen that took chat, the speaker included
  (`ServerMsg::Chat { player }`, the presence number); a member in a game or the world hears the game's chat only. The
  refusals are the room's (`ChatRefused`: `Off`, `NoKey`, `TooFast`, `Banned`). The lobby has no host, so `ChatMute` is
  `Error(NotInRoom)` there: a mute is each player's own, a local hide by presence number. The server keeps no line.
- **Refusals.** `InviteRefused`: `Off` (no lobby, or the sender is not a member), `NoSuchPlayer` (no member has the
  number: an unknown id is never an error that closes), `Yourself`, `NotInGame`, `AlreadyThere`, `AlreadyInvited`
  (one open invite per pair), `TooFast`, `TooMany`, `Cooldown`, `NoSuchInvite` (no open invite for this member has
  the number). The connection stays.
- **Limits** (`ServerConfig::hub_limits`): a member's invites, a burst of 3 and 6 more a minute (`TooFast`); 8 open
  invites sent and 8 received per member (`TooMany`); after a decline the same inviter cannot invite that player for
  2 minutes (`Cooldown`). Every message is under the connection's general limit, which ends a raw flood. The
  limits of lobby games themselves are the game rooms' (games per address, creations, the server's `max_rooms`).
- **Joins from the lobby keep the connection.** A join a member makes from the lobby screen (`CreateGame`,
  `JoinGame`, `JoinWorld`, an accepted invite) that is refused is answered `HubRefused(reason)` with the reason a
  `Refused` would carry, and the member stays connected and in the lobby. Outside the lobby a refused join is
  `Refused` and closes, as before.
- **Validation.** A receiver refuses a presence update with more than `HUB_BATCH` players or left, more players than
  its count, a number twice (also listed and left), a name outside the name rule or instance 0; a lobby update with
  more than `MAX_LISTED_GAMES` games or closed, more games than its count, a number twice or an entry a game list
  refuses; an invite whose game entry a game list refuses. The longest presence update (32 players with the longest
  names in two-byte characters, the largest numbers, the longest state, and 32 left) is 2342 bytes; the
  longest lobby update (32 of the longest entries and 32 closed) is 2182 bytes; both below `MAX_CONTROL`
  (`tests/fuzz.rs` measures them).
- **No game data, no free text.** Every field is a number, an enumerated value or a name under the remote-text rule;
  the schema check covers the new messages.
- **Privacy.** The server logs a member's number when it enters, never its address; a code is never in an invite.

## Player challenges (version 6, the `CHALLENGES` feature bit, #778)

A player challenges another player of its room (a host's room or a game room) or of its world instance to a
two-player race; the other one sees the original's challenge popup (#779) and accepts or declines. Code:
`crates/ob-server/src/challenge.rs`; tests: `crates/ob-server/tests/challenge.rs` (the Hub), the vectors below and
`challenge_messages_out_of_range_are_refused` in `tests/fuzz.rs`.

- **No text.** `ChallengeRace { mode, track, laps, direction }`: the rows of the popup, each enumerated. `mode` is a
  `RaceMode`, `track` the game's own track number (a receiver refuses one its data does not have), `laps` 1 to 10
  for the lapped modes (Circuit, URL, Street X, Drift) and exactly 1 for Sprint and Drag (the decoder refuses
  anything else), `direction` `Forward` or `Reverse`. Players are named by their numbers in the room state or the
  world updates; nothing the other side types reaches a screen.
- **Both sides.** Used only when the server offers `CHALLENGES` and both players' joins took it; else
  `Refused(Off)`, to the sender only.
- **The ask.** `Challenge { to, race }`. The server takes it from the player's lobby allowance (`TooFast` past it: each
  ask makes a popup for somebody else) and refuses it, to the sender only, when `to` is the sender (`Yourself`), not in
  the sender's room or instance (`NoSuchPlayer`), the sender is busy (`Pending`: not in free roam or its pause, in a
  race, or with a challenge open, sent or offered), the other one is busy (`Busy`, the same test), or the race is not
  one the server's track data runs (`Race(TrackNotInstalled | TrackNotForMode | BadRace)`, as a staged race is
  checked). Else the challenge gets a number (from 1, counting up, never 0, not reused while the server runs) and the
  sender gets `Sent { challenge, to, race }`, the other one `Offered { challenge, from, race }`.
- **The answer.** `ChallengeAnswer { challenge, accept }` from the challenged player only (it names no player; an
  answer to another player's challenge or to one that is over is dropped: its end was sent). Decline:
  `Ended { challenge, Declined }` to both. Accept: when both are still free and together, `Accepted { challenge }`
  to both, then the race's `RaceEvent::Load { setup, racers }` to the two of them only (the setup is the race's mode,
  track and laps, with `race_options::REVERSE` for `Reverse`); else `Ended { challenge, NoRace }`.
- **The end of an open challenge.** `ChallengeWithdraw { challenge }` from the challenger: `Ended { Withdrawn }` to
  both. No answer within `challenge_expiry_us` (20 s): `Ended { Expired }` to both, on the server's first tick at or
  after it. A player that leaves or drops: `Ended { Left }` to the other one.
- **The race.** An accepted challenge runs as a race of its own beside the room's or the world's free roam (two at once
  in one world instance too): the room's race flow for the two of them only (`RaceReady`, the server's
  `Countdown { go_at_us }`, `FinishReport` and `DidNotFinish` with the same checks a room race has, the load time-out,
  the stragglers' time-out, `Results`), sent to the two only. A racer's `RaceReady`, `FinishReport` and
  `DidNotFinish` go to its challenge race, in a world too. A challenge racer is not loaded into its room's race (it
  sits it out as `Racing`) and cannot be challenged. Nobody loading it, or both leaving before the green, ends it
  with `RaceEvent::Aborted` and `Ended { NoRace }`.
- **The result rule: the server must have seen both cars race.** After the results both get `Result { challenge,
  verdict }`. The verdict is `Won { winner }` (the first finisher of the results) only when the server saw both cars
  race: from each racer, while the race ran and before its own race ended, at least `challenge_seen_poses` (30) poses
  taken by the pose rate limit, from the first to the last of them at least `challenge_seen_us` (5 s, or half of the
  racer's own race when that was shorter: a drag), and at least `challenge_seen_m` (100 m) of positions the
  plausibility watch checked (`plausible.rs`: speed, jumps and resets are held against the server's own clock).
  Else `NotCounted(NotSeen)`. With both seen: `NotCounted(Flagged)` when the watch or the finish check doubted a racer
  (a forged finish is also `Error(BadFinish)` and a strike, as in a room), `NotCounted(NoFinish)` when nobody
  finished. A racer that left, sent no poses or stood still was not seen, whoever finished.
- **Any frame rate.** Every time the rule reads is the server's own clock; a game paces its poses to the server's
  rate (`pose_hz`) whatever its frame rate and releases the start and its finish on its fixed 1/60 s step, so the same
  race gives the same results and verdict at 30, 60, 120 and 200 fps (`the_verdict_is_the_same_at_any_frame_rate`).
- **Trust.** The server decides everything: the ask's rules, the expiry, who races, the times, the verdict. A client
  can only refuse its own challenges or race badly; it cannot answer for another player, start a race for others, or
  make a result count without the server seeing both cars.
- **The game (#779).** The pause menu's Challenge (free roam, the feature taken, somebody else in the room, no race and
  no challenge open) lists the room's players nearest first; the race is picked on the Online Race screens and goes
  out as `Challenge` (the game says `SetActivity(FreeRoam)` first: the busy test reads the last activity told). The
  other side shows the original's UI_OL_Challenge over free roam or its pause (counted as `Paused`, so an accepted
  race can be loaded) and answers with its Accept / Decline / Back; a game that cannot race the offer (busy, in the
  lobby's screens, without the track or the mode) declines it at once. An open challenge is withdrawn when its sender
  goes somewhere busy. The accepted race runs the online race flow of `online_race.rs` (load, held start released on
  a 1/60 s tick, results) and ends in free roam, with the verdict as a note. A room race's phase never gives a
  challenge racer its go time (`Net`'s `challenge_race`). Code: `crates/ob-game/src/online_challenge.rs`,
  `crates/ob-menus/src/frontend/screens/player_challenge.rs`.
- **Online off** is native: no socket, nothing of this reachable.

## Chat reports (version 6, the `REPORT` feature bit, #761)

A player reports another player's chat to the server's operator. Code: `crates/ob-server/src/report.rs`; tests:
`crates/ob-server/tests/report_e2e.rs` (over QUIC: a pressed Report reaches the operator once, no Report sends nothing),
`crates/ob-server/tests/chat_extras.rs` (the Hub's rules), the vectors below and the fuzz lists. What a report holds and
where it goes: docs/playing/online.md "What Report sends" and docs/running-a-lobby-server.md "Chat reports".

- **Offered only when reports are on.** A server offers `REPORT` only when its operator named a place for reports
  (`report-log`, `report-url`) and chat is on; a game shows Report only when the server's hello has the bit. A game
  hosting a room keeps no reports and never offers it.
- **The message.** `ChatReport { player }`: the player's number in the reporter's room, world instance or Server Lobby.
  Nothing else: the reported key and lines come from the server's own copy of what it relayed, never from the
  reporter. Valid from a room, a world instance and the Server Lobby.
- **Never answered.** Reports off, no proven key on the reporter's connection, the player not here (and not heard here
  lately), the reporter itself, a key reported again within ten minutes, past the reporter's or the server's allowance:
  the report is dropped without a message, so a reporter learns nothing about the checks.
- **The game asks first.** A game sends it only after the player confirmed a dialog saying what is sent; Cancel sends
  nothing.
- **Online off** is native: no socket, nothing of this reachable.

## Compact poses (the `COMPACT_POSE` feature bit, #795)

A full pose is about 83 bytes as a datagram (an `f32` for each of 17 numbers), a compact one 41. The layout is fixed,
little-endian and stateless: every pose stands alone, so a lost datagram costs that pose and nothing after it.
`crates/ob-net-proto/src/packed.rs` has the code and the precision table, `tests/packed.rs` measures the precision over
many poses and holds the golden bytes.

| Bytes | Field | Encoding |
|---|---|---|
| 0-1 | `seq` | `u16` |
| 2-5 | `sent_us` | `u32` |
| 6 | `epoch` | `u8` |
| 7 | `activity`, `gear` | bits 0-2: the `Activity` number (7 is malformed); bits 3-6: `gear + 1` clamped to 0..15; bit 7 must be 0 |
| 8 | `lights` | the `lights` bits (a bit past 63 is malformed) |
| 9-17 | `position` | three `i24`, metres x 512, rounded |
| 18-23 | `velocity` | three `i16`, metres per second x 128, rounded |
| 24-29 | `orientation` | 48 bits: bits 45-46 the index of the largest component, then the other three in index order, 15 bits each (bits 30-44, 15-29, 0-14), `(c / 0.70711 + 1) x 16383` rounded (0 to 32766, so a component of 0 is code 16383); the largest component is taken positive and rebuilt as `sqrt(1 - sum of squares)`; bit 47 must be 0 |
| 30-32 | `spin` | three `i8`, radians per second x 8, rounded, clamped |
| 33 | `steer` | `i8`, x 127, clamped to -1..1 |
| 34, 35 | `throttle`, `brake` | `u8`, x 255, clamped to 0..1 |
| 36-37 | `rpm` | `u16`, rpm / 2, rounded |
| 38-39 | `speed` | `i16`, metres per second x 128, rounded |

Rounding is half away from zero. The worst errors are 1 mm in a position (an axis), 4 mm/s in a velocity and under 0.01
degrees in a turn, the same at every frame rate (the receiver interpolates the same samples at its own frame times).
Spin is carried for tools; the game draws nothing from it. A pose outside the compact ranges (`PackedPose::fits`: 16 km,
255 m/s, gears -1 to 14) goes out as the full pose, on both ways. `PackedPose` serialises as exactly 40 bytes with no
length (a tuple of `u8`). Validation: a pose that does not unpack (see the table) or whose unpacked values fail the full
pose's rules is refused like any malformed datagram.

`DatagramUp::PoseQ(PackedPose)` is one pose, as `DatagramUp::Pose` is, under the same rate limit and the same bandwidth
allowance (counted at its smaller size); a server takes both from any player. `DatagramDown::PoseBatch(PoseBatch)` is 1
to 10 cars, each a player number (varint) and a compact pose, in the order the server made them, within `MAX_DATAGRAM`;
it goes only to a player whose join took the bit.

A batch never makes a car in sight late. The pose of a car of the same room, or of one within 1 km in the world, leaves in
the server step that made it; only while more messages are already queued at the server may it share a datagram with
theirs, for at most 2 ms. The one-a-second poses of the world's cars past 1 km wait for company for at most
`--pose-batch-ms` (default 20, 0 to 200) and leave with the next near one. What a player sees with full and with compact poses is measured
by `cargo run --release -p ob-server --example efficiency -- 16 64 256 --seen`.

## The join code's lockout

The room code's secret is proven with SPAKE2 (`pake.rs`); the host counts every try. An address with 3 wrong tries
gets no more for 10 minutes; 5 wrong tries from all addresses together renew the code. A locked-out joiner gets status
2 followed by the seconds to wait (`u16` little-endian, version 4), and its dialog says how long: "the host is not
taking tries from here right now (too many wrong codes): try again in 10 minutes and ask the host for the current
code".

## The server-info query (version 4, feature `SERVER_QUERY`)

A question to a server that is asked outside the join: is it there, does it speak this version, how full is it, what
does its operator call it. It is not on the control stream (nothing has been joined) and not QUIC: one UDP datagram asks
and one answers, on the server's own port, taken out before the QUIC layer reads it (`crates/ob-net/src/query.rs`).
The layout is fixed-width, little-endian and not postcard; the code is `crates/ob-net-proto/src/query.rs` and the
vectors are the last three of the table below (`query-*`, in the version's digest).

| Datagram | Layout |
|---|---|
| question | `0x30`, `"OBQ"`, asker's protocol version `u16`, kind `u8` (1 = info), nonce 8 bytes, zero padding to at least 96 bytes (at most `MAX_DATAGRAM`) |
| answer | `0x31`, `"OBQ"`, the server's protocol version `u16`, its feature bits `u32`, the question's nonce, players `u16`, most players `u16`, name length `u8`, the name (UTF-8) |

- **No amplification.** The question is padded to 96 bytes; a shorter one gets no answer. The longest possible answer
  (a 24-character name of two-byte characters, 71 bytes) is shorter than that, `answer()` never returns more bytes
  than the question had, and the socket layer checks it once more before it sends. So a forged source address can make
  the server send no more bytes than it was sent.
- **Protocol values only.** Version, feature bits, players now (never above the most), the most, and the name when the
  operator set one (`ob-server --name`; native-font text of at most 24 characters, else none). No address, key, room
  name or player name. A received answer is checked the same way (length, nonce, name text, counts) before a screen
  shows any of it.
- **Silence for everything else.** Anything that is not exactly a well-formed padded question (wrong length, magic,
  kind, non-zero padding) gets no answer and costs no allowance.
- **Rate limit per source address.** An address (an IPv6 one by its /64) may ask 5 times at once and earns one back a
  second; past it the question is dropped without an answer. All addresses together share 200 answers a second, and the
  table of addresses is capped at 4096 (a full table drops new addresses before it forgets known ones).
- **First bytes.** 0x30 and 0x31 are below 0x40 (QUIC always sets that bit), above the relay's types and outside the
  hole-punch range 0x20 to 0x2F.
- **Compatibility** is read from the version: the same version is compatible (and the shared feature bits are the ones
  both have), another one is told in the same words as a version refusal ([`version_words`]: which side is older).
  A server that does not answer is unreachable, an older build or one run with `--no-query`; the screen cannot tell
  these apart and says "no answer".
- **Asking** (`ob_net::query::ask`) sends the question up to three times within its wait and takes the first answer
  from the address asked that repeats the nonce. It opens no QUIC connection and joins nothing.

Tests: `crates/ob-net-proto/tests/query_fuzz.rs` (random and mutated bytes through both decoders and the server's
whole rule, every question length from 0 to the datagram cap, name rules, the size rule), `crates/ob-server/tests/query.rs`
(a real server on loopback: content, size on the wire, silence, the rate limit, the operator's switch, a join beside
queries) and `src/query.rs` of both crates.

## Shared traffic (version 5, the `TRAFFIC` feature bit, #864)

Players driving free roam near each other see the same traffic cars at the same places. One game of a group runs the
traffic for all (the owner); the others draw its cars. Code: `crates/ob-server/src/traffic.rs` (groups, owners,
passing cars on), `crates/ob-world/src/traffic/shared.rs` (a game's part), `crates/ob-game/src/online_traffic.rs` (the
game's glue); tests: `crates/ob-server/tests/traffic.rs` (the Hub with four games),
`crates/ob-world/tests/test_city_shared_traffic.rs` (two games on the test city at 30, 60, 120 and 200 fps).

- **Who shares.** Players that took the `TRAFFIC` bit and say `FreeRoam` in their pose. A client takes the bit only
  when asked (`ClientOptions::traffic`): the game does, a client without a world (a probe, a test's bot) does not, so
  it is never made the owner of cars it cannot run. Two such players of one room or
  world instance within `join_m` (500 m) of each other are in one group, chained (A near B near C is one group); a
  group keeps a member until it is `keep_m` (600 m) from every other member, so a pair at the edge does not flicker in
  and out. The server looks again every `regroup` (250 ms). A player alone, racing, in a shop or a menu has no group
  and runs its own traffic, exactly the original's.
- **The role.** `ServerMsg::Traffic(TrafficRole { mode, group, epoch, owner, members, held })` tells a player its part
  whenever it changes: group 0 means alone. The owner is the member with the lowest number. `epoch` counts the
  group's changes; a take or give of an older epoch is still taken (a car is named by its identity). `held` lists
  cars a member runs after hitting them, and who runs each.
- **Car identity.** `id = player × 65536 + n`: the number of the game that placed the car and its own count of
  placements. A placement is a new identity, so a car is never confused with the one that was there before.
- **The owner's cars.** Every sixth tick of 1/60 s (10 a second) the owner sends its placed cars as
  `DatagramUp::Traffic(TrafficBatch { group, epoch, sent_us, cars })`, nine a datagram, `sent_us` the server time of
  the tick. The server passes each car on to each other member by distance from that member: within `near_m` (150 m)
  every send, within `far_m` (400 m) about every 250 ms, past that not at all; nearest first, under the member's
  allowance (`budget_per_s` 250 cars a second, a burst of 50). The owner's own sends are under an allowance of their
  own (120 a second, a burst of 40). The server keeps the last state of every car it was sent. Cars do not go
  through the poses' interest management (#770, "Poses" above): they use the same near and far bands, but their
  own allowance, so a crowded instance's poses never push out the cars a member is about to meet, and a group
  stays within `keep_m` (600 m) anyway.
- **Drawing.** A member draws each car at the server time 0.2 s ago, between the two sends around it (cubic in place
  from both places and speeds, the turn in between), extrapolating at most 0.15 s past the last; a car without a send
  for 1.5 s is gone. The traffic's avoidance and placer see the other members' cars, drawn the same way. Every game
  steps its world on the fixed 1/60 s tick, so the same sends give the same drawing at any frame rate.
- **Hits.** A member whose car hits a shared car takes it: `ClientMsg::TrafficTake { epoch, car }`. The server lists it
  under `held` for everybody; from then on only the holder's sends of it pass on (to the owner too), and the owner
  draws it. The holder runs it as its own traffic runs a hit car (the MeloMvr; **choice**: a shared car is the hitter's
  until it rests), and gives it back when it has rested (below 0.5 m/s for
  2 s) or is 150 m behind: `TrafficGive { epoch, cars }` with its state; the server hands it to the owner in
  `TrafficCars`, and the owner puts it back on a lane where it is. A second take of a held car changes nothing.
- **One car, one runner.** A game runs each car at most once and lists it at most once in a send; the server refuses a
  batch that names a car twice. A member's take is its own until the server answers: a role that lists the car under
  it confirms it, one that lists it under another member hands it to that one (the game draws it from its sends again),
  and one that lists it under nobody was sent before the server had the take, so the game keeps running it. A car the
  game runs is never drawn from the network as well, and a car a member does not hold any more is drawn again. A taken
  car keeps a lane (its way's, else the other way's, else the nearest road with traffic lanes) so it stays one of the
  traffic's cars; with no lane anywhere it is not taken. A game that hands a car on (gives it back, or the owner whose
  car a member took) draws it from the states it sent of it, at their wire times, until the next runner's come: the
  samples every other game of the group has, so it is drawn the same in every game.
- **The owner leaving, a merge.** When the owner leaves or its group splits or merges, the new owner gets
  `TrafficCars { epoch, cars }` with every car the server last saw of the group, and takes them over where it draws
  them: on the nearest lane its way at its speed, or rolling when it was hit or no lane runs its way (a rolling car
  keeps a lane for its membership, as a taken one, so the new owner sends it on). A game that becomes alone takes over
  every car it drew. Nothing pops: the cars are already in its world.
- **Joining.** A game that ran its own traffic (alone, or the owner of another group) and becomes a member hands the
  owner its placed cars within the despawn distance (250 m) of the group's players, nearest first, at most
  `TRAFFIC_GIVE`; its other cars are parked, as the original's placer drops a car no human is near (0x417BB0 →
  0x5F0FC0, below). So a game put far from its traffic, or a late joiner, never hands over cars far from the group.
- **A late joiner** near a group is told its role at the next look and gets the cars near it at the next send.
- **Modes.** The server's `ServerConfig::traffic`: `Shared` (default), `Ghost` (the cars are shared but a player's car
  goes through them; nobody takes a car), `Local` (every player runs its own traffic, as offline; nobody is grouped).
- **Validation.** A receiver refuses a car with a coordinate or speed out of the world's range, an orientation that is
  not near a unit quaternion or unknown flags; a list past its limit or with an identity twice; a batch of group 0;
  a role whose members are not ascending, whose owner is not a member, whose holder is the owner or not a member, a
  held car twice, or with group 0 and members, held cars or an owner, or a `Local` role with a group.
- **Offline** nothing of this runs: a world whose traffic was never shared has no shared state, and its traffic is the
  original's to the bit (the test city's and the parity's checks).
- **Native basis (the original's placer with more than one human).** Traced in the original's disassembly and
  cross-checked in Ghidra's decompiler and caller list; the one-human case is also read in memory (career free roam).
  - *Which cars count.* Each frame the world update 0x609CF0 copies the positions of the first `+0x14` cars of the
    world list (the human racers; the AI racers and the traffic come after them) into six slots at world `+0x80 +
    0x10·i` (race coordinates at `+0xE0 + 4·i`) and fills the unused slots with 9999999 (0x4B18967F). In career free
    roam the list's `+0x14` is 1: one human, and the encounter racers are not measured from.
  - *Keeping a car.* 0x417BB0 → 0x410DE0 → 0x409840 asks 0x5F0FC0 for the least 2D distance from the car to those
    slots and lets the car stay under 250 m (0x78429C; only while the race status 0x890118 is 4). 0x5F0FC0 always
    measures slots 0 and 1 (a second human counts in every mode); slots 2–3 only when the online/LAN flags
    (0x89CF69, 0x8669F4, 0x866A14) are set and `+0x14` ≥ 3, and slots 4–5 when `+0x14` ≥ 5. So the original places
    around every human car, up to six, and never around an AI opponent. In coordinate races 0x409890 → 0x5F12B0
    measures race coordinates from the same slots, with the same flags.
  - *Placing a car.* Each try (0x42F800) picks one human racer at random (0x5EA4F0 over the human count 0x8900BC,
    the car from 0x8900B4) and places ahead of that car. The pass (0x42F910) draws a spacing for each human in turn
    (0x418240 in a loop over 0x8900BC). The placement gate 0x418110 → 0x409840 turns down a point within 250 m of
    any human.
  - *What the shared traffic does.* A group's owner treats the other members as more human racers in the same way:
    it keeps a car near any of them (`think.rs`, the `peers` test), draws the human a try places for over 1 + the
    members (`placer_try_draws`), draws a spacing per member, and turns down a point within the despawn distance of
    any of them. With one player, or in a race, `peers` is empty and the path is the original's. Differences with
    several players: a group can hold up to 32 players (`MAX_TRAFFIC_GROUP`), while the original measures at most six
    slots; the other members' places are their network poses 0.2 s back (`DRAW_DELAY_S`), not live ones; and each
    member's jam test uses its own speed (**inferred**: the original's 0x4112A0 reads the player's). A game with
    two to six players in a group places, keeps and turns down cars by the original's rules.

## Messages and vectors

Every message, error, refusal, kick reason, race event, lobby state and activity with its golden bytes and size (the payload,
without the frame's 2-byte header). `PRINT_VECTORS=1 cargo test -p ob-net-proto --test room_spec -- --nocapture`
prints them.

| Vector | Bytes | Hex |
|---|---|---|
| `up-hello` | 5 | `0004026f62` |
| `up-join` | 32 | `010172045a6fc3ab078090fe0701040909090909090909090909090909090902` |
| `up-set-profile` | 11 | `02045a6fc3ab078090fe07` |
| `up-say` | 3 | `03ac02` |
| `up-pick-race` | 6 | `0401b51f0301` |
| `up-race-ready` | 1 | `05` |
| `up-finish-time` | 5 | `0600b2de03` |
| `up-finish-score` | 4 | `06019423` |
| `up-abort-race` | 1 | `07` |
| `up-leave` | 1 | `08` |
| `up-let-rejoin` | 4 | `09026379` |
| `up-did-not-finish` | 1 | `0a` |
| `up-reach` | 11 | `0b040100cb0071098cd301` |
| `up-successor-key` | 17 | `0c07070707070707070707070707070707` |
| `up-successor-ack` | 17 | `0d07070707070707070707070707070707` |
| `up-stage-setup` | 18 | `0e094a6f27732067616d6501b51f03010401` |
| `up-set-ready` | 2 | `0f01` |
| `up-set-not-ready` | 2 | `0f00` |
| `up-start` | 1 | `10` |
| `up-chat` | 10 | `11086767205a6fc3ab21` |
| `up-chat-key` | 97 | `12` then 32 × `05`, 32 × `06`, 32 × `07` |
| `up-chat-mute` | 3 | `130201` |
| `up-chat-unmute` | 4 | `13ac0200` |
| `up-kick` | 3 | `15ac02` |
| `up-activity-free-roam` | 2 | `1400` |
| `up-activity-racing` | 2 | `1401` |
| `up-activity-paused` | 2 | `1402` |
| `up-activity-career-race` | 2 | `1403` |
| `up-activity-shop` | 2 | `1404` |
| `up-activity-scene` | 2 | `1405` |
| `up-activity-menus` | 2 | `1406` |
| `down-hello` | 8 | `0004c096b1021e01` |
| `down-joined` | 18 | `010301010101010101010101010101010101` |
| `refused-version` | 3 | `020004` |
| `refused-server-full` | 2 | `0201` |
| `refused-room-full` | 2 | `0202` |
| `refused-name-taken` | 2 | `0203` |
| `refused-bad-name` | 2 | `0204` |
| `refused-protocol` | 2 | `0205` |
| `refused-other` | 9 | `020606636c6f736564` |
| `refused-removed` | 2 | `0207` |
| `down-room-lobby` | 55 | `030172010201045a6fc3ab078090fe070001020202426f03010100040001094a6f27732067616d6501b51f030104010102c0a8a504ac02` |
| `down-room-race` | 30 | `030172010101045a6fc3ab078090fe070003010201b51f0301c0a8a50400` |
| `down-room-loading` | 11 | `030000000101b51f030100` |
| `down-room-running` | 12 | `030000000301b51f03010100` |
| `down-said` | 3 | `04020e` |
| `down-race-load` | 10 | `050001b51f0301020102` |
| `down-race-countdown` | 6 | `0501c0a8a504` |
| `down-race-results` | 31 | `050201b51f0301040101000100e80700020201000103030200000404030000` |
| `down-race-aborted` | 2 | `0503` |
| `down-race-sat-out` | 5 | `0504ac0203` |
| `kicked-malformed` | 2 | `0700` |
| `kicked-rate-limit` | 2 | `0701` |
| `kicked-timeout` | 2 | `0702` |
| `kicked-replaced` | 2 | `0703` |
| `kicked-server-closing` | 2 | `0704` |
| `kicked-other` | 6 | `070503627965` |
| `down-removed` | 2 | `0800` |
| `down-removed-kicked` | 2 | `0801` |
| `down-barred` | 5 | `0901026379` |
| `down-be-successor` | 1 | `0a` |
| `down-successor` | 29 | `0b010307070707070707070707070707070707020100cb0071098cd301` |
| `down-successor-none` | 2 | `0b00` |
| `down-handover-token` | 20 | `0ccdd70209090909090909090909090909090909` |
| `down-handover-ready` | 2 | `0d03` |
| `down-roster` | 46 | `0e056c6f62627901b42489cf15050102045a6fc3ab078090fe070404040404040404040404040404040401026379` |
| `down-race-carry` | 60 | `0f0101b51f03010280dac4090180bbb02101c0bfed21010201010000cb8703a0c8b6210000010000803f000000400000404080bbb02100509a440103` |
| `down-race-carry-none` | 2 | `0f00` |
| `down-chat` | 11 | `1002086767205a6fc3ab21` |
| `down-chat-muted` | 5 | `120202ac02` |
| `down-chat-muted-none` | 2 | `1200` |
| `chat-refused-off` | 2 | `1100` |
| `chat-refused-no-key` | 2 | `1101` |
| `chat-refused-too-fast` | 2 | `1102` |
| `chat-refused-muted` | 2 | `1103` |
| `chat-refused-banned` | 2 | `1104` |
| `dg-up-pose` | 82 | `00ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03` |
| `dg-up-ping` | 3 | `010964` |
| `dg-down-pose` | 83 | `0002ac02c0843d01010000803f00000040000040400000003f00000000000000bf0000000000000000000000000000803f000000000000000000000000000000bf0000803f0000000000409c4500004041ff03` |
| `dg-down-pong` | 5 | `010964c801` |
| `error-not-in-room` | 2 | `0600` |
| `error-not-host` | 2 | `0601` |
| `error-race-busy` | 2 | `0602` |
| `error-no-race` | 2 | `0603` |
| `error-bad-finish` | 2 | `0604` |
| `error-say-too-fast` | 2 | `0605` |
| `error-name-taken` | 2 | `0606` |
| `error-bad-race` | 2 | `0607` |
| `error-not-successor` | 2 | `0608` |
| `error-no-lobby` | 2 | `0609` |
| `error-not-all-ready` | 2 | `060a` |
| `error-countdown-running` | 2 | `060b` |
| `error-track-not-installed` | 2 | `060c` |
| `error-track-not-for-mode` | 2 | `060d` |
| `error-bad-laps` | 2 | `060e` |
| `error-too-many-players` | 2 | `060f` |
| `error-too-fast` | 2 | `0610` |
| `state-not-ready` | 21 | `030172010101045a6fc3ab078090fe070200000000` |
| `state-ready` | 21 | `030172010101045a6fc3ab078090fe070201000000` |
| `state-loading` | 21 | `030172010101045a6fc3ab078090fe070202000000` |
| `state-racing` | 21 | `030172010101045a6fc3ab078090fe070203000000` |
| `state-results` | 21 | `030172010101045a6fc3ab078090fe070204000000` |
| `query-question` | 96 | `304f42510400010102030405060708` followed by 81 zero bytes |
| `query-answer-named` | 32 | `314f4251040001000000010203040506070803004000094e696768742052756e` |
| `query-answer-bare` | 23 | `314f425104000000000001020304050607080000080000` |

Version 5 (game rooms), after version 4's vectors in the digest's order:

| Vector | Bytes | Hex |
|---|---|---|
| `up-list-games` | 3 | `16ac02` |
| `up-create-game` | 29 | `17045a6fc3ab078090fe07094a6f27732067616d6501b51f0301040107` |
| `up-join-game-listed` | 14 | `180005045a6fc3ab078090fe0704` |
| `up-join-game-code` | 19 | `1801ab939eabb424045a6fc3ab078090fe0704` |
| `down-game-list` | 64 | `130305094a6f27732067616d6501b51f03010401010006094a6f27732067616d6501b51f030104010201ac02094a6f27732067616d6501b51f03010401040201` |
| `down-game-list-empty` | 3 | `130000` |
| `down-game-created` | 8 | `1405ab939eabb424` |
| `game-refused-off` | 2 | `1500` |
| `game-refused-no-such-game` | 2 | `1501` |
| `game-refused-needs-code` | 2 | `1502` |
| `game-refused-locked-out` | 4 | `1503d804` |
| `game-refused-busy` | 2 | `1504` |
| `game-refused-too-fast` | 2 | `1505` |
| `game-refused-too-many-games` | 2 | `1506` |
| `game-refused-setup` | 3 | `15070c` |

Version 5 (the shared world room, #759), after the game rooms' vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `up-hello-v5` | 5 | `0005026f62` |
| `down-hello-v5` | 8 | `0005c096b1021e08` |
| `refused-version-v5` | 3 | `020005` |
| `up-join-world` | 15 | `19045a6fc3ab078090fe0700010208` |
| `up-join-world-any` | 31 | `19045a6fc3ab078090fe07010309090909090909090909090909090909000a` |
| `up-world-list` | 1 | `1a` |
| `down-world` | 20 | `1602114001ac02045a6fc3ab078090fe07040107` |
| `down-world-left` | 8 | `160100400001ac02` |
| `down-worlds` | 7 | `17400201400211` |
| `down-worlds-none` | 3 | `170800` |
| `refused-no-world` | 2 | `0208` |
| `error-in-world` | 2 | `0611` |
| `error-no-world` | 2 | `0612` |

Version 5 (shared traffic, #864), after the shared world's vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `up-traffic-take` | 6 | `1bac02f0a20c` |
| `up-traffic-give` | 49 | `1cac0201f0a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bf` |
| `down-traffic-role` | 16 | `180104ac02030203ac0201f0a20cac02` |
| `down-traffic-alone-shared` | 7 | `18000000000000` |
| `down-traffic-alone-local` | 7 | `18020000000000` |
| `down-traffic-cars` | 49 | `19ad0201f0a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bf` |
| `dg-up-traffic` | 99 | `0204ac028092f40102f0a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bff1a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bf` |
| `dg-down-traffic` | 99 | `0204ac028092f40102f0a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bff1a20c0c030000c9420000a2c10000404000000000000000000000003f0000403f0000a04100000000000000bf` |

Version 5 (the Server Lobby, #772), after shared traffic's vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `up-enter-hub` | 12 | `1d045a6fc3ab078090fe0724` |
| `up-invite` | 3 | `1eac02` |
| `up-answer-invite-accept` | 3 | `1f0701` |
| `up-answer-invite-decline` | 3 | `1f0700` |
| `down-hub-entered` | 3 | `1aac02` |
| `down-presence` | 58 | `1b280403045a6fc3ab078090fe070004045a6fc3ab078090fe07010105ac02045a6fc3ab078090fe07020006045a6fc3ab078090fe0703020109` |
| `down-presence-left` | 5 | `1b00000103` |
| `down-lobbies` | 25 | `1c030105094a6f27732067616d6501b51f0301040102000106` |
| `down-lobbies-none` | 4 | `1c000000` |
| `down-invited` | 23 | `1d070405094a6f27732067616d6501b51f030104010200` |
| `down-invite-sent` | 4 | `1e07ac02` |
| `invite-ended-accepted` | 3 | `1f0700` |
| `invite-ended-declined` | 3 | `1f0701` |
| `invite-ended-expired` | 3 | `1f0702` |
| `invite-ended-left` | 3 | `1f0703` |
| `invite-ended-game-closed` | 3 | `1f0704` |
| `invite-ended-not-joined` | 3 | `1f0705` |
| `invite-refused-off` | 2 | `2000` |
| `invite-refused-not-in-hub` | 2 | `2001` |
| `invite-refused-no-such-player` | 2 | `2002` |
| `invite-refused-yourself` | 2 | `2003` |
| `invite-refused-not-in-game` | 2 | `2004` |
| `invite-refused-already-there` | 2 | `2005` |
| `invite-refused-already-invited` | 2 | `2006` |
| `invite-refused-too-fast` | 2 | `2007` |
| `invite-refused-too-many` | 2 | `2008` |
| `invite-refused-cooldown` | 2 | `2009` |
| `invite-refused-no-such-invite` | 2 | `200a` |
| `down-hub-refused-full` | 2 | `2102` |
| `refused-no-hub` | 2 | `0209` |
| `down-hub-refused-no-hub` | 2 | `2109` |

Version 5 (trust and moderation, #760), after the Server Lobby's vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `refused-bad-car` | 2 | `020a` |
| `kicked-banned` | 2 | `0706` |
| `kicked-barred` | 4 | `0707d804` |
| `kicked-no-key` | 2 | `0708` |
| `error-bad-name` | 2 | `0613` |
| `error-bad-car` | 2 | `0614` |

Version 6 (a career event as the picked race), after version 5's vectors in the digest's order:

| Vector | Bytes | Hex |
|---|---|---|
| `up-pick-career-race` | 11 | `2001b51f030182c883eb0d` |
| `down-race-career-event` | 7 | `050582c883eb0d` |

Version 6 (tuned cars, #791), after the career event's vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `up-set-look` | 16 | `21ac02020ccdf8acd1013f8101050008` |
| `up-set-look-stock` | 6 | `210700000000` |
| `down-look` | 18 | `22ac02ac02020ccdf8acd1013f8101050008` |

Version 6 (player challenges, #778), after the tuned cars' vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `up-hello-v6` | 5 | `0006026f62` |
| `down-hello-v6` | 9 | `0006c096b1021e8001` |
| `refused-version-v6` | 3 | `020006` |
| `up-challenge` | 8 | `22ac0201b51f0301` |
| `up-challenge-drag` | 6 | `220204070100` |
| `up-challenge-accept` | 3 | `230501` |
| `up-challenge-decline` | 3 | `230500` |
| `up-challenge-withdraw` | 2 | `2405` |
| `down-challenge-sent` | 10 | `230005ac0201b51f0301` |
| `down-challenge-offered` | 9 | `2301050201b51f0301` |
| `down-challenge-accepted` | 3 | `230305` |
| `challenge-result-won` | 6 | `23050500ac02` |
| `challenge-refused-off` | 3 | `230200` |
| `challenge-refused-no-such-player` | 3 | `230201` |
| `challenge-refused-yourself` | 3 | `230202` |
| `challenge-refused-busy` | 3 | `230203` |
| `challenge-refused-pending` | 3 | `230204` |
| `challenge-refused-too-fast` | 3 | `230205` |
| `challenge-refused-race` | 4 | `2302060d` |
| `challenge-ended-declined` | 4 | `23040500` |
| `challenge-ended-withdrawn` | 4 | `23040501` |
| `challenge-ended-expired` | 4 | `23040502` |
| `challenge-ended-left` | 4 | `23040503` |
| `challenge-ended-no-race` | 4 | `23040504` |
| `challenge-result-not-seen` | 5 | `2305050100` |
| `challenge-result-no-finish` | 5 | `2305050101` |
| `challenge-result-flagged` | 5 | `2305050102` |

Version 6 (chat reports, #761), after the challenges' vectors:

| Vector | Bytes | Hex |
|---|---|---|
| `down-hello-report` | 9 | `0006c096b1021e8202` |
| `up-chat-report` | 3 | `25ac02` |
| `up-chat-report-zero` | 2 | `2500` |

Compact poses (0.17, #795), a block of their own; the pose is the `dg-up-pose` one with a spin of 1 rad/s about Z and a position of 1, 2, -3:

| Vector | Bytes | Hex |
|---|---|---|
| `down-hello-compact` | 9 | `0006c096b1021e8204` |
| `dg-up-pose-q` | 41 | `032c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006` |
| `dg-down-pose-batch-one` | 43 | `0301022c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006` |
| `dg-down-pose-batch-two` | 85 | `0302022c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006ac022c0140420f0001010300020000040000faff40000000c0ffffbfffdfff6f000008c0ff00c4090006` |
