"""Replay pinned internal/freelist inputs through two independent test adapters."""
import hashlib
import json
import os
from pathlib import Path
import subprocess

ROOT = Path(__file__).resolve().parents[1]


def ranges():
    commands = []
    def run(pages, gaps):
        ids = [str(i) for start, n, _, _ in pages for i in range(start, start+n)]
        commands.extend(["array", "init " + " ".join(ids)])
        commands.extend(f"alloc {tx} {n}" for _, n, tx, _ in pages)
        commands.extend(f"free {tx} {start} {n-1}" for start, n, _, tx in pages)
        commands.extend(f"range {lo} {hi}" for lo, hi in gaps)

    for gap in [(1, 300), (1, 200), (1, 199), (100, 300), (101, 300)]:
        run([(3, 1, 100, 200)], [gap])
    for gaps in [[(199, 200)], [(100, 198), (200, 300)]]:
        run([(3, 1, 199, 200)], gaps)
    run([(3, 1, 199, 200), (4, 1, 200, 201)], [(201, 199), (201, 200), (200, 200)])
    run([(3, 1, 100, 200), (4, 1, 100, 125), (5, 1, 125, 150),
         (6, 1, 125, 175), (7, 2, 150, 175), (9, 2, 175, 200)], [(50, 149), (151, 300)])
    return commands


def plans():
    ids = "init 3 4 5 6 7 9 12 13 18"
    rollback = ["init 3 5 6 7 12 13", "free 100 20 1", "alloc 100 3",
                "free 100 25 0", "alloc 100 2", "rollback 100"]
    saved = ["array", "init 5 6 8", "save 0", "array", "read 0"]
    serde = ["array", "free 2 5 1", "free 2 8 0", "releaseAll", "save 0",
             "free 3 3 1", "free 3 10 2", "save 1", "array", "read 1"]
    merge = []
    for initial, page in [("1 2 4 5 6", 3), ("1 2 5 6", 3), ("1 2", 3), ("2 3", 1)]:
        merge.extend(["hash", "init " + initial, f"merge {page}"])
    cases = {
        153: ["array", ids] + [f"alloc 1 {n}" for n in (3, 1, 3, 2, 1, 0, 0, 1, 1, 1)],
        154: ["array", "init 1", "invalidAlloc"],
        155: ["array"] + rollback,
        156: ["array", "free 100 12 0"],
        157: ["array", "free 100 12 3"],
        158: ["array", "free 100 12 3", "doubleFree"],
        159: ["array", "meta 0", "array", "meta 1"],
        160: ["array", "freeList 100 12 0"],
        161: ["array", "freeList 100 12 0", "rollback 100", "freeList 101 12 0", "releaseAll"],
        162: ["array", "free 100 12 1", "free 100 9 0", "free 102 39 0",
              "release 100", "release 101", "release 102"],
        163: ranges(),
        164: saved + ["init"],
        165: saved + ["free 5 10 2", "reload 0"],
        166: ["sort", "sort 18446744073709551615 5 0 5 1 4294967296"],
        167: ["array", "raw"],
        168: ["array", "branch"],
        169: ["array", "init 12 39", "free 100 28 0", "free 100 11 0", "free 101 3 0",
              "save 0", "array", "read 0"],
        170: ["array", "alloc 1 5", "free 2 5 0", "free 2 3 0", "free 2 8 0",
              "reader 3", "releaseAll", "alloc 4 2", "drain 4 3", "alloc 4 1"],
        171: ["array", "free 10 20 1", "free 10 25 2", "free 10 35 3",
              "free 10 39 2", "free 10 45 4", "releaseAll"] + [f"alloc 11 {n}" for n in (7, 5, 3, 2)],
        172: ["array", "free 2 5 1", "free 2 8 0", "rollback 2", "free 4 13 3",
              "releaseAll", "rollback 1337"],
        173: ["array", "init 5", "alloc 5 1", "sameTx"],
        174: serde + ["reload 0", "array", "free 5 5 4", "reload 0"],
        175: serde,
        176: [f"cross {n} {backend}" for n in (0, 1, 10, 100, 1000, 65535, 65536, 131070)
              for backend in (0, 1)],
        **{177+i: [f"bulk {10000 * 10**i}"] for i in range(4)},
        181: ["array", ids, "array", "init"],
        182: ["hash", "unsorted"],
        183: ["hash", ids] + [f"allocCount 1 {n}" for n in (3, 2, 1, 0)],
        184: merge,
        185: ["hash", "spans 1"],
        186: ["hash"] + rollback,
        187: ["hash", "spans 0"],
    }

    # The pinned newTestFreelist helper selects either implementation.
    for key in [*range(156, 176), 181]:
        original = cases[key]
        if "array" in original:
            cases[key] = original + ["hash" if op == "array" else op for op in original]
    return cases


def validate_trace(commands, trace):
    if not isinstance(trace, list) or len(trace) != len(commands) or not all(
            isinstance(item, dict) and item for item in trace):
        raise ValueError("missing or incomplete freelist trace")


def capture(ledger, bbolt, directory):
    cases = plans()
    plan = directory / "freelist.json"
    plan.write_text(json.dumps(cases))
    overlay = directory / "overlay.json"
    overlay.write_text(json.dumps({"Replace": {
        str(bbolt / "internal/freelist/boltdb_observations_test.go"):
        str(ROOT / "tests/reference/freelist_test.go")}}))
    outputs = {}
    for engine, cwd, command in [
        ("go", bbolt, ["go", "test", "-count=1", "-overlay", str(overlay),
                       "-run", "^TestBoltObservations$", "./internal/freelist"]),
        ("rust", ROOT, ["cargo", "test", "--lib", "freelist::observations::paired", "--", "--exact"]),
    ]:
        path = directory / (engine + ".json")
        path.unlink(missing_ok=True)
        subprocess.run(command, cwd=cwd, check=True, env={
            **os.environ, "BBOLT_VERIFY": "all", "BOLTDB_FREELIST_INPUT": str(plan), "BOLTDB_FREELIST_OUTPUT": str(path)})
        outputs[engine] = json.loads(path.read_text())
    pairs = {}
    for row in ledger["rows"]:
        if not row["reference"]["path"].startswith("internal/freelist/"):
            continue
        key = row["id"].split("-")[-1]
        commands = cases[int(key)]
        dataset = json.loads((ROOT / row["inputs"]["dataset"]).read_text())
        pair = {}
        for engine, records in outputs.items():
            trace = records[key]
            validate_trace(commands, trace)
            events = []
            for i, (op, item) in enumerate(zip(commands, trace)):
                if op.split()[0] in ("cross", "spans", "bulk"):
                    data = directory / f"{engine}.json.{key}.{i}"
                    if data.stat().st_size != item["length"] or item["length"] < 8 + 8 * item["count"]:
                        raise ValueError(f"truncated {op} observation")
                    with data.open("rb") as stream:
                        item["sha256"] = hashlib.file_digest(stream, "sha256").hexdigest()
                events.append({"sequence": i, "op": op, "status": "ERROR" if item.get("rejected") else "OK",
                               "observable": item})
            pair[engine] = {"id": row["id"], "dataset_sha256": dataset["sha256"],
                            "mode": "semantic-event", "output": events}
        pairs[row["id"]] = pair
    return pairs
