# Environment checks and order audits for the simulation

A tick must give the same bits on every PC. Beyond the math itself (the same-everywhere functions of
the online foundation), five things about a PC's setup could still change a result. Each has a check.

| What | The rule | The check |
|---|---|---|
| Floating-point control state (flush-to-zero, denormals-are-zero, rounding mode) | Set to the default once when a thread that runs ticks starts (`ob_core::float_env::set_default`, called first in the game's `main`). Never changed from Rust during a tick. | `Session::step` calls `float_env::assert_tick()` first: it panics, naming the differing bits, when the state is not the default. On in debug builds; in release builds with `NFSU2_FLOAT_ENV_CHECK=1`, which `checks.sh` and `gate.sh` set. |
| Rust toolchain | The release is built with one exact rustc, from checksummed archives (`scripts/release/container/Containerfile*`: `ARG RUST_VERSION=x.y.z` and the `SHA_*` lines). | `determinism.sh pin`: fails when a Containerfile is missing, the version is not one exact release, a checksum is missing or malformed, the two files differ, or Rust is installed another way. There is no `rust-toolchain.toml`: it would make a developer's rustup download another toolchain. |
| Hash-map order | Iteration over a `HashMap` / `HashSet` (including `FxHashMap`) in the simulation never lets its order reach a result: sort afterwards, use a `BTreeMap`, or the result is order-free (a count, a sum of equal steps, a minimum). | `determinism.sh maps`: clippy's `disallowed_methods` (`clippy.toml`) with `#![deny]` at the root of the simulation (`ob-sim`, the world's module, the game's `sim` and `update`) and of the dev harness code whose output is compared between runs (`dev/shot`, `dev/flow`, `dev/parity.rs`, `dev/state_hash.rs`, `dev/traffic_tap.rs`, `dev/testset.rs`, `dev/playthrough.rs`). The lint runs with `--features nfsu2/dev-harness`, or the harness is not compiled and not linted. Every audited site has `#[allow(clippy::disallowed_methods, reason = "...")]`. `for x in &map` is not caught by the lint: read those by hand when a map is added. |
| Folder listing order | Code that loads data calls `ob_core::dir_order::read_dir`, never `std::fs::read_dir`, and does not depend on the order: it sorts, or takes the exact spelling else the smallest name (`dir_order::find_ci`). Names are folded with ASCII rules only. | `determinism.sh dirs` (a direct call fails; the two hardware probes are listed). `NFSU2_DIR_ORDER=reverse` or `shuffle:<seed>` makes every listing come in that order; the test `world::order_tests` loads a track under five orders from a folder with decoys in other case and compares the hashes of everything the world saves. |
| Wall clock | No `Instant::now`, `SystemTime`, `.elapsed()` in the simulation: a tick reads the tick clocks (`ob_core::game_clock`). | `determinism.sh clock`, scope in `scripts/checks/determinism-scope.txt` (the controller devices and the latency probe are input, not simulation), fine hits in `determinism-allow.txt`. |

`checks.sh` (fast and full) runs the four scripts as steps `det_clock`, `det_dirs`, `det_pin` and `det_maps`; the
gates' self-test (`selfcheck.sh`) plants a failure for each. The unit tests: `ob-core`'s `float_env` (foreign code
changes flush-to-zero, denormals-are-zero and rounding in a thread of its own; the check fires; `set_default`
repairs it) and `dir_order`, and the game's `float_env_tick` (a real tick stops when the state was changed).

Adding a new simulation thread (the world crate, a server): call `float_env::set_default()` as its first line and
`float_env::assert_tick()` at the start of each of its ticks.

The math functions themselves are `ob_core::detmath` (#700), used by every simulation crate since #701 (lint
`scripts/checks/detmath.sh`; the one rebase it took: checks.md, "The same-everywhere math rebase"). Not covered
here: the cross-build gate (#704, checks.md "Cross-build determinism gate"), the snapshot gate and the public check (checks.md, "The determinism gates"). The player-facing summary is [Same result on any PC](../playing/determinism.md).
