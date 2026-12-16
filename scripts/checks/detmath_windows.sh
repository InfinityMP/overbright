#!/bin/bash
# detmath_windows.sh [OUTDIR]: the detmath bit-pattern vectors (crates/ob-core/tests/detmath.rs) on the Windows
# build under Wine (issue #700; docs/developing/checks.md "Detmath"). The real detmath.rs and the real test are
# compiled into a small shim package named ob-core (only `libm` as a dependency, vendored from the local crate
# cache, so no network) with x86_64-pc-windows-gnu in the release build image (podman), then run with Wine in a
# private prefix. Prints "DETMATH_WINDOWS: ok" when the digests match the ones pinned in the test; exit 1 on a
# mismatch or a failed step, 77 when podman or wine is missing (skipped).
HERE=$(cd "$(dirname "$0")" && pwd)
REPO=$(cd "$HERE/../.." && pwd)
OUT=${1:-$(mktemp -d)}
OUT=$(mkdir -p "$OUT" && cd "$OUT" && pwd)
PODMAN=${PODMAN:-podman}
command -v "$PODMAN" >/dev/null && command -v wine >/dev/null || { echo "DETMATH_WINDOWS: SKIP (needs podman and wine)"; exit 77; }
IMAGE=${IMAGE:-overbright-build:$(sha256sum "$REPO/scripts/release/container/Containerfile" | cut -c1-12)}
"$PODMAN" image exists "$IMAGE" || { echo "DETMATH_WINDOWS: SKIP (image $IMAGE missing; scripts/release/container/build.sh builds it)"; exit 77; }
mkdir -p "$OUT/target"
S=$OUT/shim
rm -rf "$S"; mkdir -p "$S/src" "$S/tests" "$S/.cargo"
cat > "$S/Cargo.toml" <<TOML
[package]
name = "ob-core"
version = "0.0.0"
edition = "2021"
[lib]
path = "src/lib.rs"
[dependencies]
libm = "0.2"
[[test]]
name = "detmath"
path = "tests/detmath.rs"
[profile.release]
opt-level = 3
TOML
cat > "$S/src/lib.rs" <<RS
#[path = "$REPO/crates/ob-core/src/detmath.rs"]
pub mod detmath;
RS
cp "$REPO/crates/ob-core/tests/detmath.rs" "$S/tests/detmath.rs"
(cd "$S" && cargo vendor --offline vendor > .cargo/config.toml 2> "$OUT/vendor.log") || { cat "$OUT/vendor.log"; echo "DETMATH_WINDOWS: FAIL (vendor)"; exit 1; }
"$PODMAN" run --rm --network=none -v "$S:/shim" -v "$REPO/crates/ob-core/src:$REPO/crates/ob-core/src:ro" -v "$OUT/target:/target" \
    -e CARGO_TARGET_DIR=/target "$IMAGE" bash -c 'cd /shim && cargo test --release --offline --target x86_64-pc-windows-gnu --no-run 2>&1' > "$OUT/build.log" 2>&1 \
    || { tail -20 "$OUT/build.log"; echo "DETMATH_WINDOWS: FAIL (build)"; exit 1; }
EXE=$(ls "$OUT"/target/x86_64-pc-windows-gnu/release/deps/detmath-*.exe | head -1)
export WINEPREFIX=$OUT/prefix WINEDEBUG=-all WINEDLLOVERRIDES="winex11.drv=;mscoree,mshtml=" DISPLAY=
timeout 900 wine "$EXE" --test-threads 1 > "$OUT/run.log" 2>&1
grep -E "^test |test result" "$OUT/run.log"
grep -q "test result: ok. 2 passed" "$OUT/run.log" && { echo "DETMATH_WINDOWS: ok"; exit 0; }
echo "DETMATH_WINDOWS: FAIL (run; $OUT/run.log)"; exit 1
