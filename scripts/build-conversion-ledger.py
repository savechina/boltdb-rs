#!/usr/bin/env python3
"""Build the machine-readable bbolt conversion ledger from the parity matrix."""

from __future__ import annotations

import argparse
import hashlib
import json
import re
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
MATRIX = ROOT / "docs/specs/001-bolt-foundation/parity-matrix.md"
OUTPUT = ROOT / "verify/evidence/conversion-ledger.json"
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"

DIRECT_EXAMPLES = {
    "ExampleBucket_Put": ("bbolt-example-bucket-put", "examples/bucket_put.rs", "bucket-put"),
    "ExampleBucket_Delete": ("bbolt-example-bucket-delete", "examples/bucket_delete.rs", "bucket-delete"),
    "ExampleBucket_ForEach": ("bbolt-example-bucket-for-each", "examples/bucket_for_each.rs", "bucket-for-each"),
    "ExampleCursor": ("bbolt-example-cursor", "examples/cursor.rs", "cursor"),
    "ExampleCursor_reverse": ("bbolt-example-cursor-reverse", "examples/cursor_reverse.rs", "cursor-reverse"),
    "ExampleDB_Update": ("bbolt-example-db-update", "examples/db_update.rs", "db-update"),
    "ExampleDB_View": ("bbolt-example-db-view", "examples/db_view.rs", "db-view"),
    "ExampleDB_Begin": ("bbolt-example-db-begin", "examples/db_begin.rs", "db-begin"),
    "ExampleTx_Rollback": ("bbolt-example-tx-rollback", "examples/tx_rollback.rs", "tx-rollback"),
    "ExampleTx_CopyFile": ("bbolt-example-tx-copy-file", "examples/tx_copy_file.rs", "tx-copy-file"),
}

GROUPED_EXAMPLES = [
    ("grouped-bucket-workflow", "bucket_test.go", "ExampleBucket_Put, ExampleBucket_Delete, ExampleBucket_ForEach", "examples/grouped_bucket_workflow.rs", ["grouped-bucket-put", "grouped-bucket-delete", "grouped-bucket-foreach"]),
    ("grouped-cursor-workflow", "cursor_test.go", "ExampleCursor, ExampleCursor_reverse", "examples/grouped_cursor_workflow.rs", ["grouped-cursor-forward", "grouped-cursor-reverse"]),
    ("grouped-db-transaction-workflow", "db_test.go", "ExampleDB_Update, ExampleDB_View, ExampleDB_Begin", "examples/grouped_db_transaction_workflow.rs", ["grouped-db-update", "grouped-db-view", "grouped-db-begin"]),
    ("grouped-tx-durability-workflow", "tx_test.go", "ExampleTx_Rollback, ExampleTx_CopyFile", "examples/grouped_tx_durability_workflow.rs", ["grouped-tx-rollback", "grouped-tx-copy-file"]),
]

INTERNAL_PATHS = {
    "bucket.rs": "src/bucket.rs",
    "db.rs": "src/db.rs",
    "tx.rs": "src/tx.rs",
    "cursor.rs": "src/cursor.rs",
    "freelist.rs": "src/freelist.rs",
    "node.rs": "src/node.rs",
    "meta.rs": "src/common/meta.rs",
    "page.rs": "src/common/page.rs",
}


def contracts_for(entry: str, kind: str, excluded: bool) -> list[str]:
    contracts = {"FR-042"}
    text = entry.lower()
    if excluded:
        contracts.add("FR-010")
    if kind == "example":
        contracts.update({"FR-061", "FR-020"})
    if kind == "benchmark":
        contracts.update({"FR-044", "FR-025"})
    if any(word in text for word in ("open", "meta", "checksum", "recover", "truncat", "magic", "version")):
        contracts.update({"FR-001", "FR-002", "FR-003"})
    if "freelist" in text or "page" in text:
        contracts.update({"FR-004", "FR-019"})
    if "transaction" in text or "rollback" in text or "commit" in text:
        contracts.update({"FR-008", "FR-018"})
    if "put" in text or "delete" in text or "get" in text or "large" in text:
        contracts.update({"FR-009", "FR-013"})
    if "cursor" in text or "foreach" in text:
        contracts.add("FR-012")
    if "bucket" in text or "sequence" in text:
        contracts.update({"FR-011", "FR-035"})
    if "lock" in text or "read" in text or "writer" in text:
        contracts.update({"FR-006", "FR-007", "FR-014"})
    if "stats" in text:
        contracts.add("FR-038")
    if "copy" in text:
        contracts.add("FR-036")
    if "batch" in text:
        contracts.add("FR-037")
    if "mlock" in text or "mmap" in text:
        contracts.update({"FR-033", "FR-043", "FR-045"})
    return sorted(contracts)


def assertion_class_for(entry: str, mode: str, excluded: bool) -> str | None:
    """Derive the FR-058 assertion class the row's Rust artifact must exercise."""
    if excluded:
        return None
    if mode == "error-kind":
        return "error-kind"
    text = entry.lower()
    if any(word in text for word in ("get", "lookup", "stats", "inspect", "info", "foreach", "for_each", "cursor", "sequence", "freelist", "pageread", "page_read")):
        return "return-shape"
    return "committed-state"


def formal_for(entry: str, kind: str, excluded: bool) -> str | None:
    """Link the row to formal/property/model evidence where it applies (FR-058)."""
    if excluded:
        return None
    text = entry.lower()
    links: list[str] = []
    if any(word in text for word in ("open", "meta", "checksum", "recover", "truncat", "magic", "version")):
        links.extend(["verify/formal/src/page_verify.rs", "verify/formal/kani/meta_format.rs"])
    if "freelist" in text or "page" in text:
        links.extend(["verify/formal/src/freelist_verify.rs", "verify/formal/kani/freelist_format.rs"])
    if "transaction" in text or "rollback" in text or "commit" in text:
        links.extend(["verify/formal/src/tx_state_verify.rs", "verify/formal/kani/tx_state.rs"])
    if "mmap" in text or "mlock" in text:
        links.append("verify/formal/src/unsafe_boundary_verify.rs (contract model)")
    if "bucket" in text or "tree" in text or "cursor" in text or "node" in text or "split" in text or "merge" in text:
        links.extend(["verify/formal/src/node_order_verify.rs", "verify/formal/src/bucket_verify.rs"])
    links = sorted(dict.fromkeys(links))
    return " + ".join(links) if links else None


def target_from_mapping(mapping: str) -> list[str]:
    targets: list[str] = []
    for raw in mapping.split(";"):
        token = raw.strip()
        if not token:
            continue
        match = re.match(r"^((?:src|tests|examples|benches)/[^:]+):([^ ]+)$", token)
        if match:
            targets.append(f"{match.group(1)}:{match.group(2)}")
            continue
        match = re.match(r"^([^:/\s]+\.rs):([^ ]+)$", token)
        if match:
            path = INTERNAL_PATHS.get(match.group(1), f"tests/{match.group(1)}")
            targets.append(f"{path}:{match.group(2)}")
    targets = sorted(dict.fromkeys(targets))
    for target in targets:
        path_text, _, symbol = target.rpartition(":")
        path = ROOT / path_text
        if not path.is_file():
            raise SystemExit(f"ledger target file missing: {target}")
        source = path.read_text()
        if f"fn {symbol}" not in source and f'"{symbol}"' not in source and f"::{symbol}" not in source:
            raise SystemExit(f"ledger target symbol missing: {target}")
    return targets


def artifact_from_mapping(mapping: str) -> list[str]:
    artifacts: list[str] = []
    for raw in mapping.split(";"):
        token = raw.strip()
        if not token:
            continue
        match = re.match(r"^(src/[^:]+):", token)
        if match:
            artifacts.append(match.group(1))
            continue
        match = re.match(r"^((?:tests|examples|benches)/[^:]+):", token)
        if match:
            artifacts.append(match.group(1))
            continue
        match = re.match(r"^([^:/\s]+\.rs):", token)
        if match:
            filename = match.group(1)
            artifacts.append(INTERNAL_PATHS.get(filename, f"tests/{filename}"))
            continue
    if not artifacts:
        # Row 203 intentionally names the nextest driver rather than one test.
        artifacts = ["tests/btree_model.rs", "tests/btree_engine.rs"]
    return sorted(dict.fromkeys(artifacts))


def sha256(text: str) -> str:
    return "sha256:" + hashlib.sha256(text.encode()).hexdigest()


def make_row(number: int, entry: str, reference_path: str, kind: str, decision: str, mapping: str) -> dict[str, Any]:
    excluded = decision.startswith("Excluded")
    normalized_kind = kind.lower()
    coverage = "direct" if normalized_kind == "example" else ("represented" if not excluded else "excluded")
    if entry in DIRECT_EXAMPLES:
        ledger_id, artifact, dataset = DIRECT_EXAMPLES[entry]
        artifacts = [artifact]
    else:
        ledger_id = f"bbolt-{kind.lower()}-{number:03d}"
        artifacts = artifact_from_mapping(mapping)
        dataset = f"represented-{number:03d}"
    mode = "file-bytes" if any(word in entry.lower() for word in ("copy", "reopen", "file")) else (
        "error-kind" if any(word in entry.lower() for word in ("error", "readonly", "closed", "mismatch")) else "semantic-event"
    )
    if excluded:
        mode = "semantic-event"
    status = "excluded" if excluded else "pending"
    assertion_class = assertion_class_for(entry, mode, excluded)
    return {
        "id": ledger_id,
        "kind": normalized_kind,
        "reference": {"path": reference_path.strip("`"), "entry": entry, "parity_row": number},
        "contracts": contracts_for(entry, kind, excluded),
        "inputs": {
            "fixture": dataset,
            "generator": "scripts/make-verification-datasets.py",
            "dataset": f"verify/evidence/datasets/{dataset}.json" if not excluded else None,
        },
        "coverage": coverage,
        **({} if assertion_class is None else {"assertion_class": assertion_class}),
        **({} if not excluded else {"exclusion": {"requirement": "FR-010", "reason": decision}}),
        "rust_artifacts": [] if excluded else artifacts,
        "rust_targets": [] if excluded else target_from_mapping(mapping),
        "comparator": {
            "mode": mode,
            "schema": "verify/evidence/schemas/result-event.schema.json"
            if mode == "semantic-event"
            else "verify/evidence/schemas/error-kind.schema.json"
            if mode == "error-kind"
            else "verify/evidence/schemas/result-event.schema.json",
            "normalization_version": "1",
        },
        "verification": {
            "dynamic": "cargo nextest run" if not excluded else None,
            "formal": formal_for(entry, kind, excluded),
            "dst": (
                "tests/deterministic_simulation.rs"
                if "writeto" in entry.lower()
                else "tests/concurrency.rs"
                if "lock" in entry.lower() or "reader" in entry.lower()
                else None
            ),
            "property": "tests/btree_model.rs" if "tree" in entry.lower() or "cursor" in entry.lower() else None,
            "latest": status,
            "command": "cargo nextest run" if not excluded else None,
            "evidence": None,
        },
        "provenance": {
            "origin": "llm-assisted",
            "model_tool_version": "Codex agent, 2026-12-06",
            "task_digest": sha256(f"Phase 21 ledger row {number}: {entry}"),
            "reviewer": "Repository owner (session user)",
            "review_date": "2026-12-06",
            "evidence": ["docs/specs/001-bolt-foundation/parity-matrix.md"],
        },
    }


def read_matrix_rows() -> list[dict[str, Any]]:
    rows: list[dict[str, Any]] = []
    for line in MATRIX.read_text().splitlines():
        if not re.match(r"^\|\s*\d+\s*\|", line):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if len(cells) < 6:
            continue
        entry = cells[1].strip("`")
        rows.append(make_row(int(cells[0]), entry, cells[2], cells[3], cells[4], cells[5]))
    if len(rows) != 282:
        raise SystemExit(
            f"expected 282 parity rows, found {len(rows)}; "
            "after a parity-matrix change, update the pinned count in this script"
        )
    return rows


def grouped_rows() -> list[dict[str, Any]]:
    result: list[dict[str, Any]] = []
    for ledger_id, path, entries, artifact, datasets in GROUPED_EXAMPLES:
        contracts = sorted({"FR-042", "FR-061", "FR-020", "FR-009", "FR-011", "FR-008", "FR-036"})
        result.append({
            "id": ledger_id,
            "kind": "workflow",
            "reference": {"path": path, "entry": entries, "parity_row": None},
            "contracts": contracts,
            "inputs": {
                "fixture": ledger_id,
                "generator": "scripts/make-verification-datasets.py",
                "dataset": f"verify/evidence/datasets/{ledger_id}.json",
            },
            "coverage": "direct",
            "assertion_class": "committed-state",
            "rust_artifacts": [artifact],
            "rust_targets": [],
            "comparator": {"mode": "semantic-event", "schema": "verify/evidence/schemas/result-event.schema.json", "normalization_version": "1"},
            "verification": {
                "dynamic": f"cargo run --example {Path(artifact).stem}",
                "formal": None,
                "dst": None,
                "property": None,
                "latest": "pending",
                "command": f"cargo run --example {Path(artifact).stem}",
                "evidence": None,
            },
            "provenance": {
                "origin": "llm-assisted",
                "model_tool_version": "Codex agent, 2026-12-06",
                "task_digest": sha256(f"Phase 21 grouped workflow: {ledger_id}"),
                "reviewer": "Repository owner (session user)",
                "review_date": "2026-12-06",
                "evidence": ["docs/specs/001-bolt-foundation/parity-matrix.md"],
            },
        })
    return result


def preserve_verification_status(rows: list[dict[str, Any]]) -> None:
    """Keep prior latest-run evidence so a matrix rebuild never resets a real run to pending."""
    if not OUTPUT.is_file():
        return
    try:
        prior = json.loads(OUTPUT.read_text())
    except (OSError, json.JSONDecodeError):
        return
    prior_verification = {
        row["id"]: row.get("verification", {})
        for row in prior.get("rows", [])
        if isinstance(row.get("id"), str)
    }
    for row in rows:
        if row.get("coverage") == "excluded":
            continue
        previous = prior_verification.get(row["id"])
        if not previous:
            continue
        if previous.get("latest") in {"pass", "failed", "pending"}:
            row["verification"]["latest"] = previous["latest"]
        for field in ("dynamic", "command", "evidence"):
            if previous.get(field):
                row["verification"][field] = previous[field]




MODULE_BOUNDARIES = [
    ("ordered-model-10k", "src/node.rs", "Ordered B+tree model, split/merge, and reopen boundary", ["FR-011", "FR-012", "FR-026", "FR-042"], "tests/btree_model.rs", "tests/btree_model.rs:random_10k_ops_match_model_and_reopen"),
    ("fuzz-key-order", "src/node.rs", "Key ordering and range-answer boundary", ["FR-012", "FR-026", "FR-052", "FR-062"], "tests/property_verification.rs", "tests/property_verification.rs:put_delete_operations_match_btree_map_across_reopen"),
    ("fuzz-nested-buckets", "src/tx.rs", "Nested bucket namespace boundary", ["FR-011", "FR-035", "FR-052", "FR-062"], "tests/transaction.rs", "tests/transaction.rs:nested_buckets_and_sequences"),
    ("fuzz-records-cursors", "src/cursor.rs", "Cursor traversal and seek boundary", ["FR-012", "FR-026", "FR-052", "FR-062"], "tests/cursor_contract.rs", "tests/cursor_contract.rs:mapped_read_cursor_traverses_multipage_and_nested_buckets"),
    ("fuzz-sequences", "src/bucket.rs", "Bucket sequence persistence boundary", ["FR-011", "FR-038", "FR-052", "FR-062"], "tests/api_parity.rs", "tests/api_parity.rs:sequence_errors_and_persistence_match_reference"),
    ("fuzz-split-rebalance-spill", "src/node.rs", "Split/rebalance/spill structural boundary", ["FR-026", "FR-031", "FR-052", "FR-062"], "tests/transaction.rs", "tests/transaction.rs:large_bucket_multipage_split_and_reopen"),
    ("fuzz-freelist-reopen", "src/freelist.rs", "Freelist accounting and reopen boundary", ["FR-004", "FR-019", "FR-052", "FR-062"], "tests/transaction.rs", "tests/transaction.rs:freelist_reuses_pages_across_commits"),
    ("fuzz-malformed-metadata-recovery", "src/common/page.rs", "Malformed page/metadata recovery boundary", ["FR-002", "FR-005", "FR-052", "FR-062"], "tests/recovery.rs", "tests/recovery.rs:corrupt_page_header_is_rejected_without_panic"),
    ("fuzz-transaction-export", "src/tx.rs", "Transaction-owned export snapshot boundary", ["FR-008", "FR-036", "FR-052", "FR-062"], "tests/transaction.rs", "tests/transaction.rs:write_to_exports_both_transaction_id_parities"),
    ("reader-writer-remap", "src/db.rs", "Immutable mapping snapshot/remap boundary", ["FR-033", "FR-043", "FR-052", "FR-062"], "tests/zero_copy_read.rs", "tests/zero_copy_read.rs:old_read_snapshot_survives_multiple_remaps_and_exports_itself"),
    ("recovery-single-valid-meta", "src/common/meta.rs", "Metadata A/B selection and recovery boundary", ["FR-001", "FR-002", "FR-003", "FR-042"], "tests/recovery.rs", "tests/recovery.rs:one_valid_meta_recovers"),
    ("cross-process-lock", "src/os.rs", "Cross-process file-lock boundary", ["FR-006", "FR-007", "FR-014", "FR-052"], "tests/concurrency.rs", "tests/concurrency.rs:cross_process_lock_timeout"),
    ("copy-write-to-inventory", "src/tx.rs", "Copy/write-to durability boundary", ["FR-036", "FR-043", "FR-045", "FR-052"], "tests/transaction.rs", "tests/transaction.rs:copy_file_preserves_unix_mode_and_replaces_existing_destination"),
]


def module_boundary_rows() -> list[dict[str, Any]]:
    result: list[dict[str, Any]] = []
    for dataset_id, source, entry, contracts, artifact, target in MODULE_BOUNDARIES:
        result.append({
            "id": f"module-boundary-{dataset_id}",
            "kind": "module-boundary",
            "reference": {"path": source, "entry": f"Functional module boundary: {entry}", "parity_row": None},
            "contracts": sorted(set(contracts)),
            "inputs": {
                "fixture": dataset_id,
                "generator": "scripts/make-verification-datasets.py",
                "dataset": f"verify/evidence/datasets/{dataset_id}.json",
            },
            "coverage": "represented",
            "assertion_class": "committed-state",
            "rust_artifacts": [artifact],
            "rust_targets": [target],
            "comparator": {
                "mode": "semantic-event",
                "schema": "verify/evidence/schemas/result-event.schema.json",
                "normalization_version": "1",
            },
            "verification": {
                "dynamic": "cargo nextest run",
                "formal": formal_for(entry, "module-boundary", False),
                "dst": None,
                "property": None,
                "latest": "pending",
                "command": None,
                "evidence": None,
            },
            "provenance": {
                "origin": "llm-assisted",
                "model_tool_version": "OpenCode agent, 2026-12-08",
                "task_digest": sha256(f"Phase 30 module boundary: {dataset_id}"),
                "reviewer": "Repository owner (session user)",
                "review_date": "2026-12-08",
                "evidence": ["docs/specs/001-bolt-foundation/plan.md"],
            },
        })
    return result


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="build-conversion-ledger.py",
        description="Build the machine-readable bbolt conversion ledger from the parity matrix.",
    )
    parser.parse_args()
    rows = read_matrix_rows() + grouped_rows() + module_boundary_rows()
    preserve_verification_status(rows)
    ledger = {
        "schema_version": "1",
        "reference": {"repository": "etcd-io/bbolt", "version": "v1.4.0", "revision": REVISION},
        "source_matrix": "docs/specs/001-bolt-foundation/parity-matrix.md",
        "coverage_policy": "Complete traceable equivalence; literal source/test porting is not required outside FR-061 examples.",
        "rows": rows,
    }
    OUTPUT.parent.mkdir(parents=True, exist_ok=True)
    OUTPUT.write_text(json.dumps(ledger, indent=2, ensure_ascii=False) + "\n")
    print(f"wrote {len(rows)} ledger rows to {OUTPUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
