# Time trials and the daily run on a verified-play server

A verified-play server (`ob-server --verified`, [ob-server.md](ob-server.md)) with the operator's own copy of the game
offers **time trials** and a **daily run**. A player takes an attempt, drives the trial, and submits the run file; the
server re-simulates it from its recorded inputs in the locked-down verify worker ([verify-worker.md](verify-worker.md))
and only then puts its time on the trial's board. Code: `crates/ob-server/src/trials.rs` (the catalog and the checks),
`crates/ob-server/src/verified.rs` (the messages, the queue, the results), `crates/ob-server/src/run_store.rs` (attempts,
results, boards, ghosts), the messages in `crates/ob-net-proto/src/verified.rs` and the client calls in
`crates/ob-net/src/verified.rs`.

## For operators

```
ob-server --verified --store runs.sqlite --identity server.id --game-dir "/srv/nfsu2" \
          [--worker PATH] [--workers N] [--queue N] [--daily-seed HEX] [--weak-sandbox]
```

- `--game-dir DIR` (or `OVERBRIGHT_SERVER_GAME_DIR`): the operator's own copy of the game, checked as
  [operator-data.md](operator-data.md) says. Without it the server keeps runs (#730) and offers no trials.
- `--worker PATH`: the `ob-verify-worker` program; by default the one beside `ob-server`. It gets `--data DIR` (the same
  folder, read-only inside its sandbox) and, unless `--weak-sandbox`, `--require-sandbox`: a kernel without Landlock
  then refuses every run in words instead of verifying outside the sandbox.
- `--workers N` (default: half the cores): runs re-simulated at once, one process and one core each. `--queue N`
  (default 64): runs waiting for a worker. Past the queue a submission is answered "slow down, try again in 30 s" and
  its attempt stays unused, so the player loses nothing.
- `--daily-seed HEX` (64 hex digits): the daily run's seed. Without it the server makes one on its first start and keeps
  it in the store, so the daily run stays the same across restarts and differs from other servers'.

At the start the server prints the trials it offers and today's daily run, for example
`trials: 260 time trials (65 routes, 2 classes); today's daily run: daily-20261216 (tt-4014-f, class 2)`.

What a re-simulation costs: about 0.2 s to start a worker and load the operator's data, then the run's ticks. Measured
on a 16-thread desktop (3 workers): the whole test day below, eight one-minute trials recorded and seven re-simulated
through the worker, takes under 2 s. A worker is held to 150 CPU seconds, 3 GiB of
address space and 180 s of wall time (`WorkerLimits`).

What the store keeps for trials: each attempt (its token, the key, the trial, when it was given and when it ends, the
run submitted with it, the SHA-256 of that run's inputs, the submission's order), each run's result (verified or not,
the time, the re-simulation's root hash, the reason in words) and each verified run's ghost. No addresses. Retention,
export, delete and the ban list are the operator kit's ([running a server](../running-a-server.md)).

## What a trial is

- **Routes**: the game's own race tracks of the Quick Race lists that are circuits, sprints or speedways (track table
  flag 0x10, none of the drag 0x2, drift 0x8 or street X 0x800 flags, not hidden, with a length), each direction the
  track runs. The run's `race=` is `tt-<track>-<f|b>` (`ob_operator::trial_id`).
- **Classes**: the game's own performance class of each stock car (`OperatorData::stock_cars`: the car lots' cars, no
  traffic car or SUV; the stock tune's class from `ob_assets::handling::setup_performance`). With the game's data that
  is class 2 (A3, RX8, 350Z, G35, 3000GT, GTO, Mustang GT, Skyline, Lancer Evo 8, RX-7, Impreza WRX) and class 3 (the
  rest). Any car of the trial's class may drive it.
- **Time trials**: every route, direction and class: `tt-<track>-<f|b>.c<class>`, one lap, the game's own world clock
  and weather, all-native gameplay settings. They are always open; an attempt lasts 24 hours.
- **The daily run** of day *d* (days since 1970-01-01, UTC) is `daily-<yyyymmdd>`: the SHA-256 of
  `"overbright daily run v1\0"`, the server's seed and *d* (u32, little-endian) picks the route (bytes 0..8 modulo the
  routes), the direction (bit 0 of byte 8, when the route runs both ways) and the class (bytes 16..24 modulo the
  classes). Only today's daily run takes attempts; its attempts end at the day's end plus 15 minutes (a run started
  before midnight). Past days' boards stay readable.
- **Weather and time of day** are not chosen yet: a trial's world (`ob_world::setup::time_trial`) has the game's own
  weather, and every trial starts at the game's own world clock (`TrialInfo::clock` is None). The message carries the
  clock so a later server can set one.

## The flow

1. The game lists the trials (`VpUp::Trials`, pages of 16; the daily run first) and the classes (`VpUp::Classes`).
2. It asks for an attempt (`VpUp::StartAttempt { trial }`) and gets `VpDown::Attempt { trial, token, expires }`: 32
   random bytes for this key and this trial, used once.
3. It records the trial (the game: `crates/ob-game/src/trials/start.rs`, its own race load in the order `ob_world::setup::time_trial` makes the same draws, so both worlds are the same; `trial_parity` proves it) and writes the token into
   the run's header as `attempt=<64 lowercase hex digits>` (`ob_net_proto::verified::attempt_word`), beside the
   portable-run keys (`build=`, `inputs=1`, `settings=` when not native, `sound=1 rules=1` when recorded with sound
   under the verified rules). The header must say the trial's `race=`, `track=`, `laps=`, a `car=` of its class, no
   `at=` and no `clock=`.
4. It submits the run as any run (`SubmitRun`, the parts, `RunStored`). Before the server stores it, it checks: the
   header reads and names one token; the token is one this server gave this key, unused and not past its end; the
   header is the token's trial; the run carries inputs. Each failure is a plain refusal (`NoAttempt`,
   `AttemptUnknown`, `AttemptUsed`, `AttemptExpired`, `NotTheTrial { why }`); free-roam runs and races that are not
   time trials are refused here with words that say only time trials are verified. Then the run is stored, the token
   marked used and the run queued for the worker with the trial's gameplay settings.
5. It asks `VpUp::RunStatus { hash }` until the state is no longer `Queued`: `Verified { ms, mark }` or
   `Refused { note }` (the verifier's words: where the run differs, the tick length the game's clock does not make, a
   ghost, a copy, not finished).
6. Boards: `VpUp::Board { trial, from }` gives pages of 20 rows: place (equal times share it), the display name, the
   first 8 bytes of the key, the time in ms, the mark and the run's hash. A board holds each key's best verified time;
   among equal times the earlier submission comes first.
7. Ghosts: `VpUp::Ghost { hash }` gives a board run's ghost as `GhostPart`s: the run file without its `I`, `H` and `A`
   lines, with `inputs=0` and no `attempt=`. The game draws it as runs.md 3.5 says.

A run is **verified** when the worker re-simulates it identical, the race finishes in the re-simulation, and its inputs
are not another player's. The time on the board is the re-simulation's, never the run's claim. "Witnessed" runs (inputs
streamed live, #732) will carry `Mark::Witnessed`; today every board run is `Verified`.

## Threat model

What the trials protect: the boards (a time on a board was driven by the key that holds it, in the trial's car, route
and settings, under this build's simulation) and the server (no player can make it work without bound).

- **A forged or edited run** (changed inputs, a changed result, other cars or settings): re-simulated from its inputs,
  it differs at a tick, or its header is not the trial and it is refused before the worker. The worker's sandbox and
  limits cover a run crafted against the verifier itself.
- **A slowed clock** (a run driven in slow motion): the verifier checks each tick's length against the native frame
  clock, so a run whose ticks are not the game's is refused. A run driven with the game itself slowed down (all ticks
  native, the player's real time stretched) still verifies, but it is not witnessed: its inputs, streamed live, fall
  behind the server's clock (by default more than 3 s plus 0.5 % of the run's time, `crate::witness`), so its row is
  "verified", never "witnessed" ([the spec](verified-protocol.md#witnessed-runs)). A run driven in advance and replayed
  live in step with the clock is the one case the mark does not catch.
- **A downloaded ghost claimed as one's own**: a ghost carries no inputs, so it is refused before the worker ("no
  inputs (a ghost)") and could not re-simulate anyway.
- **Someone else's run file** (shared, leaked): submitted as it is, its token is not the submitter's key's
  (`AttemptUnknown`); with the token swapped for one's own, the run re-simulates, but its inputs are an earlier
  run of another key (verified, or still waiting for its verdict): refused as a copy. The same holds with a few inputs changed: a run whose inputs match
  one of the trial's 50 best earlier runs by another key on 90 % of its ticks or more is refused as a copy. Changing
  more inputs than that changes the drive (the result is then the thief's own driving from that point).
- **Replaying an attempt**: a token is used once; a used token, or the same bytes under another token, is refused.
  A daily attempt cannot be taken for another day, and its run is refused after its day (plus the grace).
- **Floods**: on top of the verified-play limits (messages, submissions, run bytes, connections), per key: 20
  attempts in a burst then 120 an hour, at most 50 open attempts, 512 MiB of ghosts an hour. The verify queue is
  bounded (`--queue`); past it a run is refused with "server busy, try again"; nothing is held.
- **Not covered**: a player who drives with a bot that produces inputs as a human would (input statistics that flag a
  run for review are planned for later, #689); two keys of one person; the operator, who can edit the store.

## Tests

- `crates/ob-server/tests/trials.rs` (needs `NFSU2_ROOT`; says "skipped" and passes without): a test day on loopback,
  the real worker (the test binary started as `--worker-child`, sandboxed), four bot players over QUIC. Each takes an
  attempt, records the 4701 time trial at 30, 60 (with the sound stand-in: `sound=1 rules=1` and the shared generator
  changed every tick), 120 and 200 fps, and each run's lines equal the same bot's at 60 fps without sound; every run
  verifies at the time its own world reached and the board orders them. A changed input (differs at its tick), a run
  with 10 % shorter ticks (the tick length refused), another player's ghost under one's own attempt, another player's
  run under its own attempt and under one's own (a copy), a free-roam run and a daily attempt after its day are
  refused.
- `crates/ob-server/src/verified.rs` unit tests (a stand-in verifier, no game files): the list, attempts, boards with
  equal times, ghosts, every refusal, the copy and near-copy checks, back-pressure and the re-queue after a stop, the
  attempt limits. `trials.rs`: the daily run's choice, ids, the header checks, hostile headers.
- `crates/ob-net-proto/tests/fuzz.rs`: every trial message round-trips, is fuzzed (random, mutated, cut), is validated
  (caps, plain words), and the largest page of each kind fits a frame; `tests/vectors.rs` holds golden bytes.
- `crates/ob-verify-worker/tests/worker.rs`: the trial's settings reach the verifier through the request.

```
NFSU2_ROOT=… cargo test --release -p ob-server -p ob-net-proto -p ob-verify-worker
```

## The game's side (#734)

`crates/ob-game/src/trials/`: `config.rs` (the launcher's `OVERBRIGHT_ONLINE_VERIFIED` and `OVERBRIGHT_ONLINE_KEYS`; `Game::trials` is
None unless both name a server, and then no menu entry, thread, socket or key file exists), `net.rs` (a thread of its own
that runs one job per connection: list, attempt, submit and wait for the verdict, board, ghost), `start.rs` (`start_trial`:
the verified rules, the run's seed and start-up draws, the stock car, `drive_to_grid`, `new_race` and the world build with no
rivals, scene or traffic; `start_trial_recording`: drive, hash and input channels and the header words `build= rules=1
inputs=1 attempt=`, `Header::tail`), `flow.rs` (the strips, dialogs, upload, verdict, ghost) and the menu kinds
`Trials`, `TrialActions`, `TrialCars`, `TrialBoard`.

The player's career save is let go for the load and handed back, because the barriers, the car's parts and tuning come
from it. The trial forces the options a run is verified under (Stability Control off, the original's own default, automatic gearbox,
difficulty Medium); Keyboard Steering's ramp and the hydraulics are not in `settings=`, so a trial refuses to start with
either on.

Tests (need `NFSU2_ROOT`): `tests/trial_parity.rs` records a trial in the window game at 30, 60, 120 and 200 fps (a career
save loaded in one) and every run verifies `Identical` on `ob_operator::OperatorSource`, finished, ending `END finish`;
`tests/trials_e2e.rs` drives the menus against a real `VerifiedServer` on loopback (verifier in process) at 30 and 200
fps: list, empty board, attempt, finish, verdict text, board, ghost download, ghost race ending on its recorded tick,
leaving the trial; and with verified play off: the strip is the original's seven, no `network_attempts`, no
`key_store_uses`. Screens: shots `trial_list`, `trial_board`, `trial_verdict` (in `resolutions.py`'s screens).
