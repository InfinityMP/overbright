# rav1d 1.1.0 with three changes

This is rav1d 1.1.0 as published on crates.io (<https://github.com/memorysafety/rav1d>, BSD-2-Clause: `COPYING`), used
through `[patch.crates-io]` in the workspace's `Cargo.toml` and in `fuzz/Cargo.toml`. The ARM assembly (`src/arm`) and the
packaging files that only the upstream build uses are left out; nothing else is removed, and the x86 assembly stays for the
`av1-asm` feature.

**Why.** Overbright plays AV1 movies that a mod pack brings, which is another person's file. A damaged stream makes rav1d 1.1.0
panic (found by cutting and damaging test movies: `decode.rs`, the error path `on_error` unwraps a frame header that a
failing frame has already dropped). rav1d's C entry points are `extern "C"`, which cannot unwind, so the panic aborts the
whole process: a broken movie would close the game.

**The changes** (each marked "Overbright patch"):

1. `src/decode.rs`, `on_error`: a missing frame header is not unwrapped.
2. `src/lib.rs`, `dav1d_open`, `dav1d_send_data` and `dav1d_get_picture`: the body runs under `catch_unwind`; a panic is counted
   in the new `CAUGHT_PANICS` and comes back as the error `EINVAL`.
3. `src/lib.rs`, the worker threads: a panic in a worker is caught and counted so it cannot take the process down (the
   frame it was on never completes, and Overbright's player stops a movie whose decoder does not return within ten seconds
   (`STALL_LIMIT` in `crates/ob-assets/src/media/player.rs`); the game then plays the original movie).

**When rav1d is updated:** if the new version has these fixes (an error path that does not panic; panics caught at the C
boundary), delete this folder and the `[patch.crates-io]` and `exclude` entries. Otherwise copy the new rav1d here and make
the changes again. The tests `damaged_movies_never_panic_or_hang` and `a_damaged_stream_is_an_error` (crates/ob-assets,
`media/player/tests.rs`, `media/av1/tests.rs`) fail with the abort without them.
