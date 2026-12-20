#!/bin/bash
# shipped_addresses.sh [repo]: the game, the launcher's defaults, the release notes and the public docs carry no server
# address (#783; shipped_addresses.py, shipped-addresses-allow.txt).
exec python3 -I "$(dirname "$0")/shipped_addresses.py" "$@"
