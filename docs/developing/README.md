# Building and testing

Pages for developers. Start with [BUILDING.md](../../BUILDING.md), [ARCHITECTURE.md](../../ARCHITECTURE.md)
and the [developer guide](developer-guide.md).

## Tests and checks

| Page | What it covers |
|---|---|
| [Testing](testing.md) | The three kinds of tests, test data from your own game files, private test data. |
| [Check harness](checks.md) | The checks every merge runs: build, tests, shots, flows, the rate check across frame rates. |
| [Determinism of the simulation](determinism.md) | Environment checks and order audits; the snapshot, cross-build and public gates are in the checks page ("The determinism gates"). |
| [Test determinism](test-determinism.md) | Keeping tests independent of order, threads and timing. |
| [Fuzzing the file readers](fuzzing.md) | Fuzz targets for every parser that reads player-controlled bytes. |
| [Software-GPU check](software-gpu.md) | The startup check on Mesa's lavapipe driver. |
| [Build times](build-times.md) | How long a build takes and what the development profile saves. |

## Proving behaviour against the original

| Page | What it covers |
|---|---|
| [Parity workflow](parity-workflow.md) | Step by step: proving a simulation change against the original under Wine. |
| [Differential parity harness](parity-harness.md) | The harness that runs Overbright and the original from one start and compares them. |
| [Traffic parity harness](../traffic-harness.md) | Seeded headless traffic sessions compared with the original's statistics. |
| [Performance harness and gates](perf-gates.md) | The gates a performance change runs before and after. |
| [Evidence register and test rules](evidence.md) | The tags for claims about the original (observed, traced, inferred, choice, open), the check that enforces them, and two rules for test code and visual changes. |
| [Provenance tags](provenance.md) | How docs mark values as verified, observed, inferred or open. |

## How the program is built

| Page | What it covers |
|---|---|
| [Developer guide](developer-guide.md) | Tools, diagnostic switches, the early graphics rows, performance notes. |
| [The simulation's boundary](sim-session.md) | One world update is one call to `sim::Session::step`. |
| [Re-simulating a run](verify.md) | `ob-verify`: a run file checked from its recorded inputs on the world crate, its verdicts and limits. |
| [The room protocol](room-protocol.md) | The wire protocol of a game's rooms and the lobby (version 4): every message with its bytes and size, the version and feature-bit rules, the remote-text rule, limits, the lobby's rules; golden vectors, a second encoder, a schema check and a check that fails when a message changes without a version bump. |
| [The verified-play protocol](verified-protocol.md) | The wire protocol of `ob-server --verified`: every message with its fields, sizes and limits, version rules, what a server must refuse, the worker's pipes; golden vectors and a check that fails when a message changes without a version bump. |
| [The admin protocol](admin-protocol.md) | The wire protocol between an operator's tools (Studio Live, `ob-server admin`) and a running `ob-server`: the local socket, the SSH tunnel and operator keys, roles, every message with its fields and limits, reasons and the undo window, version rules; golden vectors and a check that fails when a message changes without a version bump. |
| [The verify worker](verify-worker.md) | `ob-verify-worker`: each run checked in a locked-down process (limits, Landlock, seccomp) fed by a bounded queue; threat model and operator options. |
| [The world state file](state-file.md) | `ob.state`: what a world snapshot holds, the file's layout and versions, the dump. |
| [Settings per frame and per tick](frame-settings.md) | Which settings are read once per frame or per world update. |
| [Settings model](settings-model.md) | Every setting's group, kind and rules; the conflict and redundancy audit. |
| [The settings page](settings-page.md) | The Enhancements page, its group pages and how they are tested. |
| [The asset cache](asset-cache.md) | Cache file names, versions, writes and temporary files. |
| [First use](first-use-builds.md) | Shader programs made before the frame that needs them. |
| [Mesa meta guard](mesa-meta-guard.md) | The lock around a Mesa Vulkan driver's internal-work commands (a driver race). |
| [Prepare](prepare.md) | `game --prepare`: the first drive's work done ahead. |
| [Running ob-server](ob-server.md) | The online server as a program: options, ports, the join code, its tests. |
| [Online race from the front end](online-front-end-race.md) | Whether the room's race can be loaded from the lobby screens: the code path, what is missing. |
| [One online session](online-session.md) | The launcher's Play and the game's LAN tab start a session through one function and one session file: variables, claim, adopt, heartbeat, tests. |
| [Time trials and the daily run](trials.md) | A verified-play server's trials: attempts, the daily run's choice, verification through the worker, boards, ghosts; operator options, protocol and threat model. |
| [The server's game data](operator-data.md) | `ob-server prepare --game-dir`: the operator's own copy of the game, checked and read for the track checks and the verifier's world source. |
| [Read-ahead](read-ahead.md) | Reading the next minutes' files ahead of time. |
| [Waits and frame times in the log](waits-log.md) | What the game's log records about waits and slow frames. |
| [Runtime I/O robustness](io-robustness.md) | How file and device errors are handled without a panic. |
| [Game-version fingerprint](game-fingerprint.md) | Recognising which edition and version of the game is installed. |

## Releases

| Page | What it covers |
|---|---|
| [How releases are built](building-releases.md) | `scripts/release/package.sh`: the player archives and their checks. |
