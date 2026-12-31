#!/usr/bin/env python3
"""Validate the verification manifest, ledger, datasets, artifacts, and report."""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT / "scripts"))
import verification_report  # noqa: E402
import paired_outputs  # noqa: E402
import _schema_validate  # noqa: E402
import evidence_guard  # noqa: E402
from evidence_guard import (  # noqa: E402
    FUZZ_GUARD_PATHS,
    KANI_GUARD_PATHS,
    MANIFEST_GUARD_PATHS,
    PERF_GUARD_PATHS,
)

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
    "fuzz-evidence.schema.json",
    "performance-evidence.schema.json",
    "mutation-evidence.schema.json",
    "kani-gate.schema.json",
    "formal-coverage-ledger.schema.json",
    "requirements-traceability.schema.json",
]
TRACEABILITY_IDS = {
    "FR-008",
    "FR-009",
    "FR-017",
    "FR-023",
    "FR-029",
    "FR-030",
    "FR-034",
    "FR-063",
    "FR-064",
    "FR-065",
    "FR-066",
    "FR-067",
    "FR-068",
    "FR-069",
    "SC-001",
    "SC-002",
    "SC-004",
    "SC-006",
    "SC-007",
    "SC-008",
    "SC-009",
    "SC-010",
    "SC-030",
    "SC-033",
    "SC-034",
    "SC-035",
    "SC-036",
    "SC-037",
    "SC-038",
    "SC-039",
}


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


def check_requirements_traceability() -> None:
    path = ROOT / "verify/evidence/requirements-traceability.json"
    require(path.is_file(), "missing requirements traceability appendix")
    document = load(path)
    require(document.get("schema_version") == 1, "requirements traceability schema_version must be 1")
    rows = document.get("requirements")
    require(isinstance(rows, list) and rows, "requirements traceability rows are empty")
    seen: set[str] = set()
    for row in rows:
        requirement = row.get("id")
        require(
            isinstance(requirement, str)
            and len(requirement) == 6
            and requirement[:3] in {"FR-", "SC-"}
            and requirement[3:].isdigit(),
            f"invalid traceability requirement id: {requirement}",
        )
        require(requirement not in seen, f"duplicate traceability requirement: {requirement}")
        seen.add(requirement)
        require(
            row.get("kind") in {"behavior", "process", "quality"},
            f"invalid traceability kind: {requirement}",
        )
        tasks = row.get("tasks")
        require(isinstance(tasks, list) and tasks, f"traceability row lacks tasks: {requirement}")
        for task in tasks:
            require(
                isinstance(task, str)
                and len(task) == 4
                and task[0] == "T"
                and task[1:].isdigit(),
                f"invalid traceability task id for {requirement}: {task}",
            )
        evidence = row.get("evidence")
        require(
            isinstance(evidence, list) and evidence,
            f"traceability row lacks evidence: {requirement}",
        )
        for artifact in evidence:
            require(
                isinstance(artifact, str) and artifact and (ROOT / artifact).is_file(),
                f"traceability evidence missing for {requirement}: {artifact}",
            )
        require(bool(row.get("note")), f"traceability row lacks note: {requirement}")
    missing = TRACEABILITY_IDS - seen
    require(not missing, f"traceability appendix omits requirements: {sorted(missing)}")


def check_manifest() -> None:
    manifest = load(ROOT / "verify/evidence/manifest.json")
    require(manifest.get("schema_version") == "1", "manifest schema_version must be 1")
    require(manifest.get("reference", {}).get("revision") == REVISION, "manifest bbolt revision mismatch")
    package = manifest.get("package", {})
    require(package.get("name") == "boltdb-rs", "manifest package name mismatch")
    require(package.get("library") == "boltdb", "manifest library identity mismatch")
    require(isinstance(manifest.get("datasets"), list) and manifest["datasets"], "manifest dataset list is empty")
    # Bind the bundle to its producer before checking individual datasets.
    check_evidence_revision(manifest)
    for row in manifest["datasets"]:
        path = ROOT / row["path"]
        require(path.is_file(), f"manifest dataset missing: {row['path']}")
        document = load(path)
        expected_payload = {key: value for key, value in document.items() if key != "sha256"}
        actual = "sha256:" + hashlib.sha256(canonical(expected_payload)).hexdigest()
        require(document.get("sha256") == actual, f"dataset hash mismatch: {row['path']}")
        require(row.get("sha256") == actual, f"manifest hash mismatch: {row['path']}")
        require(document.get("bbolt_revision") == REVISION, f"dataset revision mismatch: {row['path']}")
        if str(document.get("id", "")).startswith("represented-"):
            inputs = document.get("inputs", {})
            operations = inputs.get("operations")
            require(
                isinstance(operations, list) and bool(operations),
                f"represented dataset {document.get('id')} lacks mined operations",
            )
            require(
                all(isinstance(item, dict) and item.get("kind") != "reference-case" for item in operations),
                f"represented dataset {document.get('id')} retains a reference-case placeholder",
            )
            require(
                all("call" in item and "line" in item for item in operations),
                f"represented dataset {document.get('id')} lacks operation call/line fields",
            )
            source_inputs = inputs.get("source_inputs")
            require(
                isinstance(source_inputs, list) and bool(source_inputs),
                f"represented dataset {document.get('id')} lacks source inputs",
            )
            fixture = inputs.get("fixture", {})
            require(
                isinstance(fixture, dict)
                and isinstance(fixture.get("manifest"), str)
                and (ROOT / fixture["manifest"]).is_file(),
                f"represented dataset {document.get('id')} lacks a fixture manifest",
            )
            mining = inputs.get("mining", {})
            require(
                isinstance(mining, dict)
                and isinstance(mining.get("source_sha256"), str)
                and bool(mining["source_sha256"]),
                f"represented dataset {document.get('id')} lacks source mining provenance",
            )
            expected = document.get("expected", {})
            require(
                bool(expected.get("visible_state")) or bool(expected.get("errors")),
                f"represented dataset {document.get('id')} lacks expected state/errors",
            )
            require(
                isinstance(document.get("invariants"), list) and bool(document.get("invariants")),
                f"represented dataset {document.get('id')} lacks invariants",
            )


def _require_clean_guard_tree(label: str, head: str, paths: list[str]) -> None:
    dirty = subprocess.run(
        ["git", "status", "--porcelain", "--", *paths],
        cwd=ROOT,
        text=True,
        capture_output=True,
    )
    require(
        dirty.returncode == 0,
        f"cannot check {label} dirty tree: {dirty.stderr.strip()}",
    )
    require(
        not dirty.stdout.strip(),
        f"{label} is recorded at HEAD {head} with a dirty implementation/verification tree:\n"
        f"{dirty.stdout.rstrip()}\n"
        "commit the implementation and regenerate evidence",
    )


def _require_tree_digest(value: Any, label: str) -> str:
    require(
        isinstance(value, str)
        and len(value) == 71
        and value.startswith("sha256:")
        and all(character in "0123456789abcdef" for character in value[7:]),
        f"{label} must record a sha256 implementation_tree_digest",
    )
    return value


def _head_revision() -> str:
    try:
        return subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError) as error:
        fail(f"cannot verify evidence revision without a git checkout: {error}")


def check_evidence_revision(manifest: dict[str, Any]) -> None:
    package = manifest.get("package", {})
    recorded = package.get("revision")
    require(
        isinstance(recorded, str)
        and len(recorded) == 40
        and all(character in "0123456789abcdef" for character in recorded)
        and recorded != "working-tree",
        "manifest package revision must be a concrete git revision",
    )
    digest = _require_tree_digest(
        package.get("implementation_tree_digest"), "manifest package"
    )
    head = _head_revision()
    _require_clean_guard_tree("verification evidence", head, MANIFEST_GUARD_PATHS)
    actual = evidence_guard.tree_digest(ROOT, "HEAD", MANIFEST_GUARD_PATHS)
    require(
        actual == digest,
        f"verification evidence is stale: implementation or verification sources changed since {recorded} "
        f"(recorded tree {digest}, current tree {actual}); regenerate the evidence at the current revision",
    )


ASSERTION_CLASSES = {"error-kind", "return-shape", "committed-state"}


def check_formal_evidence_reference(row_id: str, formal: Any) -> None:
    require(isinstance(formal, str) and formal, f"row formal evidence must be a non-empty string {row_id}: {formal}")
    for token in formal.replace("+", " ").split():
        candidate = token.strip(",;")
        if candidate.endswith(".rs") or "/" in candidate:
            require((ROOT / candidate).is_file(), f"row formal evidence cites a missing file {row_id}: {candidate}")


def check_ledger() -> dict[str, Any]:
    ledger = load(ROOT / "verify/evidence/conversion-ledger.json")
    _schema_ok(ledger, "conversion-ledger.schema.json", "conversion ledger")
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
        formal = row.get("verification", {}).get("formal")
        if formal is not None:
            check_formal_evidence_reference(row_id, formal)
        if row["coverage"] == "excluded":
            require(row.get("exclusion", {}).get("requirement") == "FR-010", f"exclusion lacks FR-010 {row_id}")
            require(
                "assertion_class" not in row,
                f"excluded row must not claim an assertion class (FR-058): {row_id}",
            )
        else:
            assertion_class = row.get("assertion_class")
            require(
                assertion_class in ASSERTION_CLASSES,
                f"row must declare the reference assertion class it exercises, "
                f"one of {sorted(ASSERTION_CLASSES)}; constant-only or adjacent mappings "
                f"do not qualify (FR-058): {row_id}: {assertion_class!r}",
            )
            if assertion_class == "error-kind":
                require(
                    row["comparator"]["mode"] == "error-kind",
                    f"row declares the error-kind assertion class but its comparator is "
                    f"{row['comparator']['mode']} (adjacent mapping, FR-058): {row_id}",
                )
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
        _schema_ok(provenance, "provenance.schema.json", f"ledger provenance {row_id}")
        require(provenance.get("origin") != "automated", f"automated run cannot review ledger row {row_id}")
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
    path = ROOT / verification_report.ARCHIVE
    if not strict:
        return
    require(path.is_file(), "release validation requires verify/evidence/verification-report.json.gz")
    try:
        report = verification_report.load(path)
    except (ValueError, OSError) as error:
        fail(str(error))
    require(report.get("verdict") == "PASS", "verification report verdict is not PASS")
    require(report.get("reference", {}).get("revision") == REVISION, "report revision mismatch")
    manifest = load(ROOT / "verify/evidence/manifest.json")
    require(manifest["report"]["path"] == verification_report.ARCHIVE.as_posix(),
            "manifest points to the wrong verification report")
    report_digest = _require_tree_digest(
        report.get("package", {}).get("implementation_tree_digest"),
        "verification report package",
    )
    require(
        report_digest == manifest.get("package", {}).get("implementation_tree_digest"),
        "report implementation_tree_digest does not match manifest",
    )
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
    indexed = {row["id"]: row for row in ledger["rows"]}
    ids = set(indexed)
    seen: set[str] = set()
    for row in report.get("rows", []):
        row_id = row.get("id")
        require(row_id in ids, f"report has unknown row {row_id}")
        require(row_id not in seen, f"duplicate report row {row_id}")
        seen.add(row_id)
        source = indexed[row_id]
        if source["coverage"] != "excluded":
            require(row.get("scope") == "release" and row.get("status") == "PASS", f"missing release result {row_id}")
            digest = load(ROOT / source["inputs"]["dataset"])["sha256"]
            mode = source["comparator"]["mode"]
            comparison = row.get("comparator", {})
            rule = "per_engine" if row_id in paired_outputs.PER_ENGINE else "equal"
            require(comparison.get("acceptance") == rule, f"incorrect acceptance rule {row_id}")
            require(comparison.get("mode") == mode and paired_outputs.matches(
                comparison.get("observations"), row_id, digest, mode
            ), f"missing or nonconforming paired outputs {row_id}")
        if row.get("scope") == "release":
            require(row.get("status") in {"PASS", "EXCLUDED"}, f"failed release row {row_id}: {row.get('status')}")
            require(row.get("reproduction"), f"release row lacks reproduction {row_id}")
            comparator = row.get("comparator")
            require(isinstance(comparator, dict), f"release row lacks comparator evidence {row_id}")
            require(comparator.get("match") is True, f"release row comparator mismatch {row_id}")
    require(ids <= seen, f"report omits ledger rows: {sorted(ids - seen)[:10]}")
    fuzz_block = report.get("fuzz_evidence")
    if fuzz_block is not None:
        evidence_path = ROOT / "verify/evidence/fuzz/last-run.json"
        require(
            fuzz_block.get("path") == "verify/evidence/fuzz/last-run.json",
            "report fuzz_evidence.path must name verify/evidence/fuzz/last-run.json",
        )
        require(
            fuzz_block.get("sha256") == file_sha256(evidence_path),
            "report fuzz_evidence hash is stale",
        )
        require(
            fuzz_block.get("all_pass") is True,
            "report fuzz_evidence records a non-PASS fuzz run",
        )



FUZZ_TARGETS = {
    "kv_model",
    "nested_bucket_model",
    "cursor_order",
    "transaction_export",
    "freelist_churn",
    "writer_serialization",
    "malformed_file_recovery",
    "meta_semantic_constraints",
    "durable_reopen",
    "regime_model",
}
FUZZ_MODEL_TARGETS = {
    "kv_model",
    "nested_bucket_model",
    "cursor_order",
    "transaction_export",
    "freelist_churn",
    "durable_reopen",
    "regime_model",
}
FUZZ_INVARIANT_TARGETS = FUZZ_TARGETS - {"meta_semantic_constraints"}
FUZZ_WEEKLY_MIN_RUN_LIMIT = 200000

FUZZ_FRESHNESS_DAYS = 14

def _schema_ok(document: Any, schema_name: str, label: str) -> None:
    schema_path = ROOT / "verify/evidence/schemas" / schema_name
    require(schema_path.is_file(), f"missing schema {schema_name}")
    schema = load(schema_path)
    try:
        _schema_validate.validate(document, schema, label, schema_path.parent)
    except _schema_validate.ValidationError as error:
        fail(f"{label} fails {schema_name}: {error}")
    except _schema_validate.SchemaError as error:
        fail(f"{label}: schema {schema_name} is not validatable: {error}")


def _git_revision_fresh(recorded: str, digest: Any, label: str, paths: list[str]) -> None:
    require(
        isinstance(recorded, str)
        and len(recorded) == 40
        and all(character in "0123456789abcdef" for character in recorded),
        f"{label} must record the 40-hex implementation revision it exercised",
    )
    recorded_digest = _require_tree_digest(digest, label)
    head = _head_revision()
    _require_clean_guard_tree(label, head, paths)
    actual = evidence_guard.tree_digest(ROOT, "HEAD", paths)
    require(
        actual == recorded_digest,
        f"{label} is stale: guarded sources changed since {recorded} "
        f"(recorded tree {recorded_digest}, current tree {actual})",
    )


def check_replay_corpus() -> None:
    directory = ROOT / "tests/corpus/differential"
    require(directory.is_dir(), "missing replay corpus directory tests/corpus/differential")
    require((directory / "README.md").is_file(), "missing replay corpus README.md")
    for path in sorted(directory.glob("*.jsonl")):
        lines = [line for line in path.read_text().splitlines() if line.strip()]
        require(lines, f"empty replay corpus file: {path.name}")
        try:
            header = json.loads(lines[0])
        except Exception as error:
            fail(f"invalid replay corpus header {path.name}: {error}")
        require(
            isinstance(header, dict)
            and all(key in header for key in ("page_size", "value_size", "seed")),
            f"replay corpus header missing fields: {path.name}",
        )


def check_fuzz_evidence(required: bool) -> None:
    _check_fuzz_document(
        ROOT / "verify/evidence/fuzz/last-run.json",
        "fuzz evidence",
        required=required,
        weekly=False,
    )
    _check_fuzz_document(
        ROOT / "verify/evidence/fuzz/weekly-last-run.json",
        "weekly fuzz evidence",
        required=required,
        weekly=True,
    )


def _check_fuzz_document(path: Path, label: str, required: bool, weekly: bool) -> None:
    if not path.is_file():
        require(not required, f"missing {label}: {path.relative_to(ROOT)}")
        return
    document = load(path)
    _schema_ok(document, "fuzz-evidence.schema.json", label)
    require(document.get("schema_version") == "1", f"{label} schema_version must be 1")
    generated = document.get("generated_date")
    try:
        generated_date = datetime.date.fromisoformat(generated)
    except Exception:
        fail(f"invalid {label} generated_date: {generated!r}")
    budget = document.get("budget", {})
    require(
        isinstance(budget.get("run_limit"), int) and budget["run_limit"] >= 1,
        f"{label} must declare a run-limit budget",
    )
    if "max_total_time" in budget:
        require(
            isinstance(budget["max_total_time"], int)
            and budget["max_total_time"] >= 1,
            f"{label} max_total_time must be a positive number of seconds",
        )
    if weekly:
        require(
            budget["run_limit"] >= FUZZ_WEEKLY_MIN_RUN_LIMIT,
            f"{label} run_limit {budget['run_limit']} is below the weekly extended budget "
            f"{FUZZ_WEEKLY_MIN_RUN_LIMIT}",
        )
        require(
            document.get("run_kind") == "weekly_extended",
            f"{label} must record run_kind weekly_extended",
        )
        workflow_run = document.get("workflow_run")
        require(
            isinstance(workflow_run, str)
            and workflow_run.startswith("https://github.com/")
            and "/actions/runs/" in workflow_run,
            f"{label} must cite the GitHub Actions workflow run URL",
        )
    else:
        require(
            document.get("run_kind") in {"ci", "weekly_extended"},
            f"{label} must record run_kind ci or weekly_extended",
        )
    scope = document.get("scope", {})
    require(scope.get("seed"), f"{label} must declare a non-empty seed scope")
    require(scope.get("corpus_root"), f"{label} must declare the corpus root")
    scope_targets = scope.get("targets", [])
    require(
        isinstance(scope_targets, list)
        and len(scope_targets) == len(FUZZ_TARGETS)
        and set(scope_targets) == FUZZ_TARGETS,
        f"{label} scope must name exactly the ten declared targets",
    )
    toolchain = document.get("toolchain")
    require(isinstance(toolchain, dict), f"{label} toolchain missing")
    for field in ["cargo_fuzz", "sanitizer", "rustc"]:
        require(isinstance(toolchain.get(field), str), f"{label} toolchain.{field} missing")
    require(toolchain.get("sanitizer") in {"address", "none", "memory", "thread"}, f"invalid {label} sanitizer")
    runs = document.get("runs")
    require(isinstance(runs, list) and len(runs) >= len(FUZZ_TARGETS), f"{label} requires all ten target runs")
    targets = set()
    for run in runs:
        require(isinstance(run, dict), f"{label} run must be an object")
        for field in ["target", "seed", "run_limit", "sanitizer", "status", "corpus", "minimized_failures", "instrumentation"]:
            require(field in run, f"{label} run missing {field}")
        require(isinstance(run["target"], str) and run["target"], f"invalid fuzz target in {label}")
        require(run["target"] not in targets, f"duplicate fuzz target in {label}: {run['target']}")
        targets.add(run["target"])
        require(
            isinstance(run["seed"], str) and run["seed"],
            f"{label} run seed must be a non-empty string: {run['target']}",
        )
        require(
            isinstance(run["run_limit"], int) and run["run_limit"] >= budget["run_limit"],
            f"{label} run below the declared run-limit budget: {run['target']}",
        )
        require(run["status"] in {"PASS", "FAIL", "TIMEOUT"}, f"invalid fuzz status in {label}")
        require(run["sanitizer"] in {"address", "none", "memory", "thread"}, f"invalid run sanitizer in {label}")
        instrumentation = run["instrumentation"]
        require(isinstance(instrumentation, dict), f"{label} run instrumentation missing: {run['target']}")
        expected_model = run["target"] in FUZZ_MODEL_TARGETS
        expected_invariants = run["target"] in FUZZ_INVARIANT_TARGETS
        require(
            instrumentation.get("oracle_checked") is True,
            f"{label} run lacks oracle_checked instrumentation: {run['target']}",
        )
        require(
            instrumentation.get("invariants_checked") is expected_invariants,
            f"{label} run invariants_checked={instrumentation.get('invariants_checked')} "
            f"does not match target expectation {expected_invariants}: {run['target']}",
        )
        require(
            instrumentation.get("model_compared") is expected_model,
            f"{label} run model_compared={instrumentation.get('model_compared')} "
            f"does not match target expectation {expected_model}: {run['target']}",
        )
        require(
            isinstance(instrumentation.get("coverage_guided"), bool),
            f"{label} run coverage_guided must be boolean: {run['target']}",
        )
        require(isinstance(run["minimized_failures"], list), f"{label} minimized_failures must be a list")
        if run["status"] == "PASS":
            require(not run["minimized_failures"], f"{label} PASS run retains minimized failures: {run['target']}")
        require(required is False or run["status"] == "PASS", f"{label} target not PASS: {run['target']}")
    require(targets == FUZZ_TARGETS, f"{label} target set mismatch: {sorted(FUZZ_TARGETS ^ targets)}")
    provenance = document.get("provenance")
    if provenance is not None:
        _schema_ok(provenance, "provenance.schema.json", f"{label} provenance")
        if provenance.get("origin") == "llm-assisted":
            for field in ("model_tool_version", "task_digest", "reviewer", "review_date"):
                require(provenance.get(field), f"{label} provenance lacks {field}")
    revision = document.get("revision")
    require(
        isinstance(revision, str)
        and len(revision) == 40
        and all(character in "0123456789abcdef" for character in revision),
        f"{label} must record the 40-hex implementation revision it exercised",
    )
    digest = _require_tree_digest(document.get("implementation_tree_digest"), label)
    if weekly:
        usable_revision = subprocess.run(
            ["git", "cat-file", "-e", f"{revision}^{{commit}}"],
            cwd=ROOT,
            capture_output=True,
        )
        require(
            usable_revision.returncode == 0,
            f"{label} recorded revision unavailable: {revision}. Fetch full history before validation.",
        )
        # Pre-v2 weekly runs included the unmodified fuzz/Cargo.lock blob.
        recorded_tree = evidence_guard.tree_digest(
            ROOT, revision, FUZZ_GUARD_PATHS,
            normalize_fuzz_lock=document.get("digest_version", 1) == 2,
        )
        require(
            recorded_tree == digest,
            f"{label} implementation_tree_digest does not match recorded revision {revision} "
            f"(recorded {digest}, revision tree {recorded_tree})",
        )
    else:
        require(document.get("digest_version") == 2, f"{label} requires digest_version 2")
    if required:
        if not weekly:
            _git_revision_fresh(revision, digest, label, FUZZ_GUARD_PATHS)
        age_days = (datetime.date.today() - generated_date).days
        require(
            0 <= age_days <= FUZZ_FRESHNESS_DAYS,
            f"{label} is stale: generated {generated} ({age_days} days old, "
            f"freshness budget is {FUZZ_FRESHNESS_DAYS} days)",
        )


PERF_REQUIRED_CASES = (
    "point_get",
    "ordered_range_scan",
    "update_commit",
    "put_path_discard_logger",
    "remap_churn",
    "reader_writer_churn",
)
PERF_FRESHNESS_DAYS = 14


def check_performance_evidence(required: bool) -> None:
    path = ROOT / "verify/evidence/performance/last-run.json"
    if not path.is_file():
        require(not required, "missing performance evidence: verify/evidence/performance/last-run.json")
        return
    document = load(path)
    _schema_ok(document, "performance-evidence.schema.json", "performance evidence")
    generated = document.get("generated_date")
    try:
        generated_date = datetime.date.fromisoformat(generated)
    except Exception:
        fail(f"invalid performance evidence generated_date: {generated!r}")
    revision = document.get("revision")
    require(
        isinstance(revision, str)
        and len(revision) == 40
        and all(character in "0123456789abcdef" for character in revision),
        "performance evidence must record the 40-hex implementation revision it exercised",
    )
    digest = _require_tree_digest(
        document.get("implementation_tree_digest"), "performance evidence"
    )
    if required:
        _git_revision_fresh(revision, digest, "performance evidence", PERF_GUARD_PATHS)
        age_days = (datetime.date.today() - generated_date).days
        require(
            0 <= age_days <= PERF_FRESHNESS_DAYS,
            f"performance evidence is stale: generated {generated} ({age_days} days old, "
            f"freshness budget is {PERF_FRESHNESS_DAYS} days)",
        )
    allocation_counts = document.get("allocation_counts", {})
    require(
        isinstance(allocation_counts.get("read_point_get_records"), int)
        and not isinstance(allocation_counts.get("read_point_get_records"), bool)
        and allocation_counts["read_point_get_records"] == 0,
        "performance evidence must record zero mapped point-read allocations",
    )
    require(
        isinstance(allocation_counts.get("scan_records"), int)
        and not isinstance(allocation_counts.get("scan_records"), bool)
        and allocation_counts["scan_records"] == 0,
        "performance evidence must record zero mapped scan allocations",
    )
    require(
        isinstance(allocation_counts.get("commit_update"), int)
        and not isinstance(allocation_counts.get("commit_update"), bool)
        and allocation_counts["commit_update"] >= 0,
        "performance evidence must record numeric commit_update allocations",
    )
    lock_hold = document.get("lock_hold_timings_ns", {})
    for field in ("commit", "read_begin", "scan"):
        require(
            isinstance(lock_hold.get(field), int)
            and not isinstance(lock_hold.get(field), bool)
            and lock_hold[field] > 0,
            f"performance evidence lacks positive lock-hold timing: {field}",
        )
        wait = document.get("lock_wait_timings_ns", {}).get(field)
        elapsed = document.get("operation_timings_ns", {}).get(field)
        require(
            type(wait) is int and type(elapsed) is int and wait >= 0
            and elapsed >= wait + lock_hold[field],
            f"performance evidence lacks consistent wait/hold/elapsed times: {field}",
        )
    cases = document.get("criterion_cases")
    require(
        isinstance(cases, list) and set(cases) == set(PERF_REQUIRED_CASES),
        "performance evidence criterion_cases must name the six required cases",
    )
    measurements = document.get("criterion_measurements", {})
    require(
        isinstance(measurements, dict) and set(measurements) == set(PERF_REQUIRED_CASES),
        "performance evidence criterion_measurements must cover the six required cases",
    )
    for case in PERF_REQUIRED_CASES:
        row = measurements.get(case)
        require(isinstance(row, dict), f"missing Criterion measurement: {case}")
        mean = row.get("mean_ns")
        baseline = row.get("baseline_mean_ns")
        ratio = row.get("ratio")
        require(
            isinstance(mean, (int, float))
            and not isinstance(mean, bool)
            and mean > 0,
            f"Criterion measurement mean_ns must be positive: {case}",
        )
        require(
            isinstance(baseline, (int, float))
            and not isinstance(baseline, bool)
            and baseline > 0,
            f"Criterion measurement baseline_mean_ns must be positive: {case}",
        )
        require(
            isinstance(ratio, (int, float))
            and not isinstance(ratio, bool)
            and ratio > 0,
            f"Criterion measurement ratio must be positive: {case}",
        )
        expected = mean / baseline
        require(
            abs(ratio - expected) <= max(1e-6, expected * 1e-6),
            f"Criterion measurement ratio {ratio} does not equal mean/baseline {expected}: {case}",
        )
        require(row.get("status") == "PASS", f"Criterion measurement is not PASS: {case}")
        require(ratio <= 1.05, f"Criterion measurement exceeds the 1.05 budget: {case}")


def check_mutation_evidence() -> None:
    path = ROOT / "verify/evidence/mutation/last-run.json"
    require(path.is_file(), "missing mutation evidence: verify/evidence/mutation/last-run.json")
    document = load(path)
    _schema_ok(document, "mutation-evidence.schema.json", "mutation evidence")
    try:
        datetime.date.fromisoformat(document.get("generated_date"))
    except Exception:
        fail(f"invalid mutation evidence generated_date: {document.get('generated_date')!r}")
    for scope_file in document.get("scope", []):
        require((ROOT / scope_file).is_file(), f"mutation evidence scope file missing: {scope_file}")
    budget = document.get("budget", {})
    if document.get("mode") == "enforced":
        require(
            document.get("named", {}).get("ratio", 0.0) >= budget.get("named_ratio", 1.0),
            "mutation evidence below the declared named budget",
        )
        require(
            document.get("overall", {}).get("ratio", 0.0) >= budget.get("overall_ratio", 1.0),
            "mutation evidence below the declared overall budget",
        )
    else:
        require(
            document.get("mode") == "baseline",
            f"invalid mutation evidence mode: {document.get('mode')!r}",
        )


KANI_FRESHNESS_DAYS = 14
def check_kani_gate_evidence(required: bool = False) -> None:
    path = ROOT / "verify/evidence/kani/last-run.json"
    if not path.is_file():
        require(not required, "missing Kani gate evidence: verify/evidence/kani/last-run.json")
        return
    document = load(path)
    _schema_ok(document, "kani-gate.schema.json", "kani gate evidence")
    require(
        document.get("schema_version") == "1",
        "kani gate evidence schema_version must be 1",
    )
    require(
        document.get("skip") is False,
        "kani gate evidence records a skip; a skip is not release evidence",
    )
    require(document.get("result") == "PASS", "kani gate evidence result is not PASS")
    revision = document.get("revision")
    require(
        isinstance(revision, str)
        and len(revision) == 40
        and all(character in "0123456789abcdef" for character in revision),
        "kani gate evidence must record the 40-hex implementation revision it exercised",
    )
    digest = _require_tree_digest(
        document.get("implementation_tree_digest"), "kani gate evidence"
    )
    generated = document.get("generated_date")
    try:
        generated_date = datetime.date.fromisoformat(generated)
    except Exception:
        fail(f"invalid Kani gate evidence generated_date: {generated!r}")
    if required:
        _git_revision_fresh(revision, digest, "kani gate evidence", KANI_GUARD_PATHS)
        age_days = (datetime.date.today() - generated_date).days
        require(
            0 <= age_days <= KANI_FRESHNESS_DAYS,
            f"kani gate evidence is stale: generated {generated} ({age_days} days old, "
            f"freshness budget is {KANI_FRESHNESS_DAYS} days)",
        )
    pin_path = ROOT / "verify/formal/kani/kani.json"
    require(pin_path.is_file(), "missing Kani toolchain pin: verify/formal/kani/kani.json")
    pin = load(pin_path)
    toolchain = document.get("toolchain")
    require(isinstance(toolchain, dict), "kani gate evidence toolchain is missing")
    for field in ("kani", "cbmc", "rust_toolchain"):
        require(
            isinstance(toolchain.get(field), str) and toolchain.get(field) == pin.get(field),
            f"kani gate evidence is stale: toolchain.{field} "
            f"{toolchain.get(field)!r} != pinned {pin.get(field)!r}",
        )
    manifest_path = ROOT / "verify/formal/kani/harnesses.json"
    require(manifest_path.is_file(), "missing Kani harness manifest: verify/formal/kani/harnesses.json")
    manifest = load(manifest_path)
    declared = sum(len(row.get("proofs", [])) for row in manifest.get("harnesses", []))
    harness_count = document.get("harness_count")
    require(
        isinstance(harness_count, int) and not isinstance(harness_count, bool),
        "kani gate evidence harness_count must be an integer",
    )
    require(
        harness_count == declared,
        f"kani gate evidence harness_count mismatch: {harness_count} != manifest total {declared}",
    )
    expected_digest = hashlib.sha256(
        json.dumps(
            {
                "kani": pin["kani"],
                "cbmc": pin["cbmc"],
                "rust_toolchain": pin["rust_toolchain"],
                "harness_count": declared,
                "skip": False,
            },
            sort_keys=True,
        ).encode()
    ).hexdigest()
    require(
        document.get("config_digest") == "sha256:" + expected_digest,
        "kani gate evidence config_digest mismatch: marker does not bind to the pinned toolchain and harness manifest",
    )


def check_formal_coverage_ledger() -> None:
    path = ROOT / "verify/evidence/formal-coverage-ledger.json"
    require(path.is_file(), "missing formal coverage ledger verify/evidence/formal-coverage-ledger.json")
    document = load(path)
    _schema_ok(document, "formal-coverage-ledger.schema.json", "formal coverage ledger")
    verus_modules = document.get("verus_modules", {})
    source_dir = ROOT / verus_modules.get("source_dir", "verify/formal/src")
    derived = 0
    if source_dir.is_dir():
        for rust_file in source_dir.glob("*.rs"):
            for line in rust_file.read_text().splitlines():
                if line.lstrip().startswith("proof fn") or line.lstrip().startswith("pub proof fn"):
                    derived += 1
    recorded = verus_modules.get("proof_count")
    require(
        isinstance(recorded, int) and recorded == derived,
        f"formal coverage ledger proof_count {recorded} != {derived} proof fn declarations in verify/formal/src",
    )
    for category in document.get("fr045_unsafe_categories", []):
        for entry in category.get("dynamic_tests", []):
            check_path_symbols(str(entry), f"formal ledger {category.get('id')} dynamic test")
    for property_row in document.get("sampled_properties", []):
        check_path_symbols(str(property_row.get("artifact", "")), f"sampled property {property_row.get('id')}")
    require(
        bool(document.get("sampled_properties")),
        "formal coverage ledger must record sampled_properties (FR-051)",
    )
    require(
        bool(document.get("fuzz_seed_scope")),
        "formal coverage ledger must record the fuzz seed scope (FR-051)",
    )
    provenance = document.get("provenance")
    require(isinstance(provenance, dict), "formal coverage ledger must record provenance (FR-060)")
    _schema_ok(provenance, "provenance.schema.json", "formal coverage ledger provenance")
    for field in ("origin", "model_tool_version", "task_digest", "reviewer", "review_date", "evidence"):
        require(provenance.get(field), f"formal coverage ledger provenance lacks {field}")


def check_path_symbols(entry: str, label: str) -> None:
    text, separator, symbols = entry.rpartition(":")
    if not separator or not text.strip():
        fail(f"{label} must cite 'path: symbol', got: {entry}")
    path = ROOT / text.strip()
    require(path.is_file(), f"{label} cites a missing file: {text.strip()}")
    source = path.read_text()
    for symbol in symbols.split(","):
        symbol = symbol.strip()
        require(
            bool(symbol) and (f"fn {symbol}(" in source or f"fn {symbol} " in source),
            f"{label} cites a missing symbol: {text.strip()}:{symbol}",
        )


def check_regression_citations() -> None:
    outcomes = load(ROOT / "verify/specs/outcomes.json")
    findings = outcomes.get("findings", {})
    require(bool(findings), "outcomes.json findings are empty")
    for erf, finding in findings.items():
        citation = finding.get("regression")
        require(
            isinstance(citation, str) and citation,
            f"{erf} lacks a regression citation",
        )
        for chunk in citation.split("+"):
            check_path_symbols(chunk.strip(), f"{erf} regression")

def main() -> int:
    parser = argparse.ArgumentParser(
        prog="validate-verification.py",
        description="Validate the verification manifest, ledger, datasets, artifacts, and report.",
    )
    parser.add_argument(
        "--strict",
        action="store_true",
        help="require a PASS verify/evidence/verification-report.json.gz",
    )
    parser.add_argument(
        "--require-fuzz",
        action="store_true",
        help="require every fuzz run in the evidence to be PASS",
    )
    args = parser.parse_args()
    strict = args.strict
    require_fuzz = args.require_fuzz
    check_schemas()
    check_requirements_traceability()
    check_manifest()
    ledger = check_ledger()
    check_report(ledger, strict)
    check_fuzz_evidence(require_fuzz)
    check_performance_evidence(required=strict)
    check_mutation_evidence()
    check_kani_gate_evidence(required=strict)
    check_formal_coverage_ledger()
    check_regression_citations()
    check_replay_corpus()
    print("verification artifacts valid")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
