#!/usr/bin/env python3
"""Merge cargo-mutants shard outputs into one mutants.out directory.

Reads every `outcomes.json` below each given path (a shard directory or a
directory tree of downloaded shard artifacts), combines the outcomes, mutants,
and caught/missed/timeout/unviable lists, and writes the merged directory ready
for `scripts/mutation-budget.py`.
"""

from __future__ import annotations

import argparse
import json
import pathlib

LIST_KINDS = ("caught", "missed", "timeout", "unviable")


def load(path: pathlib.Path):
    return json.loads(path.read_text())


def read_lines(path: pathlib.Path) -> list[str]:
    if not path.is_file():
        return []
    return [line.strip() for line in path.read_text().splitlines() if line.strip()]


def find_shard_dirs(roots: list[str]) -> list[pathlib.Path]:
    found: list[pathlib.Path] = []
    seen: set[pathlib.Path] = set()
    for root_text in roots:
        root = pathlib.Path(root_text)
        if not root.exists():
            raise SystemExit(f"merge-mutation-shards: missing shard path {root}")
        for outcomes_path in sorted(root.rglob("outcomes.json")):
            parent = outcomes_path.parent
            if parent in seen:
                continue
            seen.add(parent)
            found.append(parent)
    return found


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--output", required=True)
    parser.add_argument("--expected-shards", type=int, default=0)
    parser.add_argument("shards", nargs="+")
    args = parser.parse_args()

    shard_dirs = find_shard_dirs(args.shards)
    if not shard_dirs:
        raise SystemExit("merge-mutation-shards: no outcomes.json found")
    if args.expected_shards and len(shard_dirs) != args.expected_shards:
        raise SystemExit(
            f"merge-mutation-shards: expected {args.expected_shards} shard outcomes, "
            f"found {len(shard_dirs)}"
        )

    outcomes: list[dict] = []
    mutants: list[dict] = []
    lists: dict[str, set[str]] = {kind: set() for kind in LIST_KINDS}
    versions: set[str] = set()
    starts: list[str] = []
    ends: list[str] = []
    seen_names: set[str] = set()

    for shard in shard_dirs:
        document = load(shard / "outcomes.json")
        if not isinstance(document, dict) or not isinstance(document.get("outcomes"), list):
            raise SystemExit(f"merge-mutation-shards: invalid outcomes.json in {shard}")
        for outcome in document["outcomes"]:
            scenario = outcome.get("scenario")
            name = None
            if isinstance(scenario, dict) and isinstance(scenario.get("Mutant"), dict):
                name = scenario["Mutant"].get("name")
            elif isinstance(scenario, str) and scenario.lower() != "baseline":
                name = scenario
            if name:
                if name in seen_names:
                    raise SystemExit(f"merge-mutation-shards: duplicate mutant across shards: {name}")
                seen_names.add(name)
            outcomes.append(outcome)
        mutants_path = shard / "mutants.json"
        if mutants_path.is_file():
            payload = load(mutants_path)
            items = payload.get("mutants", payload) if isinstance(payload, dict) else payload
            if not isinstance(items, list):
                raise SystemExit(f"merge-mutation-shards: invalid mutants.json in {shard}")
            mutants.extend(items)
        for kind in LIST_KINDS:
            lists[kind].update(read_lines(shard / f"{kind}.txt"))
        if isinstance(document.get("cargo_mutants_version"), str):
            versions.add(document["cargo_mutants_version"])
        if isinstance(document.get("start_time"), str):
            starts.append(document["start_time"])
        if isinstance(document.get("end_time"), str):
            ends.append(document["end_time"])

    counts = {kind: len(lists[kind]) for kind in LIST_KINDS}
    merged = {
        "outcomes": outcomes,
        "total_mutants": sum(counts.values()),
        "missed": counts["missed"],
        "caught": counts["caught"],
        "timeout": counts["timeout"],
        "unviable": counts["unviable"],
        "success": 0,
        "start_time": min(starts) if starts else "",
        "end_time": max(ends) if ends else "",
        "cargo_mutants_version": next(iter(versions)) if len(versions) == 1 else "unknown",
    }

    output = pathlib.Path(args.output)
    output.mkdir(parents=True, exist_ok=True)
    (output / "outcomes.json").write_text(json.dumps(merged, indent=2) + "\n")
    (output / "mutants.json").write_text(json.dumps(mutants, indent=2) + "\n")
    for kind in LIST_KINDS:
        (output / f"{kind}.txt").write_text("".join(f"{name}\n" for name in sorted(lists[kind])))
    print(
        f"merge-mutation-shards: merged {len(shard_dirs)} shard(s) -> "
        f"{len(outcomes)} outcome(s) ({sum(counts.values())} mutants)"
    )
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
