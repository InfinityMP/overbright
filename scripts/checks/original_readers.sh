#!/bin/bash
# original_readers.sh [repo]: the original-encoding ratchet: no crate that is not listed in original-readers.txt reads
# the original's file encodings through ob-formats' parsers, none reads one it is not listed for, and the list only
# shrinks (docs/modding/asset-format/import.md §4.3).
exec python3 -I "$(dirname "$0")/original_readers.py" "$@"
