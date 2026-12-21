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
