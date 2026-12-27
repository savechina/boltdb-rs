#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Run the pinned cargo-mutants campaign over the core B+tree modules
(src/node.rs, src/cursor.rs, src/freelist.rs) and enforce the mutation-score
budget via scripts/mutation-budget.py.

usage: scripts/run-mutation-budget.sh [--shard I/N] [--no-budget] [--fixed-timeout]

options:
  -h, --help      show this help and exit
  --shard I/N     run only this cargo-mutants shard (0-based, e.g. 0/8; requires
                  --no-budget; shards are merged by the mutation-budget job)
  --no-budget     verify completeness without writing mutation scores
  --fixed-timeout use the historical fixed 120s limit, including the baseline
                  (default: measure baseline, allow 2x its time or 120s minimum)

prerequisites:
  cargo mutants   cargo install cargo-mutants --version 27.1.0 --locked
  cargo nextest
  python3

notes:
  CARGO_MUTANTS_JOBS=1..4 overrides the local default of 3 (1 for CI/shards)
  CARGO_PROFILE_TEST_DEBUG defaults to 0 for mutation builds
  the first run records a baseline. Timeouts always fail.
  (see scripts/mutation-budget.py)
USAGE
}

shard=""
budget=1
timeout_args=(--minimum-test-timeout 120 --timeout-multiplier 2)
while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --shard)
      [[ $# -ge 2 ]] || { echo "error: --shard requires a value like 0/8" >&2; exit 2; }
      shard="$2"; shift 2 ;;
    --fixed-timeout) timeout_args=(--timeout 120); shift ;;
    --no-budget) budget=0; shift ;;
    *) echo "error: unknown argument: $1" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done
if [[ -n "$shard" ]]; then
  [[ "$shard" =~ ^[0-9]+/[0-9]+$ ]] || { echo "error: --shard must look like I/N" >&2; exit 2; }
  if (( budget == 1 )); then
    echo "error: --shard requires --no-budget (merge shards before budgeting)" >&2
    exit 2
  fi
fi

# cargo-mutants owns one scratch tree per worker. Leave its shared Cargo
# jobserver enabled to bound concurrent compilers across those trees.
workers=3
if [[ -n "$shard" || -n "${CI:-}" ]]; then workers=1; fi
workers=${CARGO_MUTANTS_JOBS:-$workers}
case "$workers" in
  1|2|3|4) ;;
  *) echo "CARGO_MUTANTS_JOBS must be 1..4" >&2; exit 2 ;;
esac

if ! command -v cargo >/dev/null 2>&1; then
  echo "required tool missing: cargo" >&2
  exit 1
fi
if ! cargo mutants --version >/dev/null 2>&1; then
  echo "required tool missing: cargo-mutants" >&2
  echo "install with: cargo install cargo-mutants --version 27.1.0 --locked" >&2
  exit 1
fi
if ! cargo nextest --version >/dev/null 2>&1; then
  echo "required tool missing: cargo-nextest" >&2
  echo "install with: cargo install cargo-nextest --locked" >&2
  exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "required tool missing: python3" >&2
  exit 1
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# Weekly evidence refers to a historical tree. Require this contract in the
# real checkout before each campaign, including every CI shard.
weekly_test=validator_rejects_weekly_fuzz_digest_that_does_not_match_recorded_revision
cargo nextest run --test verification_contract --no-tests fail -E "test(=$weekly_test)"

mkdir -p target
mutant_status=0
shard_args=()
if [[ -n "$shard" ]]; then
  shard_args=(--shard "$shard")
fi
# The cargo-mutants scratch copy has no .git and CI provides no pinned bbolt
# oracle, so checkout/toolchain gates cannot run there: evidence freshness
# needs the outer repo's git, the release fixture copy lists tracked files
# with git, and CLI parity fails closed without the oracle. The commit-cost
# timing budget is noise under per-mutant rebuilds and a baseline flake aborts
# the whole campaign. All of these stay in the normal test, lint, and
# release-gate jobs.
CARGO_PROFILE_TEST_DEBUG="${CARGO_PROFILE_TEST_DEBUG:-0}" cargo mutants \
  --jobs "$workers" \
  --gitignore true \
  --file src/node.rs \
  --file src/cursor.rs \
  --file src/freelist.rs \
  "${timeout_args[@]}" \
  --output target/mutants \
  --test-tool nextest \
  ${shard_args[@]+"${shard_args[@]}"} \
  -- -E "not test(=$weekly_test) and not test(verification_evidence_is_not_stale_for_the_checked_out_revision) and not binary_id(=boltdb-rs::release_contract) and not binary_id(=boltdb-rs::cli_parity) and not binary_id(=boltdb-rs::commit_cost)" || mutant_status=$?

# Misses and timeouts still produce a complete report. Neither counts as caught.
# Baseline and infrastructure failures also create outcomes.json.
case "$mutant_status" in
  0|2|3) ;;
  *) exit "$mutant_status" ;;
esac

if (( budget == 0 )); then
  exec python3 scripts/mutation-budget.py --check-only target/mutants/mutants.out
fi
python3 scripts/mutation-budget.py target/mutants/mutants.out
exit "$mutant_status"
