# The server's game data: the operator's own copy

No original game data ships with `ob-server` and none goes over the wire. A server that should check what a finish
needs (a track's minimum lap time, the route progress seen in the positions) or re-simulate a run (docs/developing/verify.md)
reads the data from **the operator's own copy of Need for Speed Underground 2**, on the operator's machine. Crates:
`crates/ob-operator` (the copy, the tables, the world source) and `crates/ob-server/src/operator.rs` (the track table the
room logic reads). Not native: SPEED2.EXE has no server.

## Setting it

```
ob-server prepare --game-dir "/path/to/Need for Speed Underground 2"
ob-server --game-dir "/path/to/Need for Speed Underground 2" --identity server.id
```

`--game-dir DIR` (or `OVERBRIGHT_SERVER_GAME_DIR`) names the folder of the operator's own copy: the one with `GLOBAL`,
`CARS`, `TRACKS`. `ob-server prepare` checks it and reads what the simulation needs from it, prints what it found and
exits 0, or says in plain words what is wrong and exits 1. A running server does the same at its start and does not start
on a bad folder. SPEED2.EXE is never read.

| What `prepare` or the start says | Meaning |
|---|---|
| `no game folder is set: give --game-dir ...` | No folder given. `prepare` exits 1; a server starts without game data and prints that the minimum lap time and route progress checks are off (the checks that need no data still run: #722, #724). |
| `... is not a folder` | The path is a file or does not exist. |
| `... is missing game files (GLOBAL/GlobalB.lzc, ...)` | A file the simulation reads is not there; the names are relative to the folder. |
| `... is not the edition Overbright's online checks are made for (... differ)` | The files are there but are not the unmodified version 1.2 files (SHA-256 against `ob_core::fingerprint`). A modified or other edition cannot be told from the game's own data by a run's `data=` (which is 0 for every copy), so it is refused instead of verifying wrong. |
| `the game's tables cannot be read from the folder` | The files match but a table did not parse (a damaged copy that kept its hash is not expected). |

## What is read

`OperatorCopy::open` (about 27 MB read once): the folder is a folder, every data file the game reads is there
(`ob_core::fingerprint::FILES`; the optional sky file and SPEED2.EXE are not required) and each matches the known
edition. `OperatorData::load` then reads, as `Game::new` does and with no window, graphics or audio crate in the tree
(`scripts/checks/crate-layers.txt`: `ob-operator` forbids wgpu, winit, cpal, gilrs and egui):

- the track table (GlobalB's chunk 0x34201, read by `ob_map::frontend::career::Track::parse_table`, the same function the
  game's `CareerData::load` calls): each race track's number, route length and whether it runs both ways. The server's
  `TrackTable` is made from it (`ob_server::operator::track_table`), which turns on the minimum lap time (laps times the
  route length at 240 m/s), the track and reverse-direction checks and the route progress check (docs/developing/ob-server.md);
- the car types, the part database, the style tricks, the performance packages and the tuning unlocks (GLOBALB), for the
  world a trial starts in.

Nothing of it is kept beyond the process, copied or sent: the messages carry the numbers the room logic computed
(`no_message_carries_game_data` scans every message of a race for 32-byte windows of GLOBALB, GlobalB.lzc and a track
file). The asset cache the track loads fill is the program's usual one (`NFSU2_CACHE_DIR` moves it, docs/developing/asset-cache.md).
No game mod is mounted by a server, so every accepted copy has the gameplay data hash [`OWN_DATA`] = 0: a run's `data=`
must be 0 (absent) to re-simulate here (`Verdict::Refused(Data)` otherwise, #706).

## The world source for the verifier

`OperatorSource` is the server's `ob_verify::WorldSource`: it builds the world a **time trial** run started in
from the operator's data and nothing else (`ob_world::setup::time_trial`, `crates/ob-world/src/setup/time_trial.rs`). A
trial is one stock car alone on a game track's route in one direction; the run's header names it:

| Header | Trial |
|---|---|
| `mode=race`, `race=tt-<track>-<f or b>` | The track (a number of the game's table) and the direction (`b` needs a track that runs both ways). Any other race id is refused: "not a time trial of the game's tracks". |
| `track=`, `laps=` | The track (must equal the id's) and the laps (a route that does not loop is one lap). |
| `car=` | One of the game's car types, by name (stock parts and tuning). A run without `car=` is refused. |
| `clock=` | The world clock the drive starts at. |
| `seed=` | The generator's boot seed: the start-up's draws and the world build's draws follow (`Game::boot_draws`, `Game::world_build`, the player car's render info), so the shared generator and the race generator are the game's at the first tick. |

The native player options are the game's defaults (Medium difficulty, automatic gearbox, Stability Control as the game
has it, camera 3); a run's `settings=` words other than none (Keyboard Steering) are refused by the verifier, as the
simulation under them is not this source's. No opponents, no traffic and no start scene: the grid, the countdown's
0.9 s steps, the green light. The shape of the trial id is `ob_operator::trial_id` / `parse_trial_id`; the daily run's
own naming (#733) lives there too.

## Tests

- `crates/ob-operator/tests/time_trial.rs`: no game files: a missing folder, a file, an empty folder and a folder of
  files that are not the game's each give their plain message; trial ids. With `NFSU2_ROOT` (ignored without it): the
  copy opens and its tracks are read; a time trial recorded at 60 fps verifies `identical` and the same trial recorded at
  30, 120 and 200 fps is the same file; one changed input, other gameplay data and a track the copy has no trial on are
  caught or refused in words.
- `crates/ob-server/tests/hub.rs` (end of file; skipped with a note without `NFSU2_ROOT`): a server with the track
  table of a real copy refuses a finish under laps times the minimum lap time, flags a finish with no route progress
  and turns down a track the game does not have; no message of a race carries a window of a game file.

## Open points

- **The game's own races.** A Quick Race or a map mod's test race has opponents, traffic and a start scene whose set-up is
  `Game::start_round` in the game crate (draws on the audio and render paths included); `OperatorSource` builds only the
  trial above. Runs of those races are refused here ("not a time trial of the game's tracks") until that set-up moves
  into the world crate. The game's own trial (#734) is meant to call `ob_world::setup::time_trial`, and the proof that a
  run the game records re-simulates on the server then belongs with it (#733/#734).
- **Gameplay mods.** A server mounts none; a copy with mods or another edition is refused, not hashed.
