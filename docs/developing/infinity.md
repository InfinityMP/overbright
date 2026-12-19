# Infinity in this fork

What players see is in [Playing on Infinity](../playing/infinity.md). This page is for whoever works on it, merges
upstream's changes into it, or runs its server.

## Where it is

| Part | What it holds |
|---|---|
| `crates/ob-infinity` | The services' client, without the game: the account store the Launcher writes, tokens, Identity Provider, Beholder, the queue of records. `service.rs` runs it on its own threads; the game reads a `Snapshot`. |
| `src/bin/game/infinity/` | The game's side: `config.rs` (environment), `start.rs` (making and joining lobbies, who is let in), `flow.rs` (menus), `room.rs` (the lobby's Game Room: upstream's `menus::lan_room`, led back to our menu), `join.rs` (a lobby chosen in the Launcher), `records.rs` (what is told of a race). |
| `crates/ob-menus/.../screens/server_list.rs` | The list, in the original's LAN screen. |
| `crates/ob-records` | The server: records, and optionally the meeting server and relay. |
| `ob-server`, `Gate` | The host's question "may this player in?", asked with the hello's build string. |

The rest of the game is touched by one-line hooks that do nothing when Infinity is off. Keep it so: upstream's
changes are merged into this fork, and each hook is a place where that can conflict. Find them with
`git grep -n infinity -- src crates ':!src/bin/game/infinity' ':!crates/ob-infinity' ':!crates/ob-records'`.

The protocol's version is upstream's. The hello's build string may be longer than upstream allows
(`limits::BUILD_CHARS`), since it carries the player's token behind the version.

## Settings

| Variable | Meaning |
|---|---|
| `INFINITY_LAUNCHER=1` | Set by the Launcher: Infinity is on. |
| `OVERBRIGHT_INFINITY` | `1` turns it on without the Launcher (development), `0` off. |
| `INFINITY_IDENTITY` | The Identity Provider, if not Infinity's. |
| `OVERBRIGHT_BEHOLDER` | Beholder, if not Infinity's. |
| `OVERBRIGHT_ONLINE_RENDEZVOUS` | The meeting server, `HOST:PORT`, if not Infinity's (`overbright.infinitymp.dev:27021`). `off`: none, so lobbies cannot be made or joined. |
| `OVERBRIGHT_ONLINE_RELAY` | `off`: never use the meeting server's relay. |
| `OVERBRIGHT_RECORDS` | The records server's URL, if not Infinity's (`https://overbright.infinitymp.dev`). `off`: none, so nothing about races leaves the computer. |
| `OVERBRIGHT_INFINITY_JOIN` | The room code of a public lobby (`meta.code` of its listing) to go to once the main menu is up. The game looks it up in the public list first, and says so if it is gone, full or of another version. |

With another Identity Provider the meeting server and the records server have no default: Infinity's servers go with Infinity's accounts.

The Launcher sets the game up with `game --set-root <folder>`, its data folder in `NFSU2_DATA_DIR`. With
`RECOMPLAUNCHER` set that command also says `progress 1 ...`, or `wrong-input game <reason>` for a folder that is not the
game's. `overbright` started from the Launcher gets the same data folder as `RECOMPLAUNCHER_DATA`, and with
`INFINITY_LAUNCHER=1` it does not look for new versions: it knows upstream's releases only, and the Launcher updates the
game.

## How a lobby works

1. The host's game starts its own server inside the game, registers a room with the meeting server and gets a room code.
   It sets up the room's game (upstream's `StageSetup`), as does a game that takes the lobby over: a room without one has
   no Ready or Start. Access *Open* is our public list.
2. It announces the lobby on Beholder under the game `overbright`, with the code in `meta.code` and whether a race is
   on in `meta.racing`. A friends lobby is not announced.
3. A player who joins asks the Identity Provider for a token addressed to `https://<room part>.overbright.invalid` and
   sends it with the hello. A token for one lobby is worth nothing in another.
4. The host's `Gate` checks the signature, the address, the expiry and that the name in the token is the name in the hello.

A code leads whoever holds it to the room, and the list is public. What keeps a stranger from using somebody's name is
step 4, not the code.

## The server

One program and one SQLite file:

```
cargo build --release -p ob-records
ob-records --db records.db --url https://records.example --meeting 0.0.0.0:27021 --meeting-identity meeting.id --relay
```

It listens for HTTP on `127.0.0.1:7300`, behind a TLS proxy of yours. `--url` must be the address the games are given in
`OVERBRIGHT_RECORDS`, because players' tokens are addressed to it. The meeting server's UDP port must be open to the
internet. With `--relay` the traffic of players who cannot reach each other passes through this machine.

| Request | Answer |
|---|---|
| `POST /v1/events` | Takes a player's events, with their token. An event's id is taken once, so a game may send again. |
| `GET /v1/players/{name}` | Their record. |
| `GET /v1/boards/month[?last=1]` | The month's points. |
| `GET /v1/boards/{mode}/{track}?by=lap\|race\|score&laps=N&reverse=1` | The best on a track. |
| `GET /v1/health` | Whether it runs. |

### What it stores

Every event is kept as it came (`events`); the tables `races`, `results`, `laps`, `standings` and `visits` are made
from it, and the rankings are views over those. So a ranking can be changed later and worked out again from the start.

- A result counts as a place when at least two racers of the race told the same.
- Times come from the players' games. The host's game flags what it doubts, and flagged results are left off the boards.
  That is not proof against a changed game: Time Trials' verified runs ([ob-server](ob-server.md)) are, these are not.
- No addresses are stored.

### Looking after it

```
ob-records backup copy.db --db records.db     # also while the server runs
ob-records export NAME --db records.db        # everything kept of a player
ob-records delete NAME --db records.db        # forget a player
```

Do not copy `records.db` by hand while the server runs: the newest writes are in the `-wal` file beside it.

## Tests

- `cargo test --release -p ob-infinity -p ob-records`: no game files needed.
- `src/bin/game/tests/infinity_e2e.rs`: two whole games, a meeting server, a records server and stand-ins for
  Infinity's services in one process. It needs `NFSU2_ROOT`:
  `cargo test --release -p nfsu2 -p ob-server --bin game --features dev-harness infinity`.
- Pictures of the menus, of made-up players: `game --shot infinity_home out.png`, and `infinity_lobbies`,
  `infinity_lobbies_long`, `infinity_friends`, `infinity_invitations`, `infinity_record`.

The stand-ins answer as the services' code did when they were written. `crates/ob-infinity/tests/live.rs` asks the services'
own programs instead: sign-in, friends, a listed lobby, an invitation, a token, a record. Run on this computer Beholder
(`BEHOLDER_BIND`, `BEHOLDER_GAMES=deploy/infinity/beholder-game.toml`), the Identity Provider (`server identity`, with a
new registry file) and `ob-records`, give their addresses in `OB_LIVE_BEHOLDER`, `OB_LIVE_IDENTITY` and `OB_LIVE_RECORDS`, and
run `cargo test --release -p ob-infinity --test live -- --ignored`. With `ob-records --meeting` and its address in
`OB_LIVE_MEETING`, two whole games do the same from their menus: the game's test `a_lobby_on_the_services_themselves`,
run with `--ignored`. Both make up gamertags, so they refuse any address that is not local.

What the live services need before players can use this is in [deploy/infinity](../../deploy/infinity/README.md).

## Releases

The Launcher installs a published release of this fork. `.github/workflows/infinity-release.yml` makes it on GitHub, never
on somebody's computer: a version tag (`v0.12.0`) builds the Linux and Windows archives with
`scripts/release/package.sh` ([building-releases.md](building-releases.md)), checks them and puts them, with
`SHA256SUMS`, in a draft release that a person looks at and publishes. Started by hand (`workflow_dispatch`) it builds and
checks the same and publishes nothing. It has no game files, so the checks that need them are skipped.

The Launcher reads the installed release from `VERSION` in the package and offers Join only for lobbies of that version.
Lobbies are for one release: every release has a new version, and every player needs the new one to play together.

The version tags are this fork's own. Upstream has tags of the same names on other commits, so fetch upstream with
`--no-tags`, and never move a published tag.
