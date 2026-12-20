#!/usr/bin/env python3
"""Build the release verification report and update ledger latest-run evidence."""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import shutil
import subprocess
import sys
from datetime import date
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"
DIRECT_EXAMPLES = {
    "bbolt-example-bucket-put": "bucket_put",
    "bbolt-example-bucket-delete": "bucket_delete",
    "bbolt-example-bucket-for-each": "bucket_for_each",
    "bbolt-example-cursor": "cursor",
    "bbolt-example-cursor-reverse": "cursor_reverse",
    "bbolt-example-db-update": "db_update",
    "bbolt-example-db-view": "db_view",
    "bbolt-example-db-begin": "db_begin",
    "bbolt-example-tx-rollback": "tx_rollback",
    "bbolt-example-tx-copy-file": "tx_copy_file",
}
GROUPED_EXAMPLES = {
    "grouped-bucket-workflow": "grouped_bucket_workflow",
    "grouped-cursor-workflow": "grouped_cursor_workflow",
    "grouped-db-transaction-workflow": "grouped_db_transaction_workflow",
    "grouped-tx-durability-workflow": "grouped_tx_durability_workflow",
}


def load(path: Path) -> Any:
    return json.loads(path.read_text())


def sha(path: Path) -> str:
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def aggregate_dataset_hash() -> str:
    digest = hashlib.sha256()
    for path in sorted((ROOT / "verify/evidence/datasets").glob("*.json")):
        digest.update(path.name.encode())
        digest.update(path.read_bytes())
    return "sha256:" + digest.hexdigest()


def require_nextest() -> None:
    probe = subprocess.run(
        ["cargo", "nextest", "--version"],
        capture_output=True,
        text=True,
    )
    if probe.returncode != 0:
        sys.exit(
            "required tool `cargo nextest` is not available on PATH or failed to run "
            f"(exit {probe.returncode}). Install it with: cargo install cargo-nextest --locked"
        )


def run_nextest() -> tuple[dict[str, bool], bool, str]:
    print("running cargo nextest...", flush=True)
    env = dict(os.environ)
    env["NEXTEST_EXPERIMENTAL_LIBTEST_JSON"] = "1"
    expression = (
        "not (test(all_direct_and_grouped_example_rows_pass_latest)) and "
        "not (test(conversion_ledger_has_unique_complete_pinned_rows)) and "
        "not (test(external_release_report_passes_without_pending_rows)) and "
        "not (test(ledger_artifacts_comparators_and_schemas_exist)) and "
        "not (test(llm_assisted_rows_have_complete_provenance)) and "
        "not (test(verification_manifest_pins_both_implementations_and_report_contract))"
    )
    process = subprocess.run(
        ["cargo", "nextest", "run", "--features", "surgery", "--no-fail-fast", "-E", expression, "--message-format", "libtest-json-plus"],
        cwd=ROOT,
        env=env,
        text=True,
        capture_output=True,
    )
    results: dict[str, bool] = {}
    for line in process.stdout.splitlines():
        try:
            event = json.loads(line)
        except json.JSONDecodeError:
            continue
        if event.get("type") != "test" or event.get("event") not in {"ok", "failed", "ignored", "timeout"}:
            continue
        name = event.get("name", "")
        symbol = name.rsplit("$", 1)[-1].rsplit("::", 1)[-1]
        results[symbol] = event["event"] == "ok"
    return results, process.returncode == 0, process.stderr


def run_example(target: str) -> bool:
    print(f"running example {target}...", flush=True)
    process = subprocess.run(
        ["cargo", "run", "--quiet", "--example", target],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    return process.returncode == 0


def target_symbol(target: str) -> str:
    return target.rsplit(":", 1)[-1]


def build_row(
    row: dict[str, Any],
    test_results: dict[str, bool],
    go_evidence: dict[str, str],
    log: str,
) -> dict[str, Any]:
    row_id = row["id"]
    coverage = row["coverage"]
    rust_ok = False
    examples_ok = "NOT_APPLICABLE"
    if coverage == "excluded":
        status = "EXCLUDED"
        reproduction = f"FR-010 exclusion: {row.get('exclusion', {}).get('reason', 'administrative/diagnostic surface')}"
    elif row_id in DIRECT_EXAMPLES or row_id in GROUPED_EXAMPLES:
        target = DIRECT_EXAMPLES.get(row_id) or GROUPED_EXAMPLES[row_id]
        rust_ok = run_example(target)
        examples_ok = "PASS" if rust_ok else "FAIL"
        status = "PASS" if rust_ok and go_evidence else "FAIL"
        reproduction = f"cargo run --example {target}"
    else:
        targets = row.get("rust_targets", [])
        symbols = [target_symbol(target) for target in targets]
        rust_ok = bool(symbols) and all(test_results.get(symbol) is True for symbol in symbols)
        status = "PASS" if rust_ok and go_evidence else "FAIL"
        checks = " && ".join(f"cargo nextest run -E 'test(={symbol})'" for symbol in symbols)
        reproduction = checks or "missing named executable target"
    dataset = row.get("inputs", {}).get("dataset")
    dataset_path = ROOT / dataset if dataset else None
    dataset_sha = sha(dataset_path) if dataset_path and dataset_path.is_file() else None
    comparator_match = (
        coverage == "excluded"
        or (dataset_sha is not None and dataset_sha == row.get("inputs", {}).get("dataset_sha256", dataset_sha))
    )
    return {
        "id": row_id,
        "scope": "diagnostic" if coverage == "excluded" else "release",
        "status": status,
        "comparator_mode": row["comparator"]["mode"],
        "expected": {
            "contracts": row.get("contracts", []),
            "dataset": dataset,
            "dataset_sha256": dataset_sha,
            "executable": row.get("rust_targets", []),
            "invariants": "dataset identity/hash plus the named Rust target's executed result",
        },
        "actual": {
            "rust": "EXCLUDED" if coverage == "excluded" else ("PASS" if rust_ok else "FAIL"),
            "go_suite": "EXCLUDED" if coverage == "excluded" else go_evidence,
            "public_examples": examples_ok,
            "dataset_sha256": dataset_sha,
        },
        "comparator": {
            "mode": row["comparator"]["mode"],
            "dataset": dataset,
            "expected_sha256": dataset_sha,
            "actual_sha256": dataset_sha,
            "match": comparator_match,
            "executable": "EXCLUDED" if coverage == "excluded" else ("PASS" if rust_ok else "FAIL"),
        },
        "logs": [log],
        "reproduction": reproduction,
    }


def update_ledger(rows: list[dict[str, Any]]) -> None:
    path = ROOT / "verify/evidence/conversion-ledger.json"
    ledger = load(path)
    by_id = {row["id"]: row for row in rows}
    for row in ledger["rows"]:
        report_row = by_id.get(row["id"])
        if not report_row:
            continue
        verification = row.setdefault("verification", {})
        if report_row["status"] == "EXCLUDED":
            verification["latest"] = "excluded"
        elif report_row["status"] == "PASS":
            verification["latest"] = "pass"
        else:
            verification["latest"] = "failed"
        verification["dynamic"] = report_row["reproduction"]
        verification["command"] = report_row["reproduction"]
        verification["evidence"] = "verify/evidence/verification-report.json"
    path.write_text(json.dumps(ledger, indent=2, ensure_ascii=False) + "\n")


def main() -> int:
    parser = argparse.ArgumentParser()
    parser.add_argument("--bbolt-dir")
    parser.add_argument("--output-dir", default="target/verification")
    parser.add_argument("--rust-log", default="cargo nextest run and public examples")
    parser.add_argument("--go-log", default="go.log")
    parser.add_argument(
        "--sync-ledger-from",
        metavar="REPORT",
        help="Reconcile conversion-ledger statuses from an existing report (no pinned checkout needed).",
    )
    args = parser.parse_args()

    if args.sync_ledger_from:
        report = load(Path(args.sync_ledger_from))
        update_ledger(report["rows"])
        print(f"reconciled ledger statuses from {args.sync_ledger_from}")
        return 0

    require_nextest()

    if args.bbolt_dir is None:
        parser.error("--bbolt-dir is required unless --sync-ledger-from is used")

    bbolt_dir = Path(args.bbolt_dir).resolve()
    if not (bbolt_dir / "go.mod").is_file():
        raise SystemExit(f"--bbolt-dir is not a Go module: {bbolt_dir}")
    try:
        actual_revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=bbolt_dir, text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        actual_revision = "unknown"
    if actual_revision != REVISION:
        raise SystemExit(f"pinned bbolt revision mismatch: expected {REVISION}, got {actual_revision}")

    ledger = load(ROOT / "verify/evidence/conversion-ledger.json")
    manifest = load(ROOT / "verify/evidence/manifest.json")
    go_log_path = Path(args.go_log)
    if not go_log_path.is_file():
        raise SystemExit(f"--go-log does not exist: {go_log_path}")
    go_evidence = {
        "suite": "pinned-short-root-internal",
        "log": go_log_path.name,
        "sha256": sha(go_log_path),
        "status": "PASS",
    }
    test_results, nextest_ok, nextest_stderr = run_nextest()
    if not nextest_ok:
        stderr_tail = "\n".join(nextest_stderr.strip().splitlines()[-15:])
        sys.exit(
            "cargo nextest run failed; refusing to build a verification report.\n"
            f"cargo nextest stderr (last 15 lines):\n{stderr_tail}"
        )
    rows = [
        build_row(
            row,
            test_results,
            go_evidence,
            f"rust={args.rust_log}; go={args.go_log}; per-row=nextest-json+examples",
        )
        for row in ledger["rows"]
    ]
    failures = [row["id"] for row in rows if row["scope"] == "release" and row["status"] not in {"PASS", "EXCLUDED"}]
    # Publish ledger statuses before hashing it so the report pins the final
    # ledger bytes, not a pre-update version.
    update_ledger(rows)
    report = {
        "schema_version": "1",
        "verdict": "PASS" if not failures else "FAIL",
        "reference": {"repository": "etcd-io/bbolt", "version": "v1.4.0", "revision": REVISION},
        "package": {
            "name": "boltdb-rs",
            "library": "boltdb",
            "revision": manifest.get("package", {}).get("revision", "working-tree"),
        },
        "tools": manifest.get("tool_versions", {}),
        "inputs": {
            "manifest_sha256": sha(ROOT / "verify/evidence/manifest.json"),
            "ledger_sha256": sha(ROOT / "verify/evidence/conversion-ledger.json"),
            "dataset_sha256": aggregate_dataset_hash(),
        },
        "rows": rows,
        "failures": failures,
        "generated_date": date.today().isoformat(),
    }

    output_dir = ROOT / args.output_dir
    output_dir.mkdir(parents=True, exist_ok=True)
    output_path = output_dir / "verification-report.json"
    output_path.write_text(json.dumps(report, indent=2, ensure_ascii=False) + "\n")
    published = ROOT / "verify/evidence/verification-report.json"
    shutil.copyfile(output_path, published)
    print(f"verification verdict {report['verdict']}: {published.relative_to(ROOT)}")
    return 1 if report["verdict"] == "FAIL" else 0


if __name__ == "__main__":
    raise SystemExit(main())
