"""Compare per-engine observations independently of test suite status."""
import json
import re
import struct
from functools import lru_cache
from pathlib import Path

import _schema_validate

SCHEMAS = Path(__file__).resolve().parents[1] / "verify/evidence/schemas"


# Pinned bbolt v1.4.0 contracts. A read-only check or a NoError callback
# can succeed, so substrings in a test name do not determine its outcome.
FILE_COMPARISONS = {
    "TestSurgery_CopyPage",
    "TestOpen_FileTooSmall",
    "TestFailpoint_ResizeFileFail",
    "TestTx_CopyFile",
    "TestTx_CopyFile_Error_Meta",
    "TestTx_CopyFile_Error_Normal",
    "ExampleTx_CopyFile",
}
ERROR_COMPARISONS = {
    "TestBucket_Put_Closed",
    "TestBucket_Put_ReadOnly",
    "TestBucket_Delete_ReadOnly",
    "TestBucket_Delete_Closed",
    "TestBucket_NextSequence_ReadOnly",
    "TestBucket_NextSequence_Closed",
    "TestBucket_ForEach_Closed",
    "TestOpen_ErrVersionMismatch",
    "TestOpen_MetaInitWriteError",
    "TestDB_Open_ReadOnly",
    "TestDB_Open_ReadOnly_NoCreate",
    "TestDB_BeginRW_Closed",
    "TestDB_Update_Closed",
    "TestDB_View_Error",
    "TestErrorWritesExt4",
    "TestTx_Commit_ErrTxClosed",
    "TestTx_Rollback_ErrTxClosed",
    "TestTx_CreateBucket_ErrTxClosed",
    "TestTx_DeleteBucket_ErrTxClosed",
    "TestTx_DeleteBucket_ReadOnly",
    "TestTx_ForEach_WithError",
}

def comparator_mode(entry):
    if entry in FILE_COMPARISONS:
        return "file-bytes"
    if entry in ERROR_COMPARISONS:
        return "error-kind"
    return "semantic-event"


@lru_cache(maxsize=2)
def schema(name):
    return json.loads((SCHEMAS / f"{name}.schema.json").read_text())


def valid_record(record, name):
    try:
        _schema_validate.validate(record, schema(name), name, SCHEMAS)
        return True
    except _schema_validate.ValidationError:
        return False


# Phase 86. Pin the *inputs*, not hashes of prior results. Both sides must
# independently satisfy the complete expected trace, even if they agree.
PER_ENGINE = {
    "bbolt-test-164": "sha256:b7432e39b78838d464e1ee4bbc7e4a8195f4b7c28f1ccfdef5a50b697d64044a",
    "module-boundary-reader-writer-remap": "sha256:097edbb798630e7ef1c9c75b05f0ef5b0e91d60c01ab2ee5d485569bcfae42e4",
}


def expected_trace(row_id, engine):
    if row_id == "module-boundary-reader-writer-remap":
        return [{"sequence": 0, "op": "reader-writer-remap", "status": "OK",
                 "observable": {"trace": [engine == "rust", "old", 1 << 20]}}]
    if row_id != "bbolt-test-164":
        raise ValueError(f"no per-engine contract for {row_id}")
    ids = [5, 6, 8]
    page = struct.pack("<QHHI3Q", 7, 0x10, len(ids), 0, *ids).hex()
    events = []
    for backend in ("array", "hash"):
        for op in (backend, "init 5 6 8", "save 0", backend, "read 0", "init"):
            free = ids if op in ("init 5 6 8", "save 0", "read 0") else []
            stale = engine == "go" and backend == "hash" and op == "init"
            state = {"allocs": {}, "pending": {}, "count": len(free),
                     "free": free, "cached": ids if stale else free}
            if op == "save 0":
                state["data"] = page
            events.append({"sequence": len(events), "op": op, "status": "OK", "observable": state})
    return events


def canonical(value):
    # JSON keeps booleans distinct from 0/1, unlike Python list equality.
    return json.dumps(value, sort_keys=True, allow_nan=False)


def matches(pair, row_id, digest, mode):
    if not digest or not isinstance(pair, dict):
        return False
    for engine in ("go", "rust"):
        sample = pair.get(engine)
        if not isinstance(sample, dict) or (
            sample.get("id"), sample.get("dataset_sha256"), sample.get("mode")
        ) != (row_id, digest, mode):
            return False
        value = sample.get("output")
        if mode == "semantic-event":
            if not isinstance(value, list) or not value:
                return False
            if not all(
                valid_record(event, "result-event")
                and event["sequence"] == index and event["observable"]
                for index, event in enumerate(value)
            ):
                return False
        elif mode == "error-kind":
            if not valid_record(value, "error-kind"):
                return False
        elif mode == "file-bytes":
            if not isinstance(value, str) or not re.fullmatch(r"(?:[0-9a-f]{2})+", value):
                return False
        else:
            return False
    if row_id in PER_ENGINE:
        return (mode == "semantic-event" and digest == PER_ENGINE[row_id]
                and set(pair) == {"go", "rust"}
                and all(canonical(pair[side]["output"]) == canonical(expected_trace(row_id, side))
                        for side in ("go", "rust")))
    return canonical(pair["go"]["output"]) == canonical(pair["rust"]["output"])
