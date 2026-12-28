#!/usr/bin/env bash
# Run the release Criterion suite and record the same-host zero-copy baseline.
set -euo pipefail

usage() {
  cat <<'USAGE'
Run the release Criterion suite and record the same-host zero-copy baseline,
then feed the saved baseline to scripts/check-performance-budget.sh --record.

usage: scripts/run-bench.sh [baseline-name]

arguments:
  baseline-name   Criterion baseline to save (default: zero-copy-v1)

options:
  -h, --help      show this help and exit

exit codes:
  0  success
  1  check/environment failure
  2  usage error
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    -*) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

if [[ $# -gt 1 ]]; then
  echo "error: expected at most one positional baseline-name (got $#)" >&2
  echo "run with --help for usage" >&2
  exit 2
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

baseline="${1:-zero-copy-v1}"

echo "== criterion suite (release) =="
cargo bench --bench foundation -- --save-baseline "$baseline"

echo "== record same-host baseline: $baseline =="
scripts/check-performance-budget.sh --baseline "$baseline" --record
