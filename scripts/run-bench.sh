#!/usr/bin/env bash
# Run the release Criterion suite and record the same-host zero-copy baseline.
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

baseline="${1:-zero-copy-v1}"
if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
  echo "usage: scripts/run-bench.sh [baseline-name]"
  exit 0
fi

echo "== criterion suite (release) =="
cargo bench --bench foundation -- --save-baseline "$baseline"

echo "== record same-host baseline: $baseline =="
scripts/check-performance-budget.sh --baseline "$baseline" --record
