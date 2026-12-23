# Test determinism (2026-11-04)

Test infrastructure only: no game behaviour changes (the library hooks below
are inert unless a test enters them).

## The flakes and their cause

Seen 2026-11-04 in loaded full `cargo test --release` runs, passing alone:
`tests::wrong_way_street_x` and `tests::rivals_keep_the_race_route`
("Darren 0.27 laps back"); the drag/drift/outrun parity saw a parallel test reset a global
Enhancements flag.

libtest runs every test of a binary on its own thread, side by side, in one
process. State that lives process-wide is therefore shared by whatever
tests run at the time:

| state | where | who wrote it | who read it |
|---|---|---|---|
| current profile `profiles::CURRENT` | crates/ob-menus/src/frontend/profiles/ | every test whose game commits or saves a career (`Profile::commit/save` → `set_current`): the shop tests' a community save, `FIRST`, `DriftOrderTest`, `SHOP_EXIT_AUDIO_TEST`, … | `Game::new` (`Profile::load`, `Settings::load` → the profile's options), the menus |
| data folder `XDG_DATA_HOME` (profiles on disk, options.txt) | `profiles::data_home`, `Settings::path` | `Game::new` set it once per process; `rivals_hold_the_line_and_launch_at_full_throttle` re-pointed it mid-run for the whole process; profile/option saves | `Game::new` (`profiles::boot` loads a lone profile on disk; `Settings::load_text`) |
| the settings store (`qol::InForce`: the values in force and the device facts), `display` atomics, output size, photo mode, `UNLOCK_ALL` | crates/ob-settings/src/qol/, crates/ob-render/src/render/display.rs, crates/ob-render/src/render/enh/post/blur_dof.rs, crates/ob-menus/src/frontend/career/ | `Settings::apply_enhancements` — run by **every** `Game::new` — and tests that put values in force (the ignored nitro-flame GPU tests, the library's reflection / HDR / DOF tests) | rendering, world streaming (`keep_loaded`), model fixes, menus |

So a race test started in whichever profile another test had left current —
its car, stage, parts and options — and so drove a different car against a
different field. **Observed** (`NFSU2_TEST_SHARED_STATE=1`, the old shared
state, 20 runs of the game test binary, machine load 50–230 on 16 threads):
the two race tests started in 13 different profiles (a community save LANCEREVO8
stage 4 with 43–51 parts, a community save RX7 with 58, a community save ESCALADE, `NAME` stage 6,
`DriftOrderTest`, `SHOP_EXIT_AUDIO_TEST`, …; never none) and the four races
of `rivals_keep_the_race_route` ended in 10–11 distinct outcomes out of 20; with the sandbox the same
binary gave **1** outcome in 20 runs and always no profile. The 20 shared
runs did not fail themselves (the margins hold for these profiles; the
probe `race_checks_in_a_foreign_profile_probe` runs the checks in three of
them: all pass), so the exact profile and order behind the two reported
failures is **not reproduced**; what is shown is that their inputs were not
fixed, and now are. The unchanged binary passed 20/20 runs with 16 test
threads and 10/10 with 4 under the same load. Evidence:
`docs/evidence/test-determinism/` (per-run summaries; the outcome lists are internal evidence).

The exhaust pop's flag (the player sound context's +0xF0) was a process-wide atomic until 2026-12: a pop in one
test's game, with sound or without, stayed set until the next game with sound drove in neutral or first and played it,
so `own_engine::an_added_car_drives_with_its_own_engine_and_times` heard its first drive differ from its second. It is
now a field of each game's `PlayerSfx`; regression test `own_engine::a_pop_is_heard_in_its_own_drive_only`.

Other process-wide state checked and left as is (no test reads it in a way
that varies): `career::NativeContext` (set once from the same data), the
asset cache (keyed by build id and source stat/hash, written atomically),
`GARAGE_ASYNC` (shots only), profiling/trace statics, the audio statics
(capture off in tests), `drive::PAIRS_MADE` counters. **Open**: a game test
without `game.clock` runs its menus on the wall clock (`Game::now`), so
menu timings under heavy load can differ; no failure seen from it.

Read when a renderer is built, written by frames: g_TextureFiltering
(`display::set_texture_filter`, custom 20) was put in force only by the
window's start and each frame's, so the main menu's garage renderers, built
in the tick before a game's first frame, took the level another game's last
frame left (a game at a lower World Detail draws at level 1). That made
`the_main_menus_scene_made_during_the_title_draws_the_same` fail rarely
(every pixel of the first menu's frames). `Game::new` now puts its own level
in force; regression test
`another_games_texture_filtering_leaves_the_main_menus_picture_alone`.

## The fix

* **Per-test sandbox** (`profiles::sandbox`, library, `#[doc(hidden)]`):
  `sandbox::enter(parent)` gives the calling thread its own empty data
  folder and its own current profile; `data_home()` (and so
  options.txt (`Settings::path`), backups) and `current_name/save,
  set/clear/update_current` use them on that thread only. The folder is
  removed when the thread ends. Never entered by the game: outside a
  sandbox the code paths are the old ones (one thread-local lookup).
* **Game tests** (`crates/ob-game/src/test_isolation.rs`, `cfg(test)`):
  `Game::new` enters the sandbox for its test thread (once) and takes a
  *shared* hold on the process-wide settings (an `RwLock`, held in a
  thread-local until the test's thread ends, also after a panic). A test
  that changes Enhancements, photo mode, output size or other display
  globals calls `test_isolation::exclusive()` first (done in
  `reported_issues::offscreen_window` and the nitro-window test): it waits for
  the running game tests to end, holds new ones off, and the native
  defaults are put back when it ends. A source check
  (`test_isolation::tests::a_test_that_applies_enhancements_takes_the_settings_alone`) fails for a test file that
  applies Enhancements without `exclusive()`; Durable Saves and Save Backups are read per thread
  (`qol::durable_saves`), so a test that sets only those needs none. `rivals_hold_the_line…` no longer
  re-points `XDG_DATA_HOME` for the process.
* **Library tests** (`qol::test_globals()`, `cfg(test)`): a mutex guard for
  the tests that put Enhancements / photo mode in force or assert their
  defaults (qol `hdr_output_values`, `enhancements_round_trip`, the GPU
  reflection tests, `hdr_passes_build_and_run`, the DOF test); defaults
  restored on drop. The GPU ones no longer need to run serially.
* New tests: `game_tests_start_from_their_own_sandbox` (another test's
  thread saves a PEUGOT profile and options; a game built after it has no
  profile, the 240SX and default options; fails without the sandbox),
  `profiles::tests::sandboxes_keep_threads_apart`; the ignored probe
  `race_checks_in_a_foreign_profile_probe`. The two race tests print the
  profile they start in.

## Rules for new tests

* Build games with `Game::new()`; never set `XDG_DATA_HOME` in a unit
  test (`tests/*.rs` integration binaries may: one process per file).
* Before changing a process-wide value (an Enhancements row and
  `apply_enhancements`, `qol::set_*`, `display::set_*`, photo mode,
  `UNLOCK_ALL`, a new global flag such as the drag/drift/outrun parity's Outrun Variety, a test run's mod
  (`mod_packs::set_test_mod`: its record overlays reach every car type read in the process), call
  `test_isolation::exclusive()` (game tests) or hold
  `qol::test_globals()` (library tests). Add a new global's default to
  `test_isolation::reset_globals` / `TestGlobals::drop`.
* A lock of the test's own (a `TURN` mutex) is taken before `exclusive()`, the packs' `mod_packs::test_lock()`
  after it. A game test that mounts packs calls `test_isolation::exclusive_with_packs()`, which takes both in that
  order; a test fails when a game test takes the packs' lock by itself. (Taken the other way round, two tests wait for
  each other and the run never ends.)
* The game tests share one maps folder and its enabled set, and a run file's header holds the hash of the enabled
  mods (`data=`). A test that compares two run files whole pins its own mod's hash first (`sim_mod`, `rec_run_mod` in
  the `sim_stream` tests), or a mod another test enables between the two runs changes the second header:
  `a_simulated_race_streams_every_car_and_repeats_for_its_seed` failed that way in a loaded gate; regression test
  `a_mod_enabled_by_another_test_does_not_change_a_simulated_run`.
* A test that measures the process's memory (`/proc/self/status`, the
  allocation count) runs it in a process of its own: `exclusive()` holds
  off only the other game tests. Tests without a `Game`, threads earlier
  tests left running and the memory the allocator keeps from all of them
  stay in the shared process's numbers. `tests::garage_memory::alone`
  runs the test binary again with only that test and the allocation
  count on.
* `NFSU2_TEST_SHARED_STATE=1` turns the game tests' sandbox off, to
  reproduce the old behaviour.
* The game test binary runs with `RADV_DEBUG=nodcc` (set before `main` by
  `test_isolation::NODCC`, unless `RADV_DEBUG` is already set): RADV's
  delta colour compression on the multisampled scene draws an identical
  frame differently about once in a thousand draws (two pixels of a palm's
  alpha-tested edge in `tests::streak_ticks`, which the light trails then
  carried into later frames, so the rates' comparison failed about once in
  130 runs). Redrawing that frame 30 000 times gave the second image 20–40
  times with DCC on and never with it off, with or without the staging belt,
  inline render jobs or the preloads. `tests::streak_ticks::a_redrawn_frame_is_the_same_image`
  draws it 2000 more times (a few seconds); the checks and parity gates already ran with DCC
  off (docs/developing/perf-gates.md, "Determinism notes").
* Online tests (a game and its server, or two games, in one process): a connection's waits are wall clock, and a
  machine that does not run the test process for a few seconds (a loaded gate, a debugger) stops both ends at once, which
  a lost server cannot be told from. Never budget a wait by `Instant::now() + 8 s`: use `tests::Wait` (a budget of work:
  two looks count at most 20 ms apart, so 10 s are at least 500 steps of the game, however slow the machine; a wait for
  something that never comes still ends). Never assert that something took less than some seconds: let the thing it is
  told apart from never happen in the test (`patient_cfg` gives a race minutes for a load, a finish and a comeback,
  and a challenge for its answer), or look at what was said. Where an order matters (a save before the connection ends), the test's ticks make both events
  (`online_career::Way::lose`), not two wall-clock limits. The process's connections get
  `tests::PATIENCE` from `Game::new` (`ob_net::set_test_idle`: QUIC's idle time; `tests::patient_cfg` for a test
  server: its hello and join steps and its wait for a closing connection), and the game's own waits for a server (the
  Server Lobby's entry, the look-up, the world's entry, the host's silence) do not count the time a stall took
  (`tests::note_step`, `stall_credit`, `just_stalled`). A test of the lost or silent peer itself gives
  its own server the product's waits (`test_net::real_timing(&mut server)`: `Server::idle`; QUIC takes the shorter of the
  two ends' idle times). Never switch the process's patience off for it: `SERIAL` lets six online tests run at once, and a
  connection another of them makes meanwhile would get the 6 s too and be lost on a loaded machine. Reproduce with SIGSTOP of the test process (your own PID) for 9 s once its
  first UDP sockets are open. Product timeouts are untouched (`ServerConfig::close_wait_us` defaults to its old 500 ms).
* Read a drawn frame back only after `WindowState::settle`: the frame's
  last command buffers are submitted from a worker (`FrameEnd`), so a
  read-back queued right after `draw` can copy the target before them and
  return the frame before. On a loaded machine this made the pictures of
  `tests::first_use`'s car-change, kept-water and rivals tests differ
  between two identical runs (the previous frame read: the Engage dialog
  in place of the race's first frame); `tests::first_use::picture`.

## Proof (2026-11-05)

* 30 consecutive full `cargo test --release` runs with the fix: **30/30
  exit 0, 0 failed** (45 test binaries, ~881 tests each, 13–21 s per run,
  1-minute load average 19.8–77.7 on 16 hardware threads from the other
  builds and Wine sessions): `full30-summary.txt`. (One run counts
  880 passed: a child process's line interleaved with the lib binary's
  output, not a missing test.)
* The game test binary 20× sandboxed: 20/20 passed, every race of
  `rivals_keep_the_race_route` the same outcome in all 20 (`iso20`), vs
  10–11 outcomes in 20 with the shared state (`shared20`).
* `--test-threads=1` still gives each test its own thread (the sandbox
  holds): 57 passed.
