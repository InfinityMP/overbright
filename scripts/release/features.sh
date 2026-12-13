#!/bin/bash
# The Cargo feature sets of the release builds: one definition, sourced by container/inside.sh (what is built) and
# scripts/checks/release_features.sh (what every gate type-checks), so the two cannot drift apart.
#   SHIP_FEATURES          the shipping build (`--bins`): VR compiled in, off until --vr
#   DEV_GAME_FEATURES      the dev-harness game (`--bin game`) and the tests (`--no-run`)
#   DEV_LAUNCHER_FEATURES  the dev-harness launcher (`-p ob-launcher --bin overbright`)
SHIP_FEATURES=vr
DEV_GAME_FEATURES=dev-harness,vr
DEV_LAUNCHER_FEATURES=dev-harness
