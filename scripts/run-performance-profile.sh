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
PROFILE_JSON="$profile_json" python3 - <<'PROFILE_JSON'
import datetime
import json
import os
import pathlib
import platform
import subprocess

def version(command):
    return subprocess.check_output(command, text=True).strip()

measured = json.loads(os.environ["PROFILE_JSON"])
document = {
    "schema_version": "1",
    "generated_date": datetime.date.today().isoformat(),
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
    "lock_hold_timings_ns": measured["lock_hold_timings_ns"],
    "probe_definitions": measured["probe_definitions"],
    "lock_hold_probe": "db::tests::performance_profile_probe (read begin / mapped scan / commit critical path)",
    "criterion_cases": [
        "point_get",
        "ordered_range_scan",
        "update_commit",
        "remap_churn",
        "reader_writer_churn",
    ],
    "regression_budget": "5% same-host via scripts/check-performance-budget.sh",
    "command": "scripts/run-performance-profile.sh",
}
out = pathlib.Path("verify/evidence/performance/last-run.json")
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(json.dumps(document, indent=2) + "\n")
print(f"performance evidence: {out}")
PROFILE_JSON
