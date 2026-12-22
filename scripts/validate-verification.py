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
import _schema_validate  # noqa: E402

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
    return manifest


MANIFEST_GUARD_PATHS = [
    "src",
    "tests",
    "examples",
    "benches",
    "fuzz",
    "scripts",
    "verify",
    "Cargo.toml",
    "Cargo.lock",
]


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


def check_evidence_revision(manifest: dict[str, Any]) -> None:
    recorded = manifest.get("package", {}).get("revision")
    require(
        isinstance(recorded, str) and recorded and recorded != "working-tree",
        "manifest package revision must be a concrete git revision",
    )
    try:
        head = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError) as error:
        fail(f"cannot verify evidence revision without a git checkout: {error}")
    if recorded == head:
        _require_clean_guard_tree("verification evidence", head, MANIFEST_GUARD_PATHS)
        return
    ancestor = subprocess.run(
        ["git", "merge-base", "--is-ancestor", recorded, head], cwd=ROOT
    )
    require(
        ancestor.returncode == 0,
        f"verification evidence revision {recorded} is not an ancestor of HEAD {head}",
    )
    unchanged = subprocess.run(
        [
            "git",
            "diff",
            "--quiet",
            recorded,
            "HEAD",
            "--",
            "src",
            "tests",
            "examples",
            "benches",
            "fuzz",
            "verify",
            "Cargo.toml",
            "Cargo.lock",
            ":(exclude)verify/evidence",
        ],
        cwd=ROOT,
    )
    require(
        unchanged.returncode == 0,
        f"verification evidence is stale: implementation or verification sources changed since {recorded}",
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

FUZZ_FRESHNESS_DAYS = 14
FUZZ_GUARD_PATHS = [
    "src",
    "tests",
    "examples",
    "benches",
    "fuzz",
    "verify",
    "Cargo.toml",
    "Cargo.lock",
    ":(exclude)verify/evidence",
]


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


def _git_revision_fresh(recorded: str, label: str, paths: list[str]) -> None:
    try:
        head = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=ROOT, text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError) as error:
        fail(f"cannot check {label} freshness without a git checkout: {error}")
    if recorded == head:
        _require_clean_guard_tree(label, head, paths)
        return
    ancestor = subprocess.run(["git", "merge-base", "--is-ancestor", recorded, head], cwd=ROOT)
    require(
        ancestor.returncode == 0,
        f"{label} revision {recorded} is not an ancestor of HEAD {head}",
    )
    unchanged = subprocess.run(["git", "diff", "--quiet", recorded, "HEAD", "--", *paths], cwd=ROOT)
    require(
        unchanged.returncode == 0,
        f"{label} is stale: guarded sources changed since {recorded}",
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
    path = ROOT / "verify/evidence/fuzz/last-run.json"
    if not path.is_file():
        require(not required, "missing fuzz evidence: verify/evidence/fuzz/last-run.json")
        return
    document = load(path)
    _schema_ok(document, "fuzz-evidence.schema.json", "fuzz evidence")
    require(document.get("schema_version") == "1", "fuzz evidence schema_version must be 1")
    generated = document.get("generated_date")
    try:
        generated_date = datetime.date.fromisoformat(generated)
    except Exception:
        fail(f"invalid fuzz evidence generated_date: {generated!r}")
    budget = document.get("budget", {})
    require(
        isinstance(budget.get("run_limit"), int) and budget["run_limit"] >= 1,
        "fuzz evidence must declare a run-limit budget",
    )
    scope = document.get("scope", {})
    require(scope.get("seed"), "fuzz evidence must declare a non-empty seed scope")
    require(scope.get("corpus_root"), "fuzz evidence must declare the corpus root")
    scope_targets = scope.get("targets", [])
    require(
        isinstance(scope_targets, list)
        and len(scope_targets) == len(FUZZ_TARGETS)
        and set(scope_targets) == FUZZ_TARGETS,
        "fuzz evidence scope must name exactly the ten declared targets",
    )
    toolchain = document.get("toolchain")
    require(isinstance(toolchain, dict), "fuzz evidence toolchain missing")
    for field in ["cargo_fuzz", "sanitizer", "rustc"]:
        require(isinstance(toolchain.get(field), str), f"fuzz toolchain.{field} missing")
    require(toolchain.get("sanitizer") in {"address", "none", "memory", "thread"}, "invalid fuzz sanitizer")
    runs = document.get("runs")
    require(isinstance(runs, list) and len(runs) >= len(FUZZ_TARGETS), "fuzz evidence requires all ten target runs")
    targets = set()
    for run in runs:
        require(isinstance(run, dict), "fuzz run must be an object")
        for field in ["target", "seed", "run_limit", "sanitizer", "status", "corpus", "minimized_failures", "instrumentation"]:
            require(field in run, f"fuzz run missing {field}")
        require(isinstance(run["target"], str) and run["target"], "invalid fuzz target")
        require(run["target"] not in targets, f"duplicate fuzz target: {run['target']}")
        targets.add(run["target"])
        require(
            isinstance(run["seed"], str) and run["seed"],
            f"fuzz run seed must be a non-empty string: {run['target']}",
        )
        require(
            isinstance(run["run_limit"], int) and run["run_limit"] >= budget["run_limit"],
            f"fuzz run below the declared run-limit budget: {run['target']}",
        )
        require(run["status"] in {"PASS", "FAIL", "TIMEOUT"}, "invalid fuzz status")
        require(run["sanitizer"] in {"address", "none", "memory", "thread"}, "invalid run sanitizer")
        instrumentation = run["instrumentation"]
        require(isinstance(instrumentation, dict), f"fuzz run instrumentation missing: {run['target']}")
        for flag in ("coverage_guided", "invariants_checked", "model_compared"):
            require(instrumentation.get(flag) is True, f"fuzz run lacks {flag} instrumentation: {run['target']}")
        require(isinstance(run["minimized_failures"], list), "minimized_failures must be a list")
        require(required is False or run["status"] == "PASS", f"fuzz target not PASS: {run['target']}")
    require(targets == FUZZ_TARGETS, f"fuzz target set mismatch: {sorted(FUZZ_TARGETS ^ targets)}")
    provenance = document.get("provenance")
    if provenance is not None:
        _schema_ok(provenance, "provenance.schema.json", "fuzz evidence provenance")
        if provenance.get("origin") == "llm-assisted":
            for field in ("model_tool_version", "task_digest", "reviewer", "review_date"):
                require(provenance.get(field), f"fuzz evidence provenance lacks {field}")
    if required:
        revision = document.get("revision")
        require(
            isinstance(revision, str) and len(revision) == 40,
            "fuzz evidence must record the implementation revision it exercised",
        )
        _git_revision_fresh(revision, "fuzz evidence", FUZZ_GUARD_PATHS)
        age_days = (datetime.date.today() - generated_date).days
        require(
            age_days <= FUZZ_FRESHNESS_DAYS,
            f"fuzz evidence is stale: generated {generated} ({age_days} days old, weekly budget is {FUZZ_FRESHNESS_DAYS} days)",
        )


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
KANI_GUARD_PATHS = [
    "src",
    "verify/formal/kani",
    "scripts/verify.sh",
    "Cargo.toml",
    "Cargo.lock",
]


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
    generated = document.get("generated_date")
    try:
        generated_date = datetime.date.fromisoformat(generated)
    except Exception:
        fail(f"invalid Kani gate evidence generated_date: {generated!r}")
    if required:
        _git_revision_fresh(revision, "kani gate evidence", KANI_GUARD_PATHS)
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
        help="require a PASS verify/evidence/verification-report.json",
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
    manifest = check_manifest()
    check_evidence_revision(manifest)
    ledger = check_ledger()
    check_report(ledger, strict)
    check_fuzz_evidence(require_fuzz)
    check_mutation_evidence()
    check_kani_gate_evidence(required=strict)
    check_formal_coverage_ledger()
    check_regression_citations()
    check_replay_corpus()
    print("verification artifacts valid")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
