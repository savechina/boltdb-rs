"""Cross-check the published TLC and Nextest logs from a single release run."""
import csv
import json
from pathlib import Path
import re
import sys

ROOT = Path(__file__).resolve().parents[1]
DOC = ROOT / "docs/specs/001-bolt-foundation"


def require_test(logs, target, profiles=("default", "surgery")):
    binary, test = map(re.escape, target.split(":"))
    pattern = rf"^\s*PASS\s+\[[^\n]+?\]\s+boltdb-rs::{binary} {test}$"
    for name in profiles:
        if not re.search(pattern, logs[name], re.M):
            raise ValueError(f"missing {name} PASS for {target}")


def check(directory):
    outcomes = json.loads((ROOT / "verify/specs/outcomes.json").read_text())
    obligations = set(re.findall(r"^\| (INV-\d+) \|", (DOC / "spec.md").read_text(), re.M))
    with (DOC / "invariants.csv").open() as file:
        rows = list(csv.DictReader(file))
    if not obligations or len(rows) != len(obligations) or {r["id"] for r in rows} != obligations:
        raise ValueError("missing or duplicate invariant")
    logs = {}
    for name in ("default", "surgery", "tla"):
        logs[name] = re.sub(r"\x1b\[[0-9;]*m", "", (directory / f"{name}.log").read_text())
    if not logs["tla"].rstrip().endswith("TLA+ defect matrix: all declared outcomes matched"):
        raise ValueError("incomplete TLC matrix")
    for name in ("default", "surgery"):
        if not re.search(r"Summary\s+\[[^\n]+\] ([1-9]\d*) tests run: \1 passed(?: \([^)]*\))?, 0 skipped\s*\Z", logs[name]):
            raise ValueError(f"incomplete {name} suite")
    coverage = json.loads((directory / "coverage.json").read_text())
    if coverage["missing"] or coverage["different"]:
        raise ValueError("incomplete paired observations")
    report = json.loads((directory / "verification-report.json").read_text())
    passed = {r["id"] for r in report["rows"] if r["status"] == "PASS"}
    if not passed or len(passed) != len(report["rows"]):
        raise ValueError("duplicate or failed reference cases")
    for row in rows:
        bucket = "per_engine" if row["id"] == "INV-10" else "matched"
        if row["case"] not in passed or coverage[bucket].count(row["case"]) != 1:
            raise ValueError(f"missing independent reference for {row['id']}")
        model = "Bolt" + row["model"]
        defect = row["defect"]
        if not (ROOT / "src" / (row["owner"] + ".rs")).is_file():
            raise ValueError(f"missing owner {row['id']}")
        [run] = [r for r in outcomes["runs"] if r["model"] == model
                 and r["defects"] == [defect] and r["expect"] == "violation"]
        clean = f"PASS {model} defects={{}}: no violation ("
        bad = f"PASS {model} defects={{{defect}}}: {run['invariant']} violated as declared"
        if (not any(line.startswith(clean) for line in logs["tla"].splitlines())
                or bad not in logs["tla"].splitlines()):
            raise ValueError(f"missing positive or negative TLC result {row['id']}")
        tests = {row["positive"], row["negative"]}
        if len(tests) != 2:
            raise ValueError(f"duplicate Rust observations {row['id']}")
        for target in tests:
            require_test(logs, target)
    with (DOC / "contracts/rust-surface.csv").open() as file:
        for row in csv.DictReader(file):
            profiles = ("surgery",) if row["feature"] == "surgery" else ("default", "surgery")
            require_test(logs, row["witness"], profiles)
    print(f"{len(rows)} invariant mappings verified against both suites and TLC")


if __name__ == "__main__":
    check(Path(sys.argv[1]))
