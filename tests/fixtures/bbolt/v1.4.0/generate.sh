#!/usr/bin/env bash
# Generate compatibility fixtures from the pinned bbolt reference (v1.4.0).
# Requires Go; builds the interop harness from the single tests/go module.
set -euo pipefail
HERE="$(cd "$(dirname "$0")" && pwd)"
ROOT="$(cd "$HERE/../../../.." && pwd)"
GO_DIR="$HERE/../../../go"
mkdir -p "$GO_DIR/bin"
(cd "$GO_DIR" && go build -o bin/interop ./interop)
rm -f "$HERE/flat.db" "$HERE/nested.db" "$HERE/large.db"
"$GO_DIR/bin/interop" write        "$HERE/flat.db"
"$GO_DIR/bin/interop" write_nested "$HERE/nested.db"
"$GO_DIR/bin/interop" write_large  "$HERE/large.db"
echo "generated flat.db nested.db large.db"

(cd "$ROOT" && cargo test --test interop interop_executes_both_directions)
