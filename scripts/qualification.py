"""Additional release checks. Never alter historical evidence."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "verify/evidence"
SPEC = ROOT / "docs/specs/001-bolt-foundation/spec.md"


def strict_mutations(rows, expected, critical, exclusions):
    names = {r["name"] for r in rows}
    if not names or names != expected or len(rows) != len(names):
        raise ValueError("incomplete or duplicate mutation assignment")
    if not critical or not critical <= names:
        raise ValueError("missing critical mutation scope")
    invalid = {r["name"] for r in rows if r["kind"] == "unviable"}
    if invalid != exclusions:
        raise ValueError("compiler exclusions do not match documented failures")
    unresolved = [r["name"] for r in rows
                  if r["kind"] not in {"caught", "unviable", "missed"}
                  or (r["kind"] == "missed" and r["name"] in critical)]
    killed = sum(r["kind"] == "caught" for r in rows)
    total = len(rows) - len(invalid)
    if unresolved or not critical - invalid or 10 * killed < 9 * total:
        raise ValueError(f"production mutations {killed}/{total}, unresolved {unresolved}")
    return killed, total


def campaign(folder):
    budget = runpy.run_path(str(ROOT / "scripts/mutation-budget.py"))
    shards = sorted(folder.glob("mutation-shard-*"))
    if {s.name for s in shards} != {f"mutation-shard-{i}" for i in range(8)}:
        raise ValueError("incomplete shard set")
    records, logs = [], {}
    for shard in shards:
        records.extend(budget["parse_outcomes"](shard))
        data = json.loads((shard / "outcomes.json").read_text())
        if data["cargo_mutants_version"] != "27.1.0":
            raise ValueError("unreviewed cargo-mutants version")
        for o in data["outcomes"]:
            if isinstance(o["scenario"], dict) and o["summary"] == "Unviable":
                path = (shard / o["log_path"]).resolve()
                if not path.is_relative_to(shard.resolve()):
                    raise ValueError("untrusted compiler log path")
                logs[o["scenario"]["Mutant"]["name"]] = path
    inventory = json.loads(subprocess.check_output([
        "cargo", "mutants", "--list", "--json", "--gitignore", "true",
        "--file", "src/node.rs", "--file", "src/cursor.rs", "--file", "src/freelist.rs"
    ], cwd=ROOT))
    names = {m["name"] for m in inventory}
    if len(names) != len(inventory):
        raise ValueError("duplicate mutant in independent inventory")
    # The entire three-file storage campaign is P0. No generic exemption
    # for compile errors. Require a reviewed, source-bound diagnostic.
    reviewed = set()
    for record in records:
        if record["kind"] != "unviable":
            continue
        name = record["name"]
        if name not in CONSTRUCTOR_FAILURES:
            raise ValueError(f"unreviewed compiler failure: {name}")
        if hashlib.sha256((ROOT / "src/freelist.rs").read_bytes()).hexdigest() != (
            "6274659efd144b6f1850487d7a362353f367d90af72a2bd8ccccc0c632fe5a78"
        ):
            raise ValueError("constructor review requires unchanged freelist source")
        log = logs[name].read_text()
        if "E0277" not in log or "Freelist" not in log or "Default" not in log:
            raise ValueError(f"unexpected compiler diagnostic: {name}")
        reviewed.add(name)
    return strict_mutations(records, names, names, reviewed)


CONSTRUCTOR_FAILURES = {
    f"src/freelist.rs:{line}:9: replace Freelist::new_{backend} -> Self with Default::default()"
    for line, backend in [(193, "array"), (203, "hashmap")]
}


def check_links(rows, results, upstream):
    ids = {row["id"] for row in rows}
    if not ids or len(ids) != len(rows) or len(results) != len(ids) or ids != {r["id"] for r in results}:
        raise ValueError("duplicate, missing or orphaned evidence")
    if any(r["status"] != "PASS" for r in results):
        raise ValueError("failed compatibility row")
    refs = {(r["reference"]["path"], r["reference"]["entry"]) for r in rows}
    if not upstream or upstream - refs:
        raise ValueError(f"unmapped upstream cases {sorted(upstream - refs)}")
    spec = SPEC.read_text()
    for row in rows:
        if not row["contracts"] or any(c not in spec for c in row["contracts"]):
            raise ValueError(f"missing contract {row['id']}")
        if row["kind"] == "workflow":
            example = row["id"].replace("-", "_")
            if (row["rust_artifacts"] != [f"examples/{example}.rs"]
                    or row["verification"]["dynamic"] != f"cargo run --example {example}"
                    or "fn main(" not in (ROOT / row["rust_artifacts"][0]).read_text()):
                raise ValueError(f"missing executable workflow {example}")
            continue
        if not row["rust_targets"]:
            raise ValueError(f"no Rust witness {row['id']}")
        for target in row["rust_targets"]:
            path, _, symbol = target.partition(":")
            if not symbol or symbol.split("::")[-1] not in (ROOT / path).read_text():
                raise ValueError(f"missing Rust witness {target}")


def audit(bbolt):
    paths = subprocess.check_output(["git", "ls-files", "*_test.go"], cwd=bbolt, text=True)
    upstream = {(path, entry) for path in paths.splitlines()
                for entry in re.findall(r"^func ((?:Test|Example|Benchmark|Fuzz)\w*)\(",
                                        (bbolt / path).read_text(), re.M)}
    rows = json.loads((EVIDENCE / "conversion-ledger.json").read_text())["rows"]
    results = json.loads((EVIDENCE / "verification-report.json").read_text())["rows"]
    check_links(rows, results, upstream)
    print(f"{len(upstream)} upstream entries mapped, {len(rows)} linked results")


def candidate(sha):
    def gh(*args):
        return json.loads(subprocess.check_output(["gh", "run", *args], cwd=ROOT))

    runs = gh("list", "--workflow", "ci.yml", "--event", "workflow_dispatch",
              "--commit", sha, "--limit", "1", "--json", "databaseId,headSha,conclusion")
    if (len(runs) != 1 or runs[0]["headSha"] != sha
            or runs[0]["conclusion"] != "success"):
        raise SystemExit("Blocked candidate qualification: require successful CI dispatch for " + sha)
    run = gh("view", str(runs[0]["databaseId"]), "--json", "headSha,jobs")
    decisions = [job["conclusion"] for job in run["jobs"] if job["name"] == "candidate-qualification"]
    if run["headSha"] != sha or decisions != ["success"]:
        raise SystemExit("Blocked candidate qualification: missing or skipped decision")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--reference", type=Path)
    group.add_argument("--mutations", type=Path)
    group.add_argument("--candidate")
    args = parser.parse_args()
    if args.candidate:
        candidate(args.candidate)
    elif args.reference:
        audit(args.reference)
    else:
        print("Production mutation kills and viable assignments", campaign(args.mutations))
