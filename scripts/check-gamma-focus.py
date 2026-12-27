"""Check the module population without changing Gamma's raw score."""
import json
import sys
from pathlib import Path

# See mutation-review.md for the domain and reopening condition of each survivor.
EXPECTED = {
    "cursor": (6, set()),
    "db": (6, {"ab6b16cc18f0", "760fcaaa9c06"}),
    "logger": (25, {"e970501b0845", "9a01736ca66b", "3b706bba62a5",
                    "318e5420bede", "06df867f4041"}),
    "tx": (20, {"950dd4e96601", "bceeb56c2f1e", "faf98780677a", "81a7442bb889"}),
}


def check(module, report):
    files = report["files"]
    modules = EXPECTED if module == "all" else [module]
    if set(files) != {f"src/{name}.rs" for name in modules}:
        raise ValueError("unexpected Gamma module selection")
    for name in modules:
        count, reviewed = EXPECTED[name]
        rows = files[f"src/{name}.rs"]["mutants"]
        if len(rows) != count or len({row["id"] for row in rows}) != count:
            raise ValueError(f"{name} expected {count} distinct mutants, review selectors")
        for row in rows:
            if row["status"] == "Killed":
                continue
            if row["status"] != "Survived" or row["id"] not in reviewed:
                raise ValueError(f"{name} {row['id']} {row['status']} requires review")


if __name__ == "__main__":
    check(sys.argv[1], json.loads(Path(sys.argv[2]).read_text()))
