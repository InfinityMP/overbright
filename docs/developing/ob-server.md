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
| `--identity FILE` | none | Keeps the server's key and certificate in FILE (made if missing) and the room code (room part and secret) in `FILE.secret`, so the codes stay the same across restarts (a renewed code is written there). Without it every start makes a new key and a new code. |
| `--no-long-codes` | off | A long code (pinned certificate) then only takes a dropped player's slot back with its resume token. Without this option long codes join as new players without the secret, so anybody who can reach the server can join; use it when the room code's secret should protect the server. |
| `--max-players N` | 64 | Most players connected at once. |
| `--room-capacity N` | 8 | Most players in a room. |
| `--countdown SECS` | 14 | Seconds from "everyone is ready" to the green. A game plays the sprint's start scene and countdown (about 11 s) before the green, so a value under about 12 starts the race late. Range 1 to 120. |

Nothing is stored except the identity file. Logging follows `RUST_LOG` (default `info`).

## Network

- UDP only (QUIC). Open or forward the chosen port; nothing else is needed.
- The certificate is self-signed. A short code proves the server by a secret (SPAKE2 whose confirmations cover the TLS session's exported key and the certificate: `crates/ob-net/src/pake.rs`; new connections are rate-limited per address, 3 wrong tries per address, and after 5 wrong tries in all the code is renewed while the players in stay; see [How the code keeps the wrong host out](../playing/online.md#how-the-code-keeps-the-wrong-host-out)); a 0.10.0 long code carries the certificate's fingerprint and the client accepts only that one. UDP port 27021 answers the local network's "who hosts room R" broadcast with the listening port, for the current room part only.
- The server keeps its own clock; clients sync to it, and the sprint's go time and finish times are on it. A
  finish is accepted when its reported time is within a drift allowance of the server's own measure
  (`ServerConfig::finish_tolerance_ms`, `finish_drift_permille`).
- The race protocol (version 3) is the same for every mode: the host picks a mode, a track, laps and options
  (`PickRace`); a finish report carries a time (lowest wins) or, for Drift, a score (highest wins); the results
  list is ordered by that value. Every server refuses a time under `min_race_ms` and one longer than has passed
  since the go. A server that has track data (`ServerConfig::tracks`: a hosting game fills it from its own copy of the
  game data) also refuses a time under laps times the track's minimum lap time (the route length at 240 m/s) and
  picks of tracks it does not have. A standalone `ob-server` has no track data until it reads the operator's copy
  (#729, 0.12): until then it applies only the `min_race_ms` and time-since-go checks, and accepts any track number.
  A racer's game that ends its race without a finish (a blown engine in a drag, or a false start forced by the test
  driver) sends `DidNotFinish`: accepted from the countdown on, once per racer, and listed as `FinishStatus::DidNotFinish`
  with no value, after the finishers in the order the reports came. With everybody out before the green and a
  `DidNotFinish` among them the room gets results; with only leavers it is cancelled as before.
  A build speaking another protocol version is refused at the hello with the server's version.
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
  cut off). Using it for a real handover is #718.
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
cargo test --release -p ob-net-proto -p ob-net -p ob-server -p ob-presence
```

`crates/ob-server/tests/hub.rs` drives the room logic without a network; `tests/network.rs` runs real
connections on loopback, including a lossy link. The game's end-to-end tests are in
`src/bin/game/tests/online_e2e.rs`, and `scripts/checks/online_two_hosts.sh` races games on a test network of
containers and routers (docs/developing/online-test-network.md).
