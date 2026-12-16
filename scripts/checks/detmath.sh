#!/bin/bash
# detmath.sh [--selfcheck] [repo]: the detmath lint (detmath.py; issue #700): no standard sin/cos/atan2/powf/... in the
# simulation crates and the handling code. Prints "DETMATH: ok (...)" or the hits and exits 1.
exec python3 "$(dirname "$0")/detmath.py" "$@"
