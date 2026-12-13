#!/bin/bash
# test_cache.sh [repo]: every crate with tests that reaches the asset cache enables ob-core/dev-harness for its tests (test_cache.py).
exec python3 -I "$(dirname "$0")/test_cache.py" "$@"
