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

echo "== Criterion compatibility-API baseline (quick) =="
cargo bench --bench foundation -- --quick

mkdir -p verify/evidence/performance
python3 - <<'PROFILE_JSON'
import datetime
import json
import pathlib
import platform
import subprocess

def version(command):
    return subprocess.check_output(command, text=True).strip()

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
    ],
    "lock_hold_probe": "benches/foundation.rs::reader_writer_churn",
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
