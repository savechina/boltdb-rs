#!/usr/bin/env python3
"""Validate the verification manifest, ledger, datasets, artifacts, and report."""

from __future__ import annotations

import hashlib
import json
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"
DIRECT_IDS = {
    "bbolt-example-bucket-put": "bucket_put.rs",
    "bbolt-example-bucket-delete": "bucket_delete.rs",
    "bbolt-example-bucket-for-each": "bucket_for_each.rs",
    "bbolt-example-cursor": "cursor.rs",
    "bbolt-example-cursor-reverse": "cursor_reverse.rs",
    "bbolt-example-db-update": "db_update.rs",
    "bbolt-example-db-view": "db_view.rs",
    "bbolt-example-db-begin": "db_begin.rs",
    "bbolt-example-tx-rollback": "tx_rollback.rs",
    "bbolt-example-tx-copy-file": "tx_copy_file.rs",
}
GROUPED_IDS = {
    "grouped-bucket-workflow": "grouped_bucket_workflow.rs",
    "grouped-cursor-workflow": "grouped_cursor_workflow.rs",
    "grouped-db-transaction-workflow": "grouped_db_transaction_workflow.rs",
    "grouped-tx-durability-workflow": "grouped_tx_durability_workflow.rs",
}
SCHEMAS = [
    "conversion-ledger.schema.json",
    "provenance.schema.json",
    "dataset.schema.json",
    "comparator.schema.json",
    "result-event.schema.json",
    "error-kind.schema.json",
    "manifest.schema.json",
    "verification-report.schema.json",
]


def load(path: Path) -> Any:
    try:
        return json.loads(path.read_text())
    except Exception as error:
        fail(f"invalid JSON {path.relative_to(ROOT)}: {error}")


def fail(message: str) -> None:
    print(f"FAIL: {message}", file=sys.stderr)
    sys.exit(1)


def canonical(value: Any) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def file_sha256(path: Path) -> str:
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def aggregate_dataset_sha256() -> str:
    digest = hashlib.sha256()
    for path in sorted((ROOT / "verify/evidence/datasets").glob("*.json")):
        digest.update(path.name.encode())
        digest.update(path.read_bytes())
    return "sha256:" + digest.hexdigest()


def require(condition: bool, message: str) -> None:
    if not condition:
        fail(message)


def check_schemas() -> None:
    for name in SCHEMAS:
        path = ROOT / "verify/evidence/schemas" / name
        require(path.is_file(), f"missing schema {path.relative_to(ROOT)}")
        load(path)


def check_manifest() -> dict[str, Any]:
    manifest = load(ROOT / "verify/evidence/manifest.json")
    require(manifest.get("schema_version") == "1", "manifest schema_version must be 1")
    require(manifest.get("reference", {}).get("revision") == REVISION, "manifest bbolt revision mismatch")
    package = manifest.get("package", {})
    require(package.get("name") == "boltdb-rs", "manifest package name mismatch")
    require(package.get("library") == "boltdb", "manifest library identity mismatch")
    require(isinstance(manifest.get("datasets"), list) and manifest["datasets"], "manifest dataset list is empty")
    for row in manifest["datasets"]:
        path = ROOT / row["path"]
        require(path.is_file(), f"manifest dataset missing: {row['path']}")
        document = load(path)
        expected_payload = {key: value for key, value in document.items() if key != "sha256"}
        actual = "sha256:" + hashlib.sha256(canonical(expected_payload)).hexdigest()
        require(document.get("sha256") == actual, f"dataset hash mismatch: {row['path']}")
        require(row.get("sha256") == actual, f"manifest hash mismatch: {row['path']}")
        require(document.get("bbolt_revision") == REVISION, f"dataset revision mismatch: {row['path']}")
    return manifest


def check_ledger() -> dict[str, Any]:
    ledger = load(ROOT / "verify/evidence/conversion-ledger.json")
    require(ledger.get("schema_version") == "1", "ledger schema_version must be 1")
    require(ledger.get("reference", {}).get("revision") == REVISION, "ledger revision mismatch")
    rows = ledger.get("rows", [])
    require(len(rows) >= 282, f"ledger must cover 282 source rows, has {len(rows)}")
    ids: set[str] = set()
    for row in rows:
        row_id = row.get("id")
        require(isinstance(row_id, str) and row_id, "ledger row lacks id")
        require(row_id not in ids, f"duplicate ledger id {row_id}")
        ids.add(row_id)
        require(row.get("kind") in {"test", "example", "benchmark", "workflow", "module-boundary"}, f"invalid kind {row_id}")
        require(row.get("coverage") in {"direct", "represented", "benchmark-derived", "excluded"}, f"invalid coverage {row_id}")
        reference = row.get("reference", {})
        require(reference.get("entry"), f"row lacks source entry {row_id}")
        require(reference.get("path"), f"row lacks source path {row_id}")
        require(row.get("contracts"), f"row lacks contracts {row_id}")
        require(row.get("comparator", {}).get("mode") in {"semantic-event", "file-bytes", "error-kind"}, f"invalid comparator {row_id}")
        schema = row.get("comparator", {}).get("schema")
        require(schema and (ROOT / schema).is_file(), f"missing comparator schema {row_id}: {schema}")
        status = row.get("verification", {}).get("latest")
        require(status in {"pending", "pass", "failed", "excluded"}, f"invalid status {row_id}: {status}")
        if row["coverage"] == "excluded":
            require(row.get("exclusion", {}).get("requirement") == "FR-010", f"exclusion lacks FR-010 {row_id}")
        else:
            require(row.get("inputs"), f"in-scope row lacks inputs {row_id}")
            dataset_path = row.get("inputs", {}).get("dataset")
            require(dataset_path, f"in-scope row lacks dataset {row_id}")
            dataset_file = ROOT / dataset_path
            require(dataset_file.is_file(), f"dataset missing {row_id}: {dataset_path}")
            dataset_document = load(dataset_file)
            payload = {key: value for key, value in dataset_document.items() if key != "sha256"}
            expected_dataset_hash = "sha256:" + hashlib.sha256(canonical(payload)).hexdigest()
            require(
                dataset_document.get("sha256") == expected_dataset_hash,
                f"dataset hash mismatch {row_id}: {dataset_path}",
            )
            require(
                dataset_document.get("bbolt_revision") == REVISION,
                f"dataset revision mismatch {row_id}: {dataset_path}",
            )
            artifacts = row.get("rust_artifacts", [])
            require(bool(artifacts), f"in-scope row lacks artifacts {row_id}")
            for artifact in artifacts:
                require((ROOT / artifact).is_file(), f"artifact missing {row_id}: {artifact}")
            targets = row.get("rust_targets", [])
            require(
                bool(targets) or row["kind"] in {"example", "workflow"},
                f"in-scope row lacks named executable targets {row_id}",
            )
            for target in targets:
                check_target(row_id, target)
        provenance = row.get("provenance", {})
        if provenance.get("origin") == "llm-assisted":
            for field in ("model_tool_version", "task_digest", "reviewer", "review_date"):
                require(provenance.get(field), f"LLM row lacks {field}: {row_id}")
    for row_id, filename in DIRECT_IDS.items():
        require(row_id in ids, f"missing direct ledger row {row_id}")
        path = ROOT / "examples" / filename
        source = path.read_text()
        require(f"Conversion ledger ID: {row_id}" in source, f"example ledger metadata mismatch: {path.name}")
    for row_id, filename in GROUPED_IDS.items():
        require(row_id in ids, f"missing grouped ledger row {row_id}")
        path = ROOT / "examples" / filename
        source = path.read_text()
        require(f"Conversion ledger ID: {row_id}" in source, f"grouped ledger metadata mismatch: {path.name}")
    return ledger


def check_target(row_id: str, target: str) -> None:
    path_text, separator, symbol = target.rpartition(":")
    require(bool(separator and path_text and symbol), f"invalid executable target {row_id}: {target}")
    path = ROOT / path_text
    require(path.is_file(), f"target file missing {row_id}: {path_text}")
    source = path.read_text()
    require(
        f"fn {symbol}" in source or f'"{symbol}"' in source or f"::{symbol}" in source,
        f"target symbol missing {row_id}: {target}",
    )


def check_report(ledger: dict[str, Any], strict: bool) -> None:
    path = ROOT / "verify/evidence/verification-report.json"
    if not strict:
        return
    require(path.is_file(), "release validation requires verify/evidence/verification-report.json")
    report = load(path)
    require(report.get("verdict") == "PASS", "verification report verdict is not PASS")
    require(report.get("reference", {}).get("revision") == REVISION, "report revision mismatch")
    inputs = report.get("inputs", {})
    require(
        inputs.get("manifest_sha256") == file_sha256(ROOT / "verify/evidence/manifest.json"),
        "report manifest hash is stale",
    )
    require(
        inputs.get("ledger_sha256") == file_sha256(ROOT / "verify/evidence/conversion-ledger.json"),
        "report ledger hash is stale",
    )
    require(
        inputs.get("dataset_sha256") == aggregate_dataset_sha256(),
        "report dataset aggregate hash is stale",
    )
    ids = {row["id"] for row in ledger["rows"]}
    seen: set[str] = set()
    for row in report.get("rows", []):
        row_id = row.get("id")
        require(row_id in ids, f"report has unknown row {row_id}")
        seen.add(row_id)
        if row.get("scope") == "release":
            require(row.get("status") in {"PASS", "EXCLUDED"}, f"failed release row {row_id}: {row.get('status')}")
            require(row.get("reproduction"), f"release row lacks reproduction {row_id}")
            comparator = row.get("comparator")
            require(isinstance(comparator, dict), f"release row lacks comparator evidence {row_id}")
            require(comparator.get("match") is True, f"release row comparator mismatch {row_id}")
    require(ids <= seen, f"report omits ledger rows: {sorted(ids - seen)[:10]}")


def main() -> int:
    strict = "--strict" in sys.argv
    check_schemas()
    check_manifest()
    ledger = check_ledger()
    check_report(ledger, strict)
    print("verification artifacts valid")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
