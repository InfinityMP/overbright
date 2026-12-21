# Splitting the game program into crates

The game program (`src/bin/game.rs` and `src/bin/game/`, about 130,000 lines in one binary crate) is split into
crates one step at a time, each step merged on its own with no change in behaviour (issue #1078). This page is the
map of the program, the cut lines, the order of the steps and the build times before and after each step. It
follows the earlier splits of the library (ARCHITECTURE.md "Layers", `scripts/checks/crate-layers.txt`,
[build-times.md](build-times.md)).

## The program today

Sizes (lines, before step 1). `impl Game` counts the files that add methods to `struct Game` (`state.rs`); `glob`
counts the files that start with `use crate::*`.

| part | lines | files | `impl Game` | glob | what it is |
|---|---:|---:|---:|---:|---|
| `tests/` | 36,612 | 122 | 0 | 63 | the program's unit tests (`cfg(all(test, feature = "dev-harness"))`) |
| `dev/` | 30,373 | 76 | 6 | 60 | the developer harness: shots, parity, selftest, bench, playthrough (`dev-harness` only) |
| `menus/` | 10,649 | 46 | 42 | 45 | the front end's glue: screens' actions, LAN / online / server lobbies, save flow, dialogs |
| `render/` | 8,301 | 32 | 10 | 29 | the frame: native and enhanced passes' glue, the drive view, snapshots |
| `shell/` | 4,746 | 18 | 6 | 12 | start-up, command line, window, frame loop, cadence, first run |
| `input/` | 4,462 | 21 | 19 | 8 | keys, mouse, pads, the input queue |
| `flow/` | 4,287 | 11 | 10 | 10 | race set-up and end, scenes, movies, explore, live settings |
| `enh/` | 3,784 | 14 | 11 | 11 | opt-in extras: run files (`sim_stream`), replay, ghost, photo mode, free camera |
| `shops/` | 3,017 | 11 | 8 | 9 | the shops' sessions |
| `audio/` | 2,812 | 7 | 6 | 7 | the game's audio glue (front end, world, mix) |
| `garage/` | 2,754 | 7 | 3 | 7 | the front end's garage scene |
| online client (`online_net`, `online_internet`, `online_look`) | 2,789 | 3 | 0 | 0 | the transport adapter, the server's games, a car's look on the wire |
| online play (the other `online_*.rs`) | 3,867 | 10 | 10 | 10 | the online flows on `Game`: race, lobby, session, world, challenges, traffic, chat |
| `loads/` | 2,242 | 9 | 5 | 9 | loading screens, preload, drive-in, cache |
| `career_glue/` | 1,610 | 12 | 9 | 10 | the career's free roam |
| `sim/` | 1,388 | 8 | 1 | 6 | the simulation session's glue, effects |
| `trials/` | 1,371 | 6 | 3 | 3 | verified time trials |
| `hud/` | 1,134 | 4 | 2 | 4 | the HUD's state |
| `update/` | 912 | 5 | 5 | 5 | the frame's update phases |
| `dyno/` | 822 | 5 | 3 | 5 | the dyno and tuning |
| `ui/` | 697 | 3 | 2 | 2 | UI composition, the help bar |
| `state.rs`, `car_build.rs`, `effects_glue.rs`, `dev_hooks.rs` | 737 | 4 | 3 | 3 | `struct Game`, the car build, the effects' glue, the harness's facade |

## The dependency graph

Two facts shape every cut:

- **`Game` is the hub.** `struct Game` (`state.rs`) holds every part's state as a field, and 178 `impl Game` blocks
  in 160 files add its behaviour. An inherent `impl` must live in the crate that defines the type, so a module with
  `impl Game` can only leave the program together with `Game` itself. Only about 7,300 lines outside `dev/` and
  `tests/` (and the online client) never name `Game`.
- **The root is one namespace.** `src/bin/game.rs` re-exports about 70 module globs at the crate root
  (`pub(crate) use render::native::fog::*;` …) and 318 files read them with `use crate::*`, so most references
  between parts are bare names, not paths.

The graph between the parts (references by name or by `crate::` path, from a scan of the sources:
`crate::<part>` paths plus names defined in exactly one part; approximate, it counts a method name that also exists
on a library type). Only the parts named by others are listed; `dev/` and `tests/` name every part and are named by
none of the shipped code except through `dev_hooks` and `cfg` blocks:

| part | names (outgoing, the largest) | named by (shipped code) |
|---|---|---|
| `menus/` | `shops`, online client, `flow`, `state`, `update`, `dyno`, `trials`, online play | nearly every part (input 561, shops 333, flow 189, ui 181, render 166, garage 166) |
| `render/` | `menus`, `update`, `online_presence`, `enh`, online client | `garage`, `loads`, `sim`, `menus`, `flow` |
| `state.rs` (`Game`) | its owners' types | 29 parts |
| `flow/` | `menus`, `shell`, `state`, `enh`, `loads`, `sim` | 20 parts |
| `enh/` | online client, `shell`, `state`, `menus` | 18 parts |
| online play | the online client, `menus`, `trials`, `flow`, `state` | `menus`, `flow`, `render`, `sim`, `update` |
| online client | `trials` (names only), `menus::lan_lobby::discovery_port`, `tests::{patient_cfg, just_stalled, stall_credit}` | online play, `menus`, `enh`, `shell`, `render`, `loads`, `garage`, `flow`, `trials` |
| `trials/` | `menus`, `loads`, online client, `enh` | online play, `menus`, `audio`, `loads`, `update` |

The binary-only parts are `src/bin/game.rs` (the root, `main`), `shell/startup.rs`, `shell/cli.rs` and
`shell/window.rs` (winit's event loop); `dev/` and `tests/` exist only with `dev-harness`.

The online client is the only sizeable part with no `impl Game`, no `use crate::*` and only three back-references
(the tests' patient waits, the LAN discovery port), all test or harness hooks. It goes first.

## Cut lines and order

Each step compiles on its own, keeps every path explicit (no re-export at an old path:
`scripts/checks/reexports.sh`) and is proven by the gate (parity: Original byte-identical at 30/60/120/200 fps,
shots, saves).

1. **`ob-online`: the online client** (`online_net.rs`, `online_internet.rs`, `online_look.rs` → `crates/ob-online`
   `net`, `internet`, `look`). Done; see "Step 1" below.
2. **`ob-game`: the program as a library.** Everything but `main` moves from the binary crate into
   `crates/ob-game` (`src/bin/game.rs`'s root becomes `lib.rs`; the `#[path]` modules keep their `crate::` paths,
   so the move is mechanical); `src/bin/game.rs` keeps `main`, the Windows subsystem attribute and nothing else.
   The game's own tests and the harness stay in `ob-game` (behind the same `cfg`s). This alone does not make an edit
   faster, but it is the base for step 3 and lets Studio and other tools link the game's parts. Done; see "Step 2" below.
3. **The harness and the tests over `ob-game`.** `dev/` (30k lines) and `tests/` (37k) move to a crate over
   `ob-game` (`ob-game-dev`, `dev-harness` only; the tests as its test target). Today a test build compiles the
   whole program twice (the binary and its `cfg(test)` copy, 130k + 167k lines); after this step `ob-game` (about
   60k lines) is compiled once and shared by the binary, the harness and the tests, which is the gate's largest
   saving. It needs the items the harness and the tests use to be `pub` (mechanical, by the compiler's list, as
   in step 1) and the harness's hooks in shipped code (`dev_hooks.rs`) to stay a facade with stubs. The count after step 2: 7 `impl Game`
   blocks in 6 harness files (they become functions or an extension trait in the new crate), 92 lines in 33 shipped
   files that name `dev::` behind `cfg(feature = "dev-harness")` (they call the harness directly; with the harness
   above `ob-game` they must go through hooks the program installs at start, so `dev_hooks.rs` turns from a
   compile-time facade into a table of function pointers the `game` program fills when it is built with the
   harness), the tests' reach into private fields and `pub(crate)` items (3,121 `pub(crate)` lines outside `dev/`
   and `tests/`; the compiler's list decides which become `pub`), and the inline test modules of 67 shipped files,
   which stay `ob-game`'s own unit tests (a second compile of `ob-game` with `cfg(test)`; step 4 moves them). Each of these is its own
   sub-step: (a) the hook table, gated on its own; (b) `dev/` out; (c) `tests/` out. Done ((b) and (c) as one step);
   see "Step 3a" and "Step 3b and 3c" below.
4. **`ob-game`'s own unit tests out, then game-free leaves.** (a) The inline test modules of the shipped files move to
   `ob-game-dev` and `ob-game` has no test build, so a test build compiles it once. Done; see "Step 4" below.
   (b) Game-free leaves, each a small step that can go any time: `trials/net.rs` and `trials/config.rs` (the
   verified-play client's thread and its settings, with `ob-online`), `input/pairs.rs`, `shell/probe.rs`,
   `shell/oom.rs`, `career_glue/uniques.rs`, `sim/effects/` (the parts that do not name `Game`). Not done yet (#1078):
   they are about 1,500 lines together, so they save no build time; see "Step 4" for when they are worth a crate.
5. **`Game` by its owners.** `state.rs` already groups `Game`'s state into owner structs with their own behaviour
   (`sim::SimSession`, `render::state::RenderState`, `shell::cadence::Pacing`, `loads::Loads`, `hud_glue::HudState`,
   `flow::RaceFlow`, `menus::FeState`, `shops::ShopState`, `garage::GarageFe` …). Each owner, with the methods that
   take only it, can move to a crate below `ob-game`; the `impl Game` glue that ties several owners together
   stays. This is the step that makes edits in the menus, render and flow glue cheap, and it is not mechanical:
   each owner needs its own small design (which `impl Game` methods become methods of the owner) and its own
   review. Order by the graph: render glue first (named by few parts, names `menus` and `update` mostly
   through data), then the menus glue last (named by every part).

## Build times

Measured the way [build-times.md](build-times.md) does it: the gate profile, `--features dev-harness`, no compile
cache (`RUSTC_WRAPPER` empty), `CARGO_BUILD_JOBS=8`, `nice -n 10`, wall time of the whole `cargo` command, median of
3 runs. Incremental: one file changed (an exported `#[unsafe(no_mangle)]` function whose value changes each run
appended), then:

- **loop:** `cargo build --profile gate --features dev-harness --bin game`;
- **test:** `cargo test --profile gate --features dev-harness --no-run -p nfsu2 --bin game`;
- **check:** `cargo check --profile gate --features dev-harness --bin game`.

Cold: a new, empty target folder, `loop` with `--timings` (dependencies included).

The machine: 16 cores, 61 GB RAM, NVMe; other agents' work was running (1-minute load 3–8 during the runs).

### Before step 1 (master e9a3711a5)

| file changed | loop | test | check |
|---|---:|---:|---:|
| `src/bin/game/online_net.rs` (online client) | 11.7 | 16.9 | 2.3 |
| `src/bin/game/state.rs` (`Game`) | 12.7 | 15.0 | 2.3 |
| `src/bin/game/menus/save_flow.rs` (menus glue) | 12.4 | 15.7 | 2.1 |
| `src/bin/game/dev/headless.rs` (harness) | 12.6 | 16.4 | 2.2 |

Cold `loop`: 113.6 s in all; the `game` binary itself 19.7 s (it starts at 94.0 s, after `ob-server`).

The gate's test step (`scripts/checks/gate.sh`, "tests: … rc=0 N s", the last 102 gates with a test step in
`lead/gates/*.log`): median 1,466 s, first quartile 826 s, shortest 155 s. It depends more on the machine's load
than on the code; a test build of the program is about 16 s of it after a one-file change.

### After step 1

Same commands and file edits, on the branch of step 1 (the online client's file is now
`crates/ob-online/src/net.rs`):

| file changed | loop | test | check |
|---|---:|---:|---:|
| `crates/ob-online/src/net.rs` (online client) | **4.9** (was 11.7) | **6.3** (was 16.9) | 2.3 (was 2.3) |
| `src/bin/game/state.rs` (`Game`) | 12.9 | 14.5 | 2.7 |
| `src/bin/game/menus/save_flow.rs` (menus glue) | 12.5 | 14.5 | 2.1 |
| `src/bin/game/dev/headless.rs` (harness) | 12.1 | 13.4 | 2.2 |

Cold `loop`: 113.8 s in all (was 113.6); `ob-online` 1.4 s, in parallel with the end of `ob-server`; the `game`
binary 19.3 s (was 19.7), starting at 94.4 s (was 94.0). The cold build is unchanged.

- An edit in the moved part now costs about 5 s instead of 12 (loop) and 6 s instead of 17 (test build): `ob-online`
  is rebuilt, and the `game` binary is rebuilt too, but its incremental cache is reused almost whole because the
  items it uses from `ob-online` did not change. A change to an item the game uses (a signature, a public type)
  costs more; an edit inside a function body is what the measurement shows.
- Edits elsewhere in the program are unchanged (within the noise of a busy machine): the binary is still about
  127,000 lines.
- `cargo check` is about 2 s either way.

This is the pattern each later step follows: a part that leaves the program makes its own edits cheap, so the
order favours the parts edited most once the mechanical steps (2 and 3) are done.

## Step 1: `ob-online`

What moved, unchanged apart from paths and visibility:

- `src/bin/game/online_net.rs` → `crates/ob-online/src/net.rs`, `online_internet.rs` → `internet.rs`,
  `online_look.rs` → `look.rs`.
- `discovery_port` and the tests' `TEST_DISCOVERY` (from `src/bin/game/menus/lan_lobby.rs`) →
  `crates/ob-online/src/lan.rs`: the client's host and join name the port, and so does the LAN lobby.
- The online tests' patient waits (`PATIENCE`, `calm_net`, `patient_cfg`, `real_timing`, `note_step`,
  `stall_credit`, `just_stalled`, from `src/bin/game/tests/mod.rs`) → `crates/ob-online/src/test_net.rs`: the
  client's host and fail-over call them in a test build.
- Every caller names the new path (`ob_online::net::Net`, `ob_online::lan::discovery_port` …); no re-export at the
  old paths.
- Visibility: `pub(crate)` became `pub` only on the items, fields and methods the game names (found by the
  compiler: every privacy error fixed, nothing else).
- The test-only code: what was `cfg(test)` or `cfg(all(test, feature = "dev-harness"))` in the program is
  `cfg(any(test, feature = "test-hooks"))` in the crate, and only the game's dev-dependency turns `test-hooks` on, so
  the shipped and harness builds have none of it (as before). The crate's own unit tests (moved with their files)
  run in `cargo test -p ob-online`.
- `ob-online` depends on `ob-menus` for one module (`frontend::online_text`, the online words); moving that table
  down would take `ob-menus` (and with it wgpu) out of the client's tree, a later step.

## Step 2: `ob-game`

What moved, unchanged apart from paths:

- `src/bin/game.rs`'s root → `crates/ob-game/src/lib.rs`; every file under `src/bin/game/` → the same relative path
  under `crates/ob-game/src/` (the `#[path]` attributes lost their `game/` prefix, so every `crate::` path is the
  same). `src/bin/game.rs` is the doc comment, the Windows subsystem attribute and
  `fn main() { ob_game::shell::startup::main() }`; `shell` and `shell::startup` are `pub` for it, and `main` there.
- The game's allocator (`src/allocator.rs`, `nfsu2::allocator`) → `crates/ob-game/src/allocator.rs`
  (`crate::allocator`): `ob-game` cannot depend on the package whose program depends on it. `--verify-cache` looks the caches up
  under `ob_assets::BUILD_ID`, the id they are written with (not the game's own id, which covers more sources).
- Features: the game package's `mimalloc` (default), `vr` and `dev-harness` turn on ob-game's; `ob-game` has
  `mimalloc` on by default too, so `cargo test -p ob-game` runs with the game's allocator as the game's test
  binary did. The tests' dev-dependencies (the test kit, `ob-server` with `store`, `ob-online`'s `test-hooks`)
  moved to `ob-game`.
- The game's tests are `cargo test -p ob-game --features dev-harness` (the test binary is `deps/ob_game-*`;
  the traffic harness looks for it); the build commands (`--bin game`) are unchanged.
- The checks: `crate-layers.txt` (package order, no egui), `original-readers.txt`, `test_cache.py` (exempt like the
  game package), the root's imports on `reexports-allow.txt` (a program root was never read by that check), the
  scoped test run's `ob-game/dev-harness`, the determinism clippy's package list, the paths in the scripts and
  allow lists.

Build times, same commands and edits as above (test: `cargo test --profile gate --features dev-harness --no-run
-p ob-game --lib`), before on master b27fad1bb and after on the branch, median of 3 in seconds. The machine was
busier than for step 1 (1-minute load 7-17, other gates running), so single runs spread widely:

| file changed | loop before | loop after | test before | test after | check before | check after |
|---|---:|---:|---:|---:|---:|---:|
| `state.rs` (`Game`) | 17.2 | 14.4 | 16.7 | 15.0 | 2.9 | 4.7 |
| `menus/save_flow.rs` (menus glue) | 13.5 | 18.2 | 26.8 | 24.4 | 11.2 | 3.5 |
| `dev/headless.rs` (harness) | 16.6 | 17.0 | 16.3 | 21.5 | 6.4 | 5.5 |
| `tests/traffic.rs` (tests) | 10.8 | 11.8 | 23.3 | 17.6 | 2.9 | 3.9 |

Cold `loop`: 112.8 s before, 120.5 s after (load 9 and 9-16 at the start). The gate's test step: 759 s on this step's
gate against 758 s on step 1's (the same machine and scope: all).

As planned, the step changes no edit cost: the same 127,000 lines are compiled once for the program and once more
for the tests; the differences in the table are the machine's load. Its value is the base for step 3, where the
gate's saving lands (#1078): the test step's build of the game (the second, `cfg(test)` copy of all 127,000 lines) shrinks
to the harness and the tests over a shared `ob-game`.

## Step 3a: the hook table

The harness's hooks in the game's paths (`crates/ob-game/src/dev_hooks.rs`) are a table of function pointers,
`DevHooks`, that the `game` program installs at its start when it is built with `dev-harness`
(`src/bin/game.rs`: `dev_hooks::install(dev::hooks::table())`). Without the feature nothing changed: the hooks are
the same stubs, compiled in, and no harness code is in the build. With it each hook reads the table (a `OnceLock`)
and calls through it; an empty table (a program that installed none) answers as the stubs do. The unit tests,
still inside `ob-game` until 3c, fill the table on first use.

What the game's own code names of the harness was found by the compiler (a `dev-harness` build with `dev/`
taken out): besides the 15 hooks of the facade only the harness commands' dispatch (`shell/cli.rs`, the
self-tests, flows, playthrough, photo check, bench and shot after the game is made), `--shot-list`,
`--playthrough-all`, the photo check's re-export and one debug line (`audio_state`). The other lines that name
`dev-harness` in shipped files are harness-only items the harness uses (the other direction, which stays). So
the table has three more entries: `run_command` (the dispatch, moved unchanged to `dev/commands.rs`),
`print_shot_list` and `playthrough_all`; `audio_state` moved to `dev/audio_capture.rs` and the photo check is
named at its own path. After this no shipped file names `crate::dev`, which is what 3b needs.

The hooks on the per-frame path (`record_state`, `check_tick_dt`, `frame_trace`, `audio_capture_frame`,
`instant_forward`) cost an atomic load and an indirect call in a harness build; the shipped build calls the
stubs as before.


Measured on the branch against master 985a4c8ee (both `--release --features dev-harness`), `--bench explore 600`,
interleaved, median of 3 (the machine at 1-minute load 32-36, the second PC running this step's gate): update
0.22 ms/frame before, 0.21 after; the whole frame 1.48 before, 1.40 after; the difference is in the noise. Build
times (same commands as above, median of 3, load 5-13 with single runs spread from 15 to 160 s):

| file changed | loop before | loop after | check before | check after |
|---|---:|---:|---:|---:|
| `state.rs` (`Game`) | 38.0 | 21.2 | 18.9 | 10.9 |
| `dev/headless.rs` (harness) | 27.3 | 17.9 | 6.7 | 7.3 |

As expected the step changes no edit cost (the same lines in the same crate); the differences are the machine's
load and disk. Its value is that the harness can leave `ob-game` (3b).

Next, 3b and 3c together: with `dev/` taken out of a `dev-harness` test build the compiler names 351 places in 70
of the files under `tests/` and in two shipped files' inline tests (`hud/tests.rs`, `flow/live_apply.rs`) that use
the harness (`state_hash`, `ticks`, the flows' drivers, the crate root's `dev::…::*` imports). The tests are
`ob-game`'s own test target, which cannot reach a crate above `ob-game`, so `dev/` cannot leave before the tests that
use it: the harness and those tests move in one step (the two inline test modules move into the tests).

## Step 3b and 3c: the harness and the tests out

What moved, unchanged apart from paths and visibility:

- `crates/ob-game/src/dev/` → `crates/ob-game-dev/src/dev/` (30,600 lines) and `crates/ob-game/src/tests/` →
  `crates/ob-game-dev/src/tests/` (37,000 lines), with the inline tests of `hud/tests.rs` (now `tests/hud_tick.rs`)
  and `flow/live_apply.rs` (now `tests/live_apply.rs`). `ob-game` is 59,900 lines.
- The crate root (`crates/ob-game-dev/src/lib.rs`) reads the game as the moved files did inside it:
  `pub(crate) use ob_game::*` and the game's root modules by name (so a `crate::menus::…` path is the game's
  `menus`, and a module of the harness with the same name brought by a glob does not shadow it), the game root's
  own imports the files read through `use crate::*` (only those they use; each on `reexports-allow.txt`), and the
  harness's globs that were at the game's root (`dev::selftest::*`, `dev::flow::*` …).
- The 7 `impl Game` blocks of the harness (`dev/hooks.rs`, `misc.rs`, `mouse_shots.rs`, `selftest/session.rs`,
  `teleport.rs`, `ticks.rs` (two)) are extension traits (`GameAudioCaptureExt`, `GameMiscExt`, `GameMouseExt`,
  `GameSessionExt`, `GameTeleportExt`, `GameTicksExt`) implemented for `Game`, in scope through the crate root, so
  every call `game.advance_for(…)` reads as before.
- Visibility: about 1,400 items, fields, methods and modules of `ob-game` went from `pub(crate)` (or private) to
  `pub`, each one an error of the compiler's in a build of the harness and the tests (privacy, an inaccessible
  name, a glob that exported nothing); the root's module declarations and its globs are `pub`. A glob whose items
  the harness does not name stays `pub(crate)` (the compiler warns on a `pub` glob that exports nothing).
- The unit tests' isolation (`tests/test_isolation.rs`) stays in the game, as `crates/ob-game/src/test_isolation.rs`
  (`Game::new` enters it and `ob-game`'s own inline tests use it); its own tests, which read the game's test files,
  moved to `crates/ob-game-dev/src/tests/test_isolation.rs`. The shot rain clock (`SHOT_RAIN_CLOCK`, put back by
  the isolation) moved from `dev/hooks.rs` to `dev_hooks.rs`; the online tests' slot count (`ONLINE_SLOTS_HERE`)
  from `tests/online_e2e.rs` to `test_isolation.rs`.
- The test paths in the game's code (the tests' clipboard, ports, room events, the waits' capture, the FE sounds'
  record, `Game::new`'s sandbox and patient waits, the tests' helpers `map_test_tests`, `EffectsOrder::BEFORE_FIXES`,
  `TEST_BUILD_DELAY_MS`) were `cfg(test)` and are `cfg(any(test, feature = "test-hooks"))`: `ob-game-dev`'s
  dev-dependency turns ob-game's new `test-hooks` feature on (with `ob-online`'s), as step 1 did for the online
  client. Since one `cargo test` turns a dev-dependency's feature on for every crate it builds, also for a `game`
  program built beside the tests, the paths that would change what such a program does (the sandbox and patience in
  `Game::new`, the clipboard, the FE sounds' record) run only when `dev_hooks::unit_tests()` is true: in
  `ob-game`'s own test build, and in a test binary that says so at its start (`ob-game-dev`'s tests, from the ELF's
  init array, with `RADV_DEBUG=nodcc` and the hook table: `test_isolation::unit_tests_start`).
- `ob-game-dev` is a default member of the workspace and is empty without its `dev-harness` feature
  (`#![cfg(feature = "dev-harness")]`), so a plain build turns nothing on in `ob-game` and the shipped game has none
  of it; the game package's `dev-harness` turns it on (`dep:ob-game-dev`, `ob-game-dev/dev-harness`) and
  `src/bin/game.rs` installs `ob_game_dev::dev::hooks::table()`. Its `mimalloc` feature follows the game's (the bench
  and the soak report the allocator's statistics).
- The checks: `crate-layers.txt` (package order, no egui), `original-readers.txt`, `test_cache.py` (exempt like the
  game), the scoped test run's `ob-game-dev/dev-harness`, `crate_tests.sh`, the determinism lint's roots and
  packages, the traffic harness's test binary (`deps/ob_game_dev-*`), the shot list's fallback parse, layering rule 3
  (also `ob_game_dev` outside the feature), the paths in the scripts, docs and allow lists.

The game's tests are `cargo test -p ob-game-dev --features dev-harness`; the shipped files' own inline tests (65
files) stayed `cargo test -p ob-game --features dev-harness` until step 4.
`ob-game`'s own test build installs no hook table: the one hook its tests drive through, `replay_controls` (the
recorded runs of `enh/sim_stream.rs`), reads `DevState::replay_controls` itself there, as the harness's hook does;
the command line's harness flags are parsed in `ob-game-dev`'s `tests::command`.

Build times (same commands as above: `loop` the `game` binary; `test` the test build of every game test, before
`cargo test --profile gate --features dev-harness --no-run -p ob-game --lib`, after `-p ob-game -p ob-game-dev --lib`
with both crates' `dev-harness`), seconds, median of 3, on master 7588cb340 (before) and the branch (after). The
machine was busy with other units' builds (1-minute load 12-30 before, with one run at 213, and 20-41 after), so single
runs spread widely:

| file changed | loop before | loop after | test before | test after |
|---|---:|---:|---:|---:|
| `state.rs` (`Game`, ob-game) | 19.3 | 23.9 | 18.9 | 32.9 |
| `dev/headless.rs` (harness) | 23.7 | 25.4 | 50.5 | 28.6 |
| `tests/traffic.rs` (tests) | 19.3 | 0.3 | 38.0 | 11.4 |

- An edit in a test no longer rebuilds the game: the `game` binary is not rebuilt at all (0.3 s), and the test build
  compiles only `ob-game-dev`'s tests (11 s instead of 38).
- An edit in the harness rebuilds `ob-game-dev` (twice: the library for the `game` binary and its test build) and
  not the game.
- An edit in `ob-game` costs more in the test build than before: `ob-game` is built once as a library, then its own
  inline tests (`cfg(test)`, the whole crate again) and `ob-game-dev` (library and tests) on top. The inline tests of
  the shipped files are the remaining second compile of the game; moving them to `ob-game-dev` too (step 4 below)
  makes `ob-game` a single compile.

The gate's test step (`scripts/checks/gate.sh`, scope all, local slot): 719 s for 5,560 tests in 197 binaries, against
681 s (5,559 tests, 195 binaries) and 831 s for the last two gates on master's base before it; the step mostly waits on
running the tests, not on building them, so the split does not show in it yet. One test more: `tests::command`
(the harness flags' half of `shell::command`'s parse test); two binaries more: `ob-game-dev`'s library tests and its
doc tests.

## Step 4: `ob-game`'s own unit tests out

What moved, unchanged apart from paths and visibility:

- The inline `#[cfg(test)]` modules of 34 shipped files, `shell/clock_tests.rs` and `flow/race_setup.rs`'s map
  tests with their helpers (`sprint_mod`, used by `tests/live_apply.rs` and `tests/saved_races.rs`; it was
  `cfg(any(test, feature = "test-hooks"))`) → `crates/ob-game-dev/src/tests/unit/`, one module per file of `ob-game`
  at the same path (`ob_game::enh::sim_stream`'s tests are `tests::unit::enh::sim_stream`), 4,300 lines in 37 files.
  A test's name loses its old module name: `enh::sim_stream::tests::x` is `tests::unit::enh::sim_stream::x`,
  `render::native::cover::cover_texel_tests::x` is `tests::unit::render::native::cover::x`. The same 711 tests run
  before and after (`ob-game` 136 + `ob-game-dev` 575 before; `ob-game-dev` 711 after, names mapped one to one).
- `use super::*` reads the tested module's items (`use ob_game::<path>::*`) and the crate root's (`use crate::*`); a
  name the old parent imported privately is imported by the test file the same way; a name both globs bring is
  imported by name. About 180 items, fields and modules of `ob-game` went from `pub(crate)` (or private) to `pub`,
  each one a privacy error of the compiler's.
- `ob-game` is `[lib] test = false` with no dev-dependencies: a test build compiles it once, as the library the
  `game` program, the harness and the tests share. Its `cfg(test)` arms are gone: what was `cfg(any(test, feature =
  "test-hooks"))` is `cfg(feature = "test-hooks")`, `dev_hooks::unit_tests` reads only the flag the tests' start sets,
  the test binary's own `RADV_DEBUG=nodcc` constructor and the `replay_controls` fallback for its table-less test build
  are gone (the moved tests run with the harness's table, as the other game tests do).
- One assertion changed with its process: `shell::command`'s parse test asserted that `--shot` is unknown without the
  harness's table; the test binary now has the table, so that case reads the game's own stub
  (`dev_hooks::stubs::unknown_flag`) and `tests::command` parses the harness's flags as before.
- The checks: nothing new to register (no new crate). `cargo test -p ob-game` runs no unit tests (only doc tests);
  the scoped test run still names `ob-game` and, through its dependents, `ob-game-dev`.

Build times, same commands as in "Step 3b and 3c" (`test` before: `-p ob-game -p ob-game-dev --lib`, after:
`-p ob-game-dev --lib`), before on master 4cfe6bd34 and after on the branch, interleaved (master, branch, three rounds,
each state built once untimed first and the file edited once untimed), median of 3; wall seconds, and in brackets the
CPU seconds (user + system of cargo and the compilers). 1-minute load 5-8 (the first round 8-28):

| file changed | loop before | loop after | test before | test after |
|---|---:|---:|---:|---:|
| `state.rs` (`Game`, ob-game) | 11.4 (27.8) | 11.3 (27.7) | 14.6 (51.4) | 14.6 (27.8) |
| `dev/headless.rs` (harness) | 5.3 (23.8) | 4.8 (20.6) | 11.6 (62.5) | 11.0 (56.8) |
| `tests/traffic.rs` (tests) | 0.2 | 0.2 | 8.6 (38.3) | 10.8 (56.8) |

- An edit in `ob-game` costs half the CPU in the test build: `ob-game` is compiled once, not a second time with its
  inline tests. On a machine with free cores the second compile ran beside the first, so the wall time hardly moves
  (14.6 s either way); on a busy machine it is the difference step 3b and 3c measured (18.9 s before, 32.9 s after at
  1-minute load 20-41).
- An edit in a test costs about 2 s (18 CPU s) more: `ob-game-dev`'s test build holds the 4,300 lines that moved in.
- The `game` binary (`loop`) is unchanged: the moved code was never in it.

### When the leaves are worth a crate

The game-free leaves of item 4 (b) are about 1,500 lines (`trials/net.rs` 261, `trials/config.rs` 93,
`input/pairs.rs` 128, `shell/probe.rs` 118, `shell/oom.rs` 56, `career_glue/uniques.rs` 104, `sim/effects/` 748).
Each new crate costs its registration in eight check lists and the docs, and saves nothing measurable: an edit in one
of them rebuilds `ob-game` just as much as today (`ob-game` depends on them). They become worth it when a second user
appears (Studio linking the verified-play client, `trials/`, without the game; the effects' table for a tool), or as
part of step 5's owner crates (`sim/effects/` with `sim::SimSession`).

## Step 5 design

Design only (0.16); the build is 0.17 (#1078). Numbers from master 89b404fc3; the scans and timing scripts are not
part of the repository.

### The measured problem

**Where the edits land.** The three weeks before the design (2026-11-30 to 2026-12-21): 241 commits changed
`ob-game`'s shipped code (and 267 the harness or the tests, which step 3 already took out). Each edited line of each
commit is placed by the file it lands in at that commit: inside an `impl Game` block (the glue), in a file that never
names `Game`, or elsewhere (types and free functions in a file that also has glue). The online client's files
(`ob-online` since step 1) are left out.

| part | commits | edited lines | in `impl Game` | in `Game`-free files | other |
|---|---:|---:|---:|---:|---:|
| `menus/` | 74 | 15,840 | 79% | 5% | 16% |
| online play (`online_*.rs`) | 72 | 8,611 | 56% | 0% | 43% |
| `flow/` | 53 | 5,342 | 55% | 1% | 44% |
| `enh/` | 38 | 5,460 | 30% | 0% | 69% |
| `shell/` | 37 | 5,111 | 23% | 20% | 55% |
| `input/` | 34 | 5,657 | 62% | 19% | 19% |
| `render/` | 30 | 9,249 | 15% | 45% | 40% |
| `sim/` | 25 | 1,975 | 12% | 72% | 2% |
| `audio/` | 25 | 3,015 | 84% | 2% | 13% |
| `garage/` | 18 | 2,919 | 37% | 54% | 9% |
| `loads/` | 16 | 2,391 | 59% | 30% | 12% |
| `trials/` | 16 | 2,945 | 52% | 40% | 8% |
| `shops/`, `career_glue/`, `update/`, `hud/`, `ui/`, `dyno/` | 8–22 each | 8,821 | 89% | 7% | 4% |
| all shipped `ob-game` | 241 | 79,920 | **54%** | 17% | 28% |

**What an edit costs today.** One file changed (an exported `#[unsafe(no_mangle)]` function appended, as in "Build
times"), then `cargo build --profile gate --features dev-harness --bin game`; wall and CPU seconds (user + system of
cargo and its compilers), median of 3 after one untimed run, and the `--timings` unit times of `ob-game`, `ob-game-dev`
and the `game` program's link. The machine was very busy (1-minute load 45–90, other units' builds and gates), so the
wall times are high and spread; the CPU seconds are the steadier measure.

| file changed | wall | CPU | `ob-game` | `ob-game-dev` | link | load |
|---|---:|---:|---:|---:|---:|---|
| `render/frame/mod.rs` (render glue) | 23.3 | 40.3 | 21.4 | 5.8 | 1.7 | 50–62 |
| `sim/effects/mod.rs` (sim) | 28.4 | 42.0 | 23.4 | 7.6 | 2.0 | 49–59 |
| `flow/race_setup.rs` (flow) | 26.9 | 41.2 | 24.2 | 4.3 | 1.8 | 50–60 |
| `menus/model.rs` (menus) | 23.4 | 41.8 | 21.8 | 6.7 | 1.1 | 46–59 |
| `state.rs` (`Game`) | 34.2 | 38.6 | 32.3 | 4.9 | 1.5 | 45–63 |
| `crates/ob-online/src/net.rs` (a crate below `ob-game`) | 12.8 | **6.4** | 6.5 | 5.4 | 1.3 | 47–78 |
| *with `codegen-units = 256` for `ob-game` and `ob-game-dev`:* | | | | | | |
| `flow/race_setup.rs` | 25.5 | **13.2** | 22.3 | 5.0 | 2.6 | 60–90 |
| `render/frame/mod.rs` | 30.5 | **13.5** | 27.1 | 8.7 | 1.9 | 62–90 |
| `state.rs` | 37.6 | 28.5 | 34.3 | 7.7 | 2.1 | 67–79 |

Three facts follow:

- **The crate is the unit, not the area.** Every body edit in `ob-game` costs about 41 CPU s, whatever part it is in:
  the likely reason (inferred from the next row and the codegen-units row, not profiled) is that rustc re-optimizes the
  whole codegen unit that holds the change, and with the gate profile's 16 units that is a sixteenth of 55,000 lines.
- **A crate below `ob-game` is cheap.** A body edit in `ob-online` (2,800 lines) costs 6.4 CPU s: `ob-online` itself,
  then `ob-game` and `ob-game-dev` reuse their incremental caches almost whole (the items they use did not change).
  This corrects "When the leaves are worth a crate" above: a dependency's body edit does not rebuild `ob-game` "just as
  much". A changed signature or public type costs more.
- **Smaller codegen units do most of it for every edit.** `codegen-units = 256` on the two game crates alone cuts a
  glue edit from about 41 to 13 CPU s, with no code moved (an edit in `state.rs` gains less, 39 → 29, as more of the
  crate depends on `Game`). It changes only how the gate and agents' builds are cut into units, not the shipped build
  (`profile.release`: thin LTO, one unit). The wall times at this load do not show it; the quiet-machine wall time is
  the first thing sub-step 5.0 measures (result below, "Sub-step 5.0 measured").

### Sub-step 5.0 measured

What changed: `Cargo.toml` gets `[profile.gate.package.ob-game]` and `[profile.gate.package.ob-game-dev]` with
`codegen-units = 256`. The profiles that exist and what became of each:

| profile | used by | codegen units for the two game crates |
|---|---|---|
| `release` (ship) | shipped binaries, perf numbers, PGO, `release_check.sh`, the gate's parity builds | 1, thin LTO: **unchanged** |
| `gate` | the gate's build and test steps, developers' loops | 16 → **256** |
| `dev` | `cargo build` / `cargo check` | already 256 (cargo's default for it): no change needed |
| `test` | `cargo test` without `--profile` | inherits `dev`: no change needed |
| `bench` | unused | inherits `release`: untouched |

The agents' `--release` builds (`fastbuild.env` sets `CARGO_PROFILE_RELEASE_CODEGEN_UNITS=16`) are not changed here:
cargo reads no per-package value from an environment variable (tried: `CARGO_PROFILE_RELEASE_PACKAGE_dep-x_CODEGEN_UNITS`
had no effect), only `--config 'profile.release.package.ob-game.codegen-units=256'` or a cargo config file does, and a
config file in `$CARGO_HOME` would also reach `perf.sh build`'s shipped-profile builds. Agents' loops should use
`--profile gate`.

Edit loop, second PC (12 threads, `CARGO_BUILD_JOBS=8`, `nice -n 10`; the same probe-function edit as above, median of 3
after a warm-up build; CPU = user + system seconds; each run started once the 1-minute load was under 6, and it was
1.5–4.8 at the start of every run below, never above 4 at the end: only the run's own build). An earlier pass
taken at load 13–44 (other units building there) gave the same picture with spread of ±15% and was thrown away.
`cargo build --profile gate --features dev-harness --bin game`:

| file changed | CPU before | CPU after | wall before | wall after |
|---|---:|---:|---:|---:|
| `render/frame/mod.rs` (render glue) | 45.6 | **14.0** | 12.5 | 10.6 |
| `flow/race_setup.rs` (flow) | 47.3 | **14.1** | 12.1 | 10.4 |
| `state.rs` (`Game`) | 44.0 | **29.4** | 16.6 | 16.6 |
| `ob-game-dev/src/dev/commands.rs` (harness) | 28.8 | **3.6** | 6.6 | 2.6 |

`cargo test --no-run -p ob-game-dev` (the test build), same method (load at the start 3.3–5.9):

| file changed | CPU before | CPU after | wall before | wall after |
|---|---:|---:|---:|---:|
| `ob-game-dev/src/tests/career_playtest.rs` (a test file) | 70.9 | **10.7** | 15.3 | 8.2 |
| `render/frame/mod.rs` | 47.9 | **15.7** | 15.3 | 14.2 |

The before figures are higher than the 41 s of the design measurement (another machine, another load; not
investigated further); the ratio is what carries over: about 3x for glue, 1.5x for `state.rs`, 8x for a harness or
test file.

Runtime cost: the gate-profile `game`, built before and after, ran interleaved on this machine
(`perf.sh bench`, 600 frames, explore/racing/race at Original 1080p and explore Extreme 1080p, 5 and 12 repetitions; this machine's 1-minute load 4.0–6.4 during the runs):
every CPU and GPU frame-time median is within the runs' own noise (process CPU per frame -1.3% to +2.6%, frame p50 -7.7%
to +4.1% at 7–12% noise, GPU median unchanged to 0.4%); no direction, so no cost is measurable.
Test step: the game crates' tests (`cargo test --profile gate --features dev-harness -p ob-game -p ob-game-dev`, run
through the gate's `test_par.py`, 4 binaries or shards at a time, 6 test threads each, second PC), one run each, before
948 s wall (load 4.4 at the start, 3.2 at the end) and after 819 s (3.2, 0.7): not slower, and both runs give 679
passed, 1 failed, 31 ignored with the same failing test (`first_use::the_ray_traced_rows_are_ready_before_their_first_frame`,
which fails on the second PC with or without the change). One pair only, so read it as "no slowdown", not as a 14% gain.

### What can move

`ob-game` has 939 methods in `impl Game` blocks (157 files). By the fields of `Game` each one reads (`self.<field>`)
and the `Game` methods it calls:

| owner (fields) | only it | it + read-only context¹ | crosses owners | its module's code outside `impl Game` |
|---|---:|---:|---:|---|
| `SimSession` (`sim`) | 7 | 19 | 143 | `sim/` 1,191 of 1,388 lines |
| `RenderState`, `Visuals` (`render`, `visuals`) | 2 | 0 | 37 | `render/` 6,297 of 7,602 |
| `Pacing`, `Interp` (`pacing`, `interp`) | 4 | 0 | 56 | `shell/` 2,967 of 4,092 |
| `Loads` (`loads`) | 3 | 2 | 29 | `loads/` 891 of 2,242 |
| `GarageFe` (`garage_fe`) | 0 | 1 | 16 | `garage/` 1,679 of 2,710 |
| `HudState` (`hud_state`) | 0 | 0 | 12 | `hud/` 40 of 552 |
| `RaceFlow`, `Scenes` (`race_flow`, `scenes`) | 3 | 5 | 51 | `flow/` 793 of 3,309 |
| `FeState`, `QuickRaceState` (`fe`, `quick`) | 4 | 1 | 64 | `menus/` 1,869 of 10,530 |
| `SaveFlow` (`save_flow`) | 2 | 2 | 24 | (in `menus/`) |
| `ShopState` (`shop`) | 2 | 4 | 46 | `shops/` 137 of 3,017 |
| `DynoTuning` (`dyno`) | 0 | 2 | 37 | `dyno/` 80 of 537 |
| `CareerWorld`, `Showcase` (`career_world`, `showcase`) | 0 | 6 | 44 | `career_glue/` 155 of 1,152 |
| none of these (`platform`, `audio`, `online_play` … or only other methods) | | | 549 | |

¹ `game_data`, `settings`, `mode`, `profile`, `rng`. A method counts once per owner it touches.

- **The glue cannot move.** Only 27 methods take a single owner, 42 more with read-only context; the other 870 cross
  owners or call other `Game` methods. Those calls make one cycle: 18 of the 21 parts call each other's `Game`
  methods (`menus` → `shops` 77 calls, → `flow` 36, → `dyno` 34; `flow` → `menus` 24, → `sim` 18 …), so the glue
  can neither go below `Game` nor be layered above it as extension traits. It stays in `ob-game`.
- **What moves is the code beside the glue.** The owners' fields are almost all library types (`ob_sim`, `ob_world`,
  `ob_assets`, `ob_render`, `ob_menus`) plus a few of the game's own (`DriveView`, `KeptExtras`, `WarmedFor`,
  `GarageScene`, `GarageAhead`, `Waits`, `TickSettings`, `Mode`, `Menu`). Most files that define them have exactly one
  `impl Game` block: the file splits, its types, inherent impls and free functions move, its `impl Game` block stays
  in `ob-game` at the same module path.
- **Where that pays:** `render/`, `sim/`, `garage/`, `shell/`, `loads/`, `trials/` (their edits are 15–59% glue).
  `menus/`, `shops/`, `audio/`, `career_glue/`, `update/`, `hud/`, `ui/`, `dyno/` are 79–95% glue: a crate for their
  owner structs would carry almost none of their edits.

### Crates: one per cycle, not one per owner

The owners that pay name each other (`RenderState` holds `loads::kept::KeptExtras`, `loads::warm::WarmedFor` and
`garage::GarageScene`; `Loads` holds `garage::ahead::GarageAhead` and `shell::waits::Waits`; `Pacing` holds
`sim::TickSettings`; the render glue names `Mode` and `Menu` 100 times). A crate per owner would cut every one of
those edges by hand; three crates, each one cluster, cut only the edges to the glue. In `crate-layers.txt`, between
`ob-online` and `ob-game`, bottom to top:

1. **`ob-game-model`: the game's shared state types.** `menus/model.rs` (`Mode`, `Menu`, `MenuKind`, `AfterSave`,
   `McAct`, `StatusMenu`, `LotDeal`), the state types `Menu` holds (`LanOnline`, `OnlineServer`, `MovieScreen`,
   `PerfPending`, `Reward`, `Trials` with `trials/net.rs` and `trials/config.rs`, `Showcase` with `CoverShot`) and what
   their fields need, found by the compiler; `HudState`; the `Game`-free half of `dev_hooks.rs` (the rain clock
   override, `unit_tests`, `SHOT_RAIN_CLOCK`). About 2,000–3,000 lines. Its own payoff is small (the trials client's
   edits); it is the floor the other two need.
2. **`ob-game-sim`: the simulation's session.** `SimSession` and `sim/` (`effects/`, `drive/`, `event_camera.rs`,
   `tick_settings.rs`, `rng.rs`'s non-glue part), `DriveView` (`render/drive_view.rs`: the drive's view state, which
   `SimSession` holds). About 1,300 lines. Edges out: `dev_hooks::rain_clock_override` (in `ob-game-model`),
   `Mode`/`Menu` in `event_camera.rs` (in `ob-game-model`), `enh::photo_open` and `flow::difficulty` (if they name
   no `Game` they move here; if they do, the caller gets the value passed in). Layering rule 4 and the determinism
   scope (`sim`) then hold for a whole crate.
3. **`ob-game-frame`: the frame's state and the code that draws it.** `RenderState`, `Keyed`, `Visuals` and the
   rest of `render/` outside `impl Game` (`native/`, `enh/`, `frame/`, `cars_ahead.rs`, `streak.rs`, `clocks.rs`,
   `snapshot.rs`); `GarageFe` and `garage/` (`scene.rs`, `draw.rs`, `rig.rs`, `ahead.rs`, `request.rs`); `Loads` and
   `loads/` (`kept.rs`, `warm.rs`, `preload.rs`, `loading_screen.rs`, `cache.rs`); `Pacing`, `Interp` and the
   `Game`-free `shell/` (`cadence.rs`, `waits.rs`, `probe.rs`, `oom.rs`, the window's surface helpers). About
   11,000–12,000 lines. Edges out, by the scan of the non-glue code: `enh` (`GhostCar`, `Photo`, `photo_open`),
   `online_presence` (`RemoteCars`, `online_on`), `flow` (`MOVIE_TEXTURE`, `Reward`), `input` (`FORCE_FEEDBACK`),
   `shell::window` (`WindowState`, `configure_surface`, `hdr_frame`, `ACQUIRE_STALL_S`), `hud` (`hud_textures`). Each
   defining file has one `impl Game` block: the type, constant or `Game`-free function moves down with the cluster
   (or into `ob-game-model` when the glue's types need it too); a function that takes `Game` stays, and the moved
   caller gets its result passed in.

How a cycle is broken, in this order of preference: (1) the type or constant moves down (data has no behaviour to
untangle); (2) the value is passed in, computed by the caller at the same point it was computed before; (3) a trait in
the lower crate that `Game` implements, only where a moved function must call back into the glue in the middle of its
work (none found yet). No events or queues: they would change the order things happen in.

`ob-game` keeps `Game`, `Game::new`, every `impl Game` block, `menus/`, `flow/`, `shops/`, `career_glue/`, `dyno/`,
`update/`, `ui/`, `audio/`, `input/`, `enh/` (glue), online play, `car_build.rs`, `effects_glue.rs`, the hook table and
`startup`/`cli`/`window`'s event loop: about 40,000 of its 55,600 lines.

### Order and sizes

Each sub-step is one branch and one unit, merged after its own gate, with the tree green in between. Sizes at the
project's pace (5–10 agent hours a unit):

| sub-step | what | size | why here |
|---|---|---:|---|
| 5.0 | `[profile.gate.package.ob-game]` and `ob-game-dev`: `codegen-units = 256`; the same for the agents' `--release` builds through their own build settings (`fastbuild.env`; the shipped `profile.release` stays); measure the edit loop on a quiet machine and the gate's test step against master | 2 h | every edit 41 → 13 CPU s, no code moved; the base the other gains are measured against |
| 5a | `ob-game-model` | 7–9 h | the floor for 5b and 5c; the type cycles found and cut once |
| 5b | `ob-game-sim` | 5–6 h | the smallest real move: proves the file split, the glob cleanup, the tests' paths and the check lists on 1,300 lines |
| 5c | `ob-game-frame` part 1: `render/` (`native/`, `enh/`, `state.rs`, `visuals.rs`, `cars_ahead.rs`, `streak.rs`, `clocks.rs`) with `loads/kept.rs`, `loads/warm.rs`, `garage/scene.rs` (what `RenderState` holds) | 8–10 h | the most edited non-glue code (render: 7,900 edited lines in three weeks) |
| 5d | `ob-game-frame` part 2: `render/frame/`, `render/snapshot.rs`, the rest of `garage/` and `loads/`, `Pacing`/`Interp` and `shell/`'s non-glue files | 8–10 h | the rest of the cluster; after it the frame's code is one crate |

About 30–37 agent hours in all, four units after 5.0. 5a, 5b and 5c each depend on the one before; 5d on 5c. 5.0 is
independent and goes first, so every later before/after is measured with it in place.

### Expected gain and where it stops

| | an edit in moved code | an edit in the glue | share of edited lines that gets cheaper |
|---|---:|---:|---:|
| today | 41 CPU s | 41 CPU s | — |
| after 5.0 | 13 | 13 | 100% (3×) |
| after 5a | about 6–7 (`ob-online`'s 6.4 as the model) | about 13 | about 2% (trials' client, the model types) |
| after 5b | about 6 | about 13 | about 4% |
| after 5c | about 7–8 (a larger crate of its own) | about 12 | about 14% |
| after 5d | about 7–8 | about 12 | about 20% |

The moved code's cost is `ob-online`'s measured 6.4 CPU s (its own compile, `ob-game` and `ob-game-dev` reusing
their caches, the link) plus its own compile's growth with size; the glue's gets slightly cheaper as `ob-game` loses
a quarter of its lines. Each sub-step measures both with this page's commands and adds its row.

**Where it stops paying:** after 5d. About 80% of the edited lines are in the glue or in parts that are 80–95% glue;
another crate would carry only their few types. Making the glue cheaper again needs a different shape of code (the
glue's methods turned into functions over the owners they use, which is a rewrite of the cycle), not a split; with
5.0 in place a glue edit is about 13 CPU s, and the next lever for it, if one is wanted, is the rest of the loop
(`ob-game-dev`'s 5 s rebuild on every `ob-game` change in a `dev-harness` build; a plain `--bin game` build skips it).

### Rules for every sub-step

- **No logic edits.** Allowed: moving items between files and crates; splitting a file into its moved part and its
  `impl Game` glue (the glue keeps the old module path in `ob-game`); paths (`crate::x` → `ob_game_frame::x`);
  visibility (`pub(crate)` → `pub`, only on the compiler's list); explicit imports instead of globs; a value passed in
  that the moved code read through `Game` before, computed at the same point. Not allowed: changing a body beyond
  paths, turning `impl Game` methods into owner methods, reordering, events or queues.
- **Original byte-identical at 30/60/120/200 fps.** The gate (extreme: parity, shots, saves, the rate tests) proves it
  for each sub-step; perfgate's numbers must stay within noise (moved small functions lose cross-crate inlining in the
  gate profile, which has no LTO; the shipped build has thin LTO; if perfgate flags one, `#[inline]` on it).
- **The glob cleanup.** `ob-game`'s root has 39 imports of its own modules (most of them globs) and 193 of its
  files read the root with `use crate::*`. A
  root glob of a moved module is removed (re-exporting it from the new crate would be a shim, `reexports.sh` rule 1);
  the `ob-game` files that used its names import them by path (`use ob_game_frame::render::native::fog::FogPass;`).
  The new crates have no `use crate::*` and no root globs: each moved file imports what it names. The import lists come
  from the compiler (remove the glob, build, apply rustc's "consider importing" suggestions with a script; the
  ambiguous ones by hand). `ob-game`'s own globs of modules that stay are left as they are.
- **The tests.** The owner crates have no test build (`[lib] test = false`, as `ob-game`): their files' unit tests
  stay in `ob-game-dev`'s `src/tests/unit/` at the same paths and read `ob_game_frame::…::*` instead of
  `ob_game::…::*`. `ob-game-dev` depends on the new crates; its root imports their modules by name where a moved
  module's name would otherwise resolve to `ob-game`'s glue module of the same name. Paths in the tests change by the
  compiler's list; no test's body changes. The same tests run before and after (names mapped one to one, as in step 4).
- **The `dev-harness` and `test-hooks` features** of the new crates mirror `ob-game`'s (the game package's features
  turn them on); `cfg(feature = "test-hooks")` arms move with their files.
- **The check lists, in the sub-step's first commit** (so a missing entry fails loudly): `crate-layers.txt` (`package`
  line in order below `ob-game`, `forbid <crate> egui`); `original-readers.txt` (`depends <crate>`); `test_cache.py`
  (exempt like `ob-game`); `reexports-allow.txt` (the root imports that go are taken off; nothing added);
  `stray-opens.txt` (paths of moved files that open files); `layering.sh` (rule 3 reads the new crates' sources too;
  rule 4's `sim/session` path); `checks.sh`'s scoped test features and `scope-parts.txt`; `determinism-scope.txt`
  and `determinism.sh`'s `MAPS_ROOTS` and `MAPS_PACKAGES` (the `sim` scope moves to `ob-game-sim`);
  `crate_tests.sh` (the new crates, `--features dev-harness`); `docs/refactor/move-map.tsv` (old file → new file);
  ARCHITECTURE.md ("Layers", "The game") and this page.
- **Build ids.** The new crates get none: nothing reads `ob_game::BUILD_ID` (the caches use `ob_assets::BUILD_ID`).
  If something comes to read it, the crates below it need a `build.rs` with `links` so their sources count.
- **Conflicts.** The moved folders are among the most edited (`render/frame/mod.rs`: 21 commits in three weeks): the
  unit rebases on master just before its gate, and open branches that touch moved files get the move map's rows.

### Risks

- The compiler's inventory for `ob-game-model` may pull more than the listed types (a state type's field naming glue
  types): if a type needs code that names `Game`, it stays and the dependent type stays with it; 5a's first hour is
  that inventory, and the estimate is redone from it.
- Cross-crate inlining in the gate profile (above): a measurable frame-time change blocks the merge until it is
  explained.
- 5.0 makes the gate's and agents' builds use more, smaller units: a cold build of the two crates may take longer and
  the test step's run time may move; both are measured before it merges, and 5.0 is reverted alone if the gate's test
  step gets slower overall.
- Merge conflicts with parallel work, above.

### Not done

- The glue: no `impl Game` method leaves `ob-game`; none becomes an owner method; no extension traits above `Game`.
- No crate for `menus/`, `shops/`, `flow/`, `career_glue/`, `dyno/`, `update/`, `ui/`, `audio/`, `input/` or online
  play: their edits are mostly glue.
- No crate per owner struct: the clusters above instead.
- No change to the shipped build's profile.
