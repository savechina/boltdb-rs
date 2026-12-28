#!/usr/bin/env bash
# Record same-host compatibility-API profiling evidence (FR-044/SC-018).
set -euo pipefail

usage() {
  cat <<'USAGE'
Record same-host compatibility-API profiling evidence: allocation probes,
a quick Criterion run, and a JSON evidence document.

NOTE: writes the tracked evidence file verify/evidence/performance/last-run.json.

usage: scripts/run-performance-profile.sh

options:
  -h, --help      show this help and exit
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

if ! dirty="$(python3 scripts/evidence_guard.py check-clean performance 2>&1)"; then
  echo "error: performance evidence must be recorded on a clean guarded tree:" >&2
  printf '%s\n' "$dirty" >&2
  exit 1
fi
scripts/check-performance-budget.sh --check-baseline
revision="$(git rev-parse HEAD)"
tree_digest="$(python3 scripts/evidence_guard.py digest performance)"

echo "== allocation probes (read/scan/commit paths) =="
cargo test --test zero_copy_read -- --nocapture

echo "== measured allocation + lock-hold probe =="
profile_output="$(cargo test --release --lib performance_profile_probe -- --nocapture)"
profile_json="$(printf '%s\n' "$profile_output" | python3 -c 'import sys
lines = [line[len("PERF_PROFILE "):] for line in sys.stdin if line.startswith("PERF_PROFILE ")]
if not lines:
    raise SystemExit("missing PERF_PROFILE line from performance_profile_probe")
print(lines[-1])')"
printf '%s\n' "$profile_json"

echo "== Criterion compatibility-API baseline (quick) =="
cargo bench --bench foundation -- --quick

mkdir -p verify/evidence/performance
PROFILE_JSON="$profile_json" REVISION="$revision" TREE_DIGEST="$tree_digest" python3 - <<'PROFILE_JSON'
import datetime
import json
import math
import os
import pathlib
import platform
import subprocess

def version(command):
    return subprocess.check_output(command, text=True).strip()

required_cases = [
    "point_get",
    "ordered_range_scan",
    "update_commit",
    "put_path_discard_logger",
    "remap_churn",
    "reader_writer_churn",
]
case_alias = {"put_path_discard_logger": "update_commit"}
criterion_root = pathlib.Path(os.environ.get("CARGO_TARGET_DIR", "target")) / "criterion"
baseline_label = "zero-copy-v1"

def estimate(case, label):
    if not criterion_root.is_dir():
        return None
    matches = sorted(
        path
        for path in criterion_root.rglob("estimates.json")
        if case in path.relative_to(criterion_root).parts
        and path.parent.name == label
    )
    if not matches:
        return None
    path = max(matches, key=lambda candidate: candidate.stat().st_mtime)
    document = json.loads(path.read_text())
    value = float(document["mean"]["point_estimate"])
    return value if math.isfinite(value) and value > 0 else None

measurements = {}
for case in required_cases:
    source_case = case_alias.get(case, case)
    mean = estimate(source_case, "new")
    if mean is None:
        raise SystemExit(f"missing current Criterion measurement for {case}")
    baseline = estimate(source_case, baseline_label)
    if baseline is None:
        raise SystemExit(f"missing baseline for {case}")
    else:
        ratio = mean / baseline
        status = "PASS" if ratio <= 1.05 else "FAIL"
    measurements[case] = {
        "mean_ns": mean,
        "baseline_mean_ns": baseline,
        "ratio": ratio,
        "status": status,
    }

measured = json.loads(os.environ["PROFILE_JSON"])
document = {
    "schema_version": "1",
    "generated_date": datetime.date.today().isoformat(),
    "revision": os.environ["REVISION"],
    "implementation_tree_digest": os.environ["TREE_DIGEST"],
    "host": {
        "uname": platform.uname()._asdict(),
        "rustc": version(["rustc", "--version"]),
    },
    "allocation_probes": [
        "zero_copy_read::mapped_point_get_makes_no_per_record_allocation_after_warmup",
        "zero_copy_read::mapped_cursor_makes_no_per_record_allocation_after_setup",
        "db::tests::performance_profile_probe",
    ],
    "allocation_counts": measured["allocation_counts"],
    "operation_timings_ns": measured["operation_timings_ns"],
    "lock_wait_timings_ns": measured["lock_wait_timings_ns"],
    "lock_hold_timings_ns": measured["lock_hold_timings_ns"],
    "probe_definitions": measured["probe_definitions"],
    "lock_hold_probe": "db::tests::performance_profile_probe (meta read lock / summed mapped advance stack locks / writer lock)",
    "criterion_cases": required_cases,
    "criterion_measurements": measurements,
    "regression_budget": "5% same-host via scripts/check-performance-budget.sh",
    "command": "scripts/run-performance-profile.sh",
}
out = pathlib.Path("verify/evidence/performance/last-run.json")
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(json.dumps(document, indent=2) + "\n")
print(f"performance evidence: {out}")
failed = [case for case, row in measurements.items() if row["status"] == "FAIL"]
if failed:
    raise SystemExit(f"performance evidence records failing Criterion cases: {failed}")
PROFILE_JSON
