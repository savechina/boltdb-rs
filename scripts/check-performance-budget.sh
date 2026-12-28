#!/usr/bin/env bash
# Validate Criterion's same-host 5% regression budget (FR-044 / SC-018).
#
# Record mode is run immediately after `--save-baseline zero-copy-v1`.
# Compare mode requires a fresh Criterion report created with
# `--baseline zero-copy-v1`.
set -euo pipefail

BASELINE="zero-copy-v1"
RECORD=0
CHECK_ONLY=0
while [[ $# -gt 0 ]]; do
  case "$1" in
    --baseline)
      [[ $# -ge 2 ]] || { echo "error: --baseline requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      BASELINE="$2"; shift 2 ;;
    --record) RECORD=1; shift ;;
    --check-baseline) CHECK_ONLY=1; shift ;;
    -h|--help)
      cat <<USAGE
Usage:
  scripts/check-performance-budget.sh --record
  scripts/check-performance-budget.sh --check-baseline
  scripts/check-performance-budget.sh --baseline zero-copy-v1
USAGE
      exit 0 ;;
    *) echo "error: unknown argument: $1" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

if [[ "$RECORD" == 1 && "$CHECK_ONLY" == 1 ]]; then
  echo "choose either --record or --check-baseline" >&2
  exit 2
fi

ROOT="${CARGO_TARGET_DIR:-target}/criterion"
HOST_FILE="$ROOT/host-$BASELINE.txt"

required_cases=(
  point_get
  ordered_range_scan
  update_commit
  put_path_discard_logger
  remap_churn
  reader_writer_churn
)

if [[ "$RECORD" -eq 1 ]]; then
  [[ -d "$ROOT" ]] || { echo "Criterion output not found: $ROOT" >&2; exit 1; }
  for case in "${required_cases[@]}"; do
    lookup="$case"
    [[ "$case" == "put_path_discard_logger" ]] && lookup="update_commit"
    matches=$(find "$ROOT" \( -path "*/$lookup/$BASELINE/benchmark.json" -o -path "*/$lookup/*/$BASELINE/benchmark.json" \) -print 2>/dev/null | wc -l | tr -d ' ')
    if [[ "$matches" -eq 0 ]]; then
      echo "missing baseline: $case/$BASELINE/benchmark.json" >&2
      exit 1
    fi
  done
  uname -a > "$HOST_FILE"
  echo "recorded $BASELINE host: $(cat "$HOST_FILE")"
  exit 0
fi

[[ -r "$HOST_FILE" ]] || {
  echo "missing host baseline: $HOST_FILE" >&2
  echo "run: cargo bench -- --save-baseline $BASELINE" >&2
  echo "then: scripts/check-performance-budget.sh --record" >&2
  exit 1
}
[[ "$(uname -a)" == "$(cat "$HOST_FILE")" ]] || {
  echo "unsupported host change; review compatibility, then regenerate with scripts/run-bench.sh" >&2
  exit 1
}

CHECK_ONLY="$CHECK_ONLY" ROOT="$ROOT" BASELINE="$BASELINE" REQUIRED_CASES="$(printf '%s\n' "${required_cases[@]}")" \
python3 - <<'PY'
import json, os, pathlib, sys
from math import isfinite

root = pathlib.Path(os.environ["ROOT"])
baseline = os.environ["BASELINE"]
required = os.environ["REQUIRED_CASES"].splitlines()
failures = []

def benchmark_json(case, label):
    matches = sorted(
        path
        for path in root.rglob("estimates.json")
        if case in path.relative_to(root).parts and path.parent.name == label
    )
    if not matches:
        return None
    if len(matches) != 1:
        print(f"ambiguous {label} result for {case}: {[str(m) for m in matches]}", file=sys.stderr)
        return None
    with matches[0].open() as f:
        document = json.load(f)
    estimate = document["mean"]["point_estimate"]
    return float(estimate) if isfinite(estimate) and estimate > 0 else None

case_alias = {"put_path_discard_logger": "update_commit"}
for label in required:
    case = case_alias.get(label, label)
    base = benchmark_json(case, baseline)
    if base is None:
        failures.append(f"{label}: missing/invalid {baseline} baseline")
        continue
    if os.environ["CHECK_ONLY"] == "1":
        continue
    current_candidates = []
    for path in root.rglob("estimates.json"):
        relative = path.relative_to(root).parts
        if case not in relative or path.parent.name != "new":
            continue
        current_candidates.append(path)
    if not current_candidates:
        failures.append(f"{label}: no current Criterion report")
        continue
    current_path = max(current_candidates, key=lambda path: path.stat().st_mtime)
    with current_path.open() as f:
        document = json.load(f)
    current = float(document["mean"]["point_estimate"])
    budget = float(base) * 1.05
    status = "PASS" if current <= budget else "FAIL"
    ratio = current / base
    print(f"{label}: base={base:.3f} current={current:.3f} ratio={ratio:.4f} {status}")
    if current > budget:
        failures.append(f"{label}: {ratio:.4f} exceeds 1.05 regression budget")

if failures:
    print("\nperformance budget failures:", file=sys.stderr)
    for failure in failures:
        print(f"  {failure}", file=sys.stderr)
    sys.exit(1)
PY
