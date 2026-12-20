#!/usr/bin/env python3
"""Generate deterministic datasets and the external verification manifest."""

from __future__ import annotations

import argparse
import hashlib
import json
import platform
import re
import subprocess
from pathlib import Path
from typing import Any

ROOT = Path(__file__).resolve().parents[1]
DATASETS = ROOT / "verify/evidence/datasets"
MANIFEST = ROOT / "verify/evidence/manifest.json"
MATRIX = ROOT / "docs/specs/001-bolt-foundation/parity-matrix.md"
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"
GENERATOR = "scripts/make-verification-datasets.py"
DIRECT_ENTRIES = {
    "ExampleBucket_Put",
    "ExampleBucket_Delete",
    "ExampleBucket_ForEach",
    "ExampleCursor",
    "ExampleCursor_reverse",
    "ExampleDB_Update",
    "ExampleDB_View",
    "ExampleDB_Begin",
    "ExampleTx_Rollback",
    "ExampleTx_CopyFile",
}


def op(sequence: int, kind: str, **observable: Any) -> dict[str, Any]:
    item: dict[str, Any] = {"sequence": sequence, "kind": kind}
    item.update(observable)
    return item


def random_ops(seed: str, count: int, domains: list[str]) -> list[dict[str, Any]]:
    return [
        {
            "sequence": 0,
            "kind": "parameterized-random",
            "seed": seed,
            "count": count,
            "domains": domains,
            "model": "std::collections::BTreeMap",
            "checkpoint_after": max(1, count // 10),
            "check_invariants_after_every_operation": True,
        }
    ]


def dataset(
    dataset_id: str,
    operations: list[dict[str, Any]],
    *,
    comparator_mode: str = "semantic-event",
    final_state: list[dict[str, Any]] | None = None,
    errors: list[dict[str, Any]] | None = None,
    invariants: list[str] | None = None,
    options: dict[str, Any] | None = None,
) -> dict[str, Any]:
    if final_state is None:
        final_state = []
    if errors is None:
        errors = []
    if invariants is None:
        invariants = ["no missing, duplicated, reordered, or altered committed records"]
    return {
        "schema_version": "1",
        "id": dataset_id,
        "bbolt_revision": REVISION,
        "generator": GENERATOR,
        "options": options or {"page_size": 4096},
        "inputs": {"operations": operations},
        "expected": {
            "result_schema": "verify/evidence/schemas/result-event.schema.json",
            "comparator_mode": comparator_mode,
            "final_state": final_state,
            "errors": errors,
        },
        "invariants": invariants,
        "sha256": "",
    }


def direct_datasets() -> list[dict[str, Any]]:
    records: list[tuple[str, list[dict[str, Any]], list[dict[str, Any]], list[str]]] = [
        ("bucket-put", [op(0, "create_bucket", bucket="users"), op(1, "put", bucket="users", key="alice", value="1"), op(2, "put", bucket="users", key="alice", value="one")], [{"bucket": "users", "key": "alice", "value": "one"}], ["replacement replaces prior value"]),
        ("bucket-delete", [op(0, "create_bucket", bucket="users"), op(1, "put", bucket="users", key="temporary", value="value"), op(2, "delete", bucket="users", key="temporary")], [], ["deleted key is absent before commit and after commit"]),
        ("bucket-for-each", [op(0, "create_bucket", bucket="fruits"), op(1, "put", bucket="fruits", key="cherry", value="red"), op(2, "put", bucket="fruits", key="apple", value="green"), op(3, "put", bucket="fruits", key="banana", value="yellow")], [{"key": "apple", "value": "green"}, {"key": "banana", "value": "yellow"}, {"key": "cherry", "value": "red"}], ["for_each visits raw-byte sorted records"]),
        ("cursor", [op(0, "create_bucket", bucket="colors"), op(1, "put", bucket="colors", key="black", value="000"), op(2, "put", bucket="colors", key="blue", value="00f"), op(3, "put", bucket="colors", key="green", value="0f0")], [{"key": "black"}, {"key": "blue"}, {"key": "green"}], ["cursor first/next order matches B+tree order"]),
        ("cursor-reverse", [op(0, "create_bucket", bucket="colors"), op(1, "put", bucket="colors", key="black", value="000"), op(2, "put", bucket="colors", key="blue", value="00f"), op(3, "put", bucket="colors", key="green", value="0f0")], [{"key": "green"}, {"key": "blue"}, {"key": "black"}], ["cursor last/prev order is the reverse byte order"]),
        ("db-update", [op(0, "managed_update", bucket="settings", key="theme", value="dark")], [{"bucket": "settings", "key": "theme", "value": "dark"}], ["managed closure success commits"]),
        ("db-view", [op(0, "managed_update", bucket="posts", key="first", value="hello"), op(1, "managed_view", bucket="posts", key="first")], [{"key": "first", "value": "hello"}], ["view observes one immutable committed snapshot"]),
        ("db-begin", [op(0, "begin_writable"), op(1, "create_bucket", bucket="counters"), op(2, "put", bucket="counters", key="runs", value="1"), op(3, "commit")], [{"bucket": "counters", "key": "runs", "value": "1"}], ["explicit transaction commit persists"]),
        ("tx-rollback", [op(0, "begin_writable"), op(1, "create_bucket", bucket="temporary"), op(2, "put", bucket="temporary", key="discarded", value="yes"), op(3, "rollback")], [], ["rollback discards buckets and records"]),
        ("tx-copy-file", [op(0, "create_bucket", bucket="backup"), op(1, "put", bucket="backup", key="created", value="yes"), op(2, "begin_read"), op(3, "copy_file", destination="backup.db"), op(4, "open_copy", path="backup.db")], [{"database": "backup.db", "bucket": "backup", "key": "created", "value": "yes"}], ["copy output is byte-identical to the pinned source file inventory"]),
    ]
    result = []
    for dataset_id, operations, state, invariants in records:
        mode = "file-bytes" if dataset_id == "tx-copy-file" else "semantic-event"
        result.append(dataset(dataset_id, operations, comparator_mode=mode, final_state=state, invariants=invariants))
    return result


def grouped_datasets() -> list[dict[str, Any]]:
    records: list[tuple[str, list[dict[str, Any]], list[dict[str, Any]], list[str]]] = [
        ("grouped-bucket-workflow", [op(0, "create_bucket", bucket="fruits"), op(1, "put", bucket="fruits", key="apple", value="green"), op(2, "put", bucket="fruits", key="banana", value="yellow"), op(3, "put", bucket="fruits", key="cherry", value="red"), op(4, "for_each", bucket="fruits"), op(5, "delete", bucket="fruits", key="banana")], [{"key": "apple", "value": "green"}, {"key": "cherry", "value": "red"}], ["grouped lifecycle preserves direct-example contracts"]),
        ("grouped-cursor-workflow", [op(0, "create_bucket", bucket="rivers"), op(1, "put", bucket="rivers", key="amazon", value="south"), op(2, "put", bucket="rivers", key="nile", value="africa"), op(3, "put", bucket="rivers", key="yangtze", value="asia"), op(4, "cursor_first_next"), op(5, "cursor_last_prev")], [{"forward": ["amazon", "nile", "yangtze"], "reverse": ["yangtze", "nile", "amazon"]}], ["forward and reverse traversals are exact inverses"]),
        ("grouped-db-transaction-workflow", [op(0, "managed_update", bucket="settings", key="mode", value="managed"), op(1, "managed_view", bucket="settings", key="mode"), op(2, "begin_writable"), op(3, "create_bucket_if_not_exists", bucket="settings"), op(4, "put", bucket="settings", key="mode", value="explicit"), op(5, "commit")], [{"bucket": "settings", "key": "mode", "value": "explicit"}], ["managed and explicit transaction forms agree"]),
        ("grouped-tx-durability-workflow", [op(0, "begin_writable"), op(1, "create_bucket", bucket="rejected"), op(2, "rollback"), op(3, "managed_update", bucket="durable", key="committed", value="true"), op(4, "begin_read"), op(5, "copy_file", destination="grouped_tx_durability.backup.db"), op(6, "open_copy")], [{"database": "grouped_tx_durability.backup.db", "bucket": "durable", "key": "committed", "value": "true"}], ["rollback omission and copy inclusion are preserved in the same workflow"]),
    ]
    result = []
    for dataset_id, operations, state, invariants in records:
        result.append(dataset(dataset_id, operations, final_state=state, invariants=invariants))
    return result


def core_datasets() -> list[dict[str, Any]]:
    return [
        dataset(
            "ordered-model-10k",
            random_ops("ordered-model-v1", 10_000, ["put", "get", "delete", "cursor"]),
            final_state=[{"model": "std::collections::BTreeMap", "compare": "content+order"}],
            invariants=["at least 10000 operations", "checkpoint and final order match", "reopen is loss-free"],
        ),
        dataset(
            "fuzz-key-order",
            random_ops("fuzz-key-order-weekly", 20_000, ["put", "delete", "range"]), final_state=[{"oracle": "std::collections::BTreeMap"}],
            invariants=["compare every get/range answer", "check tree invariants after every operation"],
        ),
        dataset("fuzz-nested-buckets", random_ops("fuzz-nested-weekly", 12_000, ["bucket", "put", "delete", "cursor"]), final_state=[{"oracle": "nested ordered model"}], invariants=["namespace isolation", "bucket keys yield None"]),
        dataset("fuzz-records-cursors", random_ops("fuzz-cursor-weekly", 16_000, ["put", "delete", "seek", "next", "prev"]), final_state=[{"oracle": "ordered model"}], invariants=["nearest seek", "boundary safety", "delete position"]),
        dataset("fuzz-sequences", random_ops("fuzz-sequence-weekly", 8_000, ["create_bucket", "next_sequence", "reopen"]), final_state=[{"oracle": "sequence model"}], invariants=["sequence persists and is namespace-local"]),
        dataset("fuzz-split-rebalance-spill", random_ops("fuzz-tree-weekly", 24_000, ["put", "delete", "reopen"]), final_state=[{"oracle": "structural invariants"}], invariants=["ordered nodes", "reachability", "fanout", "dirty-only spill"]),
        dataset("fuzz-freelist-reopen", random_ops("fuzz-freelist-weekly", 18_000, ["put", "delete", "reopen", "reader-pin"]), final_state=[{"oracle": "allocation model"}], invariants=["no live page reuse while pinned", "rollback restores freelist"]),
        dataset("fuzz-malformed-metadata-recovery", [op(0, "parameterized-mutation", seed="metadata-mutation-weekly", count=20_000, domains=["header", "meta", "checksum"])], errors=[{"status": "ERROR", "error_kind": "Invalid"}], invariants=["malformed input never panics", "invalid input does not mutate source"]),
        dataset("fuzz-transaction-export", random_ops("fuzz-export-weekly", 10_000, ["put", "delete", "write_to", "copy_file", "reopen"]), final_state=[{"oracle": "snapshot inventory"}], invariants=["export sees transaction snapshot", "failed export preserves destination"]),
        dataset(
            "reader-writer-remap",
            [op(0, "begin_read"), op(1, "writer_growth_and_commit"), op(2, "old_reader_verify"), op(3, "drop_old_reader")],
            final_state=[{"old_reader": "pre-commit snapshot", "writer": "not blocked"}],
            invariants=["old mapping immutable", "writer remap non-blocking", "last reference releases snapshot"],
        ),
        dataset(
            "recovery-single-valid-meta",
            [op(0, "corrupt_alternate_meta"), op(1, "reopen"), op(2, "inspect_committed_state")],
            final_state=[{"selected_meta": "valid copy", "alternate": "read-only history"}],
            invariants=["one valid copy recovers", "only valid state is not overwritten"],
        ),
        dataset(
            "cross-process-lock",
            [op(0, "open_with_lock"), op(1, "second_open", timeout_ms=50)],
            errors=[{"status": "ERROR", "error_kind": "Timeout"}],
            invariants=["cross-process writers cannot overlap", "zero timeout waits indefinitely"],
        ),
        dataset(
            "copy-write-to-inventory",
            [op(0, "seed_snapshot"), op(1, "begin_read"), op(2, "write_to_or_copy_file")],
            final_state=[{"comparator": "file-bytes"}],
            invariants=["temporary flush", "atomic replace", "symlink rejection", "partial failure preserves destination"],
        ),
    ]




def parity_represented_datasets() -> list[dict[str, Any]]:
    """Create one reference-case manifest per represented parity row.

    The executable evidence is the ledger row's named Rust target, not a
    fabricated Go per-case result. The comparator therefore checks the dataset
    identity/hash and the target's PASS status.
    """
    result: list[dict[str, Any]] = []
    for line in MATRIX.read_text().splitlines():
        if not re.match(r"^\|\s*\d+\s*\|", line):
            continue
        cells = [cell.strip() for cell in line.strip("|").split("|")]
        if len(cells) < 6:
            continue
        number = int(cells[0])
        entry = cells[1].strip("`")
        source_path = cells[2].strip("`")
        kind = cells[3].lower()
        decision = cells[4]
        if decision.startswith("Excluded") or entry in DIRECT_ENTRIES:
            continue
        dataset_id = f"represented-{number:03d}"
        ledger_row = f"bbolt-{kind}-{number:03d}"
        text = entry.lower()
        mode = (
            "file-bytes"
            if any(word in text for word in ("copy", "reopen", "file"))
            else "error-kind"
            if any(word in text for word in ("error", "readonly", "closed", "mismatch"))
            else "semantic-event"
        )
        document = dataset(
            dataset_id,
            [
                op(
                    0,
                    "reference-case",
                    entry=entry,
                    ledger_row=ledger_row,
                    source_path=source_path,
                )
            ],
            comparator_mode=mode,
            final_state=[{"ledger_row": ledger_row, "requires": "PASS"}],
            invariants=[
                f"named Rust executable evidence for {entry} must pass",
                "dataset identity and hash are preserved by the release bundle",
            ],
        )
        document["inputs"]["reference"] = {
            "path": source_path,
            "entry": entry,
            "parity_row": number,
            "ledger_row": ledger_row,
        }
        document["expected"]["executable"] = {
            "ledger_row": ledger_row,
            "requires_rust_status": "PASS",
        }
        result.append(document)
    return result


def canonical_bytes(value: Any) -> bytes:
    return json.dumps(value, sort_keys=True, separators=(",", ":"), ensure_ascii=False).encode()


def write_dataset(document: dict[str, Any]) -> tuple[str, str, str]:
    payload = {key: value for key, value in document.items() if key != "sha256"}
    digest = hashlib.sha256(canonical_bytes(payload)).hexdigest()
    payload["sha256"] = f"sha256:{digest}"
    path = DATASETS / f"{document['id']}.json"
    path.write_text(json.dumps(payload, indent=2, ensure_ascii=False) + "\n")
    return document["id"], str(path.relative_to(ROOT)), payload["sha256"]


def command_output(command: list[str]) -> str:
    try:
        return subprocess.check_output(command, text=True, stderr=subprocess.STDOUT).strip()
    except (OSError, subprocess.CalledProcessError):
        return "unavailable"


def write_manifest(dataset_rows: list[dict[str, str]]) -> None:
    try:
        rust_revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
    except (OSError, subprocess.CalledProcessError):
        rust_revision = "working-tree"
    comparators = [
        {"id": "semantic-events", "mode": "semantic-event", "schema": "verify/evidence/schemas/result-event.schema.json"},
        {"id": "error-kinds", "mode": "error-kind", "schema": "verify/evidence/schemas/error-kind.schema.json"},
        {"id": "file-bytes", "mode": "file-bytes", "schema": "verify/evidence/schemas/result-event.schema.json"},
    ]
    manifest = {
        "schema_version": "1",
        "reference": {"repository": "etcd-io/bbolt", "version": "v1.4.0", "revision": REVISION},
        "package": {"name": "boltdb-rs", "library": "boltdb", "revision": rust_revision},
        "tool_versions": {
            "rustc": command_output(["rustc", "--version"]),
            "cargo": command_output(["cargo", "--version"]),
            "go": command_output(["go", "version"]),
            "python": platform.python_version(),
        },
        "datasets": dataset_rows,
        "comparators": comparators,
        "commands": {
            "generate": "scripts/make-verification-datasets.py",
            "go": "BBOLT_VERIFY=all TEST_FREELIST_TYPE=array go test -short -timeout 10m . ./internal/...  # from pinned checkout",
            "rust": "cargo nextest run && scripts/run-examples.sh",
            "report": "scripts/run-verification.sh --bbolt-dir <pinned-bbolt> --output-dir target/verification --profile smoke",
        },
        "report": {
            "path": "verify/evidence/verification-report.json",
            "schema": "verify/evidence/schemas/verification-report.schema.json",
            "comparator_boundary": "Byte compatibility is asserted only where the dataset declares file-bytes; workflows use semantic events or error kinds.",
        },
    }
    MANIFEST.write_text(json.dumps(manifest, indent=2) + "\n")


def main() -> None:
    parser = argparse.ArgumentParser(
        prog="make-verification-datasets.py",
        description="Generate deterministic datasets and the external verification manifest.",
    )
    parser.parse_args()
    DATASETS.mkdir(parents=True, exist_ok=True)
    rows = []
    for document in direct_datasets() + grouped_datasets() + core_datasets() + parity_represented_datasets():
        rows.append(dict(zip(("id", "path", "sha256"), write_dataset(document))))
    write_manifest(rows)
    print(f"wrote {len(rows)} datasets and {MANIFEST.relative_to(ROOT)}")


if __name__ == "__main__":
    try:
        main()
    except FileNotFoundError as error:
        raise SystemExit(
            f"make-verification-datasets: missing input: {error.filename or error}"
        ) from error
