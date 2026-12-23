# Check harness (2026-11-05)

The checks every merge and every night run. Scripts: `scripts/checks/`
(repo-relative, everything into an output directory, never `/tmp`).
Not native: test tooling only; the game's behaviour is unchanged (the shot
targets below are `--shot` arms, the parity gate passes against the base).

## Commands

```
scripts/checks/checks.sh fast  <outdir>          # merge set   (276 s measured; build up to date)
scripts/checks/checks.sh full  <outdir>          # 274 targets x2 + flows etc. (257-362 s measured)
scripts/checks/checks.sh shots <outdir> T1 T2 …  # just those shot targets (twice, pixdiffed)
CHECKS=full scripts/checks/gate.sh <outdir> <base commit|base dir> [extreme]   # nightly: full + parity (1008 s measured)
scripts/checks/shot_targets.py [repo [game]]     # every --shot target: `game --shot-list` (the shot table, crates/ob-game-dev/src/dev/shot/targets/); trees without it: parsed from fn shot
scripts/checks/halo.sh <outdir> [game]   # the glow shell / blue tint around the car at max in the rain must not return (docs/notes/graphics/wet-road-car.md "The glow shell, the washed road and the distance veil at max settings")
scripts/checks/perfgate.sh run <outdir> <outdir of gate.sh>/b/game   # perf regression gate vs the accepted baseline (docs/notes/performance/budget.md)
scripts/checks/baselines.sh record|check|rebless <outdir> <game> …   # the stored output baselines: frames, sounds, simulation hashes ("Output baselines")
scripts/checks/loadgate.sh run <outdir> base=<game>[@original|@base] new=<game>[@original|@base]   # the load-speed gate: warm, cold, 4 cores ("Load-speed gate")
scripts/checks/selfcheck.sh <outdir>             # the gates' self-test: broken inputs must fail, good ones pass (~20 s)
scripts/checks/release_features.sh              # the release feature sets (vr, dev-harness) still compile: cargo check, in fast and full
scripts/checks/devprobes.sh                      # the developer probes (devprobes/) still compile: cargo check -p devprobes
scripts/checks/crate_layers.sh [repo]            # the crate layers: no new upward reference, package edges only down, no dev-harness in the shipped tree, Studio's crates without the library `nfsu2` (ARCHITECTURE.md "Layers"; in fast and full)
scripts/checks/layering.sh [repo]               # the render layers (core/native: no enhancement layer, QoL read or global state beyond layering-allow.txt; render code: no settings read beyond layering-settings-allow.txt), the game names the harness only behind its feature; in fast and full
scripts/checks/detmath.sh [--selfcheck] [repo]     # the same-everywhere math lint: no standard sin/cos/tan/asin/acos/atan/atan2/hypot/exp/exp2/ln/log2/log10/cbrt/powf/mul_add/hyperbolic call and no `powi` (write the product) in the simulation crates (ob-sim, ob-core, ob-world, ob-net-proto, ob-net, ob-server), the handling code they step (crates/ob-assets/src/handling) and the game's crates/ob-game/src/sim; the workspace's glam must have its `libm` feature; detmath-allow.txt stays empty (an entry fails); `--selfcheck` plants a call, a powi, an allow entry and glam without libm, and each must fail; in fast and full
scripts/checks/detmath_windows.sh [outdir]      # the detmath bit-pattern vectors (crates/ob-core/tests/detmath.rs) built for x86_64-pc-windows-gnu in the release image and run under Wine: the digests must match the Linux ones (needs podman and wine; exit 77 = skipped; not in the gate, run on a change to detmath or `libm`)
scripts/checks/server_image.sh OUTDIR [repo]           # the server's container image (#735): builds deploy/server/Containerfile, checks it (non-root, no game files), starts it rootless with a read-only root, a test client signs in, SIGTERM stops it with exit 0; SKIP (exit 77) without podman, never a pass
scripts/checks/verify_budget.sh [outdir]               # the re-simulation time (#727): a three-minute run verified in a release build, numbers printed, 20 s budget; by hand on a quiet machine
scripts/checks/public_check.sh [--linux-only] [outdir]   # the public determinism check (#705; no game files): the detmath vectors plus a synthetic car on a generated flat world and the generated test city's AI lap (#92), a hash per tick, on Linux with the game and home out of reach and, when podman, wine and the release image are here, the same two tests built for Windows and run under Wine, files compared; the tests run in the gate's test step too
scripts/checks/reexports.sh [repo]                # no re-export at an old path of the crate split: no `use ob_*::…` at a crate root and no `pub use ob_*::…` anywhere (src/, crates/, build_support/) beyond reexports-allow.txt (each with its reason); a fixed one is taken off the list; in fast and full
scripts/checks/snapshot.sh OUTDIR [repo]               # the snapshot gate (#697, state-file.md "The snapshot gate"): every world flow of the rate gate at 30/60/120/200 fps and a jittered schedule, a state file written in one process and restored in a new one runs on bit for bit (every tick's hash, the state at the end); step snapshot in fast (when ob-world is in scope) and full; last line SNAPSHOT: PASS / FAIL
scripts/checks/crossbuild.sh OUTDIR [repo]             # the cross-build determinism gate (#704, "Cross-build determinism gate"): the world crate's runner built against glibc, musl and for Windows (run under Wine; Wine is not Windows), every world flow of the rate gate at every schedule and the recorded runs equal tick for tick in all three; no C library math call in the simulation (symbol check); step crossbuild in fast (scoped: part crossbuild) and full; last line CROSSBUILD: PASS / FAIL / SKIP
scripts/checks/determinism.sh clock|dirs|pin|maps|all [repo]   # the environment checks of the simulation (#702, determinism.md): no wall-clock read in the simulation, no direct directory listing in code that loads data, the release toolchain pinned, no unaudited hash-map iteration (clippy); steps det_clock, det_dirs, det_pin, det_maps in fast and full; checks.sh and gate.sh also set NFSU2_FLOAT_ENV_CHECK=1 so every tick checks the floating-point control state
scripts/checks/original_readers.sh [repo]        # the original-encoding ratchet: no crate off original-readers.txt reads the original's file encodings through ob-formats' parsers, none reads a module it is not listed for, and the list only shrinks as kinds graduate (docs/modding/asset-format/import.md §4.2); in fast and full
scripts/checks/stray_opens.sh [repo]            # the stray-open lint: no direct `std::fs` open of a path in production code beyond the counts of stray-opens.txt (a game file is read through `game_fs`, which the asset layer answers); in fast and full
scripts/checks/docs_later.sh [repo]               # the deferral lint: every "comes later", "not yet", "planned", "(preview)" ... in README.md and the public docs (phrases: docs-later-phrases.txt; lab-record folders: docs-later-skip.txt) names an open issue (`#123` or an issues URL) in its list item, table row or paragraph, or is listed in docs-later-allow.txt (history or a state of the code; one line per wording); in fast and full
scripts/checks/shipped_addresses.sh [repo]         # nothing that ships carries a server address (#783): the public docs, release notes, deploy samples and the client crates' non-test code hold no public IP address, no IPv6 address outside the private and documentation ranges and no `host.name:port`; reviewed exceptions in shipped-addresses-allow.txt; it plants an address in a temporary tree first to show it fails on one; in fast and full
scripts/checks/studio_checks.sh [repo] [part]    # Studio's dependency budget, lint and registry coverage ("Studio checks"; in fast and full)
scripts/checks/wasm32.sh [repo]                  # the packages on crate-layers.txt's `wasm` line build for wasm32 (part of crate_layers.sh; WASM32_REQUIRED=1 fails where the target is missing)
scripts/checks/guard.sh LIMIT CMD...                  # a step's limit: wall seconds, or `cpu:N` (CPU seconds of its tree + a no-progress stall; "Limits that load cannot trip")
scripts/checks/crate_tests.sh [repo]                 # every crate's own unit tests, one crate at a time (`cargo test -p <crate> --lib`; catches tests that only pass with another crate's dev-harness unified in; run by hand and in the nightly set, not in fast)
scripts/checks/soak_images.sh <game> <outdir> [runs]   # the gate's image dumps N times with one binary (run-to-run flakes; "Image soak")
scripts/checks/memsoak.sh <game> <outdir>       # the memory soak: shops, car changes and races cycled, the held and the GPU memory must not grow ("Memory soak"; in full)
scripts/checks/fuzz.sh                           # the fuzz smoke: every parser target on mutated inputs (docs/developing/fuzzing.md; FUZZ_SECS, FUZZ_ITERS, FUZZ_ONLY)
scripts/checks/release_check.sh [outdir]          # the shipping binary (no dev-harness): no harness strings, harness flags give the usage error
scripts/checks/resolutions.sh <outdir> [game]    # the resolution matrix, every size x aspect option x 15 screens (docs/notes/graphics/resolutions.md; RES_SET=family|all, RES_MOUSE=1, RES_REPORT_ONLY=1)
scripts/checks/studio_shots.sh <outdir> [studio]  # Studio's Home, World and Races shot matrix, headless (STUDIO_SET=all|family, STUDIO_SIZES; "Studio shots")
scripts/checks/wine_smoke.sh <outdir> [game]     # the Windows dev-harness game.exe under Wine (report-only in full; "Wine smoke")
scripts/checks/traffic_harness.sh <outdir> [bin]  # the traffic harness, this game only: free roam standing and with the scripted player, statistics (report-only, in no set; docs/traffic-harness.md)
scripts/checks/wine_smoke.sh --selfcheck <outdir> [game]   # every Wine smoke check on a broken input: each must fail
scripts/checks/wine_smoke.sh --env-check <outdir>  # the Wine runs' environment on a stand-in for wine (no Wine needed)
scripts/checks/online_two_hosts.sh <outdir> [case…]  # online play on a test network of rootless-podman containers: the host game and each client behind a cone or symmetric router container, a public segment, a third game, the lapped modes (circuit, URL, Street X: three games each, a different car each, laps, grid slots and the live order checked), the host behind a router with and without a forwarded port (a passing negative check), the Windows client under Wine, and an OS-level socket trace for online off; no skips, a case that cannot run fails (in no set; docs/developing/online-test-network.md)
ASSET_LAYER=1 scripts/checks/gate.sh …           # the parity with the new binary reading through an import of NFSU2_ROOT (docs/modding/asset-format/import.md §13)
CHECKS=full scripts/checks/gate.sh …            # with the rate gate v2 (counted by default: RATE=strict; RATE=0 leaves it out)
scripts/perf/perf.sh rate <outdir> <game>        # the rate gate v2 alone: hash columns, α=0 images, WAVs across 30/60/120/200 Hz + jitter
```

| set | what |
|---|---|
| fast | build (`--features dev-harness`; then `game --dev-harness` must answer `dev-harness: on`, else the set stops: a binary without the harness is never tested), `cargo test --profile gate --no-fail-fast --features dev-harness` (run through `home_mask.sh`: the player's data and cache folders are hidden behind empty ones in a user + mount namespace, and the step fails when the tests wrote anything there, an entry made and removed again included; `home-mask.txt`), `--selftest`, `evidence.sh` (about a second: every claim row of the coverage maps and the deviation table carries an evidence tag; docs/developing/evidence.md), `prepare.sh` (`game --prepare` on empty folders of its own: ends with `ok=1` and its stamp, a second run changes no cache file, a first load after it finds every pipeline in the pipeline cache, a killed run leaves no stamp and the next one passes; docs/developing/prepare.md), the targets of `fast-shots.txt` (31 on 2026-11-11; the count is whatever the file lists, checks.txt prints it), the four flows side by side (`firstrace`, `firstdrag`, `postrace`, `--playthrough`) |
| full | fast + every target of `shot_targets.py` (274), each run twice and pixdiffed (determinism), intro GPS (offline audio), `--flow rain`, `--selftest-showcase`, explore at 1080p, `--bench drive`, the combination matrix (`scripts/checks/matrix.sh`, the settings model: every Graphics tier on Original and on max, every Customize Display value under max, every pair of rows, every settings-model rule, four scenes, live switches; ~70 s; docs/developing/settings-model.md), `memsoak.sh` (the memory soak, "Memory soak" below; `MEMSOAK=0` leaves it out), `devprobes.sh` (the ~160 developer probes in `devprobes/` type-check; a failure fails the set; `DEVPROBES=1` adds it to fast), `fuzz.sh` (the fuzz smoke, docs/developing/fuzzing.md: 38 targets, 2 s each on mutated inputs over seeds from the player's files; a panic, a call over 3 s or an allocation over 256 MiB fails the set; `FUZZ=1` adds it to fast), `release_check.sh` (the shipping build without `dev-harness`, in `$CARGO_TARGET_DIR/ship`: none of the maintainer's save names, harness flags or harness variables in `strings`, the only `NFSU2_SHOT_*` left those of Mark Spot's report and the renderer's enhancement override, `--selftest` and `--dev-harness` exit 2 with the usage error; prints its size; `RELEASE=1` adds it to fast) , `resolutions.sh` (the resolution-matrix work / the resolution fixes, **a failing step**: `RES_SET=family`, one size per aspect family plus the minimum 640×480 and the portrait 1080×1920, 8 sizes; a FAIL cell fails the set (XFAIL = a case listed in `KNOWN`, the option's own rule), and so does its self-test when a check does not fail on deliberately broken input; prints its `RESOLUTIONS:` and `RESOLUTIONS SELFTEST:` lines into checks.txt; `RES_SET=off` leaves it out; docs/notes/graphics/resolutions.md), `wine_smoke.sh` (the platform work, **report-only** except for the build: the Windows build under Wine, its `WINE_SMOKE:` line and seconds in checks.txt / `steps_s`; a Windows game that does not compile, `WINE_SMOKE: FAIL (build)`, fails the set as `wine_build`; `WINE_SMOKE=off` leaves it out, no wine/Xvfb/podman = skipped; "Wine smoke" below) |

Environment: `CARGO_TARGET_DIR` (default `<repo>/target`), `JOBS` (shots
side by side, default 4), `DET` (two runs per shot; fast 0, full 1),
`PREV=<earlier outdir>` (every deterministic shot pixdiffed against that
run: "changed: …"), `SHOT_CLOCK` (default 0, see below; empty = wall clock),
`SKIP_BUILD=1`, `SKIP_TESTS=1`, `HISTORY` (default `<outdir>/../checks-history.jsonl`).
`TMPDIR` is set to `<outdir>/tmp` (the shots' and flows' own data folders)
and removed at the end; `RADV_DEBUG=nodcc` as `perf.sh parity`.
Every process is waited for by PID; nothing is killed by name.

Output: `<outdir>/checks.txt` (one line per step), per-step logs, `shots/`
and `shots2/` (PNG, log, `shots.tsv`: target, run, rc, panic/validation
count, ms). Exit status 0 only when every step passed; last line
`CHECKS: PASS|FAIL (…)`.

## Build profile (`CHECKS_PROFILE`)

The checks build and test with the **gate** profile (`Cargo.toml` `[profile.gate]`: the release settings
without LTO, 16 codegen units, incremental; docs/developing/build-times.md has the measured times). It computes the
same results as the shipped profile (Rust does no fast-math); only build time and binary size differ.

- `CHECKS_PROFILE=gate` (the default) or `CHECKS_PROFILE=release` (the shipped profile, e.g. to compare
  with an older run), from the environment or `scripts/local.env`. `scripts/lib/common.sh` sets `CK_PROFILE`
  and `CK_PDIR` from it.
- Cargo keeps each profile in its own folder under the target dir: the checks' binaries are in
  `target/gate/` (`game`, `examples/pixdiff`, …), the shipped profile's in `target/release/`; gate and
  release artifacts never mix. The scripts that default to a binary (`resolutions.sh`, `lavapipe.sh`,
  `halo.sh`, `wine_smoke.sh`, `texture_mod_shot.sh`, `map_mod_looks_shot.sh`, `selfcheck.sh`'s pixdiff, `shot_targets.py`) read
  it from the profile's folder.
- checks.txt's first line names the profile (`profile gate`). With `PREV=<earlier outdir>` a run built
  with another profile is named (`note: PREV was built with profile …`; runs without the word were
  release builds).
- **Always the shipped profile (`--release`):** `gate.sh`'s parity (base and candidate are both built by
  `perf.sh build`, so the parity compares like with like), `perfgate.sh` and every perf number,
  `release_check.sh`, the fresh-start launcher build, `pgo.sh` and the release container. `gate.sh`
  prints `gate: checks profile gate; parity builds: release (both sides)`.

## Summary line (diffable)

Each run writes `summary.json` (one line) and `summary.md` (one table row)
and appends the JSON to the history file:
`{"set","date","ok","seconds","bin_md5","tests","shots","shots_failed","nondeterministic_new","changed_vs_prev","failed","steps_s"}`.

## Cargo test total

Before, successful `test result` lines were filtered out, so a test binary
that died (signal, abort) printed nothing and looked green. Now: `cargo test
--no-fail-fast` and the line `tests: N passed, M failed, K ignored; B test
binaries, R results`. Each `Running` / `Doc-tests` header must be followed
by its own result (the last `test result` before the next header: some lib
tests run the test binary as a child, whose result lines appear too); the
step fails on rc ≠ 0, any failure, B ≠ R or 0 passed.

Data tests (docs/developing/testing.md) are listed as `ignored, needs NFSU2_ROOT ...`
when the tests were built without the game, `ignored, needs OB_PRIVATE ...`
without the private set, and `needs NFSU2_ROOT ... and OB_PRIVATE ...` for
both. The line `data tests ignored: G need the game files (NFSU2_ROOT), P the
private set (OB_PRIVATE), B both; ...` counts the three reasons apart
(`ck_data_tests` in scripts/lib/common.sh). With NFSU2_ROOT set (always, here)
G must be 0; with the private set here (`ck_private_here`) or
`OB_REQUIRE=private`, P and B must be 0 too, else the step fails. A public
checkout without the set passes with P and B stated.

### Test binaries side by side (`test_par.py`, `TEST_JOBS`)

`cargo test` runs its test binaries one after another; the slowest (the game's own unit tests) then waits for all the
others. checks.sh runs the same `cargo test` command through `scripts/checks/test_par.py`: a cargo runner
(`CARGO_TARGET_<host>_RUNNER`) records each test binary's command line, folder and environment exactly as cargo starts
it and returns at once; the recorded binaries then run `TEST_JOBS` at a time (default 4; the longest first, by the last
run's times in `<target>/.test-par-times.json`, else by file size), each one process with its own libtest harness and
`RUST_TEST_THREADS`, as under cargo. Doc tests run in cargo as before (rustdoc starts a merged doc-test binary through
the runner too; the runner runs it in place with the variable rustdoc sets without a runner). The log is cargo's,
in cargo's order, each binary's whole output after its `Running` line and cargo's `error: test failed` lines after a
failed one, so the accounting above reads it unchanged; its last line `test_par: N binaries, F failed, J at a time;
W s wall, S s of binaries; slowest: ...` names the slowest. Per-binary output: `chk/test-par/out/`. `TEST_JOBS=1`: one
at a time through the runner; `TEST_JOBS=0`: plain `cargo test`.

**Shards of the long binaries (`TEST_SHARDS`).** One binary, the game's own tests (~550, 700-1000 s), is longer than all
the others together, so it sets the step's time. A binary whose last run took more than `TEST_SHARD_MIN` seconds
(default 300; `<target>/.test-par-times.json` holds the seconds of its shards added, so it stays "long"; without
history, a test binary over `TEST_SHARD_SIZE_MB`, default 40) is run as `TEST_SHARDS`-times-2 processes, `TEST_JOBS` at a time
(`TEST_SHARDS` default 3; `1` = off, the binary runs whole as before; more groups than slots, longest first, so a group
weighed wrong does not hold the step back). `test_par.py` lists its tests (`--list`), splits them into groups of about equal time
(per-test seconds of the last run, from `--report-time`, in `<target>/.test-par-test-times.json`, a test's wait for
`exclusive()` included; an unknown test counts as the median; the first run splits by order) and runs each group as its own process with `--exact` names, Process-wide state (settings, packs, `test_isolation::exclusive()`) is now per shard
process; `exclusive()` still excludes only the tests of its own process, which is all it ever did. The shards' outputs are
put together under the one `Running` line: the same `test ... ok` lines, the failure blocks, one summed `test result`
line, so `tests: N passed, M failed, K ignored; B test binaries, R results` and the data-test counts are those of plain
cargo. Every listed test must appear exactly once in the shards' output; a missing or doubled test, or a shard without a
result, fails the binary (`error: test_par: shards of ...`). A binary run with arguments of its own (a filter) is not
split. The last lines of the log name the shards (`test_par: game in 3 shards of N/N/N tests, S/S/S s each`);
per-shard output: `chk/test-par/out/<binary>.shardN.log`. Shards run with `RUSTC_BOOTSTRAP=1` so libtest accepts
`--report-time`; nothing in the game's tests starts cargo or rustc.

**Network tests stay in one process (`TEST_SHARD_TOGETHER`).** The game's isolation (the settings lock, the memory
slots, the lobby tests' `SERIAL` lock) lives inside one process, and LAN discovery is a broadcast that reaches every process of
the run, so tests that host or join rooms must not run in two shards at once. The tests whose names contain one of
`tests::online_ tests::lan_ tests::lobby_results tests::room_chat tests::trials_e2e` (about 95 of the game's 604; the
list is `TEST_SHARD_TOGETHER`, space separated, name pieces) are always one group, which runs as one process (in the
checks, inside the one private network of the run, as before). Only the other tests are spread over the remaining groups.

**Leaving tests out (`TEST_SKIP`).** `TEST_SKIP="path::of::test other::test"` (exact full names, as `--list` prints them)
leaves those tests out of every test binary that has them, sharded or not: they are not run and not counted (libtest
reports them as `filtered out`), and the log says `test_par: skipped by TEST_SKIP: NAME` after that binary's output. A
name no binary has changes nothing. The remote gate (`gate-remote.sh`) sets it for the ray-traced test
(`tests::first_use::the_ray_traced_rows_are_ready_before_their_first_frame`), because the second PC's card has no ray
queries; that test runs in the local gate only. A caller's own `TEST_SKIP` is kept.

### Steps side by side (lanes, `CHECKS_LANES`; parity beside the checks, `GATE_PARALLEL`)

While the test binaries run, the steps that need nothing of theirs run in background lanes, each lane one step after
another: `xb` the cross-build gate (its own build folder), `side` the game's selftest, online-off and prepare runs and
the source lints (provenance, evidence, crate layers, layering, detmath, re-exports, determinism clock/dirs/pin, stray
opens, original readers, test cache, docs later, Studio checks), and `cargo`, once cargo test has left the build folder
(`chk/test-par/cargo-done`), the steps that build in it (test-set generator, snapshot gate with its own home mask,
determinism maps (clippy), release_features). Each step keeps its command, limit and log; its `run` line at its usual
place waits for it, so checks.txt has the same lines in the same order and the steps' seconds are their own. A lane
command that differs from its run line, a lane that died, or a lane step whose place was never reached fails the set.
`CHECKS_LANES=0`: every step at its place, one after another.

The crate-layer check (`crate_layers.sh`) keeps its `cargo tree` outputs per hash of the manifests, the lock file,
cargo's config and the toolchain (`<target folder>/crate-layers-cache`, `CRATE_LAYERS_CACHE=off`: none), and reads the
shipped packages' features from one workspace tree (the per-package inverted trees only when that tree holds a
`dev-harness` feature, to name the package). The web build (`wasm32.sh`) has a build folder of its own
(`<target folder>/wasm32-check`, `WASM32_TARGET_DIR`): in the gate's folder it stood in line for cargo's build lock
behind the test build, which took the whole of its limit at load although its result was fine.

**Limits that load cannot trip.** A step that compiles (`crate_layers`, `release_features`, `det_maps`, clippy) has a limit of CPU seconds
of its process tree (`cpu:N`, `scripts/checks/guard.sh`), not wall seconds: at load 100 a 45 CPU-second compile takes
a quarter of an hour, and failing it for that fails the machine, not the code. A runaway (a build script that never
ends) hits the CPU limit; a hang (no CPU and no output for 15 minutes, `GUARD_STALL`) ends too; a starved but working
tree is neither. The reason is in the step's log ("guard: …"). The cargo steps (build, tests, the generator build, the
cross-build, the snapshot gate, the release, fresh-machine, devprobe and fuzz steps) take `cpu_cap BASE` in `checks.sh`: their
old quiet-machine wall limit times the core count, as CPU seconds. `provenance` (a Python scan, 0.2 CPU s) has
`PROV_LIMIT=cpu:60`: it failed at its 120 s wall limit on a loaded PC, where a scan of that size has no CPU to run in.
`test_set` (the generator plus four short laps of the game, 2.3 CPU s) has `TS_LIMIT=cpu:300` and `selfcheck` (259 cases, 177 CPU s) has
`SC_LIMIT=cpu:1800`: its nested `checks.sh` runs are inside the limit, since `guard.sh` counts the CPU of every descendant of the command,
also those in sessions of their own (a nested `guard.sh`). The nested runs reuse the gate's test-set generator (`CK_GEN`, set by `selfcheck.sh`;
it builds the generator once itself when none is there) instead of each building it again in a folder of its own: that build was 590 s
of wall at load 20-45 (110 CPU s), once per nested `fast` case. `selfcheck.sh` proves the limits: the same cheap nested run on one core shared with
four busy loops trips a 4 s wall limit and passes the CPU limit, and a runaway below a nested `guard.sh` ends the outer guard.
Steps that do little work and run no cargo (the lints under a minute of CPU) keep a plain wall limit; so do the game runs
and the timing runs, whose time is frames and GPU, not CPU (not converted yet).

gate.sh runs the parity part (base and new release builds, the online-off check against the base, perf.sh parity)
beside checks.sh; its lines follow the checks' lines as before (`parity-part.out`), and a parity part that stops early
(a failed build) ends the gate with its status once the checks have finished. `GATE_PARALLEL=0`: the checks first,
then the parity.

## Online off (`online_off.sh`, #746)

```
scripts/checks/online_off.sh OUTDIR GAME [BASE_GAME]   # in fast and full (checks.sh, no base) and in every gate (against master's build)
```

The default must stay exactly the original's, so every online slice runs this. With online play off, the game
runs the shots `explore` (the play), `lan` and `lan_list` (the LAN tab searching and finished) and `online` (the Online
tab) under the socket tracer `socktrace.py`: a seccomp filter hands every `socket` and `socketpair` system call of the
game, its threads and its children to the tracer before it runs (a seccomp user notification; no strace, no ptrace, no
root). It replaced gdb catchpoints, which under load could lose a many-threaded game's exit ("Couldn't get registers:
No such process") and so failed a run that had finished.
The check passes when:

- every traced run reached its end (the tracer's `SOCKTRACE: exited normally`) and made **no socket call**, and the player's folders stayed untouched (home mask);
- the tracer is not blind (three witnesses): a planted socket and a planted socketpair are both seen, and the game
  with online **on** (a host under `--flow online`) shows a network socket;
- with a BASE_GAME (the gate gives it its master build, `a/game`, and its own, `b/game`): the same on the base, and each
  shot's PNG is **byte for byte** the base's (clock pinned at 0, one asset cache per side).

A failing line names its file. The runs' asset caches are removed at the end (`ONLINE_OFF_KEEP_CACHE=1` keeps them). The
gate prints `gate: online_off: PASS|FAIL` and counts it in its verdict; checks.sh prints an `online_off` line. It
took 25 s for four shots on each of two builds plus the witnesses (a quiet machine, the cache cold).
The socket-trace case of `online_two_hosts.sh` uses the same `socktrace.py`.

## A shot never draws a substitute screen

`game --shot <name> <out.png>` draws the screen it names or fails. A name that is not in the shot table (after
the `finished_career_`, `_kit`, `_audio`, `_spin`, `_cust` and `_dday` variants and the `crib_parts` and
`explore_rain` aliases are read) stops before any setup with `no such screen`, a page of a family (`settings_<page>`,
`options_graphics_<page>`) must be one the family lists, and a target that cannot reach its screen (`vinyl_ask` on a
locked vinyl group) fails with the reason instead of drawing another list. The shot table's unit test
(`shot_table_names`) checks that every listed name is accepted and that unknown names and unlisted pages are
refused. A check that needs a different path than the player's says so (docs/developing/evidence.md, test rule 1).

## Coverage of modes, screens and rates (#1084)

| What | Check | Where |
|---|---|---|
| Sprint, drift, Street X, URL, Lap Knockout across 30/60/120/200 fps and a jittered schedule | rate gate flows `racing-sprint`, `racing-drift`, `racing-streetx`, `racing-url`, `racing-lapko` | gate (`perf.sh parity`), full |
| Drag (Quick Race), a second URL and Lap KO track, the career-event sprint (`--bench drive`), rain at two amounts | `racing-drag`, `racing-url2`, `racing-lapko2`, `drive`, `explore-rain`, `explore-drizzle` | full (nightly) |
| Every event kind of the career flow and the World Map jump: one state table at every rate | `sim_career_rates` in `perf.sh`: the four `hash-career-<hz>.tsv` of NEW must be byte-identical (the segment's own base-vs-new compare did not look across rates) | gate |
| Garage and customize pages, car lot, shop entry, SMS, magazines, DVDs, dyno, sponsors, drag and outrun HUDs, replay at every size and aspect | the resolution matrix's screens (`resolutions.py` SCREENS, docs/notes/graphics/resolutions.md) | full (nightly), family set |
| Night | shot `explore_night` | gate (fast shot set) and full |

Audio against the original (the parity harness, docs/developing/parity-harness.md "Audio") is a developer tool, not a
gate step: it needs the original under Wine, a private prefix copy and the maintainer's saves, and `audiomix.py`
prints windows to read, not a verdict. Scenarios: `audio_freeroam*`, `audio_race`, and since #1084 `audio_drag`
(STAGE_1_DRAG_1 from the countdown, fixed up-shifts) and `audio_drift` (STAGE_1_DRIFT_1, handbrake slides), written
from the verified `drag_s1` / `drift_s1` start and input lists but **not yet run against the original**. Cost per
mode: one `parity.py run` is 1-3 minutes (boot to the main menu, load, the run's seconds, the WAV). To do, in this
order: run both and read `audiomix.py` for the engine, tyre and music windows (as `audio_race` was); then sprint,
Street X, URL and outrun (one scenario file each from `sprint_s1`, `streetx_s4`, `url_qr`, `outrun_*`); then the menus,
pause and post-race (no scenario start kind exists for them: a `[start] kind = "menu"` would be the harness work). Career
races started from the World Map have no scenario for the same reason (`[start] kind = "world_map"`: the original is
driven to the map by keys, as the Quick Race start is); the clone's side of that path is the career flow's World Map jump,
run at every rate by `sim_career`.

## Studio checks

`studio_checks.sh` (fast and full; settings in `scripts/checks/studio-checks.txt`) checks three things about the
Studio crates, and `selfcheck.sh` plants a failure for each:

- **budget**: a Studio package's dependency tree stays within the crate count of its `budget` line (a new
  dependency is a decision; a line more than 25 % above the real count is lowered).
- **lint**: production code has no `dbg!`, `todo!` or `unimplemented!`, and prints (`println!`) only in the files a
  `print-ok` line names, with its reason.
- **registry**: every command of the Studio registry is documented in `docs/modding/studio-cli.md` and named by
  a test, so a new command does not land without both.

The web build is part of `crate_layers.sh`: the packages on the `wasm` line must build for
`wasm32-unknown-unknown`.

## Shot targets added

| target | what | deterministic |
|---|---|---|
| `lapko` | Quick Race circuit with Lap KO (`settings.qr[0].lap_ko`, 3 laps, 3 opponents; `race.knockout`, 0x89E7B0 = 3), full throttle to 3 s after the green | yes |
| `explore_rain` | free roam in the shower: the world clock at 162 s as `NFSU2_RAIN_CLOCK=162` (the bench's rain scene), through a shot-only static (`SHOT_RAIN_CLOCK`; the variable still wins) | yes |
| `explore_night` | free roam at night, dry: the world clock at 100 s (outside the shower, night from about 61 s on) through the same static (#1084) | yes |
| `photo` | photo mode as `--photo` opens it in free roam: the still with the help bar and Aperture f/2.8 (`photo_check(…, Some(out))` stops there) | yes |
| `options_texture_pack` | Image group, World Texture Pack selected, greyed ("Not Generated") | yes |
| `options_texture_pack_ready` | the same with an (empty) generated-pack manifest written into the shot's own data folder: the row enabled (refuses to run with `NFSU2_SHOT_REAL_SAVE` / `NFSU2_SHOT_DATA`) | yes |
| `music_main` | the main menu left running `NFSU2_SHOT_MS` (default 12000) of ticks, for the music: with `NFSU2_AUDIO_WAV` the mix of those seconds (`pack_media_e2e.sh`) | the audio, yes |
| `crashcam`, `replay` | existed (crash camera, replay at its middle, paused); now in both sets | yes |

### Mod media end to end (`pack_media_e2e.sh OUTDIR [GAME]`, #96)

Runs the real game (dev-harness build, `NFSU2_ROOT`) under `home_mask.sh`, with the offline mixer (nothing audible), on
a data folder of its own (`NFSU2_SHOT_DATA`): the boot's intro (`--shot boot_intro`, `BOOT_AT=3`) with no pack, with
a pack whose `movies/FMVOpening.vp6` is another of the game's movies (the frame differs; the log says `replaced by`)
and with a pack holding the original intro file itself (the frame is the no-pack frame to the byte); then `music_main`
with `enh.own_music 1` and a 440 Hz test song (the capture holds the tone, a Goertzel check on seconds 4-10), with the
option off (no tone) and with the music folder gone (byte-identical to the option-off capture). It is not in the gate
(it needs the game files and a GPU); run it after a change to the movie screens, the pack movies or the own-music
path.

### Mod AV1 movies end to end (`pack_av1_e2e.sh OUTDIR [GAME]`, #96)

The same mask, mixer and data folder, for a pack's AV1 movie. The movies are made from synthetic pictures
(`crates/ob-assets/tests/media/make_big.py`: ffmpeg with SVT-AV1 and Opus, numpy), each frame showing its own number as 16
black/white blocks. `--shot boot_intro` with `BOOT_AT` shows the boot's FMVOpening at that moment, the shot waiting for the decoder
(`Player::set_lockstep`), and `av1_shot_check.py` reads the screenshot: the frame number, the movie's shape and its four
coloured corners. It runs 1280x720 in 1280x720, 2560x1080 in 2560x1080, 5120x1440 in 5120x1440, and other shapes
(16:9 in 21:9, 4:3, 1:1, 16:9 in 5:4) in other windows; `--flow movie` with `NFSU2_RATE=30|60|120|200` captures the movie's
soundtrack on the offline mixer (identical at every rate); a cut file falls back to the original (the log line, the
original's frame to the byte); the no-pack intro is the same on two runs. Not in the gate (game files and a GPU).
The crate's own tests (`cargo test -p ob-assets --features av1 --lib media::`) cover the container, decoder, colour and
player on synthetic files, with mutation tests for damaged files; `OB_AV1_BENCH=<file> cargo test --release -p ob-assets --features av1 --lib -- --ignored av1_decode_time`
measures decode time. A decoder that stops (`NFSU2_DEV_MOVIE_FAULT=hang:N` or `die:N` after N packets, `NFSU2_DEV_MOVIE_STALL_MS` for a short limit; dev-harness builds only) is run with `--flow movie` (`NFSU2_FLOW_MOVIE_LOCKSTEP=0`, `NFSU2_FLOW_MOVIE_UNTIL_FALLBACK=1`, or `NFSU2_FLOW_MOVIE_SKIP=1` for Enter on a movie that never shows a picture): the script checks the log line and that the original plays. `studio_media_shots.sh OUTDIR` takes the Studio pictures of the Mod media chip and its dialog at 960x600, 1280x720 and 2560x1080. The pack sounds with the game files: `cargo test -p ob-audio --lib pack_sounds` (needs `NFSU2_ROOT`).

## Renamed shot targets

The parity compares shots by name: a base binary draws a target under the name it knows. A renamed target is
listed in `scripts/checks/shot-renames.txt` (`OLD NEW`; `OLD* NEW*` renames a prefix). `gate.sh` takes the parity
shots that the base knows by their own name or by an old one (`shot_renames.py pick`), prints
`gate: renamed shots (new=base): …` and passes the pairs to `perf.sh parity` as `SHOT_BASE_MAP`: the base side runs
`--shot OLD`, the new side `--shot NEW`, and both images are filed under NEW. `shot_targets.py`'s parser for trees
without the shot table lists the variants under their old names. The finished-career variants are named
`finished_career_<target>` (the screen with the finished-career save as the profile): `finished_career_shop_checks`,
`finished_career_specials_hydro3`, `finished_career_specials_purge`, `finished_career_dynorun`, and the prefix on any
other target. The map holds the old names of the maintainer's private set and is part of that set; without it
the map is empty.

## Renamed private fixtures

A base binary reads the private set's files by the names it was built with. A fixture renamed since then is listed in
`scripts/checks/fixture-renames.txt` (`OLD NEW`, paths under the set's root). Before the parity `gate.sh` links each
OLD to its NEW in the set the parity reads (`fixture_renames.py alias`: its own copy of the new tree, or, when the
caller names `OB_PRIVATE`, a copy of that set made of links; never the caller's folder itself) and prints
`gate: renamed private fixtures: aliased N under their old names for the base`. The new binary reads only the new
names. The map holds the old names and is part of the private set; without it the map is empty.

## Determinism (run to run, one binary)

Survey 2026-11-05 (274 targets × 2 runs, 4 at a time, `RADV_DEBUG=nodcc`):
on the wall clock 89 targets differ run to run (listed in
`nondeterministic.txt`, tag `wallclock`: main, career, options, worldmap, the
shops, car lot, crib, memory-card and dialog screens, …). Cause: `Game::now`
without a fixed clock reads `started.elapsed()`, so the pulse of the selected
icon (and similar loops) is at a different phase each run. Fix (harness, no
code change): the checks pin the shot clock with the main-thread pass's `NFSU2_SHOT_CLOCK` at
**0**. Then all 274 repeat byte for byte. Not 10 (the main-thread pass's value): the shots
open their screens at front-end time 0 and draw them at `NFSU2_SHOT_MS`
(5 s); a clock at 10 s catches openings and cross-fades half way (e.g.
`pause_quit` drew the pause menu fading into the question). Against the
wall-clock images, clock 0 changes 100 targets by small areas only (the
selected icon's pulse, 2.5 % of the pixels in `main`; worst 31 689 pixels).
`gate.sh` passes the same clock to `perf.sh parity`, so its shot gate covers
the front-end shots too. Tag `always` in `nondeterministic.txt` is for
targets that differ even with the clock pinned (none today).
`Game::now` runs on the game's ticks, not the wall
clock: the 89 targets repeat byte for byte with the clock unpinned too (each
shot twice with `NFSU2_SHOT_CLOCK` unset, all identical), and their
`wallclock` entries are gone. The pin stays the checks' default (it fixes the
front-end time of the still).

Not standalone (left out of the list: `UNLISTED` in crates/ob-game-dev/src/dev/shot/targets/mod.rs; `EXCLUDE` in `shot_targets.py`'s fallback parser): `shop_checks`,
`specials_hydro3`, `specials_purge` (need the finished career: run as
`finished_career_…`), `vinyl_ask` (fails on a fresh profile, "the vinyl question" not
reached; open, predates the check harness).

## The determinism gates

Four checks stand behind "a run re-simulates on any PC" (the player's page: [Same result on any PC](../playing/determinism.md)).
Each has its own section; this is how they fit together.

| Check | Script and step | Proves | Game files | Runs when |
|---|---|---|---|---|
| Snapshot gate | `snapshot.sh`, step `snapshot` (fast and full); details in [state-file.md](state-file.md) "The snapshot gate" | A state file written in one process and restored in a new one runs on bit for bit: every world flow of the rate gate at 30/60/120/200 fps and a jittered schedule, every tick's hashes and the end state. | yes | `ob-world` is in the tests' scope |
| Cross-build gate | `crossbuild.sh`, step `crossbuild` (fast and full); "Cross-build determinism gate" below | The same runs on glibc, musl and Windows (under Wine) give the same hashes every tick; no simulation code calls a C library math function. | yes | scope part `crossbuild` (`ob-world` and its dependencies, which include `ob-sim` and `ob-core`); `CROSSBUILD=off` skips |
| Public check | `public_check.sh` (not a step of `checks.sh`; `.github/workflows/public-check.yml` by hand) | The detmath vectors and a synthetic car on a generated floor, pinned digests, on Linux and Wine, from a clean clone. | no | by hand, on a hosted runner, and after a change of the simulation or `libm` |
| Environment and order checks | `determinism.sh` steps `det_clock`, `det_dirs`, `det_pin`, `det_maps` ([determinism.md](determinism.md)) | The PC's floating-point mode, toolchain, hash-map and folder order and the wall clock cannot change a result. | no | always |

The portable run files (#706) are checked by tests in the game and Studio (the header fields, the refusal messages and
the Runs page's wording); see [Runs](../modding/asset-format/runs.md) "Portable runs".

A change to a simulation file selects both game-file gates: the scope (below) maps a `.rs` file in `ob-sim`, `ob-core` or
`ob-world` to its crate and the crates above it, and `ob-world` is in that set; `selfcheck.sh scope` has the cases
(`scope-sim-selects-crossbuild`, `scope-world-selects-crossbuild`, `scope-core-selects-crossbuild`, and
`scope-studio-skips-crossbuild` for a change that stays in Studio). Merge gates and anything under `scripts/` run everything.

## The public determinism check (`public_check.sh`, #705)

A check of the simulation that runs from a clean clone with no game files, so anyone can run it and a hosted runner can.
It has three parts, each a test that pins its digests in its own source:

* the `detmath` vectors (`crates/ob-core/tests/detmath.rs`): two million inputs per function of the same-everywhere math;
* the synthetic car (`crates/ob-world/src/public_check.rs`, `crates/ob-world/tests/public_check.rs`): a car whose handling
  record is written in the test (made-up values of a light front-drive coupe, nothing of the original's), put on a
  generated flat world (`World::flat`, a 10 km square floor) and driven for 20 s at 60 Hz by a fixed script (settle,
  full throttle, a steering sweep from `detmath::sin`, brakes, the handbrake in a turn, part throttle). One hash per
  tick (the car's position, orientation, velocity, spin, shown rpm, the clocks and the generator) and one digest of
  the 1200; the test also checks the car really drove (above 20 m/s, over 100 m away, on the floor). The car is
  `Car::bare` (a physics record and nothing drawn). The collision stamp counters are process-wide, so the check runs
  one world per process: the test binary holds this one test.

* the generated test city (`crates/ob-world/tests/public_check_city.rs`, issue #92): the folder `cargo run -p ob-testcity --example gen -- DIR`
  writes (or, without `PUBLIC_CHECK_CITY_DIR`, the one the test writes itself with the same function), the generated car and the
  generated AI numbers, one lap on the AI driver from the grid to the player's finish, a tick every 1/60 s. One line per tick:
  the tick counter, the car's state hash (as above) and the world's root hash (the one a run file's `H` records carry: the race,
  the rival, the traffic and the rest); one digest of all of them. The test checks the lap really was raced (finish between 15 and
  120 s, above 20 m/s). Again one world per process.

`PUBLIC_CHECK_OUT=<file>` writes the hashes (`<tick>\t<hash>` lines and the digest); `PUBLIC_CHECK_CITY_OUT=<file>` writes the city
lap's (`<frame>\t<tick>\t<state>\t<root>` lines and the digest) and `PUBLIC_CHECK_CITY_DIR=<dir>` names the generated city;
`PUBLIC_CHECK_CITY_EXPECT=<hex>` compares the city's digest with that one instead of the pinned (the failing case that proves the
check can fail: `PUBLIC_CHECK_CITY_EXPECT=0 scripts/checks/public_check.sh --linux-only OUT` must end in FAIL). `DETMATH_PRINT=1` prints the
vectors' digests. After a deliberate change of the simulation or of `libm` the pinned digest is re-blessed with a
reason, like any other output (`PUBLIC_CHECK_PRINT=1` prints it).

`scripts/checks/public_check.sh [outdir]` builds the three tests and the generator with `NFSU2_ROOT` unset, generates the city
into `outdir/city`, runs the tests with an empty home, a bare environment and, with bubblewrap, the real home hidden and no
network, writes `linux-detmath.txt`, `linux-ticks.txt` and `linux-city.txt`, then (podman, wine and the release image here) builds the same tests for x86_64-pc-windows-gnu in the
release image, generates the city again under Wine (the two generated folders must be identical, byte for byte), runs the tests under Wine in a private prefix and compares the files byte for byte. The crates for the
container come from `outdir/cargo-home` (first run: `FETCH_NETWORK=default`, or copy a release build's `cargo-home`).
Last line `PUBLIC_CHECK: ok (...)` or `FAIL (...)`; `--linux-only` skips the Windows part. On the development machine the 1200
tick hashes, the city lap's tick hashes and the detmath digests are identical on Linux and under Wine.

`.github/workflows/public-check.yml` runs the same three tests (the city's after the `gen` example has written it) on a hosted Linux and a hosted Windows runner (by hand
only: hosted runners are not turned on, #691). The hosted Windows run is the real Windows proof; Wine is the stand-in.

## The server image (`server_image.sh`; in full, #735)

`scripts/checks/server_image.sh OUTDIR` builds the verified-play server's container image from `deploy/server/Containerfile`
(the programs built inside the build from the source tree: needs the network for the base image and the crates the first time;
`OB_IMAGE_PROGRAMS=DIR` takes a folder with `ob-server` and `ob-verify-worker` built for glibc 2.36 or older instead), then:
the image's user is not root, `/game` is an empty folder and no original game file is anywhere in it; it starts the container
the way `docs/running-a-server.md` says (rootless podman with `--network=pasta`, `--read-only` root, `--cap-drop=all`,
`--security-opt no-new-privileges`, the state folder and an empty game folder as mounts); the log has the server's first-run text and its certificate fingerprint;
the test client (`crates/ob-server/examples/test_client.rs`, built on the host with `CARGO_TARGET_DIR` set) connects with that
fingerprint and signs in; `ob-server sandbox-check` runs inside the running container (so with its flags): the verify worker
is started as the server starts it for a run and must report Landlock and the system-call allowlist, else the check fails
(without game files this is a probe of the lockdown, not a verified run, and the PASS line says so); a client on the host's
own address submits a run before signing in and the server's refusal line must show that address, or pasta's gateway
(169.254.x.x: pasta hands traffic that starts on the host to the container from there, and keeps a remote client's address; one
machine cannot test that half, and the PASS line says which case it saw). Any other address fails (rootlessport and slirp4netns
show their own); `NETWORK=<mode>` tries another, the default and the guide's is `pasta`;
`podman stop` ends the server with exit code 0 and its `stopping` line inside a few seconds;
`ob-server players` in the image shows the player in the kept store; a second start on the same state has the same
certificate and no first-run text. It runs in the full set (`SERVER_IMAGE=1` adds it to fast, `SERVER_IMAGE=off` leaves it out and records it as skipped). Last line `SERVER_IMAGE: PASS (...)`, `FAIL (...)` or `SKIP (...)`. A skip (exit 77: no
podman, or no network for the base image) is recorded as skipped in the summary and is never a pass; inside a gate
(`OB_IN_GATE=1`) it fails. `CONTAINERFILE=<file>` builds another definition: the proof that the check can fail is an image whose
entrypoint does not exist (`SERVER_IMAGE: FAIL (the server did not start ...)`). The image stays between runs (tagged with the hash
of the Containerfile and the source); the containers the script starts are removed by it. The two service unit files in `deploy/server/`
(`ob-server.service`, `ob-server-container.service`) are plain text the guide installs; the check does not start systemd.

## The re-simulation time (`verify_budget.sh`, #727; run by hand on a quiet machine)

`scripts/checks/verify_budget.sh [OUTDIR]` prints two numbers, separately, each the median of three verifications of a
three-minute run (10,800 ticks) in a release build, each against the budget of 20 s (`VERIFY_BUDGET_SECONDS`;
`VERIFY_BUDGET_REPS`):

* **synthetic**: the ignored test `a_three_minute_run_verifies_within_the_budget` (`crates/ob-verify/src/tests.rs`) records a
  free-roam run of the check's car on the flat world (every channel, a hash per tick) and verifies it in process. It needs no
  game files; the flat world costs less a tick than a race with rivals and traffic.
* **real**: `a_three_minute_real_trial_verifies_within_the_budget` (`crates/ob-verify-worker/tests/worker.rs`) records a time trial of
  the game's own track on the operator's copy (`VERIFY_BUDGET_GAME`, else `NFSU2_ROOT`) and verifies it through the real
  `ob-verify-worker` program: its start, its lockdown, its data load and the re-simulation, as a server would. Without a copy it
  prints `VERIFY_BUDGET_REAL: SKIPPED (...)` and only the synthetic number was measured; the case does nothing without
  `VERIFY_BUDGET_REAL=1`, so the ordinary test runs never spend the time.

It is a timing, so it measures only on a quiet machine: after its own builds it waits (up to `VERIFY_BUDGET_WAIT`, 900 s) for an
idle CPU (under 10 % busy over 5 s) and for no compiler, game, container or Wine process, then refuses (exit 3) when that never
happens; `VERIFY_BUDGET_FORCE=1` measures anyway and the numbers then prove nothing. Last line `VERIFY_BUDGET: PASS`, `FAIL` or
`REFUSED`. It is not in `checks.sh`.

## Memory soak (`memsoak.sh`; in full)

`game --bench soak [cycles]` (crates/ob-game-dev/src/dev/bench/soak.rs) plays what a long session repeats, cycle by
cycle on the offscreen bench window with the garage's cars built on threads as in the window: a stock car from
the car lot into the current slot (the car loaded for free roam), two trades back to back at the car lot
through its own keys, question and save point, free roam, every open list of the body shop
stepped eight times and a part bought, a rim brand's styles, the paint shop's base paints and the vinyls, a part
of each performance category bought, the dyno's scene, a stage-1 circuit's start, the in-game map and the SMS
mailbox, with the sounds on the offline mixer (nothing is heard). After each cycle it prints the memory the game
holds (`NFSU2_ALLOC_COUNT=1`: the bytes it allocated through its allocator and did not free, without what the
allocator keeps for reuse), glibc's heap (the drivers' and C libraries' allocations), the resident and private
memory, the GPU memory the device allocated (the allocator report) and the pipelines made; after the warm-up
(`NFSU2_SOAK_WARMUP`, 2 cycles) the slope over the cycles is fitted. `memsoak.sh` runs 12 cycles (under a
minute warm) and fails when the held memory grows more than `MAX_MB` (10) MB per cycle or the GPU's more than
`MAX_GPU_MB` (2), on a non-zero exit, a panic or validation error, or no `SOAK:` line; `OPTIONS=<options.txt>`
plays with that options file, `PHASES=lot,trade,shop,rims,paint,perf,dyno,race,map,roam` (`NFSU2_SOAK_PHASES`) runs
some phases only, to find which one grows; `NFSU2_VRAM_REPORT=<file>` writes the GPU allocations by label after
each cycle. The resident memory is reported only: glibc's and mimalloc's reuse moves it by ±25 MB a cycle and it
levels off (measured on Linux / RADV: about 1.2 GB after 3 cycles, then flat over 30 cycles; the held memory
+0.1 MB a cycle, the GPU's flat).

## Image soak (`soak_images.sh`, `SOAK=N`; 2026-11-11)

```
scripts/checks/soak_images.sh BIN OUTDIR [RUNS] [SCENES] [SIZES]   # default 10, "drive race", "1280x960 3840x2160"
PAR=3 LOAD=8 IOLOAD=1 scripts/checks/soak_images.sh target/release/game <outdir> 20 drive 1280x960
SOAK=20 scripts/checks/checks.sh full <outdir>    # the soak as an optional step (off by default)
```

The parity gate's Original image dumps (`perf.sh parity`, gate `images`:
`--bench SCENE 600`, a dump every 100 frames, `NFSU2_BENCH_GPU=0`,
`RADV_DEBUG=nodcc`; scene `rain` = drive with `NFSU2_RAIN_CLOCK=162`) run
RUNS times with **one** binary; every run is compared with run 1 frame by
frame (pixdiff). Two runs of one binary must be byte-identical, so any
difference is nondeterminism in the binary or the driver, never a change
between base and new: the tool for a gate that failed `images` by a few
pixels.

* `PAR=n` runs at once (several processes on the GPU, as concurrent gates);
  `LOAD=n` starts n `nice -n 19` busy loops of its own and `IOLOAD=n` n
  write+fsync loops (1 GiB files in OUTDIR), both stopped by PID at the end
  (also on Ctrl-C / timeout).
* `CACHE=shared` (default): one asset cache, filled by a short warm-up run
  per scene (as a gate side after its first run); `CACHE=fresh`: every run
  builds its own cache (the gate side's first run; exposes anything whose
  order changes run to run in the prepared cache).
* `FRAMES`, `EVERY`, `KEEP=1` (keep identical runs' dumps), `PIXDIFF`.
* Output `OUTDIR/soak.txt`: per scene/size how many runs differ from run 1,
  per run the frames with pixels and the largest channel difference, and per
  frame the number of distinct images; `OUTDIR/diffs/<set>/rNN/`: run 1's and
  run NN's frame, a difference image (red = differing pixels, ImageMagick
  `compare`) and the first differing pixels (`*.pixels.txt`). Last line
  `SOAK: IDENTICAL | DIFFER | FAIL`; exit 0 / 1 / 2.
* In `checks.sh` (any set but `shots`): `SOAK=N` adds the step `soak`
  (`SOAK_SCENES`, `SOAK_SIZES`, `SOAK_PAR`, `SOAK_LOAD`, `SOAK_IOLOAD`); a
  run that differs fails the step. Off by default (20 runs of the two
  default sets take ~5 min on an idle machine).

Measured 2026-11-11 (fast release build of the base, reference desktop GPU, machine
load average 20–130 during the runs, `PAR=3 LOAD=8 IOLOAD=1`):

| binary | cache | sets × runs | differ |
|---|---|---|---|
| base | shared | drive 1280×960 × 20, race 3840×2160 × 20 | 0 of 19, 0 of 19 |
| base | fresh | drive 1280×960 × 12, race 3840×2160 × 12 | 0 of 11, 0 of 11 |
| base | shared, `PAR=4 LOAD=12 IOLOAD=2` | all 5 scenes × 2 sizes × 8 | 0 of 70 |
| with the fix below | shared / fresh | as the first two rows | 0 of 19, 0 of 19 / 0 of 11, 0 of 11 |

The gates' three one-off differences of that day (1–4 pixels, ±1, in
consecutive dumps of one set: race 3840×2160 400–600, drive 1280×960
100–300) did not come back in these 182 runs (**open**). Their pattern, a
±1 carried over several dumps, matches a one-frame disturbance carried on
by the post passes' feedback (streak / overbright, as the main-thread pass's frame-0 race in
docs/notes/performance/main-thread.md); no ordering or timing dependence of the Original
bench path was found that could cause one (of the base: the render workers'
in-order queue, the main thread's writes after the scene's hand-off, the
bench's synchronous loads, the fixed clock, the post self-check verdict).

Measured 2026-11-26 (a current master build, gate and release profile,
race and racing 3840×2160, after a one-off 2-pixel ±1 difference in a 4K
race set of a gate at load ~24; that gate's frames were gone, so the
pixels could not be located):

| binary | conditions | runs per scene | differ |
|---|---|---|---|
| gate profile | `PAR=2` | 20 | 0 of 19, 0 of 19 |
| gate profile | `PAR=4 LOAD=12 IOLOAD=1` (load 40) | 40 | 0 of 39, 0 of 39 |
| gate profile | `PAR=3 LOAD=6`, two Extreme 4K racing benches on the GPU beside it | 40 | 0 of 39, 0 of 39 |
| release profile | `PAR=4 LOAD=12 IOLOAD=1` | 40 | 0 of 39, 0 of 39 |
| gate profile | `EVERY=10` (61 frames a run), `PAR=4 LOAD=8`, the two GPU benches | 40 | 0 of 39, 0 of 39 |

Run 1 of every soak equals run 1 of the others (gate and release builds
alike). The bench steps a fixed 1/60 s per frame and dumps by frame
number, so load cannot shift a dump to another tick. Still **open**; the
images gates now keep a differing set's frames and pixel positions
(`docs/developing/perf-gates.md`, "Evidence of a differing dump set") so
the next occurrence can be located.

Fixed with it (of the base): `assign_textures`
(`crates/ob-render/src/render/native/world/build/textures.rs`) numbered the flip-books'
frames (the world's first texture slots) in `World::texture_animations`'
`HashMap` order, a new order every process, so two cache builds of one
binary gave different texture slots, texture-array layouts and track cache
files (`track-L4RA.nfc`, `w.tdmap`); now in hash order: two fresh cache
builds of one binary are byte-identical (the wgpu pipeline cache, a driver
blob, still differs). The images did not depend on the order (12 fresh-cache
runs each of drive 1280×960 and race 3840×2160 identical before the fix).

## Timings (2026-11-05, reference desktop GPU, 16 threads, build up to date)

| run | total | biggest steps |
|---|---|---|
| fast | 276 s | playthrough 178 s (the four flows side by side), cargo test 78 s, selftest 17 s, 28 shots 3 s |
| full | 257–362 s | 274 targets x 2 at 4 jobs 46–141 s, playthrough 118–122 s, cargo test 31–36 s |
| nightly (`CHECKS=full gate.sh`) | 1008 s | the full checks + two full-profile builds + `perf.sh parity` (images, window, enhanced, 24 shots, audio, sim) |

A first build from an empty target dir adds ~3.5 min (sccache warm).

## Machine setup (2026-11-11)

Not native: test tooling only. The scripts carry no private paths. Everything
machine-specific comes from `scripts/local.env` (git-ignored; template
`scripts/local.env.example`, or `NFSU2_LOCAL_ENV=<file>`), sourced once by
`scripts/lib/common.sh` and logged (`local env <file|none>` in checks.txt and
the gate's first line):

| variable | used by | without it |
|---|---|---|
| `NFSU2_ROOT` | every script that starts the game | stops with a clear message (no default) |
| `CHECKS_PROFILE` | checks.sh's `cargo build` / `cargo test`, fuzz.sh, the scripts' default binary paths | `gate` |
| build env (e.g. a fast-build file) | every `cargo` call (a fast-build file's `CARGO_PROFILE_RELEASE_*` values are the ones the gate profile sets itself) | the plain profiles |
| `PERF_WORK` | perf.sh build / profile | `<repo>/target/perf-work` |
| `PERF_BASELINES` | perfgate.sh | perfgate stops with a message |
| `ASSET_BASELINES` | baselines.sh (the stored output baselines) | `$PERF_BASELINES/asset-layer`; neither set: baselines.sh stops with a message |
| `PRESET_user` | perf.sh / budget.sh / perfgate presets `user` and `max` (`max` = it + `MAX_ROWS`) | those presets stop with a message; perfgate's set leaves its two `max` configs out (skipped, named) |
| `IGPU_DEVICE` | `IGPU=1` (MESA_VK_DEVICE_SELECT) | `IGPU=1` stops with a message |
| `SAMPLY` | perf.sh profile | `samply` on PATH |
| `GATE_EXCLUDE` | gate.sh's rsync of the trees | only `/target*`, `.git`, `scripts/local.env` excluded |
| `CK_FAST_TMP` | gate.sh, checks.sh, wine_smoke.sh (RAM temp folders, below) | every output stays under OUTDIR on the disk |

### RAM temp folders (`CK_FAST_TMP`)

The short-lived outputs of a run can live in RAM instead of the disk, which spares a slow or nearly full disk the
writes (a gate's checks write about 2 GB of them: the game's asset cache, the scratch data folders of the shots and
flows, the home mask, and the Wine smoke's prefix). Set `CK_FAST_TMP` in `scripts/local.env` to a folder on a RAM
filesystem, for example `/dev/shm/ob-checks`; unset (the default) keeps every output under OUTDIR as before.

- `gate.sh` makes one folder per gate under it and exports it, so the checks it starts use the same one; `checks.sh`
  and `wine_smoke.sh` started alone make their own.
- Before using it, the scripts check that the free space (the smaller of the filesystem's and `MemAvailable`) is the
  space the step needs plus `CK_FAST_MARGIN_MB` (default 8192 MB) and say so when they fall back to the disk.
- The folder is removed when the script ends, whatever the result (exit trap). `WINE_KEEP_PREFIX=1` keeps the Wine
  prefix, so it keeps it on the disk.
- Results, logs, shots and evidence never go there, and neither do build outputs and target folders. The checks'
  verdicts are the same; only the place of the scratch data differs.

Tools are checked up front (`ck_need_tools`: cargo, timeout, python3, …).
`RADV_DEBUG=nodcc` stays the parity/check default: only Mesa's RADV reads it.

## How the gates decide

A step that did not run never counts as passed:

- **checks.sh**: an empty shot list (missing `fast-shots.txt` /
  `FAST_SHOTS_FILE`, a failing `shot_targets.py`, `shots` without targets)
  fails; every shot must write its TSV row (per run); a shot without its PNG
  fails determinism; every step's log (selftest, flows, intro GPS, 1080p,
  bench, showcase) is grepped for `panicked|validation error`
  (`scripts/lib/common.sh`, one pattern everywhere); lavapipe without a
  driver is recorded as **skipped** (`summary.json` `skipped`, last line
  `CHECKS: PASS (full, skipped: lavapipe; …)`), `LAVAPIPE=require` fails it;
  the importer unit tests (`scripts/tests`) run when Python has Pillow, else
  skipped likewise; so are the steps that need the maintainer's private set
  where it is missing (the public tree, docs/developing/testing.md "Private data"): a
  shot or flow that exits 3 with a `SKIP: ... needs the maintainer's private
  set (OB_PRIVATE)` line, each such `SKIP:` line of the selftest (the
  selftest itself still has to pass), and the release check's
  `RELEASE: ok, private terms NOT LOADED` (exit 3; in a public checkout after
  `release: privacy scan: maintainer tool, not in this checkout`). In a public checkout
  `scripts/tests/` and `devprobes/` are absent (both are private): the
  importer tests and the devprobes step are recorded as skipped, never failed.
  The gate's parity (perf.sh) does the same without the set (no
  `tests/fixtures/native_saves/` in `$OB_PRIVATE`, else in the tree): a shot
  that exits 3 with a `SKIP:` line on both sides is listed as
  `shots: SKIP (needs the maintainer's private set (OB_PRIVATE)): …` and left
  out of the comparison, and the `parity` scenario of the sim gate (it starts
  from a private save) is left out with `sim parity: SKIP (…)`. With the set
  there, such a skip stays a failed run. `halo.sh` and `scripts/map_xtest.sh`
  (their default saves are private) exit 3 with a `SKIP (… needs the
  maintainer's private set (OB_PRIVATE) …)` line unless a save of your own is
  named. `set -o pipefail` in every gate script.
- **lavapipe.sh**: matches the renderer's `GPU adapter: ` info line (the
  bench's `adapter: ` too); a shot whose log names no adapter fails (nothing
  would prove lavapipe was used); exit 3 = SKIP.
- **perf.sh parity**: each gate line is an explicit verdict (`FAIL: …` and
  counted). images / window / enhanced: the dump sets are the union of the
  sets that were run and the sets on either side; a set with no frames on a
  side (MISSING), a failed side run (rc ≠ 0 or a panic line on either side)
  or a pixdiff failure (a frame missing on one side, over the limits) fails;
  zero sets compared fails. A set whose runs were clean but whose frames
  differ by a flake's size (every differing frame at most `IMG_EVID_PIXELS`,
  default 10000, pixels) is run once more on both sides, each a fresh process
  with its side's cache: reruns that agree make it `FLAKY` (the line says
  which first run differed from its own rerun; not counted; the evidence
  folder keeps all four sides' frames and logs, a bug to chase), reruns that
  differ too, or a rerun that fails, keep it a failure. `IMG_RERUN=0` turns
  the rerun off. shots: either side's rc / panic, a missing PNG
  or a real difference fails; an empty `SHOTS` fails. audio: rc, missing
  WAV, difference. sim: rc on either side, no hash table from NEW,
  difference. Unknown gate names stop the run.
- **perf.sh bench**: exit 1 when a run has rc ≠ 0 or (JSON arms) no JSON
  that parses (the warm-up runs too); `bench.log` gets an `expect reps N
  labels … configs …` line and a `bench: N runs, M failed` line. A resume
  checks the binary's hash per label (`runs/.bin-<label>`) and re-runs
  unparsable JSONs.
- **perfstat.py gate**: fails when incomplete: a config of the `expect` line
  with fewer than REPS runs in an arm, a FAIL metric without values
  (`MISSING` cell), an unreadable run file, or no `expect` line.
  `compare` fails on a config run by one arm only.
- **perfgate.sh**: fails when the bench fails (both modes); `accept` checks
  each copy and moves `current` last. Without `PRESET_user` (machine-local, so
  a public checkout has none) the gate set's two "max" configs are left out:
  `perfgate: SKIP <config>: needs PRESET_user …` lines, a `skip` line per
  config in `bench.log`, and the verdict names them
  (`PERFGATE: pass (…) (skipped 2: …)`).
- **gate.sh**: identical base and new binaries pass only when the game's
  sources (`src`, `crates`, `build_support`, `build.rs`, `Cargo.*`) are identical too (a
  docs, scripts or tools-only change such as `examples/`, reported); with different sources it is a FAIL
  (stale or wrong build). An empty parity shot list or a parity log without
  its verdict fails. Last line `GATE: PASS|FAIL: …`; with steps that did not
  run it ends `; skipped: checks N, parity M (named above)` (the CHECKS
  line's `skipped:` list and the parity's `SKIP` lines).

## Output baselines (`baselines.sh`)

What the engine draws, plays and simulates today, stored as hashes, so that a change of plumbing (the asset layer
reading an imported base set instead of the game folder, docs/modding/asset-format/parity.md) can be proven to
reproduce it bit for bit. The parity gate compares two binaries side by side; a baseline is the same comparison
against a stored record, and it can be run with either data source.

```
scripts/checks/baselines.sh record  <outdir> <game> [note]          # run the set, store it; `current` -> it
scripts/checks/baselines.sh check   <outdir> <game> [baseline dir]  # run it again, compare with the store
scripts/checks/baselines.sh rebless <outdir> <game> <reasons> [note]  # an intended change (below)
ASSETS=base NFSU2_BASE_SET=<dir> scripts/checks/baselines.sh check …   # the same set read from the base set
```

- **The set** (`OUTPUTS`, default all four): `images` (Original `--bench` explore, race, racing, drive and rain,
  every 100th of 600 frames at 1280×960 and 3840×2160), `shots` (the gate's shots: `fast-shots.txt` minus
  `nondeterministic.txt`, clock pinned at 0), `audio` (the explore and race shots' WAVs from the offline mixer),
  `sim` (`NFSU2_STATE_HASH` over `--flow firstrace`, `firstdrag`, `postrace`, `--playthrough` and the parity
  scenario; the last needs the private set and is stored as `SKIP` without it). Pictures are hashed decoded
  (`pixdiff --hash`: XXH3-128 of the size and the RGBA8 pixels), so a PNG encoder change does not count; the state
  hash files are kept whole, so a changed run names its first differing step and part (`hashdiff.py`).
  `RADV_DEBUG=nodcc` as the parity gate.
- **The store**: `$ASSET_BASELINES` (else `$PERF_BASELINES/asset-layer`), one folder per baseline with
  `outputs.tsv` (kind, item, hash, detail), `sim/*.tsv`, the binary that made it (`game`), `pixdiff`, `meta.txt`
  (note, source commit, GPU, the set) and the binary's load numbers (`summary.md`, `summary.json`: the load-speed
  gate's warm, cold and 4-core runs). Machine-local, never in the repository: the pictures' hashes depend on the GPU
  and its driver.
- **The source switch**: `ASSETS=original` (the default) or `ASSETS=base`. Every run gets the asset layer's switch:
  `NFSU2_BASE=off`, or for `base` `NFSU2_BASE` set to the folder `NFSU2_BASE_SET` names; a `base` run counts only
  when the game's log has the layer's exit line (`asset layer: ... from base set`) and an `original` run only
  without it, so a binary without the asset layer can never pass as one that read the base set. A baseline is
  always recorded from the original files.
- **Verdicts**: `BASELINES: PASS: identical to the stored baseline` or `BASELINES: FAIL: N items differ` with
  every changed item (`diff.tsv`: item, stored hash, new hash, detail). A run that fails, a missing picture or a
  panic line is a changed item (`RUN-FAILED`), never a pass.

### Re-bless rule

A change that is **meant** to move an output (an AI fix that changes the simulation's hashes, a native fix that
changes a frame) re-records the baselines **in the same change**, and every changed item is accounted for:

1. `baselines.sh check` against `current` lists what moved.
2. A reasons file names the cause for every changed item, one `<glob><TAB><why>` per line (the first matching glob
   counts), for example `sim/*<TAB>rivals brake for the corner as the original (choice: example text for a reason file) does` or
   `image/img-race-*<TAB>…`.
3. `baselines.sh rebless <outdir> <game> <reasons> "<change>"` runs the set again and refuses (`BASELINES: FAIL: N
   of M changed items have no reason`) while a single item is unmapped; with all mapped it records the new
   baseline, links it to the old one and writes `changes.tsv` (item, old hash, new hash, reason) into it.
4. The change's description carries the `changes.tsv` summary: which items moved and why. An item that changed
   without a reason is a bug of the change, not a re-bless.

A change of plumbing (the asset layer, a reader moved, a cache format) never re-blesses: it must pass `check`
unchanged.

### The same-everywhere math rebase (#701)

The single rebase of the simulation's recorded outputs. Every transcendental call in the simulation crates
(ob-sim, ob-world, ob-core, the game's `sim`) goes through `ob_core::detmath` (the pure-Rust `libm`, the same bits
on every PC) instead of the system's C library, glam's own sin/cos/atan2 come from `libm` too (its `libm` feature),
and integer powers are explicit products. `libm` and glibc differ in the last bit of some results, so every state
hash moves from the first tick that calls such a function; nothing else changed (the products give the same bits
as `powi` did). This is the rebase, done once in the change that made it; a later change that moves an output is a
normal re-bless with its own reasons.

What moved, base (master before the change) against the change, on the development machine:

| Output | Moved | Size |
|---|---|---|
| state hashes (`NFSU2_STATE_HASH`, `--flow firstrace / firstdrag / postrace`, `--playthrough`) | every flow, from its first steps (traffic first) | all four flows still pass their own checks (rivals kept their lanes, stayed on their wheels, the finish drew steadily, the playthrough finished the career) |
| an AI-only custom race (`--simulate`, Studio's sample races, seed 1) | the hash from its first one (tick 59) | positions within 1 cm for the first 13 to 15 s; then the last-bit differences grow, the way any tiny change does in a race of several cars, into another race of the same AI (each race still finishes; places and times differ) |
| free roam (`--simulate-world`, 120 s of traffic) | the hash from tick 59 | positions within 1.4 cm over the whole run |
| pictures (the parity's image, window, enhanced and shot sets) | from the frame after the first transcendental call on | the same world state draws the same bits (frame 0 of every set is identical; frame 100 differs in a few dozen pixels by 1 level): the renderer's own math changes nothing seen. Later frames follow the simulation's last-bit drift: in `--bench drive` every car is at the same place to the centimetre at frame 600, and the chase camera's heading differs by a 0.11 pixel pan, which moves the edges of lit windows and signs (up to 206 levels in single pixels, 0.4 of 255 on average) |
| replays across display rates (the rate gate: 30, 60, 120, 200 Hz and a jittered rate against 60) | nothing | identical at every rate, as before |
| the physics and AI tests against the original's captures (`docs/evidence`, ob-sim, ob-world) | nothing | all pass with their tolerances unchanged |
| run files (`ob.run`) | runs recorded before 0.11 | they no longer re-simulate (runs.md 3.9); they read and play as ghosts as before |

The machine-local baselines (`baselines.sh`, the parity gate's base binary) move with it: `sim/*` for the hashes
above and, where the camera or a car pose moves a pixel, `image/*`, `shot/*` and `audio/*`. Re-bless them once after
the merge with this reason file (one line per glob):

```
sim/*	the same-everywhere math (#701): libm in place of the system math library; last-bit differences from the first transcendental call
image/*	the same-everywhere math (#701): camera and car poses from libm math (last-bit differences)
shot/*	the same-everywhere math (#701): camera and car poses from libm math (last-bit differences)
audio/*	the same-everywhere math (#701): the simulation's last-bit differences reach the engine and skid sounds
```

One call was left after the rollout and found by the cross-build gate (#704): the turbo's blow-off wave
(`ob_assets::handling::sin16`, outside the crates the lint read then) took the C library's `sinf`, so the turbo's boost
of a car lifting off the throttle differed in the last bit between glibc and musl / Windows. It goes through
`ob_core::detmath` now and the lint reads `crates/ob-assets/src/handling` too. It is part of the same rebase (same
reason lines; it also reaches the engine sound through `sin16`).

## Cross-build determinism gate (`crossbuild.sh`, #704)

The check behind "a run re-simulates on any PC". It builds a small runner of the world crate three ways and runs
the same headless runs with each, one world per process:

| build | how | C library |
|---|---|---|
| `glibc` | on the machine (`cargo test --profile gate -p ob-world --lib --no-run`, with line tables) | the system's glibc, linked dynamically |
| `musl` | in the gate's image (`x86_64-unknown-linux-musl`) | musl, linked statically |
| `windows` | in the gate's image (`x86_64-pc-windows-gnu`, mingw-w64), run under Wine in a prefix of the gate's own | mingw's runtime on Wine's `msvcrt` |

**Wine is not Windows.** The `windows` build runs Windows code, but its C runtime and system calls are Wine's. A pass
says the Windows build agrees with Linux under Wine; agreement on real Windows stays open until a Windows machine
runs the same script (#691). The summary line says so every time.

**The runner** is the ob-world test `crossbuild_tests::crossbuild_run` (`crates/ob-world/src/crossbuild_tests.rs`),
started once per run with `OB_CROSSBUILD_RUN` and `OB_CROSSBUILD_OUT`. It writes one line per tick: the tick, the
world's state hash, the root hash (`ob_world::state_hash`, the run file's) and the snapshot's checksum (xxh3 over every
field of the world's snapshot, the state file's body), then the root hash and the checksum of the state at the end. One world per process because the collision stamps' counters are process-wide: a
second world in the same process would start from the first one's counters.

**The runs.**
- The world flows of the rate gate (the snapshot gate's: `firstrace firstdrag postrace racing explore outrun` and the
  drift race) at 30, 60, 120 and 200 fps and the jittered schedule, from the world's start to the end of the snapshot
  gate's run. `menus garage scenes replay` have no world of their own (the game runs them) and are named n/a.
- The recorded runs in `scripts/checks/crossbuild/runs/*.run`: the player's held actions per drawn frame at 60 fps
  on free roam (two), the drag race, the test track's sprint and the city sprint with traffic, the races with the
  player's own controls (no autopilot). The files were made by a seeded script at the controls
  (`crossbuild.py make-run SEED WORLD SECONDS`), not by a person; a run recorded in the game cannot be replayed by
  the world crate alone yet.

Every build must give every run every tick's two hashes and the end equal to the `glibc` build's; the first tick
that differs is named with its column.

A run counts when its test printed `test result: ok. 1 passed` and its table ends in the `end` line, with exit
status 0 or SIGKILL (-9, `crossbuild.py judge`). A run that has finished both and is then killed from outside while
the process exits (seen once in some thousands of Wine runs at high load; the gate's tools and the kernel's OOM
killer did not send it) is reported as a `NOTE:` line and counted: the kill changes neither the verdict nor the
table. A kill before the verdict or the `end` line, any other status and a failed test fail the run. The self-check
covers each case.

**The symbol check.** In the `glibc` runner, every reference to a C library math function whose last bit differs
between libraries (`sin cos tan asin acos atan atan2` and the hyperbolic ones, `exp exp2 exp10 expm1 log log2 log10
log1p pow cbrt hypot sincos fma erf erfc lgamma tgamma`, each with its `f` form, and the compiler's `__powisf2` /
`__powidf2`) is traced through the line tables' inline chain (`addr2line -i`) to the first frame in this repository.
When that frame is simulation code (detmath.py's scope, not a test file and not a `tests` module) the check fails
and names the file and function. Exact functions (`fmod`, from `%` and `rem_euclid`, `floor`, `ceil`, `trunc`,
`round`, `sqrt`, ...) give the same bits everywhere and are not listed. References from tests, loaders and third-party
crates are counted, not failed. It complements the source lint (`detmath.sh`): the lint reads the code, this check
reads what the compiler made of it, inlined library wrappers included.

**Its own test.** `crossbuild.py selfcheck` (run first by the gate and by `selfcheck.sh`) compiles small programs:
a planted `sin`, an inlined `powf` and an `atan2` in simulation files must fail the symbol check, the same calls in a
test file or a loader and exact functions in the simulation must pass. A planted hash difference (named at its
tick), a short table, a changed end and a missing run must fail the comparison.

**Images and builds.** The gate's image (`scripts/checks/crossbuild/Containerfile`) is the release build image plus
the standard library for musl, pinned by SHA-256; it is built once when missing, which needs the network. The builds
themselves are offline: the crates come read-only from the machine's crate cache. Without podman, Wine, objdump or
addr2line, or with an image that cannot be built, the step is skipped (exit 77, recorded as skipped); inside a gate
(`OB_IN_GATE=1`, set by `gate.sh`) such a skip is a failure. The step runs without the home mask: its user namespace
maps your account to root, where rootless podman looks for `/var/lib/containers` instead of your own images (the step
refuses to start there). The runs themselves go through a home mask of their own, verified after them.

```
scripts/checks/crossbuild.sh OUTDIR [repo]   # OB_CROSSBUILD_JOBS (runs side by side, 4), JOBS (cargo, 8),
                                             # OB_CROSSBUILD_TARGET (keep the builds' target folders elsewhere)
```

Output in OUTDIR: `build-*.log`, `symbols.txt`, `runs/<build>/<run>.tsv` and `.log`, `compare.txt` (the Wine prefix
and the target folders sit in `OB_CROSSBUILD_TARGET`, default OUTDIR). To find the field where builds part, run the
runner again with `OB_CROSSBUILD_DUMP=<tick>`: it writes that tick's snapshot as JSON beside the table
(`<table>.<tick>.json`), and a `diff` of two builds' files names the field. Last line:

```
CROSSBUILD: PASS (40 runs (35 flow runs, 5 recorded) x 3 builds: glibc, musl, Windows under Wine (Wine is not Windows; real Windows open: #691); … ticks of each build equal, and every end; symbols ok; n/a: menus garage scenes replay; …)
```

In the checks it is the step `crossbuild` (fast and full), scoped by the part `crossbuild`: a change to ob-world or
any crate it is built from. `CROSSBUILD=off` leaves it out (recorded as skipped).

## Load-speed gate (`loadgate.sh`)

Fails a change that makes loading measurably slower and names the stage that got slower. The asset layer's moves
(docs/modding/asset-format/performance.md §6) must pass it besides the equality gates.

```
scripts/checks/loadgate.sh run <outdir> base=<base game> new=<new game>        # two binaries
scripts/checks/loadgate.sh run <outdir> orig=<game>@original base=<game>@base  # one binary, both data sources
scripts/checks/loadgate.sh bench <outdir> today=<game>   # runs only;  … summary <outdir>   numbers per stage
scripts/checks/loadgate.sh selftest                      # the statistics on generated data
```

- **Runs.** Per arm, mode and scene `REPS` runs (default 10, at least 8), the arms adjacent and their order turned
  each repetition, after one warm-up run per arm (its asset cache and driver shader cache filled; each arm has its
  own). Scenes (`SCENES`): `--bench boot` (process start to the entry, the first frame and the title) and
  `--bench explore 20` (the first free-roam load of a process and its first frame); `transitions` can be added.
  Every run writes `NFSU2_TRACE`; each span's wall time summed over the run is a stage (`frame: …` spans left out).
- **Per-kind gate (scene `unit`).** `UNIT=<import unit> loadgate.sh run OUT kept=BIN@set=A open=BIN@set=B SCENES=unit`:
  an arm may name its own base set (`@set=DIR`, a base arm); the scene runs `overbright-import bench-unit` (the file
  next to BIN, or `UNIT_BIN`) once per run: the original's parser on the kept bytes where the unit is not graduated,
  the kind's loader of the open files where it is. Stages `unit open` and `unit load`; the two arms must report the
  same model hash (Eq1) or the gate fails. A unit of several kinds (a car's meshes and textures) is measured for one kind against a set graduated without it: `overbright-import graduate --without-kind <name> --unit <unit>` makes that set. A kind's graduation passes it, set against its stage-0 set, before it
  merges (performance.md §6).
- **Modes** (`MODES`): `warm` (every file in the OS's file cache), `cold` (below), `cores` (warm, pinned with
  `taskset -c` to `LOW_CPUS`, default `0-3`: four cores of a low-end machine; the game's thread pools follow the
  affinity). `IGPU=1` runs every mode on the integrated GPU.
- **Cold without root.** `drop_caches` needs root. Before every cold run, `scripts/perf/coldcache.py drop`
  flushes and drops the arm's files from the OS's file cache with `fdatasync` + `posix_fadvise(DONTNEED)`, which
  any user may do on files they can open: the game data, the arm's asset cache and shader cache and the arm's copy
  of the binary. DONTNEED leaves pages that another process maps or keeps reading, so by default the gate first
  makes a **private copy** of the game data in its folder (`COLD_ROOT=copy`; fresh inodes no other program on the
  machine touches, ~1.7 GB, removed at the end) and every mode reads that copy. After each drop the tool measures
  with `mincore` what is still resident and writes it into the run's log (`cold: dropped N MB, resident after M
  MB`); `COLD_ROOT=inplace` drops the game folder itself (other programs reading it then keep pages warm, the log
  shows how many). Reading through `O_DIRECT` was not used: it bypasses the cache instead of emptying it, and the
  game's own reads (mapped cache files, buffered reads) would still hit it. What stays warm: the system's and the
  driver's libraries and the kernel, as after a reboot of a running desktop.
- **Noise model.** Per mode and measure (each total and each stage): the shift = the Hodges–Lehmann estimate of
  new − base (median of all pairwise differences, with its 95 % interval); the noise = 1.4826 × the pooled median
  absolute deviation of both arms around their own medians; the **limit = max(floor, 5 % of the base median,
  2 × noise)** (`NOISE_K`), floors 5 ms for totals and 2 ms for stages (warm, 4 cores), 20 ms and 10 ms cold; and
  the one-sided Mann–Whitney p of "new is slower" (exact without ties). **SLOWER** (fails): shift > limit and
  p < 0.01 / M, M the measures of that mode (Bonferroni: about one false alarm in a hundred gates on noise alone,
  checked by the self-test on 500 generated A/A gates). Shift > limit without that p: "slower, not proven"
  (reported, passes: repeat with more runs). A stage that is missing from some runs of an arm counts 0 in those
  runs. A stage that no run of one arm has (new work, or work that went away) is **one-sided**: it is listed with
  its time and which arm has it (`loadgate: warm: one-sided stages (in one arm only, not judged): …`), never judged
  and never a failure; it still counts in M, so no other measure's threshold moves. The totals (`boot start -> entry`,
  `start -> first frame`, `start -> title`, the explore load) are the verdict for work only one arm does, so a stage
  that is both new and slow shows up in them or not at all.
- **Source against source.** An `original` arm against an arm that reads a base set (`orig=BIN@original open=BIN@set=DIR`)
  differs in how every game file reaches the loader: the original's read costs a stage that has no counterpart (the
  parse stages), the open files' read costs `rebuild original` (the original's bytes made from the items for a loader
  that still reads that encoding). Those stages are one-sided and listed as a cost; the totals decide. The mount's own
  cost is in `boot start -> entry` (the set is opened before the game starts).
- **Verdict.** One line per mode (`loadgate: cold: SLOWER: totals: …; slower stage: explore World::load: from the
  cache +20.1 ms (+…%)`), then `LOADGATE: PASS|FAIL: …`; `loadgate.md` holds every measure's medians, shift,
  interval, noise, limit and p. A run that failed (rc ≠ 0, a panic line, no JSON or trace, a `base` arm without
  the asset layer's exit line, an `original` arm with it) or fewer than 8 runs in an arm fails the gate.
- **Machine.** `LOADGATE_LOCK=<file>`: each repetition holds `flock` on that file (a shared machine's measuring
  lock); `LOADGATE_MAXLOAD=N`: each repetition first waits for a 1-minute load average under N
  (`LOADGATE_MAXWAIT` s at most, default 1800). About 25 s per repetition of two arms, three modes and two scenes on
  the reference desktop, so about 5 minutes for a gate of 10 (plus the copy of the game data, ~10 s on a quiet disk).

**Proof** (reference desktop, other jobs keeping the load average at about 8–40; docs/evidence/load-gate/): the
same binary in both arms passes (`LOADGATE: PASS: no load slower beyond its noise limit`, no measure flagged); a
binary that sleeps 20 ms inside the track's cache read fails in every mode and names the stage
(`LOADGATE: FAIL: slower: warm: explore World::load: from the cache; cold: …; cores: …`, +18.5 / +20.5 / +20.6 ms,
p 5.4e-06). On such a shared machine the load totals' noise (30–170 ms) hides a 20 ms change; the stages, measured
on their own, do not. On a quieter machine (load 5–12) the A/A passes again and the planted run fails warm and on 4
cores with the warm load total flagged too (`explore load +20.3 ms`). Stages nest (`drive_in` holds `World::load`
holds its cache read), so the verdict names the innermost stage that carries the shift: among the slower stages with
at least 80 % of the largest shift, the one with the smallest base time. `loadgate.sh selftest`: the exact U distribution, 500 generated A/A gates of 60 measures
(about 1 % flag anything), a planted 25 ms on a quiet stage found, a new 30 ms stage found.

## Affected tests (`scope.py`, `CHECKS_SCOPE`)

The fast set that `gate.sh` runs against a commit base does only what the diff can reach. `scripts/checks/scope.py` takes
the files changed against the base (committed, staged, unstaged and untracked), maps each `.rs` file under a crate's `src/`,
`tests/` or `examples/` to its crate (`cargo metadata`), and adds every crate that depends on a changed one, transitively
(normal, build and dev edges). That is the **affected set**. `checks.sh fast` then

- runs `cargo test` for the affected default-member crates only (`-p` per crate, `nfsu2/dev-harness` when the library is in it, `ob-game/dev-harness` when the game is),
- builds only those crates' bins and examples, and
- skips the parts whose crates are not affected (table below).

The cheap lint steps (provenance, evidence, crate layers, layering, re-exports, stray opens, Studio checks, importer tests) always run.

| part | needs one of these crates affected |
|---|---|
| `tests` | its own crate (the affected set) |
| `bin`: build of the game binary, harness check, selftest, prepare, fast shots, the four flows | the game library `nfsu2` and everything it depends on |
| `parity.images`, `.window`, `.enhanced`, `.shots`, `.audio`, `.sim`, `.rate` (`perf.sh parity` and its two release builds) | the same |
| `studio_shots` (`STUDIO_SHOTS=1`) | `ob-studio-gui` and its dependencies |
| `crossbuild` (`crossbuild.sh`) | `ob-world` and everything it depends on (the simulation and its loaders) |

The snapshot gate (`snapshot.sh`) is not a part of this table: its step runs when `ob-world` is among the crates whose tests run.

The table is `scripts/checks/scope-parts.txt` (`@package` = the package and its dependency closure). Because the affected set
is transitive, any change to a game crate reaches `nfsu2` and so every game part; a Studio-only change (`ob-studio`,
`ob-studio-gui`, `ob-look`) reaches none of them. The one program such a build still makes is the game itself (as a plain build,
without the developer harness): the Studio tests that record runs start it from the build's folder.

**Everything runs** (scope `all`) when: `CHECKS_SCOPE=all`; the diff is empty; the checkout is on `master`, `main` or a
`release*` branch; the base is a folder; or any changed file is not a `.rs` file in a crate's `src/`, `tests/` or
`examples/`: a `Cargo.toml`, `Cargo.lock`, `build.rs`, `build_support/`, a shader, a test fixture, anything under `scripts/`
(`scripts/checks/**` included), a root file, a non-Markdown file of `docs/`, anything of `docs/evidence/` or
`docs/modding/asset-format/`. (Documentation no code reads is the exception, next section.) `checks.sh full` (the nightly, the release gates) is never scoped, and
`checks.sh` without `CHECKS_BASE` (which `gate.sh` sets to its base) runs everything. **Merge gates set `CHECKS_SCOPE=all`.**

**Documentation that no code reads** does not widen the scope. A Markdown page of `docs/` or of the repository root
(`ARCHITECTURE.md`, `README.md`, `BUILDING.md`, ...) and a picture of `docs/` cannot change a build or a test unless some Rust
code opens it, so `scope.py` (`doc_kind`, `doc_readers`) counts it only for the crates whose code names it, not as a
safety trigger. Rust files are scanned without their comment lines; a doc is named by

- its repository path (`docs/modding/studio.md`, with any `../` before it: `include_str!`, `read_to_string(".../docs/x.md")`),
- a folder above it with at least two parts, followed by a quote or `/{` (`"docs/modding/asset-format"`, `docs/x/{name}`),
- its file name, when no other tracked file has that name (`.join("../../docs").join("troubleshooting.md")`),
- for a root file: `../NAME` anywhere, or `"NAME"` in the root package's code.

The affected set is then those crates and, as always, everything that depends on them (`docs/modding/studio.md`: Studio's
GUI tests compare it with the editor; `docs/developing/room-protocol.md`: the protocol crate's spec test; `docs/troubleshooting.md`:
the core and launcher crates). A page named by a Rust file that belongs to no crate (a build script, `fuzz/`, a probe) is "all".
A page no code names (almost every page: `docs/developing/checks.md`, `ARCHITECTURE.md`, `docs/modding/README.md`, ...) affects
no crate: `scope.py` prints `SCOPE_NONE=1` and the line `scope: none (only documentation no code reads: ...)`; `checks.sh`
then runs no build and no test (`tests: skipped (scope: documentation only)`), the parity is left out, and every lint step
still runs (provenance, evidence, crate layers, layering, `docs_later`, the Studio checks, the importer tests, ...), because a
doc change is what those lints read. Mixed with a code file, the doc counts as above and the code decides the rest; mixed with
a script, a manifest or any other safety trigger, everything runs. `docs/evidence/**` and `docs/modding/asset-format/**`
(tests read their data, and build paths in them with `format!`) and every non-Markdown, non-picture file (`.txt`, `.tsv`,
`.json`) stay safety triggers. When unsure, widen: a new way for a test to open a doc that the four forms above miss must be
added to `doc_readers` (the cases are in `scripts/tests/test_scope.py` and `selfcheck.sh scope`).

The scope is printed as `scope: ...` at the top of `checks.txt`, on the `CHECKS:` line, and at the end of the `GATE:` line, e.g.
`scope: ob-studio, ob-studio-gui (affected) - game binary checks (selftest, prepare, shots, flows) skipped: no affected crate - parity skipped: no affected crate`
or `scope: all (Cargo.lock (manifest, lock file or build script))`. A gate with no affected parity crate does not build the
base or the candidate for the parity. `selfcheck.sh scope` has the cases (Studio only, a bottom crate, the safety triggers,
the env switch).

**What the scope saves (measured 2026-11-28).** One Studio-only change (a comment line in an `ob-studio` source
file, committed on a scratch branch) gated four times on this machine against the same base, `gate.sh OUT BASE
extreme` with `CHECKS=fast` through the shared gate queue, twice with its own scope (`ob-studio, ob-studio-gui
(affected)`) and twice with `CHECKS_SCOPE=all`, alternating. Wall time from the slot to the `GATE:` line; bytes the
gate wrote are its process tree's `write_bytes` (`/proc/PID/io` of the shell that reaped it: what reached the
block layer, RAM folders not counted); the disk delta is `/proc/diskstats` for the whole disk over the same time,
other units' builds and runs included, so it is an upper bound only.

| run | scope | wall | checks | build | tests (binaries) | the gate wrote | read | whole disk | load (median / max) |
|---|---|---|---|---|---|---|---|---|---|
| 1 | affected | 148 s | 147 s | 73 s | 736 (24), 46 s | 0.38 GB | 0.03 GB | 5.3 GB | 21 / 24 |
| 1 | all | 1449 s | 614 s | 1 s | 3442 (104), 538 s | 9.77 GB | 2.34 GB | 38.0 GB | 18 / 28 |
| 2 | affected | 29 s | 28 s | 0 s | 736 (24), 18 s | 0.15 GB | 0.24 GB | 0.7 GB | 18 / 18 |
| 2 | all | 1207 s | 551 s | 1 s | 3442 (104), 497 s | 9.77 GB | 1.24 GB | 29.4 GB | 8 / 15 |

So a Studio-only gate takes 0.5–2.5 minutes instead of 20–24 and writes 0.15–0.4 GB instead of 9.8 GB: about 10–40×
less time and 25–65× fewer bytes. The full run's extra time is the game's tests (about 9 minutes), the selftest,
prepare, the fast shots, the flows and the playthrough (about 1.3 minutes together), then the parity (about 10–14
minutes: the candidate's two release builds, the shots and dumps of both binaries and the rate gate); its writes
are mostly those builds and the parity's dumps. Both full runs found the base binary in the base cache (0 s); a run
without that hit adds about 4.5 minutes for the base build (the same change's first full run, stopped for a release
gate, missed the cache: 260 s). The first affected run built the Studio crates (73 s); the second found them built.

**What the scope saves for a simulation change (measured 2026-11-28).** A comment line in `ob-sim`'s `lib.rs` (no
behaviour change), same method as above: `gate.sh OUT BASE extreme`, `CHECKS=fast`, through the gate queue, once with
its own scope (`nfsu2, ob-audio, ob-launcher, ob-menus, ob-render, ob-sim, ob-studio, ob-studio-gui (affected)`) and
once with `CHECKS_SCOPE=all`; wall time from the process start (the queue wait was under a minute), bytes from the
process tree's `/proc/PID/io` `write_bytes`, the disk delta from `/proc/diskstats` for the whole disk (other work
included: an upper bound).

| run | scope | wall | checks | build | tests (binaries) | the gate wrote | read | whole disk | load at the end |
|---|---|---|---|---|---|---|---|---|---|
| 1 | affected | 2522 s | 1035 s | 127 s | 2806 (89), 693 s | 12.26 GB | 7.05 GB | 92.1 GB | 9 |
| 1 | all | 2145 s | 745 s | 77 s | 3494 (106), 614 s | 10.13 GB | 4.56 GB | 67.9 GB | 14 |

A simulation change saves nothing worth the name: the affected set is every crate above `ob-sim`, which is the game
library and with it all seven parity gates, the parity's two release builds and its dumps (the bulk of the time and
of the writes), so only about 20 % of the tests (2806 of 3494) and the shots of the other crates are left out. The
affected run was the slower one here: it missed the base cache (a 244 s base build; the full run hit it) and its
checks step ran 290 s longer, the machine being busier at that time. One pair of runs, so read it as "about the same
as a full run", not as a measured difference. The scope pays for changes that stay in the top crates (the Studio
case above); a change in a crate the game depends on costs the full gate.

## Self-test of the gates (`selfcheck.sh`)

`scripts/checks/selfcheck.sh OUTDIR [case]` (part of `checks.sh full`, or
`SELFCHECK=1`): about 6 minutes at load 20 (177 CPU s), no GPU, no game data. The game is replaced by
`selfcheck_stub.py` (writes PNGs, dump sets, bench JSON, WAVs, state hashes
and the adapter line; faults from a `faults` file next to it); the real
pixdiff compares. Every case must give the expected verdict (the count is on the
`SELFCHECK:` line):

| gate | must pass | must fail |
|---|---|---|
| perf.sh parity | identical stubs; a renamed target with `SHOT_BASE_MAP`; a dump set that differs once only (FLAKY, evidence kept) | dump set missing on new; zero dump sets; a set on new only; differing frame (images, window), also after a rerun; a once-only flake with `IMG_RERUN=0`; new or base side run rc 1; shot panic / missing PNG / different / rc; `SHOTS=` empty; a renamed target without the map, or different; WAV differs; state hash differs / missing / flow rc / flow panic; unknown gate |
| shot_renames.py | the gate's pick: a base target, an exact and a prefix rename, a target the base lacks left out | |
| perf.sh rate | rate-independent hashes; rate-dependent hashes or images give exit 3 under a policy that reports them | hashes or images depend on the rate (counted, exit 1); a jittered run ends short; a run fails; the self-test injection is missed |
| checks.sh | `shots` (DET=1), `fast` with two shots | `shots` without targets; shot panic / rc / nondeterministic / no PNG; empty or missing fast list; flow panic / rc; no NFSU2_ROOT |
| perf.sh bench | complete | a failed run |
| perfstat.py gate | complete A/A | a config missing in one arm; one rep missing; a truncated JSON |
| perfgate.sh run | A/A on stubs; without `PRESET_user` the two "max" configs skipped and named in the verdict | a failed bench; with `PRESET_user` a bench failing only in the "max" configs |
| halo.sh | in a tree without the private set and no `OB_PRIVATE`: exit 3 with the SKIP line naming the set | with the save in `$OB_PRIVATE` a failing bench (the check ran) |
| lavapipe.sh | llvmpipe adapter | hardware adapter; no adapter line; panic; (no ICD → rc 3) |
| matrix.sh | clean | panic line |
| wine_smoke.sh `--env-check` | the script as it is | copies of it whose windowed wrapper keeps `NFSU2_HEADLESS_ONLY`, keeps the caller's `DISPLAY` or `WAYLAND_DISPLAY` or names no `NFSU2_AUDIO_HOST=none`, whose headless runs do not set the guard, or whose Wine runs keep a Wine sound driver |

## Rate gate v2 (on by default, `RATE=strict`)

Rule: the game is never locked to 30 or 60 fps, and gameplay and look
are identical at 30, 60, 120 and 200 fps (reference: the original at a steady
60 fps). The gate runs
ONE binary against itself across display schedules; it is not base vs new.

**Run it:** `scripts/perf/perf.sh rate <outdir> <game>` (alone);
`scripts/checks/checks.sh full …` and `scripts/checks/gate.sh …` run it by
default (with `CHECKS=fast` the gate's parity runs it as its `rate` gate).
`RATE=strict` (the default) fails on any difference across rates; `RATE=1`
on a run that failed, a missed self-test, or a column / image class
`scripts/checks/rate-columns.txt` marks `fail` — since the final policy every
state column at every schedule (jitter included) and every image class, so
the two agree; `RATE=0` leaves the gate out. A jittered run that ends short
of the others counts (the runs end on a tick count). perf.sh rate's exit: 0
all identical, 1 hard (counted column or image class, failed run, missed
self-test), 3 only report-only differences. About 15–25 min on the loaded
machine (see the evidence file's last line).

**Evidence of a differing flow:** when a flow's state tables or WAVs differ across
schedules (or a run fails), `perf.sh rate` copies that flow's `.tsv` and `.wav` of every
schedule, the reference's included, to `rate-evidence/<flow>/` (`RATE_FLOW_EVIDENCE_DIR`;
the gate sets it to `<gate>/rate-evidence`, a plain `perf.sh rate OUT` uses `OUT/../rate-evidence`),
so a failure that does not reproduce can still be compared byte for byte.

**What it guarantees** (docs/original/uncapped-fps.md "Rate independence: what the
gate guarantees"): all 600 state cells (15 columns × 10 flows × 30 / 120 /
200 Hz and jitter) identical to 60 Hz; every offline mix byte-identical;
the racing bench's α = 0 frames identical to 60 Hz in the `orig`, `step` and
`hist` classes; the `taa` class (Extreme with TAA, a history over drawn
frames by nature) within mean |Δ| ≤ 2.5/255 per frame.

**Schedules** (`NFSU2_RATE`, `crates/ob-game-dev/src/dev/rate.rs`): `30 60 120 200`:
frames of exactly 1/hz s in 1/36 000 s units; the f32 interval handed to
`Game::advance` is compensated so the sum of intervals never falls behind the
exact time (the cadence sees the ticks at the integer schedule's frames;
`naive:<hz>` keeps the old uncompensated 1/hz, which shows the old drift). `jitter:<seed>`
(default `jitter:7`, `RATE_JITTER`): 4–40 ms frames plus a 120 ms stall every
4–6 s; hashes only. In a rate run the game's clock is its own (`Game::now`/
`seconds` on ticks; the harness pins no clock), the harness
keys every flow input on the world-update (tick) index (`rate::keyed`; the flows drive `ticks::Frames`, one tick at a time inside the drawn
frames, and queue their keys for that tick through the input queue,
`Game::input_at`, so an input or a check happens at its tick, also
in a frame that holds two; this is the default without `NFSU2_RATE` too), and runs each frame's draw-side state updates headless
(`rate::drawn`: HUD and menu layout, the mouse map's frame, the garage's
request, `frame_drawn`; `NFSU2_RATE_DRAW=<mask>` picks them). Without
`NFSU2_RATE` the flows run their 1/60 s frames (or `NFSU2_*_HZ`) through
the same tick driver, the benches as before.

**Flows** (`RATE_FLOWS`): `firstrace firstdrag postrace` (as before),
`menus` (main → Career and back → Options: Audio, Display → Quick Race:
Circuit, track, the car lot stepped three times, into the race),
`garage` (body-shop parts list stepped, Hydraulics with a level-2 part
pumping, Customize categories), `scenes` (the career's start scene, the dyno's
DynoEnter, stage 0's race start), `outrun` (the explore outrun flow),
the racing bench on each Quick Race mode (#1084: `racing-sprint`, `racing-drift`, `racing-streetx`, `racing-url`,
`racing-lapko`: `NFSU2_QR_MODE`, Lap KO with `NFSU2_QR_KO`; each about 17 s at five schedules plus the control; in the
gate), and in the full set (the nightly: `RATE_SET=full`, set by `checks.sh full`) also `racing-drag`,
`racing-url2` and `racing-lapko2` (the mode's second listed track, `NFSU2_QR_TRACK_INDEX=1`), `drive` (the career's
first sprint) and `explore-rain` / `explore-drizzle` (the explore bench with `NFSU2_RAIN_CLOCK` 162 / 150: a full shower
and one arriving; the rain's drops, splats and wind are in the `fx` column), benches `racing explore replay` (`RATE_SECS`, default 10 s of ticks at
every schedule: `NFSU2_RATE_TICKS`, the frame that would pass the last tick
cut to end on it; replay after 600 race frames). Each runs at every schedule plus a second run at the reference
(`ctl`): a column that differs run to run is marked `nd`.

**Columns** (`NFSU2_STATE_HASH`, `crates/ob-game-dev/src/dev/state_hash.rs`): the eight
legacy columns unchanged (`step dt all global player race rivals traffic`;
`global` keeps the drawn-frame counter, so the base-vs-new sim gate compares
old and new binaries as before), then `rate` (R / S / F: the cadence the state
picks next), `gsim` (globals without the frame counter: mode and menu kind,
every RNG stream reachable — game, race field, autopilot, traffic, encounters
and their field, particles —, game and world clocks, the update counter, cash,
the scene clock, the replay's playback), `clk` (`now`, `seconds`, the stepped
world time), `enc` (zone, encounters and outrun), `hud` (`Hud` and `HudState`),
`fe` (the front end's remembered state and hovers, the icon menu's opening,
the garage FE), `fx` (particles by key, life and position; the rain: RNG,
drops, splats, wind), `vis` (overbright level, nitrous blur and camera
velocity, tint, fog, horizon fog, flare blink, screen flash), `envf` (the
env cube's per-tick schedule: the tick's schedule index, the faces due at
it and the eye they are rendered from; not the drawn-frame counter) and `aud` (what has been posted
to the mixer: voices started, each live voice's source, handle, gain, pitch,
pan and send). The last column, `root`, is the root hash (`ob_world::state_hash`: the run file's `H` root, `ob.run/1.5`, runs.md), over the world's parts only, the same definition a bare `ob_world::World` gives; its parts are in the columns above, so it adds nothing the rate gate does not already count (`root` is `fail` across rates, `report` in the sim gate: an older base binary does not print it). `hashdiff.py` (the sim gate) matches columns by name, compares
the common ones and says which only one side prints; the policy file's
`parity` field: legacy columns `fail`, v2 columns `report`. `clk` also holds
the GameClock (tick, package clock, real-time clock, sim clock, world
counter); it and `fe` do not read the wall clock.

**Images**: the racing bench at the numeric rates dumps its α = 0 frames at
ticks ≡ 0 (mod 6) from the schedule's start (`NFSU2_RATE_DUMP`); `rateimg.py`
compares them by tick against 60 Hz for `orig` (Original), `step`
(Extreme with Anti-Aliasing 5 and no volumetric fog), `hist` (Extreme) and
`trail0` (`step` with Light Trails off: no 60 Hz frame is drawn between the
ticks of a 30 Hz frame, so the tick-stepped effects, the light probes' bakes
among them, step both ticks in one frame), each AE 0, and `taa` (Extreme with TAA: mean |Δ| ≤ `TAA_MEAN`/255 per frame,
default 2.5; p99.9 is not measured, pixdiff gives no histogram, the max
channel diff is reported). `images@CLASS fail` in `rate-columns.txt` makes a
difference (for `taa`: one over its bound) a hard failure of the rate gate;
all five count. Byte-identical frames are identical without decoding; only pairs whose files differ go to pixdiff, and a tick pixdiff calls different is decoded once more by `rateimg.py` itself: when that decode finds the pixels the same, the tick still counts, but the line says "decoders disagree" (a tool or machine fault, not a rate difference) and the evidence line gives the files' hashes from before pixdiff and after. **Audio**: each run's offline mix (`NFSU2_AUDIO_WAV`,
rendered per tick after the tick's sounds: each tick its real-time
length, 800 frames a RACE tick and 1600 a SCENE tick at 48 kHz, flows and
benches alike, docs/original/uncapped-fps.md "Audio on ticks"; before: pumped per world update; the bench pumps 800 / 1600 samples per tick in a rate
run) compared byte for byte (`ratewav.py`). **Self-test**:
`NFSU2_RATE_SELFTEST=<tick>` (harness only) draws once from the game's RNG per
drawn frame from that tick; firstrace at 60 and 120 Hz with it must show a
column differing earlier than without it, at or after the tick, else `FAIL:
RATE SELF-TEST: MISSED`. `selfcheck.sh` has the stub cases (identical,
rate-dependent, report-only exit 3, run fails, self-test missed).

**Output**: `<outdir>/rate.txt`: per flow one line (steps and digest per
schedule, the control, per rate the identical columns and each differing
column's first tick), its WAV line, the image lines, the self-test line, the
table (`ratetable.py`: flow × rate × column, `=` identical, a number = first
differing tick, `end@N`, `nd…`) with the identical cells per rate and in
total — the number later units move — and `RATE: PASS|DIFFERENCES|FAIL`.

**Baseline (2026-11-12, `docs/evidence/checks/rate-2026-11-12.txt`; 334 s on
the loaded machine; exit 3 = report-only differences; self-test caught at
gsim@300):** identical cells **236 of 600** (30 Hz 14/150, 120 Hz 110/150,
200 Hz 101/150, jitter 11/150). In short:
- 30 Hz and jitter differ in the sim columns from the first frame ≥ 25 ms
  (tick 180 race scene, 593 racing, 1201 explore) and run fewer ticks.
- 120 / 200 Hz: `player race rivals traffic gsim fx enc` identical in every
  flow but `menus` (the front end without a world ticks per drawn frame,
  so `dt`/`clk` differ from tick 0 and the race it starts from tick 1004);
  `envf` differs everywhere (env-face counter per draw); `hud` in the
  races from the first HUD tick (the HUD is stepped in the draw); `vis` in
  the benches from their first drawn frame (tint/fog/overbright per
  draw); `clk` at 200 Hz (the frame that runs tick n starts later than n/60 s:
  wall-clock FE time); `fe` in `garage` at 1080 (F4–F7) and `menus` at 60.
- `aud` differs run to run at 60 Hz in firstrace, firstdrag, scenes, racing,
  replay (`nd`; control) — an open determinism finding — and by
  rate in menus/garage from tick 1–2 and outrun from 193.
  **With the audio clock** `aud` is identical run to run in every flow (five 60 Hz
  runs each) and is no longer excluded from the self-test (`RATE_ND`); the
  causes and the audio clock: docs/original/uncapped-fps.md "Audio on ticks". What
  still differs at 120/200 Hz are sounds posted from the draw: the garage
  request's turn and part sounds (`garage_request`). **With the HUD on the tick**
  the HUD updates on the tick and its sounds go out with the tick's audio:
  `hud` is identical to 60 Hz in every flow wherever the sim is, `aud` in
  explore and outrun at 120/200 Hz (rate-columns.txt counts them;
  docs/original/uncapped-fps.md "HUD on ticks"; evidence rate-2026-11-12-u4.txt).
- Images: no α = 0 frame at 30 Hz; 120/200 Hz every frame differs
  (Original and step: max diff 181–249); 60 vs 60 differs in some frames too
  (see the evidence line `ctl`).
- WAVs: identical only in some flows at 120/200 Hz; see the `wav` lines.

**Bisected:** firstdrag ≥ 120 Hz from step 1909 (2026-11-11
baseline, binary 2f1e2af): the harness, not the game. That flow's bot counted
its shift and steer waits per drawn frame (`shift_wait -= dt`,
`steer_hold -= dt` each frame), so at 120/200 Hz a steer key was released a
world tick off the 60 Hz run's; the first state to differ was the player's car
(`player`, then `race`). Fixed by the drag check (10d7a13: race-clock deadlines, one
decision per world update), already in this base: firstdrag at 60/120 Hz is
identical over all 4576 steps without `NFSU2_RATE` and in every sim column
with it. postrace from step 0: also the harness: its Enter that skips the
start scene was keyed on the drawn-frame count (`frame > 2`); the scene ticks
at 1/30 s, so at 60 Hz the 3rd frame boundary falls after tick 0, at 120/200 Hz
before any tick (25 / 15 ms < 33.3 ms) and at 30 Hz after tick 2 — the scene
was skipped at a different tick (step 0 at 120/200, step 1 at 30). With the
tick-keyed input of a rate run postrace is identical at 120/200 Hz in every
sim column. No production code is involved in either; a later harness change (to the
cadence) makes tick keying the default for the flows outside rate runs.

### Base binary cache

`gate.sh` builds the base tree and the new tree with the shipped release profile and compares their output. Units
gated against the same base commit would build the same base binaries again and again (thin LTO, codegen-units 1: the
compile cache barely helps). With `GATE_BASE_CACHE=<dir>` (machine-local: set it in `scripts/local.env`) the base's
`game` and `pixdiff` are built once per key and reused (`scripts/checks/base_cache.sh`):

- **Key**: the sha256 of the base commit's git tree (every file the build can read, `Cargo.lock` included, also
  listed on its own), `perf.sh`'s build step (`harness_features` and `cmd_build`: profile, binaries, features, the
  variables it unsets), `rustc -vV` (version, commit, LLVM, host target), `cargo -V`, the C linker's version, the cargo
  configuration outside the tree, and the build environment `perf.sh build` leaves (`CARGO_*`, `RUST*`, `CC`/`CXX`/`AR`,
  `*FLAGS`, `PKG_CONFIG*`; not the target dir, job count, compiler wrapper, the fast-build overrides it unsets or
  runtime-only variables). The inputs are kept in `OUTDIR/base-key.txt`. The binaries embed the folder they were built
  in; that path is left out of the key on purpose: the gate names the private set itself (`OB_PRIVATE`), so a base
  built in another gate's folder behaves the same.
- **Hit**: the entry (`<dir>/<key>/`: the files, read only, and `MANIFEST`, their sha256s) is hard-linked (or copied)
  into `OUTDIR/a` and every sha256 is checked there. A missing file, a missing manifest or a mismatch is reported, the
  entry dropped and the base rebuilt: a broken entry is never used.
- **Miss**: the base is built as without the cache, then stored through a temporary folder that is renamed into place
  only when complete. One lock per key (`flock`): a second gate missing the same key waits for the first one's build
  and then hits instead of building it too.
- **Bound**: after a store only the `GATE_BASE_CACHE_KEEP` (default 10) most recently used entries stay; an entry in use
  (its key locked) is never removed.
- A base that is a folder, not a commit, never uses the cache (its content has no stable name).

The gate log says which: `gate: base build: cache hit <key> (N s)`, `gate: base build: cache miss <key> (N s)` (with
`(bad entry: …)` when an entry was dropped), or `gate: base build: miss, no cache (…)`; a hit that waited for another
gate's build of the same key says `(waited N s for another gate's build of it)` (a hit alone takes well under a
second). The self-test's
`base-cache-*` case covers hit, miss, a corrupt entry, a missing file and manifest, a failed build, two gates missing
one key at once, the bound and the key's inputs.

The other builds in a gate are of the new tree (the checks' build, the new binary, the asset layer's import tool with
`ASSET_LAYER=1`), which differ from gate to gate, so they are not cached here.

## Studio shots (`studio_shots.sh`)

Studio (`overbright-studio`, docs/modding/studio.md) draws its whole window off-screen with `--shot`; its World and
Races workspaces are the map editor (docs/modding/map-editor.md). This step runs it on three screens at the sizes of
the resolution matrix (`resolutions.py`'s `MATRIX`; `STUDIO_SET=family`: its `FAMILY_SET`) plus `2560x1440@1.5` and
`3840x2160@2` (display scales; `STUDIO_SCALES`): `start` (Home, no map mod open), `props_3d` (a map mod made by the
script, with no edits, open on the city in World, the 3D view, the prop browser below) and `races_map` (the same mod
in Races). Every run starts with no display variable at all (`DISPLAY`, `WAYLAND_DISPLAY` unset), so a Studio that
tried to open a window would fail; each cell has its own data, cache and maps folders under the output dir.
A cell passes when the run exits 0, its log has no panic / validation-error line, the PNG has exactly the asked
pixel size, the image is not one flat colour (grey standard deviation ≥ `STUDIO_MIN_STD`, 0.02), the log says
`studio layout: fits` (Studio checks its own window after the last frame; otherwise it logs `studio layout: clipped:
…` and the cell fails) and, on the two world screens, the middle 30 % of the window (the view) is not flat either and
the log says `editor layout: toolbar fits` (the map editor's toolbar after the last frame: no item cut off at the
window's edge or on top of another; otherwise it logs `editor layout: toolbar clipped: …` with the items, and the
cell fails). A `--shot` runs on a fixed clock (no frame time in the status bar, the view's animations at a fixed
time), so the first world cell is drawn a second time and must give the same picture pixel for pixel
(`STUDIO_REPEAT=0` skips this; a `repeat` line in results.txt). Sizes whose window in points (size ÷
scale) is below Studio's smallest window, 960×600, are listed as `n/a` and not run (640×480 and 800×600 of
the matrix). `checks.sh full` runs the family set (a failing cell fails the set); `STUDIO_SHOTS=1` adds it to
fast, `STUDIO_SHOTS=off` leaves it out. The whole matrix (75 cells) took about 2.5 minutes here at `JOBS=2`.
Last line `STUDIO_SHOTS: N cells, P pass, F fail; K sizes under the smallest window (S s)`. selfcheck.sh runs it
on the stand-in Studio (`selfcheck_stub.py` under Studio's name): a good run passes; a failing exit, a panic
line, no PNG, a wrong size, a flat image, a flat view, a clipped toolbar, a clipped Studio layout, a picture that differs between two runs,
an unknown screen, a missing binary and a copy of the script that keeps `DISPLAY` must each fail.

## Wine smoke (`wine_smoke.sh`, 2026-11-12)

The Windows build (`x86_64-pc-windows-gnu`, the developer harness) under Wine on the reference desktop, headless:
a private Xvfb (`-displayfd`, or `WINE_DISPLAY=<n>`), a fresh private `WINEPREFIX` under the output dir (never
`~/.wine`, never the original-game prefix) pinned to the x11 driver right after `wineboot`; every Wine process
(`winepath` included) gets `DISPLAY` = that Xvfb, no `WAYLAND_DISPLAY` / `XDG_SESSION_TYPE` and
`XDG_RUNTIME_DIR=<outdir>/xdg`; at the end only that prefix's wineserver (`wineserver -k` with its `WINEPREFIX`)
and our Xvfb (by PID) are stopped.
- Wine's kill after a program's exit: once a Windows program has closed its wineserver connection on its way
  out, the server sends its Unix process SIGKILL if it is still there about half a second later
  (`server/process.c`, `process_sigkill`). On a busy machine the C library's exit handlers (the Vulkan driver's)
  can take that long, and a program that did all its work and exited with 0 came back as rc 137 (its shot written,
  0 pixels off). `scripts/checks/wine_exit_note.c` (built with `cc` into the output dir and preloaded into every
  headless run) writes the status `exit()` was given before it carries on; rc 137 with the program's own note
  counts as that status and is listed in a `wine_exit_kills:` line, rc 137 without one (killed before it exited)
  stays a failure. Without `cc` the runs go as before (`exit notes: off`). `--env-check` proves both cases.
- No sound output: `checks.sh` exports `NFSU2_AUDIO_HOST=none` for everything it starts (the game finds no sound
  host, so it opens no device; its captures use the offline mixer and `NFSU2_AUDIO_WAV` files) and
  `NFSU2_AUDIO_SINK_LOG=<outdir>/audio-sinks.log`: the game's device path adds a line to that file for every output
  it opens. The step "no sound output" at the end fails the set when the file has a line ("sound output opened").
  `selfcheck.sh` proves both sides (`checks-shots-sink-host-none`, `checks-shots-sink-opened`).
- `NFSU2_HEADLESS_ONLY`: `checks.sh` exports it for everything it starts, and Wine hands the Unix environment to
  the Windows program, so the windowed steps (`w_window`, `l_play`) drop it (one wrapper, only with our own
  display set); every other Wine run sets it itself (stand-alone runs too), and the Linux reference shots do.
- Never heard: the prefix has no sound driver (`HKCU\Software\Wine\Drivers` `Audio` empty, set right after the
  first boot; Wine's ALSA driver opens the machine's sound cards directly, which a private `XDG_RUNTIME_DIR` does
  not stop), and the windowed steps start the game with `NFSU2_AUDIO_HOST=none` (no sound device is opened).
  They also set `NFSU2_KEEP_RUNNING=1`: nobody focuses their window, and In the background's native Pause
  would stop the game (docs/original/focus-loss.md). The other windowed scripts (`*_xtest.sh`,
  `dyno_xvfb.sh`) set it too.
  `w_window` and `l_play` fail when their logs say a device was opened (`audio: … output at`, an ALSA message);
  `--env-check` proves the wrapper carries the switch. The launcher's fresh-machine test starts its game the
  same way and fails on the same line.

- The exe: `WINE_EXE=<game.exe>`, else built by `scripts/release/container/build.sh --windows --dev-harness
  --fast` into `WINE_BUILD` (default `$CARGO_TARGET_DIR/<smoke build dir>`; a cold one compiles every crate for Windows, a warm one took ~3–4 min here).
  `WINE_DXC_DIR=<dir with dxcompiler.dll [dxil.dll]>` copies DXC next to it (not shipped in the tree,
  docs/playing/platform-windows.md).
- Steps (one line each in `<outdir>/wine_smoke.txt`): `harness` (`--dev-harness`), `version`, `check_game`
  (the game as a `Z:\` path), `selftest` (Vulkan), `vk_<t>` for `WINE_SHOTS` (default `main explore race qrcars
  career`: exit 0, a Vulkan `GPU adapter:` line, the image vs Linux's within the tolerance), `vk_fallback`
  (`explore` with `NFSU2_GPU_DROP=multiview,pipeline_cache`, the features DX12 lacks: the fallbacks' log line
  and the image vs Linux's with the same drop), `dx12_main` (`WGPU_BACKEND=dx12`, Wine's vkd3d; `WINE_DX12=0`
  skips it), `shops` (`--bench shops 12`: the body shop's list, the list stepped through with each previewed car
  built on a thread as in the window, the paint shop and the doors' decals; no screen's resident memory may grow
  over `WINE_SHOPS_MAX_MB`, default 4, MB a second: the Windows build's allocator once kept each ended thread's
  heap, `src/allocator.rs` "thread_end"). Every log is grepped for panic / validation-error lines.
- The private set: `OB_PRIVATE` (else the repository) is handed to every Wine run as Wine sees it (`Z:\…`); a
  Windows harness built in the container with the set otherwise looks for it under the container's `/src`
  and fails (the harness builds the path from its parts, so the message has one kind of separator).
- The launcher (`overbright.exe` beside the build's programs, `WINE_LAUNCHER=` to name one; skipped without):
  `l_render_<s>` (the Mods page, its HUD states, the HUD mod browser, the first-run screen vs the Linux
  launcher's renders), `l_list` (`--list-folder` of a folder with accents as a drive-letter path over 300
  characters, whatever the output dir's length: past MAX_PATH), `l_hud` (`--add-hud-mod` with the stand-in of scripts/checks/hud_mod_standin.py: the 7-Zip file
  chosen, its extracted folder and the map ZIP beside it used, 710 PNGs in the data folder), `l_tpf`
  (`--add-packages` with a package made for another game: its result line), `l_start`
  (tests/launcher_start.sh under Wine: the failure screen after a crashing start, launcher.log, a panic in the window reported with exit code 101), `l_mouse`
  (tests/launcher_mouse.sh under Wine: the folder browser, This PC and the drives, a game folder and a package
  by the mouse alone, docs/launcher.md "The mouse"), `l_play` (the launcher with
  "Start the game directly" starts `game.exe` beside it: the game's log reaches the title screen), `l_update`
  (the updater against a fake newer release on 127.0.0.1, scripts/checks/update_fake_release.py, with the build's
  developer-harness launcher `overbright.exe` beside `game.exe` and its `--update-test` steps: find, download, checksum, unpack beside the running
  old folder, old kept until the new has started once, removed after, the way back, a wrong checksum refused;
  `WINE_ONLY=update` runs only this step).
- Studio (`overbright-studio.exe` beside the build's programs, `WINE_STUDIO=` to name one; a build made here must
  have it, with `WINE_EXE` and none found it is skipped; `LINUX_STUDIO` draws the references; its World and Races
  workspaces are the map editor): `s_start` (`--shot` on Home with no map mod open, 1280×720), `s_props` (a map mod
  made here open on the city in World, the 3D view: the world loaded and drawn under Wine, 1280×720) and `s_races`
  (the same mod in Races on the 2D map, 1600×960 at display scale 1.5): each exits 0, writes a PNG of the asked
  size, and `s_start` and `s_races` match the Linux Studio's shot with the same arguments within the tolerance
  (both sides name their maps folder relatively, so Home prints the same text). The 3D view is not the same run to
  run even on Linux (the world's streaming: a few hundred to a few thousand pixels between two Linux runs), so
  `s_props` only reports its comparison and instead needs the view in the middle of the window not to be one flat
  colour. `--selfcheck` adds Studio cut to 64 KiB (`s_start`) and a good Studio's `s_start` compared with `s_races`'s
  image.
- `w_window`: the game in its window on the Xvfb (no flags, Vulkan through Mesa's software present), reading the
  monitor and its modes and reaching the title screen (Enter skips the boot movies).
- `w_link`: Studio's link under Wine. `game.exe --simulate-world --studio-link <folder>` runs headless on a map mod made
  by the step; the step writes `command.txt` as Studio does (through a temporary file and a rename) and reads `game.txt`
  and `loaded.txt`: a probe is answered, the opt-in "what did the game load" question (`op=loaded`) is answered with the
  mod's name, and a stop ends the run, with no panic line. The link is plain files (no pipe, no socket), so what Wine
  can break is the rename and the file times. Where Wine's GPU path fails on the host (the Vulkan submission error), the
  step reports that as its failure like the other Wine steps: report-only in the gate.
- Drive-letter paths: `winepath -w` cuts its answer at MAX_PATH (Wine 11: a 282-character folder came back as its
  first 257 characters, a folder that does not exist); a path outside the prefix's `drive_c` is built as `Z:` plus
  the path with backslashes instead whenever winepath's answer is a cut-off start of it.
- Reference images: `WINE_REF=<dir>` (checks.sh passes its own `shots/`, same clock and isolation), else the
  Linux game (second argument) shoots them.
- Tolerance (`pixdiff --max-pixels $WINE_TOL_PIXELS --max-diff $WINE_TOL_DIFF`, default 64 pixels, channel
  diff 4). Measured: winevulkan on the host's RADV gives **byte-identical** images to the Linux build (0 pixels
  in all 6 Vulkan shots, two separate runs, 1280×960); same naga SPIR-V, same driver. The margin only covers the
  known run-to-run quirk of the Linux gate (1–4 pixels, channel diff 1); anything larger is a real difference.
  DX12 has no measured tolerance (it does not render here).
- DX12 here: the device opens on vkd3d, but Wine's FXC (d3dcompiler_47 on vkd3d-shader) rejects every shader
  with a sampler (`E5017 … Shader model 5.1+ resource array`; wgpu 30 binds samplers through an SM 5.1 heap),
  and a compile error is fatal in wgpu. Without DXC that is recorded as **XFAIL** (counted as passed);
  any other DX12 outcome that is not a match is a failure.
- `--selfcheck`: the exe cut to 64 KiB (`harness`, `version`, `selftest`, `vk_broken_exe`, `dx12_main` must fail),
  a folder that is not the game (`check_game`), main compared with race's image (`vk_wrong_ref`), a log with a
  planted panic line (`panic_grep`): `WINE_SMOKE_SELFCHECK: PASS` only when every one failed.
- `--env-check` (no Wine, no Xvfb, no game; in `selfcheck.sh`): with `NFSU2_HEADLESS_ONLY`, `DISPLAY=:0` and
  `WAYLAND_DISPLAY` set as checks.sh and the desktop leave them, `w_window` and `l_play` run their own code with a
  stand-in `wine` (it writes the environment the program gets and refuses the window under the guard, as the game
  does) on a display name no X server has, and one headless run starts without the guard inherited: the windowed
  steps must reach the stand-in's title screen, every run must see only our display and runtime folder, the
  headless run must carry the guard. No `NFSU2_AUDIO_HOST` is inherited there (checks.sh's own value would hide a
  wrapper that drops it): the windowed runs must name `NFSU2_AUDIO_HOST=none` themselves, and every run must carry
  Wine's sound drivers (ALSA, PulseAudio, OSS, CoreAudio) switched off in `WINEDLLOVERRIDES`.
  `WINE_SMOKE_ENVCHECK: PASS|FAIL`.
- Exit 0 pass, 1 fail, 3 skip; last line `WINE_SMOKE: PASS|FAIL (…)|SKIP (…) (N s)`.

What it does **not** prove: real Windows drivers (NVIDIA/AMD/Intel Vulkan ICDs, real D3D12 drivers) — under
Wine the host's Mesa driver renders; DX12 rendering at all, and real FXC/DXC behaviour; NTFS and Windows file
semantics (mapped-file replace, sharing violations, antivirus, OneDrive, MAX_PATH, non-ASCII user names);
audio devices (WASAPI, device switching); gamepads and wheels (WGI/XInput/DirectInput); frame pacing and timer
resolution (Wine's `Sleep`/`timeBeginPeriod` are not Windows'); exclusive full screen, Alt+Tab, DPI scaling and
multi-monitor (the shots are offscreen); the window icon and manifest as Explorer shows them; SmartScreen /
Defender on an unsigned exe; performance. Those stay on the tester checklist (real machines).


## The test city (`ob-testcity`, #92)

A small world made entirely from our own generated data (`crates/ob-testcity`: boxes, planes, patterned textures,
`TC_` names; GPL-3.0-or-later like the rest, nothing derived from the original's files, no input file read), written in
the original's chunk layouts so the engine's readers run on it unchanged. Slice 1 writes the world: `TRACKS/L4RA.BUN` and
`TRACKS/STREAML4RA.BUN` (four stream sections, a ring road, 70 buildings, lamp posts, a fence, collision floors and
walls). `crates/ob-assets/tests/test_city.rs` writes it into a scratch folder with no game file in reach, loads it with
`World::parse`, and checks the sections, visibility, placements, textures, floor height and wall hits; the generated bytes
are pinned by a digest (`TESTCITY_PRINT=1` prints it). The crate is a dev-dependency only: the game, the launcher and the
release never contain or need it, and with no generated folder nothing changes. Slice 2 adds the roads, the AI route and the start grid of one circuit
(`TRACKS/ROUTESL4RA/Paths4001.bin`, `Routes4001F.bin`, `TrackPosMarkersAll.bin`: a rounded-square ring of 1.2 km with a loop
checkpoint list, a reset zone, eight grid slots, start, finish and split markers) and the AI's shared numbers
(`ob_testcity::ai`, the tuning, rating bounds and class curves in `GlobalB`'s chunk layouts). `crates/ob-asset-format/tests/test_city_routes.rs`
decodes every chunk with the roads kinds and pins the bytes by a digest; `crates/ob-world/tests/test_city_lap.rs` loads the
route with `load_route` and `AiRoutes::load`, seats the AI driver (`Autopilot`) on the grid and runs two laps headless; it
finishes in 4781 ticks on the road, and the finish time's bits are pinned (`TESTCITY_PRINT=1` prints them). The lap uses the public
check's synthetic car with its tyre grip raised to what the AI's corner speeds assume; the generated car of slice 3 replaces it.
Slice 4 adds the reverse direction, free roam with traffic and barriers. The routes folder also holds `Routes4001B.bin` (the same road with its
points in reverse order), the backward markers (grid, start and finish line), and `RoutesFreeRoam.bin` / `PathsFreeRoam.bin`
(the road with its points open to the traffic fill); the generated car's table record is a traffic model. The world gets concrete
barriers (collision walls and boxes) beside both edges of the ring road. `crates/ob-world/tests/test_city_reverse.rs` runs the AI two
laps clockwise; `test_city_traffic.rs` runs free roam with the free-roam traffic on the generated car (`World::from_roam`) with the player at
full throttle into the outer barrier: the car stops at it, the traffic stays on the road. Both run at 30, 60, 120 and 200 drawn frames a
second and compare the end state bit for bit. `crates/ob-world/tests/common` is their shared set-up.

Slice 5 makes the game binary start on the generated folder alone (`ob_testcity::shared`, `hud`; `cargo run -p ob-testcity --example gen -- DIR`
writes it). The folder now also holds the files the game's start reads: `OVERBRIGHT_TESTSET.txt` (the marker), `GLOBAL/GlobalB.lzc` (the
`GLOBALB.BUN` chunks stored in a JDLZ block), the career tables in `GLOBALB.BUN` (one two-lap circuit event with one rival, its track record, the
AI's numbers, one light material, one rival preset ride), `LANGUAGES/English.bin` (four labels), and the front end's, the HUD's and the fonts' bundles.
A folder with the marker is checked by `qol::setup::check` for the files being there and not for the original's sizes and hashes; a folder
without it is checked as before. With the marker the game, started as a window, skips the boot screens and the menus and starts on the grid of
the set's one event with its one car as a race outside the career (`Game::start_test_set`; nothing is saved). Native play on an original install
is unchanged: no marker, no other branch.

Placeholders, as the set has no art of the original: the front end has no screens (no menus, no loading screen, no movies; the game starts
in the race), the HUD is one package of our own (`HUD_SingleRace`: the speed and its unit, the gear, a ring with the rpm needle, lap, lap and best
times, race time, place and the start countdown, in a 5 by 7 pixel font drawn in `ob_testcity::hud`), there is no sky (the sky is the clear
colour), no sound bank (the game's sounds stay silent, as for a folder without them), no start scene, no minimap and no sun or weather data. The
world's textures are made half as bright as they look, since the world shader brightens them. The car, the city and the AI route are slice
1 to 4's.

`scripts/checks/test_set.sh` (a step of `checks.sh`, fast and full; `--shot testset` and `testset_lap` are the harness's targets, left out of the
shot set) generates a set into the run's output folder and checks its size, then runs the game on it with the player's folders masked and
the original's folder (when `NFSU2_ROOT` names one) replaced by an empty one in the run's mount namespace: two laps on the autopilot to the
player's finish at 30, 60, 120 and 200 drawn frames a second, one result line (ticks, finish time, the car's position bits, the state hashes of the
player, the race, the rival and the traffic) that must be the same at all four, and three pictures (the grid, the first lap, the second lap) that
must not be empty. `crates/ob-assets/tests/test_city.rs` also loads the set's front end and checks the folder check on it. The stray-opens and
original-readers lints see no new direct open and no new reader. The public check runs on the set too (the rest of the issue): `crates/ob-world/tests/public_check_city.rs` has the AI drive one
lap of the generated circuit to the finish with no window, no GPU, no game file and no maintainer-only file, and pins the digest of
the state hash and the root hash after every tick; `public_check.sh` and `.github/workflows/public-check.yml` run it on the city the
`gen` example wrote (the section "The public determinism check" below), so a contributor's clone proves a drivable race, not only the flat floor.
