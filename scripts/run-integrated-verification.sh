#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Run the full integrated verification gate: Verus proofs, formal/production
congruence pins, widened property/DST/Go-differential tests, structured fuzz,
evidence validation, TLA+ model check, and the Kani harness gate.

THIS GATE IS HEAVY: it installs/invokes formal tools (Verus, TLA+/TLC, Kani)
and can run for hours.

usage: scripts/run-integrated-verification.sh

options:
  -h, --help      show this help and exit

environment:
  PROPERTY_CASES  property differential cases (default: 1024)
  DST_ITERATIONS  Shuttle deterministic-schedule iterations (default: 4096)
  DIFF_CASES      Go/replay differential seeds (default: 16)
  FUZZ_RUNS       libFuzzer -runs budget passed to run-fuzz.sh (default: 256)
  FUZZ_SEED       libFuzzer -seed passed to run-fuzz.sh (default: 20261208)
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

echo "== integrated verification: Verus proofs (verify/formal/) =="
scripts/verify.sh verus

echo "== integrated verification: formal<->production congruence pins =="
cargo test --lib formal_pin

# Property and DST are ordinary `tests/` targets: the inline `cargo test` gate
# already runs them at smoke size, so this gate only raises their budgets in
# place instead of keeping separate one-line wrapper scripts.
echo "== integrated verification: property differential model (${PROPERTY_CASES:-1024} cases) =="
PROPERTY_CASES="${PROPERTY_CASES:-1024}" cargo test --test property_verification \
  put_delete_operations_match_btree_map_across_reopen -- --exact

echo "== integrated verification: deterministic schedule (Shuttle DST, ${DST_ITERATIONS:-4096}) =="
DST_ITERATIONS="${DST_ITERATIONS:-4096}" cargo test --test deterministic_simulation \
  dst_reader_snapshot_survives_random_writer_schedules -- --exact

echo "== integrated verification: Go differential (${DIFF_CASES:-16} seeds) =="
DIFF_CASES="${DIFF_CASES:-16}" cargo test --test interop \
  differential_same_operation_sequence_matches_go_bbolt -- --exact

echo "== integrated verification: replay differential (${DIFF_CASES:-16} seeds) =="
DIFF_CASES="${DIFF_CASES:-16}" cargo test --test differential_replay \
  differential_replay_matches_go_and_writes_corpus_on_mismatch -- --exact
cargo test --test differential_corpus -- --exact

echo "== integrated verification: structured fuzz targets =="
FUZZ_RUNS="${FUZZ_RUNS:-256}" scripts/run-fuzz.sh

echo "== integrated verification: evidence bundle schema + hashes =="
python3 scripts/validate-verification.py --strict --require-fuzz

echo "== integrated verification: evidence + wiring contract =="
cargo test --test verification_contract

echo "== integrated verification: TLA+ model check =="
scripts/verify.sh tla

echo "== integrated verification: Kani bounded harness gate =="
scripts/verify.sh kani

echo "INTEGRATED VERIFICATION: PASS"
