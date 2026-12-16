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

It prints the address it listens on and the **join code**. Players paste that code on the launcher's Online page
in **Join a game** mode. The first player in the room is its host: that game's free-roam pause menu offers
**Online Sprint**. Stop the server with Ctrl-C (or SIGTERM).

| Option | Default | What it does |
|---|---|---|
| `--port N` | 27020 | The UDP port it listens on. |
| `--bind ADDR` | 0.0.0.0 | The local address it listens on. |
| `--advertise IP` | the bind address (127.0.0.1 for 0.0.0.0) | The address the join code names: the one players reach the server at. |
| `--identity FILE` | none | Keeps the server's key and certificate in FILE (made if missing), so the join code stays the same across restarts. Without it every start makes a new key and a new code. |
| `--max-players N` | 64 | Most players connected at once. |
| `--room-capacity N` | 8 | Most players in a room. |
| `--countdown SECS` | 14 | Seconds from "everyone is ready" to the green. A game plays the sprint's start scene and countdown (about 11 s) before the green, so a value under about 12 starts the race late. Range 1 to 120. |

Nothing is stored except the identity file. Logging follows `RUST_LOG` (default `info`).

## Network

- UDP only (QUIC). Open or forward the chosen port; nothing else is needed.
- The certificate is self-signed; the join code carries its fingerprint, and clients accept only that one.
- The server keeps its own clock; clients sync to it, and the sprint's go time and finish times are on it. A
  finish is accepted when its reported time is within a drift allowance of the server's own measure
  (`ServerConfig::finish_tolerance_ms`, `finish_drift_permille`).

## Tests

```
cargo test --release -p ob-net-proto -p ob-net -p ob-server -p ob-presence
```

`crates/ob-server/tests/hub.rs` drives the room logic without a network; `tests/network.rs` runs real
connections on loopback, including a lossy link. The game's end-to-end tests are in
`src/bin/game/tests/online_e2e.rs`, and `scripts/checks/online_two_hosts.sh` races games on a test network of
containers and routers (docs/developing/online-test-network.md).
