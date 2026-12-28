#!/usr/bin/env python3
"""Enforce the ED6 mutation budget from cargo-mutants output (CD-5/CER-007).

Reads `target/mutants/mutants.out/{outcomes.json,mutants.json,caught.txt,
missed.txt,timeout.txt,unviable.txt}`, writes
`verify/evidence/mutation/last-run.json`, and fails below the declared budget
when an earlier evidence file exists (enforced mode). The first run records a
baseline. Timeouts are unresolved and always fail the budget.
"""

from __future__ import annotations

import argparse
import datetime
import json
import pathlib
import re
import subprocess
import sys

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parent))
import _schema_validate

NAMED_BUDGET = 0.90
OVERALL_BUDGET = 0.85
NAMED_PATTERN = re.compile(r"rebalance|merge|split|spill|seek|next|prev")
DEFAULT_EVIDENCE = pathlib.Path("verify/evidence/mutation/last-run.json")
DEFAULT_MUTANTS_OUT = pathlib.Path("target/mutants/mutants.out")
SCHEMA = pathlib.Path("verify/evidence/schemas/mutation-evidence.schema.json")


def read_lines(path: pathlib.Path) -> list[str]:
    if not path.is_file():
        return []
    return [line.strip() for line in path.read_text().splitlines() if line.strip()]


def load_json(path: pathlib.Path):
    return json.loads(path.read_text())


def mutant_details(mutant: dict) -> dict:
    function = mutant.get("function") or {}
    if isinstance(function, dict):
        name = (
            function.get("function_name")
            or function.get("name")
            or function.get("function")
            or ""
        )
    else:
        name = str(function)
    span = mutant.get("span") or {}
    start = span.get("start") if isinstance(span, dict) else None
    line = start.get("line") if isinstance(start, dict) else mutant.get("line")
    return {
        "name": mutant.get("name", ""),
        "file": mutant.get("file", ""),
        "function": name,
        "line": line,
    }


def classify(summary: str) -> str | None:
    value = summary.strip().lower().replace("_", "")
    if value in {"success", "baseline"}:
        return None
    if value in {"timeout", "timeoutmutant"}:
        return "timeout"
    if value in {"unviable", "unviablemutant"}:
        return "unviable"
    if value in {"caught", "caughtmutant", "killed"}:
        return "caught"
    if value in {"missed", "missedmutant", "survived"}:
        return "missed"
    return None


def read_snapshot(mutants_out: pathlib.Path) -> tuple[list[dict], dict]:
    outcomes_path = mutants_out / "outcomes.json"
    if not outcomes_path.is_file():
        raise SystemExit(f"mutation budget: missing {outcomes_path}")
    outcomes_doc = load_json(outcomes_path)
    if isinstance(outcomes_doc, dict):
        outcomes = outcomes_doc.get("outcomes", [])
    elif isinstance(outcomes_doc, list):
        outcomes = outcomes_doc
    else:
        raise SystemExit("mutation budget: invalid outcomes.json shape")

    mutants_path = mutants_out / "mutants.json"
    if not mutants_path.is_file():
        raise SystemExit(f"mutation budget: missing {mutants_path}")
    assigned = load_json(mutants_path)
    if isinstance(assigned, dict):
        assigned = assigned.get("mutants")
    if not isinstance(assigned, list) or not isinstance(outcomes, list):
        raise SystemExit("mutation budget: invalid assignments or outcomes")
    pending = {}
    for mutant in assigned:
        name = mutant.get("name") if isinstance(mutant, dict) else None
        if not isinstance(name, str) or not name or name in pending:
            raise SystemExit(f"mutation budget: invalid or duplicate assignment {name!r}")
        pending[name] = mutant_details(mutant)

    records = []
    baselines = 0
    for outcome in outcomes:
        if not isinstance(outcome, dict):
            raise SystemExit("mutation budget: malformed outcome")
        scenario = outcome.get("scenario")
        summary = outcome.get("summary")
        if scenario == "Baseline":
            if summary != "Success":
                raise SystemExit(f"mutation budget: baseline failed ({summary})")
            baselines += 1
            continue
        mutant = scenario.get("Mutant") if isinstance(scenario, dict) else outcome.get("mutant")
        name = mutant.get("name") if isinstance(mutant, dict) else None
        if not isinstance(name, str) or name not in pending:
            raise SystemExit(f"mutation budget: unexpected or duplicate outcome {name!r}")
        kind = classify(str(summary))
        if kind is None:
            raise SystemExit(f"mutation budget: cannot classify {summary!r} for {name!r}")
        # Use the assigned function for the named budget, never a result override.
        records.append({**pending.pop(name), "kind": kind})

    if not baselines:
        raise SystemExit("mutation budget: missing successful baseline")
    return records, pending


def parse_outcomes(mutants_out: pathlib.Path) -> list[dict]:
    records, pending = read_snapshot(mutants_out)
    if pending:
        raise SystemExit(f"mutation budget: missing {len(pending)} outcomes: {sorted(pending)[:3]}")
    for kind in ("caught", "missed", "timeout", "unviable"):
        path = mutants_out / f"{kind}.txt"
        if path.is_file():
            names = read_lines(path)
            parsed = [record["name"] for record in records if record["kind"] == kind]
            if sorted(names) != sorted(parsed):
                raise SystemExit(f"mutation budget: {kind}.txt disagrees with outcomes.json")
    return records


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument(
        "mutants_out",
        nargs="?",
        default=str(DEFAULT_MUTANTS_OUT),
        help="cargo-mutants mutants.out directory",
    )
    parser.add_argument(
        "--evidence",
        default=str(DEFAULT_EVIDENCE),
        help="path to write mutation evidence JSON",
    )
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--check-only", action="store_true",
                      help="validate a shard without publishing a score")
    mode.add_argument("--status", action="store_true",
                      help="inspect a partial run without validating or writing a score")
    args = parser.parse_args()

    mutants_out = pathlib.Path(args.mutants_out)
    if args.status:
        # During a run the sidecar text files can lag the JSON snapshot.
        records, remaining = read_snapshot(mutants_out)
        pending = len(remaining)
        print(f"{len(records)}/{len(records) + pending} processed, {pending} pending")
        print(", ".join(f"{sum(r['kind'] == kind for r in records)} {kind}"
                        for kind in ("caught", "missed", "timeout", "unviable")))
        print("Caught = detected by tests. Unviable = failed to build. No score published.")
        for record in records:
            if record["kind"] != "caught":
                print(f"{record['kind']}: {record['name']}")
        return 0

    evidence_path = pathlib.Path(args.evidence)
    existing = evidence_path.is_file()
    records = parse_outcomes(mutants_out)

    if not records:
        raise SystemExit("mutation budget: no mutant outcomes found")

    if args.check_only:
        print(f"mutation budget: verified {len(records)} assigned outcomes")
        return 0

    summary = {
        kind: sum(1 for record in records if record["kind"] == kind)
        for kind in ("caught", "missed", "timeout", "unviable")
    }
    total = sum(summary.values())
    named_records = [
        record
        for record in records
        if record["function"]
        and NAMED_PATTERN.search(record["function"])
        and record["kind"] != "unviable"
    ]
    named_caught = sum(
        1 for record in named_records if record["kind"] == "caught"
    )
    named_total = len(named_records)
    named_ratio = named_caught / named_total if named_total else 1.0
    overall_caught = summary["caught"]
    overall_total = total - summary["unviable"]
    overall_ratio = overall_caught / overall_total if overall_total else 1.0
    mode = "enforced" if existing else "baseline"

    try:
        rustc = subprocess.run(
            ["rustc", "--version"], capture_output=True, text=True, check=False
        ).stdout.strip()
    except OSError:
        rustc = "unavailable"

    missed = [
        {
            "file": record["file"],
            "function": record["function"],
            "name": record["name"],
            "line": record["line"],
        }
        for record in records
        if record["kind"] == "missed"
    ][:200]

    document = {
        "schema_version": "1",
        "generated_date": datetime.date.today().isoformat(),
        "tool": {"cargo_mutants": "27.1.0", "rustc": rustc},
        "scope": sorted({record["file"] for record in records if record["file"]}),
        "budget": {"named_ratio": NAMED_BUDGET, "overall_ratio": OVERALL_BUDGET},
        "summary": {
            "total": total,
            "caught": summary["caught"],
            "missed": summary["missed"],
            "timeout": summary["timeout"],
            "unviable": summary["unviable"],
        },
        "named": {
            "functions": sorted({record["function"] for record in named_records}),
            "caught": named_caught,
            "total": named_total,
            "ratio": round(named_ratio, 6),
        },
        "overall": {
            "caught": overall_caught,
            "total": overall_total,
            "ratio": round(overall_ratio, 6),
        },
        "missed": missed,
        "mode": mode,
    }

    schema = json.loads(SCHEMA.read_text())
    try:
        _schema_validate.validate(document, schema, "mutation evidence", SCHEMA.parent)
    except _schema_validate.ValidationError as error:
        raise SystemExit(f"mutation budget: evidence fails {SCHEMA}: {error}")
    except _schema_validate.SchemaError as error:
        raise SystemExit(f"mutation budget: schema {SCHEMA} is not validatable: {error}")

    evidence_path.parent.mkdir(parents=True, exist_ok=True)
    evidence_path.write_text(json.dumps(document, indent=2) + "\n")
    print(
        "mutation budget: "
        f"mode={mode} named={named_caught}/{named_total} ({named_ratio:.1%}) "
        f"overall={overall_caught}/{overall_total} ({overall_ratio:.1%})"
    )
    if summary["timeout"]:
        print(f"mutation budget: {summary['timeout']} unresolved timeouts", file=sys.stderr)
        return 1
    if mode == "enforced" and (
        named_ratio < NAMED_BUDGET or overall_ratio < OVERALL_BUDGET
    ):
        print(
            f"mutation budget: FAILED (requires named >= {NAMED_BUDGET:.0%}, "
            f"overall >= {OVERALL_BUDGET:.0%})",
            file=sys.stderr,
        )
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
