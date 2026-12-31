#!/usr/bin/env python3
"""Build the release verification report and update ledger latest-run evidence."""

from __future__ import annotations

import argparse
import csv
import hashlib
import json
import os
import re
import shutil
import subprocess
import tempfile
import sys
from datetime import date
from pathlib import Path
from typing import Any

import verification_report
import paired_outputs
import freelist_cases
import power_cases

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


def canonical_payload_hash(document: dict[str, Any]) -> str:
    payload = {key: value for key, value in document.items() if key != "sha256"}
    canonical = json.dumps(payload, sort_keys=True, separators=(",", ":"), ensure_ascii=False)
    return "sha256:" + hashlib.sha256(canonical.encode()).hexdigest()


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


def parse_go_results(go_log_path: Path, go_status_path: Path | None) -> dict[str, Any]:
    """Parse the pinned bbolt `go test` log; never assume a PASS (FR-059)."""
    text = go_log_path.read_text()
    packages_ok = re.findall(r"^ok\s+(\S+)", text, flags=re.MULTILINE)
    packages_fail = re.findall(r"^(?:FAIL|--- FAIL:)\s*(\S+)", text, flags=re.MULTILINE)
    build_failures = re.findall(r"^# (\S+)", text, flags=re.MULTILINE)
    status: str | None = None
    if go_status_path is not None and go_status_path.is_file():
        raw = go_status_path.read_text().strip()
        status = "PASS" if raw == "0" else "FAIL"
    if status is None:
        if packages_fail or build_failures:
            status = "FAIL"
        elif packages_ok:
            status = "PASS"
        else:
            status = "UNKNOWN"
    return {
        "suite": "pinned-short-root-internal",
        "log": go_log_path.name,
        "sha256": sha(go_log_path),
        "status": status,
        "packages_ok": sorted(set(packages_ok)),
        "packages_failed": sorted(set(packages_fail)),
        "build_failures": sorted(set(build_failures)),
        "exit_code_source": go_status_path.name if go_status_path is not None and go_status_path.is_file() else "log-parse",
    }


def parse_interop_results(interop_log_path: Path | None) -> dict[str, Any]:
    """Parse the Go/Rust interop differential log for the real comparison verdict."""
    if interop_log_path is None:
        return {"status": "UNKNOWN", "reason": "no interop log provided"}
    if not interop_log_path.is_file():
        return {"status": "UNKNOWN", "reason": f"interop log missing: {interop_log_path}"}
    text = interop_log_path.read_text()
    passed = len(re.findall(r"test result: ok", text))
    failed = len(re.findall(r"test result: FAILED", text))
    if failed:
        status = "FAIL"
    elif passed:
        status = "PASS"
    else:
        status = "UNKNOWN"
    return {
        "status": status,
        "log": interop_log_path.name,
        "sha256": sha(interop_log_path),
        "suites_ok": passed,
        "suites_failed": failed,
    }


# These tests consume the completed report. run-verification.sh runs both
# unfiltered profiles after publication, even if the report failed.
REPORT_CONSUMERS = (
    "all_direct_and_grouped_example_rows_pass_latest",
    "conversion_ledger_has_unique_complete_pinned_rows",
    "external_release_report_passes_without_pending_rows",
    "ledger_artifacts_comparators_and_schemas_exist",
    "llm_assisted_rows_have_complete_provenance",
    "verification_manifest_pins_both_implementations_and_report_contract",
    "verification_evidence_is_not_stale_for_the_checked_out_revision",
    "release_bump_commit_tag_notes_and_errors",
    "release_finish_resumes_from_failed_push_without_rebumping",
    "release_finish_skips_push_when_remote_tag_already_exists",
    "release_finish_requires_release_commit_and_annotated_tag",
    "release_local_publishes_from_local_gates_without_candidate_qualification",
    "release_finish_local_resumes_without_candidate_qualification",
)
PRODUCER_FILTER = " and ".join(f"not (test(={name}))" for name in REPORT_CONSUMERS)


def run_nextest() -> tuple[dict[str, bool], bool, str]:
    print("running cargo nextest...", flush=True)
    env = dict(os.environ)
    env["NEXTEST_EXPERIMENTAL_LIBTEST_JSON"] = "1"
    process = subprocess.run(
        ["cargo", "nextest", "run", "--features", "surgery", "--no-fail-fast", "-E", PRODUCER_FILTER, "--message-format", "libtest-json-plus"],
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


STATS_ENTRIES = {"TestDBStats_Sub", "TestTxStats_add", "TestTxStats_GetAndIncAtomically", "TestTxStats_Sub"}


def validate_stats(entry, counters):
    size = 2 if entry == "TestDBStats_Sub" else 12
    if (not isinstance(counters, list) or len(counters) != size
            or any(type(value) is not int for value in counters)):
        raise ValueError(f"invalid {entry} statistics")


def stats_pairs(ledger, bbolt, directory):
    second = 1_000_000_000
    inputs = [
        [1, 2, 3, 100, 101, 1000, 1001*second, 10000, 10001, 10001*second, 100000, 100001*second],
        [2, 3, 4, 101, 102, 1001, 1002*second, 11001, 11002, 11002*second, 110001, 110010*second],
    ]
    return private_pairs(ledger, bbolt, directory, "stats", "TestBoltStatisticsObservations",
                         "stats_observations::paired", STATS_ENTRIES, validate_stats,
                         "counters", {"BOLTDB_STATS_INPUT": json.dumps(inputs)})


NODE_ENTRIES = {"TestNode_put", "TestNode_read_LeafPage", "TestNode_write_LeafPage",
                "TestNode_split", "TestNode_split_MinKeys", "TestNode_split_SinglePage"}


def validate_node(entry, trace):
    def records(rows):
        return isinstance(rows, list) and bool(rows) and all(
            isinstance(row, list) and len(row) == 3 and type(row[2]) is int
            and all(isinstance(v, str) and v for v in row[:2]) for row in rows)

    if entry == "TestNode_put":
        valid = records(trace) and len(trace) == 3
    elif not isinstance(trace, dict):
        valid = False
    elif entry.startswith("TestNode_split"):
        groups = trace.get("groups")
        count = 2 if entry.endswith("MinKeys") else 5
        valid = (type(trace.get("parent")) is bool and isinstance(groups, list)
                 and all(records(group) for group in groups)
                 and sum(map(len, groups)) == count)
    else:
        rows = trace.get("records")
        writing = entry == "TestNode_write_LeafPage"
        valid = (type(trace.get("leaf")) is bool and records(rows)
                 and len(rows) == (3 if writing else 2))
        if writing:
            page = trace.get("page")
            valid = (valid and isinstance(page, list) and len(page) == 4096
                     and all(type(v) is int and 0 <= v <= 255 for v in page))
    if not valid:
        raise ValueError(f"incomplete node observations for {entry}")


def node_pairs(ledger, bbolt, directory):
    return private_pairs(ledger, bbolt, directory, "node", "TestBoltNodeObservations",
                         "node::node_observations::paired", NODE_ENTRIES, validate_node,
                         "trace", {})


WIDGET_COUNTS = {"TestDB_Batch": 2, "TestDB_BatchFull": 3, "TestDB_BatchTime": 1}
BATCH_ENTRIES = {*WIDGET_COUNTS, "TestDB_Batch_Panic", "BenchmarkDBBatchAutomatic",
                 "BenchmarkDBBatchSingle", "BenchmarkDBBatchManual10x100"}


def validate_batch(entry, trace):
    if entry == "TestDB_Batch_Panic":
        valid = trace is True
    elif not isinstance(trace, dict):
        valid = False
    elif entry in WIDGET_COUNTS:
        found = trace.get("found")
        valid = (trace.get("early") is False and isinstance(found, list)
                 and len(found) == WIDGET_COUNTS[entry] and all(v is True for v in found))
    else:
        rows = trace.get("rows")
        valid = (trace.get("empty") is True and trace.get("restored") == 1000
                 and isinstance(rows, list) and len(rows) == 1000
                 and all(isinstance(row, list) and len(row) == 2 and type(row[0]) is int
                         and row[1] == "filler" for row in rows)
                 and len({row[0] for row in rows}) == 1000)
    if not valid:
        raise ValueError(f"invalid batch observations for {entry}")


def batch_pairs(ledger, bbolt, directory):
    return private_pairs(ledger, bbolt, directory, "batch", "TestBoltBatchObservations",
                         "batch_observations::paired", BATCH_ENTRIES, validate_batch,
                         "trace", {})


LIFECYCLE_EXPECTED = {
    "TestOpen_MultipleGoroutines": [30] * 30,
    "TestDB_Open_InitialMmapSize": {"isolated": True, "size": 1 << 27},
    "TestDB_Close_PendingTx_RW": {"early": False, "closed": True},
    "TestDB_Close_PendingTx_RO": {"early": False, "closed": True},
    "TestDBUnmap": {"released": True, "size": 0},
    "TestOpenWithPreLoadFreelist": [True, True, False],
    "TestMethodPage": ["ok", "ok", "unloaded"],
}


def validate_lifecycle(entry, trace):
    expected = LIFECYCLE_EXPECTED[entry]
    if json.dumps(trace, sort_keys=True) != json.dumps(expected, sort_keys=True):
        raise ValueError(f"unexpected lifecycle observations for {entry}: {trace!r}")


def lifecycle_pairs(ledger, bbolt, directory):
    return private_pairs(ledger, bbolt, directory, "lifecycle", "TestBoltLifecycleObservations",
                         "db::lifecycle_observations::paired", set(LIFECYCLE_EXPECTED),
                         validate_lifecycle, "trace", {})


NAMESPACE_ENTRIES = {"TestManyDBs", "TestTx_MoveBucket",
                     "TestBucket_MoveBucket_DiffDB", "TestBucket_MoveBucket_DiffTx"}


def namespace_inputs():
    def token(label):
        return hashlib.sha256(label.encode()).hexdigest()

    src, dst = "sb1/sb2", "db1/db2"
    return {
        "keys": [[token(f"db-{i}-{j}")[:16] for j in range(100)] for i in range(100)],
        "cases": [
            [src, dst, "source", ""],
            ["grandparent/sb2", "grandparent/db2", "source", ""],
            ["", dst, "source", ""], [src, "", "source", ""],
            [src, dst, "", ""], [src, dst, "source", "target"],
            [src, dst, "record", ""], [src, dst, "source", "record"],
            [src, src, "source", ""], ["", "", "source", ""],
        ],
        "records": {
            name: [[token(f"{name}-{i}")[:1 + i % 63],
                    token(f"value-{name}-{i}") * (1 + i % 12)] for i in range(64)]
            for name in ("source", "target", "parent")
        },
    }


def validate_namespace(plan, entry, trace):
    if entry == "TestManyDBs":
        expected = [sorted(group) for group in plan["keys"]]
    elif entry == "TestBucket_MoveBucket_DiffDB":
        expected = "DifferentDB"
    elif entry == "TestBucket_MoveBucket_DiffTx":
        expected = ["TxNotWritable", "TxNotWritable"]
    elif entry == "TestTx_MoveBucket":
        contents = {"": None, "record": "bar"}
        contents.update({name: sorted(rows) for name, rows in plan["records"].items()})
        outcomes = ["OK"] * 4 + ["BucketNotFound", "BucketExists", "IncompatibleValue",
                                  "IncompatibleValue", "SameBuckets", "SameBuckets"]
        expected = []
        for case, result in zip(plan["cases"], outcomes, strict=True):
            src, dst, left, right = case
            before = [contents[left], contents[left if src == dst else right]]
            after = [None, before[0]] if result == "OK" else before
            expected.append([before, result, after, after])
    else:
        raise ValueError(f"unexpected namespace entry {entry}")
    if trace != expected:
        raise ValueError(f"incorrect namespace observations for {entry}")


def namespace_pairs(ledger, bbolt, directory):
    plan = namespace_inputs()
    inputs = directory / "namespace.json"
    inputs.write_text(json.dumps(plan))

    def validate(entry, trace):
        validate_namespace(plan, entry, trace)

    return private_pairs(ledger, bbolt, directory, "namespace", "TestBoltNamespaceObservations",
                         "namespace_observations::paired", NAMESPACE_ENTRIES, validate,
                         "trace", {"BOLTDB_NAMESPACE_INPUT": str(inputs)})


PAGE_ENTRIES = {"TestRevertMetaPage", "TestFindPathsToKey", "TestFindPathsToKey_Bucket",
                "TestTx_RecursivelyCheckPages_MisplacedPage",
                "TestTx_RecursivelyCheckPages_CorruptedLeaf",
                "TestTx_Check_CorruptPage", "TestTx_Check_WithNestBucket"}


def validate_pages(entry, trace):
    def page_id(value):
        return type(value) is int and value >= 2

    def diagnostic(value, text):
        return isinstance(value, str) and text in value

    if not isinstance(trace, list):
        raise ValueError(f"missing page trace for {entry}")
    if entry == "TestRevertMetaPage":
        valid = trace == [["new Value for 123", "additional object", None],
                          ["\0" * 100, None, "\0" * 100]]
    elif entry in ("TestFindPathsToKey", "TestFindPathsToKey_Bucket"):
        key = "0451A" if entry.endswith("_Bucket") else "0451"
        valid = (len(trace) == 3 and isinstance(trace[0], list) and bool(trace[0])
                 and all(isinstance(path, list) and path and all(map(page_id, path))
                         for path in trace[0])
                 and isinstance(trace[1], str) and isinstance(trace[2], str)
                 and trace[1] <= key <= trace[2])
    elif entry == "TestTx_Check_WithNestBucket":
        valid = len(trace) == 2 and page_id(trace[0]) and trace[1] == []
    elif entry == "TestTx_Check_CorruptPage":
        valid = (len(trace) >= 3 and all(isinstance(row, list) and len(row) == 2
                 and page_id(row[0]) and isinstance(row[1], list) for row in trace)
                 and len({row[0] for row in trace}) == len(trace))
        if valid:
            victim = len(trace) // 2
            valid = all(not errors if i != victim else len(errors) == 1 and diagnostic(
                errors[0], f"leaf page({pid}) needs to be > (found <) than previous element")
                for i, (pid, errors) in enumerate(trace))
    elif entry == "TestTx_RecursivelyCheckPages_MisplacedPage":
        valid = len(trace) == 1 and diagnostic(trace[0], "needs to be >= the key in the ancestor")
    elif entry == "TestTx_RecursivelyCheckPages_CorruptedLeaf":
        valid = (len(trace) == 2 and diagnostic(trace[0], "needs to be < than key of the next element in ancestor")
                 and diagnostic(trace[1], "needs to be > (found <) than previous element"))
    else:
        valid = False
    if not valid:
        raise ValueError(f"unexpected page observations for {entry}")


def page_pairs(ledger, bbolt, directory):
    fixtures = directory / "page-inputs"
    fixtures.mkdir()
    return private_pairs(ledger, bbolt, directory, "pages", "TestBoltPageObservations",
                         "surgery::page_observations::paired", PAGE_ENTRIES, validate_pages,
                         "trace", {"BOLTDB_PAGES_DIR": str(fixtures)}, features=["surgery"])


def harness_pairs(ledger, bbolt, directory):
    overlay = directory / "harness-overlay.json"
    overlay.write_text(json.dumps({"Replace": {
        str(bbolt / "boltdb_harness_observations_test.go"): str(ROOT / "tests/reference/harness_test.go")}}))
    config = [5, 73001, 1000, 1024, 1024]
    env = {**os.environ, "BOLTDB_HARNESS_DIR": str(directory),
           "BOLTDB_QUICK_CONFIG": json.dumps(config)}
    subprocess.run(["go", "test", "-count=1", "-overlay", str(overlay),
                    "-run", "^TestHarnessObservations$", ".", "-args", f"-quick.seed={config[1]}"],
                   cwd=bbolt, env=env, timeout=120, check=True)
    subprocess.run(["cargo", "test", "--lib", "harness_observations::paired", "--", "--exact"],
                   cwd=ROOT, env=env, timeout=120, check=True)
    pairs = {}
    for engine in ("go", "rust"):
        flags, rounds = load(directory / f"quick.{engine}")
        if flags != config or len(rounds) != flags[0] or not all(rounds):
            raise ValueError("incomplete quick_test.go replay")
        summary = [flags, [[len(items), hashlib.sha256(json.dumps(items).encode()).hexdigest()]
                           for items in rounds]]
        remap = load(directory / f"remap.{engine}")
        if len(remap) != 3 or type(remap[0]) is not bool or remap[1:] != ["old", 1 << 20]:
            raise ValueError("missing reader or writer generation")
        for row_id, op, trace in [("bbolt-test-203", "TestMain", summary),
                                  ("module-boundary-reader-writer-remap", "reader-writer-remap", remap)]:
            row = next(r for r in ledger["rows"] if r["id"] == row_id)
            if op == "TestMain" and row["reference"]["path"] != "quick_test.go":
                raise ValueError("unexpected TestMain package")
            dataset = load(ROOT / row["inputs"]["dataset"])
            pairs.setdefault(row_id, {})[engine] = {
                "id": row_id, "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": op, "status": "OK",
                            "observable": {"trace": trace}}]}
    return pairs


VOLUME_CASES = {
    "size": "TestOpen_Size_Large",
    "overflow": "TestBucket_Delete_FreelistOverflow",
    "buckets": "BenchmarkBucket_CreateBucketIfNotExists",
}


def volume_pairs(ledger, bbolt, directory):
    overlay = directory / "volume-overlay.json"
    overlay.write_text(json.dumps({"Replace": {
        str(bbolt / "boltdb_volume_observations_test.go"): str(ROOT / "tests/reference/volume_test.go")}}))
    pairs = {}
    for engine, cwd, command in [
        ("go", bbolt, ["go", "test", "-count=1", "-v", "-timeout", "30m", "-overlay", str(overlay),
                       "-run", "^TestVolumeObservations$", "."]),
        ("rust", ROOT, ["cargo", "test", "--config", "profile.test.package.boltdb-rs.opt-level=2",
                        "--lib", "volume_observations::paired", "--", "--exact", "--nocapture"]),
    ]:
        subprocess.run(command, cwd=cwd, check=True, timeout=1800,
                       env={**os.environ, "BOLTDB_VOLUME_DIR": str(directory)})
        for case, entry in VOLUME_CASES.items():
            trace = load(directory / f"{case}.{engine}.json")
            if (not isinstance(trace, list)
                    or (case == "size" and (len(trace) != 2 or trace[0] < 1 << 30
                                             or not 0 < trace[1] <= trace[0] + 5 * 4096))
                    or (case == "overflow" and (len(trace) != 3 or trace[0] <= 65535
                                                or trace[0] != trace[1] or trace[2] != 0))
                    or (case == "buckets" and trace != [1000000])):
                raise ValueError(f"invalid full-scale {engine} observation for {entry}: {trace}")
            row = next(r for r in ledger["rows"] if r["reference"]["entry"] == entry)
            dataset = load(ROOT / row["inputs"]["dataset"])
            pairs.setdefault(row["id"], {})[engine] = {
                "id": row["id"], "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": entry, "status": "OK",
                            "observable": {"trace": trace}}]}
    return pairs


CONCURRENT_CASES = {"TestConcurrentGenericReadAndWrite", "TestConcurrentRepeatableRead",
                    "TestDB_Concurrent_WriteTo_and_ConsistentRead"}


def validate_concurrency(name, groups):
    if name == "TestConcurrentGenericReadAndWrite":
        valid = ([len(group) for group in groups] == [1, 10, 50, 100, 200]
                 and all(len(worker) == 15 and all(type(n) is int and n >= 0 for n in worker)
                         for group in groups for worker in group))
    elif name == "TestConcurrentRepeatableRead":
        valid = (len(groups) == 4 and all(len(group) == 10 and len(set(group)) == 10
                                          and all(isinstance(v, str) and v for v in group)
                                          for group in groups))
    else:
        valid = (len(groups) == 50
                 and all(len(group) == 5 and all(isinstance(v, dict) and v == group[0]
                                                 for v in group) for group in groups)
                 and all(group[0] for group in groups[1:]))
    if not valid:
        raise ValueError(f"incomplete or inconsistent {name} observations")


def concurrency_pairs(ledger, bbolt, directory):
    return private_pairs(ledger, bbolt, directory, "concurrency", "TestConcurrencyObservations",
                         "concurrency_observations::paired", CONCURRENT_CASES,
                         validate_concurrency, "trace", {})


def common_pairs(ledger, bbolt, directory):
    import random
    rng = random.Random(73)
    cases = [
        [[4, 5, 6, 10, 11, 12, 13, 27], [1, 3, 8, 9, 25, 30]],
        [[4, 5, 6, 10, 11, 12, 13, 27, 35, 36], [8, 9, 25, 30]],
    ]
    for _ in range(100):
        cases.append([sorted(rng.randrange(64) for _ in range(rng.randrange(50)))
                      for _ in range(2)])
    path = directory / "merge-input.json"
    path.write_text(json.dumps(cases))
    sizes = {"TestPage_typ": 5, "TestPage_dump": 1,
             "TestPgids_merge": 2, "TestPgids_merge_quick": 100}

    def validate(entry, values):
        if not isinstance(values, list) or len(values) != sizes[entry]:
            raise ValueError(f"incomplete page observations for {entry}")
        if entry.startswith("TestPgids"):
            inputs = cases[:2] if entry == "TestPgids_merge" else cases[2:]
            for pair, actual in zip(inputs, values):
                if actual != sorted(pair[0] + pair[1]):
                    raise ValueError("page ID multiplicity changed")
        elif any(not isinstance(x, str) or not x for x in values):
            raise ValueError("empty page label or dump")

    return private_pairs(ledger, bbolt / "internal/common", directory, "common",
                         "TestCommonObservations", "common::page::common_observations::paired",
                         set(sizes), validate, "trace", {"BOLTDB_COMMON_INPUT": str(path)},
                         features=("surgery",))


FAULT_CASES = {
    "map": "TestFailpoint_MapFail", "lock": "TestFailpoint_mLockFail",
    "remap": "TestFailpoint_mLockFail_When_remap", "resize": "TestFailpoint_ResizeFileFail",
    "space": "TestFailpoint_LackOfDiskSpace",
}


def validate_fault(event):
    if (not isinstance(event, list) or len(event) != 2 or event[0] is not True
            or type(event[1]) is not int or event[1] <= 0):
        raise ValueError("expected injected failure followed by successful retry")


def fault_pairs(ledger, bbolt, directory):
    # gofail derives the package name from the last directory component.
    module = directory / "bbolt"
    module.mkdir()
    archive = subprocess.check_output(["git", "archive", REVISION], cwd=bbolt)
    subprocess.run(["tar", "-xf", "-"], input=archive, cwd=module, check=True)
    shutil.copy(ROOT / "tests/reference/faults_test.go", module)
    # Observe caller-key mutation synchronously at the existing gofail seam.
    # Only the disposable archive is instrumented. No algorithm is replaced.
    bucket = module / "bucket.go"
    source = bucket.read_text()
    marker = "// gofail: var beforeBucketPut struct{}"
    if source.count(marker) != 1:
        raise ValueError("missing beforeBucketPut hook")
    bucket.write_text(source.replace(marker, "if testBeforeBucketPut != nil { testBeforeBucketPut() }")
                      + "\nvar testBeforeBucketPut func()\n")
    env = {**os.environ, "BOLTDB_FAULT_DIR": str(directory)}
    for cwd, cmd in [
        (module, ["go", "run", "go.etcd.io/gofail", "enable", "."]),
        (module, ["go", "test", "-count=1", "-run", "^(TestFaultObservation|TestOwnershipObservations)$", "."]),
        (ROOT, ["cargo", "test", "--lib", "tx::storage_observations::ownership", "--", "--exact"]),
        (ROOT, ["cargo", "test", "--test", "failpoint", "paired_faults", "--", "--exact"]),
    ]:
        subprocess.run(cmd, cwd=cwd, check=True, env=env, timeout=180)
    pairs = {}
    for name, entry in FAULT_CASES.items():
        row = next(r for r in ledger["rows"] if r["reference"]["entry"] == entry)
        dataset = load(ROOT / row["inputs"]["dataset"])
        mode = row["comparator"]["mode"]
        for engine in ("go", "rust"):
            trace = load(directory / f"{name}.{engine}.json")
            validate_fault(trace)
            if mode == "file-bytes":
                if trace[1] != 10000:
                    raise ValueError("incomplete resize retry")
                output = (directory / f"{name}.{engine}.db").read_bytes().hex()
            else:
                output = [{"sequence": 0, "op": entry, "status": "OK",
                           "observable": {"trace": trace}}]
            pairs.setdefault(row["id"], {})[engine] = {
                "id": row["id"], "dataset_sha256": dataset["sha256"],
                "mode": mode, "output": output}
    for engine in ("go", "rust"):
        traces = load(directory / f"ownership.{engine}.json")
        for entry in ("TestTx_Rollback_Freelist", "TestIssue72", "TestFailpoint_UnmapFail_DbClose"):
            trace = traces[entry]
            if entry == "TestTx_Rollback_Freelist":
                if len(trace) != 2 or not trace[0] or trace[0] != trace[1]:
                    raise ValueError("rollback changed the persisted freelist")
            elif entry == "TestIssue72":
                if len(trace) != 14 or trace != sorted(trace):
                    raise ValueError("incomplete ordered issue 72 inventory")
            elif len(trace) != 2 or trace[0] != "open" or trace[1] != 4096:
                raise ValueError("unmap failure did not release lock")
            row = next(r for r in ledger["rows"] if r["reference"]["entry"] == entry)
            dataset = load(ROOT / row["inputs"]["dataset"])
            pairs.setdefault(row["id"], {})[engine] = {
                "id": row["id"], "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": entry, "status": "OK",
                            "observable": {"trace": trace}}]}
    return pairs


STORAGE_CASES = {
    "TestTx_allocatePageStats": (2, int), "TestTx_releaseRange": (6, str),
    "TestDB_Stats": (3, int), "TestDB_Consistency": (7, str),
    "TestMlock_DbOpen": (1, int), "TestMlock_DbCanGrow_Small": (1, str),
    "TestMlock_DbCanGrow_Big": (1, bool), "TestBucket_Stats": (13, int),
    "TestBucket_Stats_RandomFill": (13, int), "TestBucket_Stats_Large": (13, int),
    "TestDB_Put_VeryLarge": (2, int), "TestBucket_Put_ValueTooLarge": (1, str),
    "TestTx_TruncateBeforeWrite": (2, bool),
}


def validate_storage(entry, trace):
    size, kind = STORAGE_CASES[entry]
    if (not isinstance(trace, list) or len(trace) != size
            or any(type(x) is not kind or x == "" for x in trace)):
        raise ValueError(f"incomplete storage trace for {entry}")


def storage_pairs(ledger, bbolt, directory):
    return private_pairs(ledger, bbolt, directory, "storage", "TestStorageObservations",
                         "tx::storage_observations::paired", set(STORAGE_CASES),
                         validate_storage, "trace",
                         {"BOLTDB_STORAGE_KEYS": str(directory / "storage-keys.json")})


def private_pairs(ledger, bbolt, directory, name, go_test, rust_test, entries, validate, field, env, *, features=()):
    cargo_flags = ["--features", ",".join(features)] if features else []
    overlay = directory / f"{name}-overlay.json"
    overlay.write_text(json.dumps({"Replace": {
        str(bbolt / f"boltdb_{name}_observations_test.go"): str(ROOT / f"tests/reference/{name}_test.go")}}))
    pairs = {}
    for engine, cwd, command in [
        ("go", bbolt, ["go", "test", "-count=1", "-overlay", str(overlay),
                       "-run", f"^{go_test}$", "."]),
        ("rust", ROOT, ["cargo", "test", *cargo_flags, "--lib", rust_test, "--", "--exact"]),
    ]:
        path = directory / f"{name}-{engine}.json"
        path.unlink(missing_ok=True)
        subprocess.run(command, cwd=cwd, check=True, timeout=600, env={
            **os.environ, **env, f"BOLTDB_{name.upper()}_OUTPUT": str(path)})
        output = load(path)
        if set(output) != entries:
            raise ValueError(f"incomplete {name} observations")
        for row in ledger["rows"]:
            entry = row["reference"]["entry"]
            if entry not in entries:
                continue
            validate(entry, output[entry])
            dataset = load(ROOT / row["inputs"]["dataset"])
            pairs.setdefault(row["id"], {})[engine] = {
                "id": row["id"], "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": entry, "status": "OK",
                            "observable": {field: output[entry]}}]}
    return pairs


def validate_boundary(case, trace):
    if case == "cross-process-lock":
        valid = trace == "Timeout"
    elif case == "recovery-single-valid-meta":
        valid = trace == [[3, "1"], [2, "0"]]
    elif case == "copy-write-to-inventory":
        valid = (isinstance(trace, list) and len(trace) == 4
                 and all(isinstance(data, str) and len(data) >= 4 * 4096 * 2
                         and len(data) % (4096 * 2) == 0 and re.fullmatch("[0-9a-f]+", data)
                         for data in trace)
                 and trace[0] == trace[1] and trace[2] == trace[3] and trace[0] != trace[2])
    else:
        valid = False
    if not valid:
        raise ValueError(f"invalid observations for {case}")


REPLAY_CASES = (
    "ordered-model-10k", "fuzz-key-order", "fuzz-nested-buckets",
    "fuzz-records-cursors", "fuzz-sequences", "fuzz-split-rebalance-spill",
    "fuzz-freelist-reopen", "fuzz-transaction-export",
)


def replay_trace(path, count, interval):
    checkpoints = []
    digest = hashlib.sha256()
    seen = 0
    with path.open("rb") as stream:
        for index, line in enumerate(stream):
            event = json.loads(line)
            if (not isinstance(event, list) or len(event) < 4 or event[0] != index
                    or any(type(n) is not int or n < 0 for n in event)):
                raise ValueError(f"invalid observation at {path}:{index}")
            pos = 2 + event[1] * 2
            if pos >= len(event):
                raise ValueError("missing bucket inventory")
            while pos < len(event):
                if pos + 2 > len(event):
                    raise ValueError("truncated sequence")
                pos += 2 + event[pos + 1] * 2
            if pos != len(event):
                raise ValueError("truncated records")
            digest.update(line)
            seen += 1
            if seen % interval == 0 or seen == count:
                checkpoints.append([seen, digest.hexdigest()])
                digest = hashlib.sha256()
    if seen != count:
        raise ValueError(f"expected {count} observations, found {seen}")
    return checkpoints


def replay_pairs(ledger, directory):
    subprocess.run(["cargo", "test", "--test", "interop", "seeded::module_replay",
                    "--", "--exact"], cwd=ROOT, check=True, timeout=900,
                   env={**os.environ, "BOLTDB_REPLAY_DIR": str(directory)})
    pairs = {}
    for case in REPLAY_CASES:
        row_id = f"module-boundary-{case}"
        row = next(row for row in ledger["rows"] if row["id"] == row_id)
        dataset = load(ROOT / row["inputs"]["dataset"])
        op, = dataset["inputs"]["operations"]
        for engine in ("go", "rust"):
            trace = replay_trace(directory / case / engine, op["count"], op["checkpoint_after"])
            pairs.setdefault(row_id, {})[engine] = {
                "id": row_id, "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": case, "status": "OK",
                            "observable": {"trace": trace}}]}
    return pairs


def initial_write_pair(ledger, events, traces):
    entry = "TestOpen_MetaInitWriteError"
    selected = [e for e in events if e.get("Test") == entry
                and e.get("Package") == "go.etcd.io/bbolt"]
    if ([e["Action"] for e in selected if e["Action"] != "output"] != ["run", "skip"]
            or not any(e["Action"] == "output" and e.get("Output", "").strip() ==
                       "db_test.go:424: pending" for e in selected)):
        raise ValueError("upstream pending skip changed; review derived initial-write workload")
    row = next(r for r in ledger["rows"] if r["reference"]["entry"] == entry)
    dataset = load(ROOT / row["inputs"]["dataset"])
    if dataset["id"] != "open-meta-init-write-error":
        raise ValueError("cannot bind initialization errors to a skip-only dataset")
    pair = {}
    for engine in ("go", "rust"):
        trace = traces.get(engine)
        if trace != [9, 0, 16384] or not all(type(v) is int for v in trace):
            raise ValueError(f"{engine}: expected EBADF, no partial file and four-page retry")
        errno, initial, retry = trace
        pair[engine] = {
            "id": row["id"], "dataset_sha256": dataset["sha256"], "mode": "error-kind",
            "output": {"sequence": 0, "op": "initial-write", "status": "ERROR",
                       "error_kind": "Io", "errno": errno,
                       "failed_length": initial, "retry_length": retry}}
    return pair


def capture_initial_write(ledger, bbolt, directory, adaptations):
    raw = subprocess.check_output(
        ["go", "test", "-count=1", "-json", "-run", "^TestOpen_MetaInitWriteError$", "."],
        cwd=bbolt, text=True, timeout=120)
    events = [json.loads(line) for line in raw.splitlines()]
    traces = {engine: load(directory / f"init-{engine}.json") for engine in ("go", "rust")}
    pair = initial_write_pair(ledger, events, traces)
    adaptations["bbolt-test-111"] = {
        "source": "OpenFile (derived, upstream skipped)", "upstream": events, **traces}
    return {"bbolt-test-111": pair}


def boundary_pairs(ledger, directory):
    subprocess.run(["cargo", "test", "--test", "interop", "boundaries::"],
                   cwd=ROOT, check=True, timeout=180,
                   env={**os.environ, "BOLTDB_BOUNDARY_DIR": str(directory)})
    pairs = {}
    for engine in ("go", "rust"):
        case = "fuzz-malformed-metadata-recovery"
        row_id = f"module-boundary-{case}"
        row = next(r for r in ledger["rows"] if r["id"] == row_id)
        dataset = load(ROOT / row["inputs"]["dataset"])
        mutations = load(directory / f"mutations-{engine}.json")
        if (len(mutations) != dataset["inputs"]["operations"][0]["count"]
                or any(value not in ("Invalid", [2, "0"], [3, "1"]) for value in mutations)
                or not all(value in mutations for value in ("Invalid", [2, "0"], [3, "1"]))):
            raise ValueError("missing mutation or recovery outcome")
        pairs.setdefault(row_id, {})[engine] = {
            "id": row_id, "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
            "output": [{"sequence": 0, "op": case, "status": "ERROR",
                        "observable": {"error_kind": "Invalid", "count": mutations.count("Invalid"),
                                       "trace": mutations}}]}
        traces = {
            "cross-process-lock": load(directory / f"lock-{engine}.json"),
            "recovery-single-valid-meta": load(directory / f"recovery-{engine}.json"),
            "copy-write-to-inventory": [
                (directory / "exports" / f"{i}.{engine}.{method}").read_bytes().hex()
                for i in range(2) for method in ("write", "copy")
            ],
        }
        for case, trace in traces.items():
            validate_boundary(case, trace)
            row_id = f"module-boundary-{case}"
            row = next(row for row in ledger["rows"] if row["id"] == row_id)
            dataset = load(ROOT / row["inputs"]["dataset"])
            timeout = case == "cross-process-lock"
            event = {"sequence": 0, "op": case, "status": "ERROR" if timeout else "OK",
                     "observable": {"error_kind": trace} if timeout else {"trace": trace}}
            pairs.setdefault(row_id, {})[engine] = {
                "id": row_id, "dataset_sha256": dataset["sha256"],
                "mode": "semantic-event", "output": [event]}
    return pairs


def cli_pairs(ledger, directory):
    pairs = {}
    for row in ledger["rows"]:
        if not row["reference"]["path"].startswith("cmd/bbolt/"):
            continue
        targets = [target_symbol(t) for t in row.get("rust_targets", [])
                   if t.startswith("tests/cli_parity.rs:")]
        if not targets:
            continue
        dataset = load(ROOT / row["inputs"]["dataset"])
        mode = row["comparator"]["mode"]
        pair = {}
        for engine in ("go", "rust"):
            events = []
            for target in targets:
                path = directory / f"{target}.{engine}.jsonl"
                if not path.is_file() or not path.stat().st_size:
                    events = []
                    break
                for line in path.read_text().splitlines():
                    record = json.loads(line)
                    events.append({"sequence": len(events), "op": target,
                                   "status": "OK" if record["exit"] == 0 else "ERROR",
                                   "observable": record})
            if not events:
                continue
            if mode == "file-bytes":
                if len(events) != 1 or events[0]["status"] != "OK":
                    continue
                output = events[0]["observable"].get("bytes")
            else:
                output = events
            pair[engine] = {"id": row["id"], "dataset_sha256": dataset["sha256"],
                            "mode": mode, "output": output}
        pairs[row["id"]] = pair
    return pairs


def build_row(
    row: dict[str, Any],
    test_results: dict[str, bool],
    go_evidence: dict[str, Any],
    interop_evidence: dict[str, Any],
    log: str,
    observations: dict[str, Any] | None = None,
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
        status = "PASS" if rust_ok and go_evidence["status"] == "PASS" else "FAIL"
        reproduction = f"cargo run --example {target}"
    else:
        targets = row.get("rust_targets", [])
        symbols = [target_symbol(target) for target in targets]
        rust_ok = bool(symbols) and all(test_results.get(symbol) is True for symbol in symbols)
        status = "PASS" if rust_ok and go_evidence["status"] == "PASS" else "FAIL"
        checks = " && ".join(f"cargo nextest run -E 'test(={symbol})'" for symbol in symbols)
        reproduction = checks or "missing named executable target"
    dataset = row.get("inputs", {}).get("dataset")
    dataset_path = ROOT / dataset if dataset else None
    dataset_sha = None
    declared_sha = None
    if dataset_path and dataset_path.is_file():
        dataset_doc = load(dataset_path)
        declared_sha = dataset_doc.get("sha256")
        dataset_sha = canonical_payload_hash(dataset_doc)
    dataset_integrity = (
        coverage == "excluded"
        or (dataset_sha is not None and declared_sha is not None and dataset_sha == declared_sha)
    )
    cross_match = (
        coverage == "excluded"
        or (
            dataset_integrity
            and paired_outputs.matches(observations, row_id, dataset_sha, row["comparator"]["mode"])
            and go_evidence["status"] == "PASS"
            and interop_evidence["status"] == "PASS"
            and rust_ok
        )
    )
    if not cross_match:
        status = "FAIL"
    return {
        "id": row_id,
        "scope": "diagnostic" if coverage == "excluded" else "release",
        "status": status,
        "comparator_mode": row["comparator"]["mode"],
        "expected": {
            "contracts": row.get("contracts", []),
            "dataset": dataset,
            "dataset_sha256": declared_sha,
            "executable": row.get("rust_targets", []),
            "invariants": "paired outputs from the same dataset and comparator, declared dataset hash integrity, the named Rust target's executed result, the pinned Go suite result, and the Go/Rust interop differential result",
        },
        "actual": {
            "rust": "EXCLUDED" if coverage == "excluded" else ("PASS" if rust_ok else "FAIL"),
            "go_suite": "EXCLUDED" if coverage == "excluded" else go_evidence["status"],
            "go_rust_interop": "EXCLUDED" if coverage == "excluded" else interop_evidence["status"],
            "public_examples": examples_ok,
            "dataset_sha256": dataset_sha,
        },
        "comparator": {
            "mode": row["comparator"]["mode"],
            "dataset": dataset,
            "expected_sha256": declared_sha,
            "actual_sha256": dataset_sha,
            "match": cross_match,
            "acceptance": "per_engine" if row_id in paired_outputs.PER_ENGINE else "equal",
            "observations": observations,
            "dataset_integrity": dataset_integrity,
            "go_suite": "EXCLUDED" if coverage == "excluded" else go_evidence["status"],
            "go_rust_interop": "EXCLUDED" if coverage == "excluded" else interop_evidence["status"],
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
        verification["evidence"] = verification_report.ARCHIVE.as_posix()
    path.write_text(json.dumps(ledger, indent=2, ensure_ascii=False) + "\n")


def validate_reference_inventory(rows, declarations):
    """Compare package-qualified entry points. TestMain occurs in multiple packages."""
    entries = re.findall(r"^(.+?_test\.go):func ((?:Test|Benchmark|Example|Fuzz)\w*)\(",
                         declarations, re.MULTILINE)
    mapped = [(r["reference"]["path"], r["reference"]["entry"]) for r in rows
              if r["reference"].get("parity_row") is not None]
    actual, expected = set(entries), set(mapped)
    if (not entries or len(entries) != len(actual) or len(mapped) != len(expected)
            or actual != expected):
        raise ValueError(f"pinned inventory mismatch: declared={len(entries)} mapped={len(mapped)} "
                         f"missing={sorted(actual - expected)} extra={sorted(expected - actual)}")


def audit_pinned_inventory(ledger, bbolt):
    # Read the git object so local build output cannot contribute extra test cases.
    declarations = subprocess.check_output(
        ["git", "grep", "-E", r"^func (Test|Benchmark|Example|Fuzz)[[:alnum:]_]*\(",
         REVISION, "--", "*_test.go"], cwd=bbolt, text=True)
    validate_reference_inventory(ledger["rows"], declarations.replace(REVISION + ":", ""))


def write_inventory(path, ledger, coverage, adaptations):
    status = {key: state for state, ids in coverage.items() for key in ids}
    with path.open("w", newline="") as output:
        writer = csv.writer(output)
        writer.writerow(["id", "status", "path", "entry", "mode", "dataset", "rust_targets",
                         "supplemental_source"])
        for row in ledger["rows"]:
            key = row["id"]
            if key in status:
                writer.writerow([key, status[key], row["reference"]["path"], row["reference"]["entry"],
                                 row["comparator"]["mode"], row["inputs"]["dataset"],
                                 " ".join(row["rust_targets"]), adaptations.get(key, {}).get("source", "")])


def observation_coverage(ledger, observations):
    """Classify actual pairs independently of suite-level release eligibility."""
    coverage = {"missing": [], "different": [], "matched": [], "per_engine": []}
    for row in ledger["rows"]:
        if row["coverage"] == "excluded":
            continue
        row_id = row["id"]
        pair = observations.get(row_id)
        dataset = load(ROOT / row["inputs"]["dataset"])
        digest = canonical_payload_hash(dataset)
        if not isinstance(pair, dict) or not {"go", "rust"}.issubset(pair):
            status = "missing"
        elif dataset["sha256"] == digest and paired_outputs.matches(
            pair, row_id, digest, row["comparator"]["mode"]
        ):
            status = "per_engine" if row_id in paired_outputs.PER_ENGINE else "matched"
        else:
            status = "different"
        coverage[status].append(row_id)
    return coverage


def main() -> int:
    parser = argparse.ArgumentParser()
    mode = parser.add_mutually_exclusive_group()
    mode.add_argument("--print-producer-filter", action="store_true")
    mode.add_argument("--pairs-only", action="store_true",
                      help="compare both engines locally without publishing a report")
    parser.add_argument("--bbolt-dir")
    parser.add_argument("--output-dir", default="target/verification")
    parser.add_argument("--rust-log", default="cargo nextest run and public examples")
    parser.add_argument("--rust-log-file", help="path to the raw Rust suite log (hashed into run_evidence)")
    parser.add_argument("--go-log", default="go.log")
    parser.add_argument("--go-status", help="path to a file holding the go test exit code")
    parser.add_argument("--interop-log", help="path to the Go/Rust interop differential log")
    parser.add_argument("--examples-log", help="path to the public examples log (hashed into run_evidence)")
    mode.add_argument(
        "--sync-ledger-from",
        metavar="REPORT",
        help="Reconcile conversion-ledger statuses from an existing report (no pinned checkout needed).",
    )
    args = parser.parse_args()

    if args.print_producer_filter:
        print(PRODUCER_FILTER)
        return 0

    if args.sync_ledger_from:
        source = Path(args.sync_ledger_from)
        report = verification_report.load(source) if source.suffix == ".gz" else load(source)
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
    audit_pinned_inventory(ledger, bbolt_dir)
    observations_path = ROOT / args.output_dir / "paired-outputs.json"
    observations_path.parent.mkdir(parents=True, exist_ok=True)
    observations_path.unlink(missing_ok=True)
    functional_path = observations_path.with_name("functional-adaptations.json")
    functional_path.unlink(missing_ok=True)
    inventory_path = observations_path.with_name("compatibility.csv")
    inventory_path.unlink(missing_ok=True)
    observations_path.with_name("coverage.json").unlink(missing_ok=True)
    replay = subprocess.run(
        ["cargo", "test", "--test", "differential_replay", "paired_example_observations", "--", "--exact"],
        cwd=ROOT, env={**os.environ, "BOLTDB_PAIRED_OUTPUTS": str(observations_path)},
    )
    observations = load(observations_path) if observations_path.is_file() else {}
    with tempfile.TemporaryDirectory() as directory:
        cli = subprocess.run(
            ["cargo", "test", "--test", "cli_parity"], cwd=ROOT,
            env={**os.environ, "BBOLT_ROOT": str(bbolt_dir), "BOLTDB_CLI_OBSERVATIONS": directory},
        )
        observations.update(cli_pairs(ledger, Path(directory)))
        observations.update(replay_pairs(ledger, Path(directory)))
        observations.update(boundary_pairs(ledger, Path(directory)))
        observations.update(power_cases.linux_gates(ledger, bbolt_dir, Path(directory)))
        observations.update(power_cases.capture_native(
            ledger, bbolt_dir, Path(directory).resolve(), observations_path.parent))
        adaptations = power_cases.adaptations(ledger, bbolt_dir, Path(directory))
        observations.update(capture_initial_write(ledger, bbolt_dir, Path(directory), adaptations))
        functional_path.write_text(json.dumps(adaptations, indent=2) + "\n")
        observations.update(page_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(namespace_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(lifecycle_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(batch_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(node_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(harness_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(volume_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(concurrency_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(common_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(fault_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(storage_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(stats_pairs(ledger, bbolt_dir, Path(directory)))
        observations.update(freelist_cases.capture(ledger, bbolt_dir, Path(directory)))
        observations_path.write_text(json.dumps(observations, indent=2) + "\n")
    coverage = observation_coverage(ledger, observations)
    observations_path.with_name("coverage.json").write_text(json.dumps(coverage, indent=2) + "\n")
    write_inventory(inventory_path, ledger, coverage, adaptations)
    print("Paired observations", {k: len(v) for k, v in coverage.items()}, flush=True)
    if args.pairs_only:
        return int(bool(cli.returncode or replay.returncode or not coverage["matched"]
                        or coverage["missing"] or coverage["different"]))
    manifest = load(ROOT / "verify/evidence/manifest.json")
    go_log_path = Path(args.go_log)
    if not go_log_path.is_file():
        raise SystemExit(f"--go-log does not exist: {go_log_path}")
    go_status_path = Path(args.go_status) if args.go_status else None
    go_evidence = parse_go_results(go_log_path, go_status_path)
    interop_path = Path(args.interop_log) if args.interop_log else None
    interop_evidence = parse_interop_results(interop_path)
    rust_log_path = Path(args.rust_log_file) if args.rust_log_file else None
    examples_log_path = Path(args.examples_log) if args.examples_log else None
    test_results, nextest_ok, nextest_stderr = run_nextest()
    run_evidence = {
        "commands": {
            "rust_suite": "cargo nextest run --features surgery --no-fail-fast -E '<ledger contract exclusions>'",
            "go_suite": "BBOLT_VERIFY=all TEST_FREELIST_TYPE=array go test -short -timeout 10m . ./internal/...",
            "examples": "scripts/run-examples.sh",
            "interop": "cargo test --test interop",
        },
        "logs": {
            "go": go_evidence["log"],
            "go_sha256": go_evidence["sha256"],
            "rust": args.rust_log,
            "rust_sha256": sha(rust_log_path) if rust_log_path and rust_log_path.is_file() else None,
            "interop_sha256": interop_evidence.get("sha256"),
            "examples_sha256": sha(examples_log_path) if examples_log_path and examples_log_path.is_file() else None,
        },
        "pinned_revisions": {
            "bbolt": REVISION,
            "boltdb_rs": manifest.get("package", {}).get("revision", "working-tree"),
        },
    }
    if not nextest_ok:
        run_evidence["rust_suite_error"] = "\n".join(nextest_stderr.strip().splitlines()[-15:])
    rows = [
        build_row(
            row,
            test_results,
            go_evidence,
            interop_evidence,
            f"rust={args.rust_log}; go={args.go_log}; interop={Path(args.interop_log).name if args.interop_log else 'none'}; per-row=nextest-json+examples",
            observations.get(row["id"]),
        )
        for row in ledger["rows"]
    ]
    failures = [row["id"] for row in rows if row["scope"] == "release" and row["status"] not in {"PASS", "EXCLUDED"}]
    if cli.returncode:
        failures.append("CLI comparison failed: inspect paired-outputs.json")
    if replay.returncode:
        failures.append("paired replay failed: inspect paired-outputs.json")
    if not nextest_ok:
        failures.append("rust-suite: cargo nextest exited non-zero (see run_evidence.rust_suite_error)")
    if go_evidence["status"] != "PASS":
        failures.append(f"go-suite: pinned bbolt go test status {go_evidence['status']} (see run_evidence.logs.go)")
    if interop_evidence["status"] != "PASS":
        failures.append(f"interop: Go/Rust differential status {interop_evidence['status']}")
    # Publish ledger statuses before hashing it so the report pins the final
    # ledger bytes, not a pre-update version.
    update_ledger(rows)
    fuzz_evidence_block = None
    fuzz_evidence_path = ROOT / "verify/evidence/fuzz/last-run.json"
    if fuzz_evidence_path.is_file():
        fuzz_document = load(fuzz_evidence_path)
        fuzz_runs = fuzz_document.get("runs", [])
        fuzz_evidence_block = {
            "path": "verify/evidence/fuzz/last-run.json",
            "sha256": sha(fuzz_evidence_path),
            "run_limit": fuzz_document.get("budget", {}).get("run_limit"),
            "targets_pass": sum(1 for run in fuzz_runs if run.get("status") == "PASS"),
            "targets_total": len(fuzz_runs),
            "all_pass": bool(fuzz_runs) and all(run.get("status") == "PASS" for run in fuzz_runs),
        }
    report = {
        "schema_version": "1",
        "verdict": "PASS" if not failures else "FAIL",
        "reference": {"repository": "etcd-io/bbolt", "version": "v1.4.0", "revision": REVISION},
        "package": {
            "name": "boltdb-rs",
            "library": "boltdb",
            "revision": manifest.get("package", {}).get("revision", "working-tree"),
            "implementation_tree_digest": manifest.get("package", {}).get(
                "implementation_tree_digest", ""
            ),
        },
        "tools": manifest.get("tool_versions", {}),
        "inputs": {
            "manifest_sha256": sha(ROOT / "verify/evidence/manifest.json"),
            "ledger_sha256": sha(ROOT / "verify/evidence/conversion-ledger.json"),
            "dataset_sha256": aggregate_dataset_hash(),
        },
        "run_evidence": run_evidence,
        "fuzz_evidence": fuzz_evidence_block,
        "rows": rows,
        "failures": failures,
        "generated_date": date.today().isoformat(),
    }

    output_dir = ROOT / args.output_dir
    output_dir.mkdir(parents=True, exist_ok=True)
    output_path = output_dir / "verification-report.json"
    output_path.write_bytes((json.dumps(report, indent=2, ensure_ascii=False) + "\n").encode())
    published = ROOT / verification_report.ARCHIVE
    with output_path.open("rb") as source:
        verification_report.publish(published, source)
    print(f"verification verdict {report['verdict']}: {published.relative_to(ROOT)}")
    return 1 if report["verdict"] == "FAIL" else 0


if __name__ == "__main__":
    raise SystemExit(main())
