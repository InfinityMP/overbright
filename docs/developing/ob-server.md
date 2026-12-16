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
**Online Sprint**. Stop the server with Ctrl-C (or SIGTERM).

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
- The race protocol (version 2) is the same for every mode: the host picks a mode, a track, laps and options
  (`PickRace`); a finish report carries a time (lowest wins) or, for Drift, a score (highest wins); the results
  list is ordered by that value. Every server refuses a time under `min_race_ms` and one longer than has passed
  since the go. A server that has track data (`ServerConfig::tracks`: a hosting game fills it from its own copy of the
  game data) also refuses a time under laps times the track's minimum lap time (the route length at 240 m/s) and
  picks of tracks it does not have. A standalone `ob-server` has no track data until it reads the operator's copy
  (#729, 0.12): until then it applies only the `min_race_ms` and time-since-go checks, and accepts any track number.
  A build speaking another protocol version is refused at the hello with the server's version.

## Tests

```
cargo test --release -p ob-net-proto -p ob-net -p ob-server -p ob-presence
```

`crates/ob-server/tests/hub.rs` drives the room logic without a network; `tests/network.rs` runs real
connections on loopback, including a lossy link. The game's end-to-end tests are in
`src/bin/game/tests/online_e2e.rs`, and `scripts/checks/online_two_hosts.sh` races games on a test network of
containers and routers (docs/developing/online-test-network.md).
