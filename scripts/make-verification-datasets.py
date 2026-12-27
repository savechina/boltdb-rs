#!/usr/bin/env python3
"""Generate deterministic datasets and the external verification manifest.

Represented parity rows are mined from the pinned bbolt v1.4.0 test sources
(FR-056): each dataset carries the entry's operation sequence, source inputs,
fixture mapping, expected visible state/errors, and invariants derived from
the actual Go function body. Sources are read from BBOLT_SRC_DIR when set, or
fetched once from the pinned revision on GitHub into target/bbolt-src/.
"""

from __future__ import annotations

import argparse
import hashlib
import json
import os
import platform
import re
import subprocess
from pathlib import Path
from typing import Any

from paired_outputs import comparator_mode

import evidence_guard
import verification_report

ROOT = Path(__file__).resolve().parents[1]
DATASETS = ROOT / "verify/evidence/datasets"
MANIFEST = ROOT / "verify/evidence/manifest.json"
MATRIX = ROOT / "docs/specs/001-bolt-foundation/parity-matrix.md"
REVISION = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb"
GENERATOR = "scripts/make-verification-datasets.py"
RAW_SOURCE_BASE = "https://raw.githubusercontent.com/etcd-io/bbolt/" + REVISION
SOURCE_CACHE = ROOT / "target/bbolt-src" / REVISION[:12]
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

# bbolt API calls mined into operation sequences, longest name first so the
# scanner prefers specific calls over their substrings.
API_CALLS = [
    "CreateBucketIfNotExists",
    "CreateBucket",
    "DeleteBucket",
    "DeletePrefix",
    "NextSequence",
    "SetSequence",
    "ForEachBucket",
    "ForEach",
    "Check",
    "Compact",
    "CopyFile",
    "WriteTo",
    "Cursor",
    "Commit",
    "Rollback",
    "Update",
    "View",
    "Batch",
    "Begin",
    "Bucket",
    "Seek",
    "First",
    "Last",
    "Next",
    "Prev",
    "Put",
    "Get",
    "Delete",
    "Stats",
    "Sequence",
    "FillPercent",
    "Close",
    "Open",
    "NoSync",
    "NoGrowSync",
    "FreelistType",
    "Reopen",
]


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


def initial_write_dataset():
    # Keep represented-111 unchanged. The reference body has only a pending skip.
    return dataset(
        "open-meta-init-write-error",
        [op(0, "observe-upstream-skip", source="represented-111", reason="pending"),
         op(1, "create-empty-file"),
         op(2, "open-writable", descriptor="read-only"),
         op(3, "stat"), op(4, "retry-writable"), op(5, "close"), op(6, "stat")],
        comparator_mode="error-kind",
        errors=[{"kind": "Io", "errno": "EBADF", "operation": "initial write"}],
        final_state=[{"failed_length": 0, "retry_length": 16384}],
        invariants=["no partial initialization", "the first opener releases the file lock"],
    )


def core_datasets() -> list[dict[str, Any]]:
    return [
        initial_write_dataset(),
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




def ensure_reference_source_cache() -> None:
    """Fetch the pinned bbolt source tarball once when no local cache exists."""
    if (SOURCE_CACHE / "db.go").is_file():
        return
    parent = SOURCE_CACHE.parent
    parent.mkdir(parents=True, exist_ok=True)
    archive = parent / f"bbolt-{REVISION[:12]}.tar.gz"
    url = f"https://github.com/etcd-io/bbolt/archive/{REVISION}.tar.gz"
    subprocess.run(
        ["curl", "-fsSL", "--retry", "3", "-o", str(archive), url],
        check=True,
    )
    extract = parent / f".extract-{os.getpid()}"
    if extract.exists():
        import shutil

        shutil.rmtree(extract)
    extract.mkdir(parents=True)
    subprocess.run(["tar", "-xzf", str(archive), "-C", str(extract)], check=True)
    extracted = extract / f"bbolt-{REVISION}"
    if not extracted.is_dir():
        raise SystemExit("make-verification-datasets: pinned bbolt tarball lacks expected root")
    if SOURCE_CACHE.exists():
        import shutil

        shutil.rmtree(SOURCE_CACHE)
    extracted.rename(SOURCE_CACHE)
    import shutil

    shutil.rmtree(extract, ignore_errors=True)
    archive.unlink(missing_ok=True)


def load_reference_source(source_path: str) -> tuple[str, str]:
    """Return (sha256, text) of one pinned bbolt source file."""
    override = os.environ.get("BBOLT_SRC_DIR")
    if override:
        path = Path(override) / source_path
        text = path.read_text(encoding="utf-8", errors="replace")
    else:
        ensure_reference_source_cache()
        path = SOURCE_CACHE / source_path
        text = path.read_text(encoding="utf-8", errors="replace")
    digest = hashlib.sha256(text.encode("utf-8", errors="replace")).hexdigest()
    return digest, text


def extract_function_body(text: str, entry: str) -> tuple[int, str]:
    """Return (start_line, body) of `func <Entry>(...)` through the next top-level func."""
    marker = re.compile(rf"^func {re.escape(entry)}\(", re.MULTILINE)
    match = marker.search(text)
    if match is None:
        raise SystemExit(
            f"make-verification-datasets: entry {entry} not found in pinned bbolt source"
        )
    start_line = text.count("\n", 0, match.start()) + 1
    rest = text[match.start():]
    following = re.search(r"^func ", rest[1:], re.MULTILINE)
    body = rest[: following.start() + 1] if following else rest
    return start_line, body


def mine_operations(body: str, start_line: int) -> list[dict[str, Any]]:
    """Mine the ordered API/test call sequence from a Go function body."""
    operations: list[dict[str, Any]] = []

    def collect(matches: list[tuple[int, str]]) -> list[dict[str, Any]]:
        sequence: list[dict[str, Any]] = []
        for offset, name in sorted(matches, key=lambda item: item[0]):
            line = start_line + body.count("\n", 0, offset)
            sequence.append(op(len(sequence), "reference-op", call=name, line=line))
        return sequence

    api_matches: list[tuple[int, str]] = []
    api_pattern = re.compile(
        r"\.(?:Everything)?(" + "|".join(API_CALLS) + r")\(\)|\.(?:" + "|".join(API_CALLS) + r")\("
    )
    for match in api_pattern.finditer(body):
        api_matches.append((match.start(), match.group(1) or match.group(0).lstrip(".").rstrip("(")))
    operations = collect(api_matches)
    if operations:
        return operations

    # Some represented tests exercise surgery/failpoint/helper entry points
    # without a direct bbolt bucket call. Mine their concrete call sequence
    # (receiver.Method or free function) so the dataset carries real inputs
    # and operations instead of an empty placeholder.
    generic = re.compile(
        r"\b([A-Za-z_][A-Za-z0-9_]*)\s*(?:\.\s*([A-Za-z_][A-Za-z0-9_]*)\s*)?\("
    )
    skip = {
        "if", "for", "func", "switch", "return", "range", "defer", "go",
        "make", "new", "append", "len", "cap", "string", "int", "uint",
        "byte", "rune", "error", "struct", "map", "chan", "select",
    }
    generic_matches: list[tuple[int, str]] = []
    seen: set[tuple[str, int]] = set()
    signature_end = body.find("{")
    if signature_end == -1:
        signature_end = 0
    for match in generic.finditer(body):
        if match.start() <= signature_end:
            continue
        receiver = match.group(1)
        method = match.group(2)
        called = f"{receiver}.{method}" if method else receiver
        if (receiver in skip and method is None) or called.endswith((".func",)):
            continue
        offset = match.start()
        line = start_line + body.count("\n", 0, offset)
        if (called, line) in seen:
            continue
        seen.add((called, line))
        generic_matches.append((offset, called))
        if len(generic_matches) >= 32:
            break
    operations = collect(generic_matches)
    if not operations:
        operations = [op(0, "reference-entry-call", call=body.split("(", 1)[0].strip() or "entry", line=start_line)]
    return operations


def mine_source_inputs(body: str) -> list[str]:
    """Mine literal key/value/option inputs from a Go function body."""
    inputs: list[str] = []
    for pattern in (
        r"\[\]byte\(\"([^\"]{1,64})\"\)",
        r"b\(\"([^\"]{1,64})\"\)",
        r"(?<![\w])\"([A-Za-z0-9_./:\- ]{1,48})\"",
        r"\b(\d{1,6})\b",
    ):
        for match in re.finditer(pattern, body):
            literal = match.group(1)
            if literal not in inputs:
                inputs.append(literal)
            if len(inputs) >= 48:
                return inputs
    if not inputs:
        stop = {
            "func", "var", "const", "type", "if", "else", "for", "range",
            "return", "defer", "go", "select", "switch", "case", "default",
            "package", "import", "struct", "map", "chan", "interface", "nil",
            "true", "false", "err", "t", "db", "tx",
        }
        for word in re.findall(r"\b[A-Za-z_][A-Za-z0-9_]*\b", body):
            if word not in stop and word not in inputs:
                inputs.append(word)
            if len(inputs) >= 12:
                break
    return inputs


def mine_expected_errors(body: str, start_line: int) -> list[dict[str, Any]]:
    """Mine expected error outcomes from a Go function body."""
    errors: list[dict[str, Any]] = []
    for match in re.finditer(r"errors\.Is\(err, bolt\.(\w+)\)", body):
        errors.append(
            {
                "kind": "error-kind",
                "expect": f"bolt.{match.group(1)}",
                "line": start_line + body.count("\n", 0, match.start()),
            }
        )
    for match in re.finditer(r"if err == nil", body):
        errors.append(
            {
                "kind": "expected-error",
                "line": start_line + body.count("\n", 0, match.start()),
            }
        )
    if not errors:
        errors.append({"kind": "operations-must-succeed"})
    return errors


def mine_visible_state(
    body: str, start_line: int, operations: list[dict[str, Any]]
) -> list[dict[str, Any]]:
    """Mine expected visible reads/comparisons from a Go function body."""
    state: list[dict[str, Any]] = []
    get_lines = [
        item["line"] for item in operations if item.get("call") in {"Get", "Seek", "First", "Last"}
    ]
    for match in re.finditer(
        r"(?:bytes\.Equal\([^,]+,\s*|string\([^)]+\)\s*[!=]=\s*|\[q\]byte\([^)]+\)\s*[!=]=\s*)[bq]?\"?([A-Za-z0-9_./:\- ]{0,48})\"?",
        body,
    ):
        expected = match.group(1).strip('"')
        nearest = min(get_lines, key=lambda line: abs(line - (start_line + body.count("\n", 0, match.start()))), default=None)
        state.append(
            {
                "kind": "equality",
                "expect": expected,
                "nearest_read_line": nearest,
                "line": start_line + body.count("\n", 0, match.start()),
            }
        )
        if len(state) >= 16:
            break
    stats = sorted({match.group(1) for match in re.finditer(r"stats\.(\w+)", body)})
    for counter in stats[:8]:
        state.append({"kind": "statistics", "counter": counter})
    if not state:
        for match in re.finditer(r"\b(assert|require)\.([A-Za-z_][A-Za-z0-9_]*)\(", body):
            state.append(
                {
                    "kind": "assertion",
                    "helper": match.group(1),
                    "assertion": match.group(2),
                    "line": start_line + body.count("\n", 0, match.start()),
                }
            )
            if len(state) >= 16:
                break
    if not state:
        state.append({"kind": "executable-parity", "requires": "PASS"})
    return state


def mine_go_options(body: str) -> dict[str, Any]:
    options: dict[str, Any] = {}
    if "NoSync(true)" in body or "NoSync(" in body:
        match = re.search(r"NoSync\((true|false)\)", body)
        if match:
            options["no_sync"] = match.group(1) == "true"
    match = re.search(r"FillPercent\(([\d.]+)\)", body)
    if match:
        options["fill_percent"] = float(match.group(1))
    if "FreelistType(" in body:
        options["freelist_type"] = "array or hashmap (mined from FreelistType call)"
    return options


FIXTURE_MAPPING = {
    "dir": "tests/fixtures/bbolt/v1.4.0",
    "files": ["flat.db", "nested.db", "large.db"],
    "manifest": "tests/fixtures/bbolt/v1.4.0/manifest.toml",
    "interop_harness": "tests/go/interop",
}


def mine_reference_entry(source_path: str, entry: str) -> dict[str, Any]:
    """Mine one pinned bbolt entry point into FR-056 dataset fields."""
    source_sha256, text = load_reference_source(source_path)
    start_line, body = extract_function_body(text, entry)
    operations = mine_operations(body, start_line)
    return {
        "source_sha256": source_sha256,
        "entry_line": start_line,
        "body_lines": body.count("\n"),
        "operations": operations,
        "source_inputs": mine_source_inputs(body),
        "visible_state": mine_visible_state(body, start_line, operations),
        "errors": mine_expected_errors(body, start_line),
        "go_options": mine_go_options(body),
    }


def parity_represented_datasets() -> list[dict[str, Any]]:
    """Create one mined manifest per represented parity row (FR-056).

    The executable evidence is the ledger row's named Rust target; the dataset
    additionally carries the concrete reference workload mined from the pinned
    Go function body so the equivalence claim has real inputs and expectations.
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
        mode = comparator_mode(entry)
        mined = mine_reference_entry(source_path, entry)
        invariants = [
            f"named Rust executable evidence for {entry} must pass",
            "dataset identity and hash are preserved by the release bundle",
        ]
        if any(item["kind"] == "expected-error" for item in mined["errors"]):
            invariants.append("the reference expects the operation to fail with a pinned error kind")
        if any(item["kind"] == "statistics" for item in mined["visible_state"]):
            invariants.append("statistics counters stay consistent with committed records")
        options: dict[str, Any] = {"page_size": 4096}
        options.update(mined.pop("go_options"))
        document = dataset(
            dataset_id,
            mined.pop("operations"),
            comparator_mode=mode,
            final_state=[{"ledger_row": ledger_row, "requires": "PASS"}],
            errors=mined.pop("errors"),
            invariants=invariants,
            options=options,
        )
        document["inputs"]["source_inputs"] = mined.pop("source_inputs")
        document["inputs"]["mapping_kind"] = "represented"
        document["inputs"]["fixture"] = dict(FIXTURE_MAPPING)
        document["inputs"]["mining"] = {
            "source_path": source_path,
            "source_sha256": mined.pop("source_sha256"),
            "entry_line": mined.pop("entry_line"),
            "body_lines": mined.pop("body_lines"),
        }
        document["expected"]["visible_state"] = mined.pop("visible_state")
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
        validate_represented_completeness(document)
        result.append(document)
    return result


def validate_represented_completeness(document: dict[str, Any]) -> None:
    """Fail closed when a represented dataset lacks any FR-056 field."""
    dataset_id = document["id"]
    inputs = document["inputs"]
    require(bool(inputs["operations"]), f"{dataset_id}: no operations")
    require(
        all(item["kind"] != "reference-case" for item in inputs["operations"]),
        f"{dataset_id}: placeholder reference-case operation survived",
    )
    require(
        all("call" in item and "line" in item for item in inputs["operations"]),
        f"{dataset_id}: operations lack mined call/line fields",
    )
    reference = inputs["reference"]
    require(bool(reference["path"]) and bool(reference["entry"]), f"{dataset_id}: no reference entry")
    require(bool(inputs["source_inputs"]), f"{dataset_id}: no source inputs")
    fixture = inputs["fixture"]
    require((ROOT / fixture["manifest"]).is_file(), f"{dataset_id}: fixture manifest missing")
    require(inputs["mining"]["source_sha256"], f"{dataset_id}: mining lacks source digest")
    expected = document["expected"]
    require(
        expected["visible_state"] or expected["errors"],
        f"{dataset_id}: no expected visible state or errors",
    )
    require(bool(document["invariants"]), f"{dataset_id}: no invariants")


def require(condition: Any, message: str) -> None:
    if not condition:
        raise SystemExit(f"make-verification-datasets: {message}")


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


def implementation_revision() -> str:
    # Record the commit that last changed a guarded input, not a later
    # evidence or tooling commit; the tree digest is the binding key.
    try:
        revision = subprocess.check_output(
            [
                "git",
                "rev-list",
                "-1",
                "HEAD",
                "--",
                *evidence_guard.MANIFEST_GUARD_PATHS,
            ],
            text=True,
        ).strip()
    except (OSError, subprocess.CalledProcessError):
        revision = ""
    return revision or "working-tree"


def write_manifest(dataset_rows: list[dict[str, str]]) -> None:
    rust_revision = implementation_revision()
    tree_digest = evidence_guard.tree_digest(ROOT, "HEAD", evidence_guard.MANIFEST_GUARD_PATHS)
    comparators = [
        {"id": "semantic-events", "mode": "semantic-event", "schema": "verify/evidence/schemas/result-event.schema.json"},
        {"id": "error-kinds", "mode": "error-kind", "schema": "verify/evidence/schemas/error-kind.schema.json"},
        {"id": "file-bytes", "mode": "file-bytes", "schema": "verify/evidence/schemas/result-event.schema.json"},
    ]
    manifest = {
        "schema_version": "1",
        "reference": {"repository": "etcd-io/bbolt", "version": "v1.4.0", "revision": REVISION},
        "package": {
            "name": "boltdb-rs",
            "library": "boltdb",
            "revision": rust_revision,
            "implementation_tree_digest": tree_digest,
        },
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
            "path": verification_report.ARCHIVE.as_posix(),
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
