"""Validate focused Gamma results and record the independent equivalence review."""
import hashlib
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
COUNTS = {"cursor": 6, "db": 6, "logger": 25, "tx": 20}
# Revisit the corresponding arguments in mutation-review.md on source changes.
# Include callees that establish the length and node-type invariants.
INPUTS = {
    "db": ("db", "common/meta", "common/types"),
    "logger": ("logger",),
    "tx": ("tx", "common/page", "common/bucket", "common/types"),
}
FINGERPRINTS = {
    "db": "645bd2b233cbb23bcc1445518d40d4174c89cd2bf5351bbde9946b9f86364f47",
    "logger": "252098e8eeb74ad822b1ec4b9978902b82658d8f436b0074957542525f1688c7",
    "tx": "a904ddde08ca4d1ac532424d0d09bb68182e8e59a49d526a17474db78655f0d5",
}
CASES = {
    "ab6b16cc18f0": ("db", 603, 16, "relational.lt_to_le", "(page_size) <= (crate::common::meta::META_PREFIX)"),
    "760fcaaa9c06": ("db", 604, 16, "relational.gt_to_ge", "(page_size) >= (u32::MAX as usize)"),
    "e970501b0845": ("logger", 333, 18, "relational.ge_to_gt", "(z) > (0)"),
    "9a01736ca66b": ("logger", 333, 23, "literal.int_increment", "1"),
    "3b706bba62a5": ("logger", 336, 36, "literal.int_decrement", "1459"),
    "318e5420bede": ("logger", 336, 56, "literal.int_decrement", "36523"),
    "06df867f4041": ("logger", 336, 78, "literal.int_decrement", "146095"),
    "950dd4e96601": ("tx", 1322, 12, "relational.gt_to_ge", "(depth + 1) >= (stats.depth)"),
    "bceeb56c2f1e": ("tx", 1322, 20, "literal.int_increment", "2"),
    "faf98780677a": ("tx", 1352, 40, "try.propagate_to_unwrap", "::gamma_rt::panic_on_failure(value.get(BUCKET_HEADER_SIZE..).ok_or(Error::Invalid))?"),
    "81a7442bb889": ("tx", 1370, 19, "cond.always_true", "true"),
}


def fingerprint(root, module):
    digest = hashlib.sha256()
    for name in INPUTS[module]:
        source = (root / f"src/{name}.rs").read_text()
        digest.update(hashlib.sha256(source.encode()).digest())
    return digest.hexdigest()


def check_domain(module, rows):
    """Evaluate the reduced domains described in mutation-review.md."""
    if module == "db":
        # Only equality differs. Both limits fail the preceding power-of-two guard.
        for boundary in (16 + 64, 2**32 - 1):
            if boundary.bit_count() == 1:
                raise ValueError("reachable page size boundary")
    elif module == "logger":
        # z == 0 is the only changed branch. Rust divides towards zero.
        if -(146096 // 146097) != 0:
            raise ValueError("different Gregorian era at zero")

        def year(d, a=1460, b=36524, c=146096):
            return (d - d // a + d // b - d // c) // 365

        for d in range(146097):
            if not year(d) == year(d, a=1459) == year(d, b=36523) == year(d, c=146095):
                raise ValueError(f"different Gregorian year at day {d}")
    elif module == "tx":
        # Normalize depth + 1 to zero. Only the sign of previous - (depth + 1)
        # matters for integer comparisons with 0 and 1, absent overflow.
        for previous in (-1, 0, 1):
            original = max(previous, 0)
            if original != (0 if 0 >= previous else previous) or original != (
                    0 if 1 > previous else previous):
                raise ValueError("different maximum depth")
        # The source fingerprints bind the call-path review. Require live
        # controls on both sides of the inline decoder and the branch path.
        controls = {
            "69f108ef9b0e": "malformed_stats_return_invalid",
            "764927a3a62a": "malformed_stats_return_invalid",
            "bf9b720cd5c0": "nested_stats_propagate_bad_children",
            "e97aea07139a": "counts_branch_overflow_and_preserves_maximum_depth",
        }
        by_id = {row["id"]: row for row in rows}
        for key, test in controls.items():
            control = by_id.get(key, {})
            witness = "tx::mutation_guards::mutation_guard_tx_" + test
            if control.get("status") != "Killed" or witness not in control.get("killedBy", []):
                raise ValueError(f"missing tx control {key} from {witness}")


def check(module, report, root=ROOT):
    files = report["files"]
    modules = COUNTS if module == "all" else [module]
    if set(files) != {f"src/{name}.rs" for name in modules}:
        raise ValueError("unexpected Gamma module selection")
    killed = 0
    equivalent = []
    for name in modules:
        count = COUNTS[name]
        path = f"src/{name}.rs"
        entry = files[path]
        rows = entry["mutants"]
        if len(rows) != count or len({row["id"] for row in rows}) != count:
            raise ValueError(f"{name} expected {count} distinct mutants, review selectors")
        reviewed = False
        for row in rows:
            if row["status"] == "Killed":
                killed += 1
                continue
            start = row.get("location", {}).get("start", {})
            identity = (name, start.get("line"), start.get("column"),
                        row.get("mutatorName"), row.get("replacement"))
            if row["status"] != "Survived" or CASES.get(row["id"]) != identity:
                raise ValueError(f"{name} {row['id']} {row['status']} requires review")
            if not reviewed:
                if (entry.get("source") != (root / path).read_text()
                        or fingerprint(root, name) != FINGERPRINTS[name]):
                    raise ValueError(f"{name} source changed, recheck equivalence assumptions")
                check_domain(name, rows)
                reviewed = True
            equivalent.append(row["id"])
    return {"killed": killed, "equivalent": sorted(equivalent), "unexplained": []}


if __name__ == "__main__":
    path = Path(sys.argv[2])
    result = check(sys.argv[1], json.loads(path.read_text()))
    path.with_name("equivalence-review.json").write_text(json.dumps(result, indent=2) + "\n")
    reasons = {
        ("db", 603): "META_PREFIX is not a power of two",
        ("db", 604): "u32::MAX is not a power of two",
        ("logger", 333): "same truncated quotient at zero",
        ("logger", 336): "same year for all 146097 days",
        ("tx", 1322): "same maximum at equal depth",
        ("tx", 1352): "bucket header length checked before slicing",
        ("tx", 1370): "node decoder accepts only leaf or branch",
    }
    for key in result["equivalent"]:
        name, line, column, operator, _ = CASES[key]
        print(f"REVIEWED EQUIVALENT  src/{name}.rs:{line}:{column} "
              f"[{operator}]  {reasons[name, line]}")
    print(f"Focused review passed — {result['killed']} killed, "
          f"{len(result['equivalent'])} reviewed equivalent, 0 unexplained survivors")
