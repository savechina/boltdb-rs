"""Additional release checks. Never alter historical evidence."""
import argparse
import hashlib
import json
from pathlib import Path
import re
import runpy
import subprocess
import sys

import verification_report

ROOT = Path(__file__).resolve().parents[1]
EVIDENCE = ROOT / "verify/evidence"
SPEC = ROOT / "docs/specs/001-bolt-foundation/spec.md"


NODE_EDITS = frozenset({
    "src/node.rs:444:47: replace * with + in NodeArena::split_node_id",
    "src/node.rs:600:30: replace && with || in NodeArena::rebalance",
})
NODE_INPUTS = {
    "src/node.rs": "70cdfd6a0d27bb87f098a73dd54fa76307f0b20554626c67c550c9edb9070c27",
    "src/common/types.rs": "ba77e493107004d74d1da6234f596f47a1d68e7c7a7f4e26f0de0acc602407e8",
}


def github(endpoint):
    pages = json.loads(subprocess.check_output([
        "gh", "api", "--hostname", "github.com", "--paginate", "--slurp",
        f"repos/savechina/boltdb-rs/{endpoint}",
    ], cwd=ROOT))
    return [item for page in pages for item in page]


def independent_review(revision):
    """Only accept a project review explicitly approving both arguments."""
    decision = f"SC-032 approve NodeArena split and rebalance equivalence at {revision}"
    for pr in github(f"commits/{revision}/pulls"):
        if pr["state"] != "open" or pr["head"]["sha"] != revision:
            continue
        approvals = {}
        # GitHub lists reviews in submission order. Comments are not votes.
        for review in github(f"pulls/{pr['number']}/reviews"):
            user = review.get("user") or {}
            if user.get("type") != "User" or user["id"] == pr["user"]["id"]:
                continue
            if review["state"] == "COMMENTED":
                continue
            approvals.pop(user["id"], None)
            if (review["state"] == "APPROVED" and review["commit_id"] == revision
                    and review["author_association"] in {"OWNER", "MEMBER", "COLLABORATOR"}
                    and (review["body"] or "").strip() == decision):
                approvals[user["id"]] = review["html_url"]
        if approvals:
            return next(iter(approvals.values()))
    return None


def approved_misses(rows, revision):
    pending = NODE_EDITS.intersection(r["name"] for r in rows if r["kind"] == "missed")
    if not pending:
        return set()
    for path, digest in NODE_INPUTS.items():
        source = ROOT / path
        if not source.is_file() or hashlib.sha256(source.read_bytes()).hexdigest() != digest:
            raise ValueError(f"stale NodeArena equivalence argument for {path}")
    try:
        url = independent_review(revision)
    except (OSError, subprocess.CalledProcessError) as exc:
        print("Independent review unavailable", exc, file=sys.stderr)
        return set()
    if not url:
        return set()
    print("SC-032 independently reviewed exclusions", url, sorted(pending))
    return pending


def strict_mutations(rows, expected, critical, exclusions, equivalents=frozenset()):
    names = {r["name"] for r in rows}
    if not names or names != expected or len(rows) != len(names):
        raise ValueError("incomplete or duplicate mutation assignment")
    if not critical or not critical <= names:
        raise ValueError("missing critical mutation scope")
    invalid = {r["name"] for r in rows if r["kind"] == "unviable"}
    if invalid != exclusions:
        raise ValueError("compiler exclusions do not match documented failures")
    missed = {r["name"] for r in rows if r["kind"] == "missed"}
    if not equivalents <= missed & NODE_EDITS:
        raise ValueError("equivalence requires a matching NodeArena miss")
    unresolved = [r["name"] for r in rows
                  if r["kind"] not in {"caught", "unviable", "missed"}
                  or (r["kind"] == "missed" and r["name"] in critical - equivalents)]
    killed = sum(r["kind"] == "caught" for r in rows)
    total = len(rows) - len(invalid) - len(equivalents)
    if unresolved or not critical - invalid - equivalents or 10 * killed < 9 * total:
        raise ValueError(f"production mutations {killed}/{total}, unresolved {unresolved}")
    return killed, total


def shard_digest(folder):
    paths = [folder / "outcomes.json", folder / "mutants.json", *sorted((folder / "log").glob("*.log"))]
    hashes = {}
    for path in paths:
        if not path.resolve().is_relative_to(folder.resolve()) or not path.is_file():
            raise ValueError(f"missing or untrusted shard input {path}")
        digest = hashlib.sha256()
        with path.open("rb") as stream:
            for block in iter(lambda: stream.read(1024 * 1024), b""):
                digest.update(block)
        hashes[path.relative_to(folder).as_posix()] = digest.hexdigest()
    return hashlib.sha256(json.dumps(hashes, sort_keys=True).encode()).hexdigest()


def check_shard(folder, record, revision, shard):
    expected = dict(revision=revision, shard=shard, digest=shard_digest(folder))
    if record != expected:
        raise ValueError(f"stale, misassigned or altered mutation shard {shard}")


def capture_shard(stage, shard, revision):
    folder = ROOT / "target/mutants/mutants.out"
    receipt = ROOT / "target/mutation-start.json"
    if not re.fullmatch("[0-7]/8", shard):
        raise ValueError("invalid candidate shard")
    if (subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip() != revision
            or subprocess.check_output(["git", "status", "--porcelain"], cwd=ROOT)):
        raise ValueError("dirty or unexpected mutation checkout")
    record = dict(revision=revision, shard=shard)
    if stage == "start":
        if folder.exists():
            raise ValueError("require fresh shard output")
        receipt.parent.mkdir(exist_ok=True)
        with receipt.open("x") as file:
            json.dump(record, file)
    elif stage == "finish" and json.loads(receipt.read_text()) == record:
        with (folder / "candidate.json").open("x") as file:
            json.dump(dict(record, digest=shard_digest(folder)), file)
        receipt.unlink()
    else:
        raise ValueError("unmatched mutation run")


def check_compiler_failure(name, phases, log, reviews, root=ROOT):
    """Require the reviewed generated expression itself to fail to type-check."""
    path, line, _, _ = name.split(":", 3)
    review = reviews.get(path, {})
    expected = review.get("replacements", {}).get(name)
    if not expected or phases != [("Build", {"Failure": 101})]:
        raise ValueError(f"unreviewed compiler failure: {name}")
    if hashlib.sha256((root / path).read_bytes()).hexdigest() != review["sha256"]:
        raise ValueError(f"compiler review requires unchanged source: {path}")

    expression = name.rsplit(" with ", 1)[1]
    # Keep the original shard bytes for provenance. Hosted Cargo adds
    # SGR color spans even to captured, non-interactive diagnostics.
    log = re.sub(r"\x1b\[[0-9;]*m", "", log)
    errors = re.findall(r"^error\[.*$", log, re.MULTILINE)
    diagnostics = re.findall(
        r"^error\[E0277\]: the trait bound `([^\n`]+): Default` is not satisfied\n"
        r" +--> " + re.escape(f"{path}:{line}:") + r"\d+\n +\|\n"
        + re.escape(line) + r" \| +" + re.escape(expression)
        + r" /\* ~ changed by cargo-mutants ~ \*/$", log, re.MULTILINE,
    )
    qualified = {
        "NodeId": "node::NodeId",
        "MappedPage<'_>": "page::MappedPage<'_>",
        "Freelist": "freelist::Freelist",
        "Cursor<'tx>": "cursor::Cursor<'tx>",
        "Entry<'_>": "cursor::Entry<'_>",
    }
    if (not diagnostics or len(diagnostics) != len(errors)
            or any(t not in (expected, qualified.get(expected)) for t in diagnostics)
            or re.search(r"^error: (?!could not compile `boltdb-rs` |command `[^\n]*cargo(?: '--color=always')? test --no-run )", log, re.MULTILINE)):
        raise ValueError(f"unexpected compiler diagnostic: {name}")


def campaign(folder):
    budget = runpy.run_path(str(ROOT / "scripts/mutation-budget.py"))
    shards = sorted(folder.glob("mutation-shard-*"))
    if {s.name for s in shards} != {f"mutation-shard-{i}" for i in range(8)}:
        raise ValueError("incomplete shard set")
    records, logs = [], {}
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    for number, shard in enumerate(shards):
        check_shard(shard, json.loads((shard / "candidate.json").read_text()), revision, f"{number}/8")
        records.extend(budget["parse_outcomes"](shard))
        data = json.loads((shard / "outcomes.json").read_text())
        if data["cargo_mutants_version"] != "27.1.0":
            raise ValueError("unreviewed cargo-mutants version")
        for o in data["outcomes"]:
            if not re.fullmatch(r"log/[^/]+\.log", o["log_path"]) or not (shard / o["log_path"]).is_file():
                raise ValueError("missing raw mutation log")
            kind = budget["classify"](o["summary"])
            if kind in {"caught", "missed"} or o["scenario"] == "Baseline":
                phases = [(p["phase"], p["process_status"]) for p in o["phase_results"]]
                expected = {"Failure": 100} if kind == "caught" else "Success"
                if phases != [("Build", "Success"), ("Test", expected)]:
                    raise ValueError("unverified baseline or nextest failure")
            if isinstance(o["scenario"], dict) and kind == "unviable":
                path = (shard / o["log_path"]).resolve()
                if not path.is_relative_to(shard.resolve()):
                    raise ValueError("untrusted compiler log path")
                phases = [(p["phase"], p["process_status"]) for p in o["phase_results"]]
                logs[o["scenario"]["Mutant"]["name"]] = (path, phases)
    inventory = json.loads(subprocess.check_output([
        "cargo", "mutants", "--list", "--json", "--gitignore", "true",
        "--file", "src/node.rs", "--file", "src/cursor.rs", "--file", "src/freelist.rs"
    ], cwd=ROOT))
    names = {m["name"] for m in inventory}
    if len(names) != len(inventory):
        raise ValueError("duplicate mutant in independent inventory")
    # The entire three-file storage campaign is P0. No generic exemption
    # for compile errors. Require a reviewed, source-bound diagnostic.
    reviews = json.loads((ROOT / "scripts/mutation-compiler-review.json").read_text())
    reviewed = set()
    for name, (path, phases) in logs.items():
        check_compiler_failure(name, phases, path.read_text(), reviews)
        reviewed.add(name)
    return strict_mutations(records, names, names, reviewed, approved_misses(records, revision))


def check_links(rows, results, upstream):
    ids = {row["id"] for row in rows}
    if not ids or len(ids) != len(rows) or len(results) != len(ids) or ids != {r["id"] for r in results}:
        raise ValueError("duplicate, missing or orphaned evidence")
    if any(r["status"] != "PASS" for r in results):
        raise ValueError("failed compatibility row")
    cases = [r for r in rows if r["kind"] not in {"module-boundary", "workflow"}]
    refs = {(r["reference"]["path"], r["reference"]["entry"]) for r in cases}
    if not upstream or len(cases) != len(refs) or upstream != refs:
        raise ValueError(f"duplicate or unmatched upstream cases {sorted(upstream ^ refs)}")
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
            name = re.escape(symbol.split("::")[-1])
            if not symbol or not re.search(rf"\bfn\s+{name}\s*\(", (ROOT / path).read_text()):
                raise ValueError(f"missing Rust witness {target}")


def audit(bbolt):
    paths = subprocess.check_output(["git", "ls-files", "*_test.go"], cwd=bbolt, text=True)
    upstream = {(path, entry) for path in paths.splitlines()
                for entry in re.findall(r"^func ((?:Test|Example|Benchmark|Fuzz)\w*)\(",
                                        (bbolt / path).read_text(), re.M)}
    rows = json.loads((EVIDENCE / "conversion-ledger.json").read_text())["rows"]
    results = verification_report.load(ROOT / verification_report.ARCHIVE)["rows"]
    check_links(rows, results, upstream)
    print(f"{len(upstream)} upstream entries mapped, {len(rows)} linked results")


def release_candidate(tag):
    """Resolve an annotated release back to its tested implementation."""
    from evidence_guard import tree_digest

    def git(*args):
        return subprocess.check_output(["git", *args], text=True, cwd=ROOT).strip()

    if not re.fullmatch(r"v[0-9]+\.[0-9]+\.[0-9]+", tag):
        raise ValueError("invalid release tag")
    ref = "refs/tags/" + tag
    if git("cat-file", "-t", ref) != "tag" or git("rev-parse", ref + "^{commit}") != git("rev-parse", "HEAD"):
        raise ValueError("require annotated release tag at HEAD")
    release = "HEAD"
    if git("log", "-1", "--format=%s") == "chore: refresh verification evidence":
        release = "HEAD^"
    if git("log", "-1", "--format=%s", release) != f"chore(release): {tag}":
        raise ValueError("expected release commit")
    base = git("rev-parse", release + "^")
    metadata = ["Cargo.toml", "Cargo.lock", "fuzz/Cargo.lock"]
    allowed = {*metadata, "CHANGELOG.md", "README.md", "SECURITY.md", "docs/getting-started.md",
               "docs/src/introduction.md", "docs/src/getting-started.md", "docs/src/diagnostics.md",
               "verify/evidence/manifest.json", verification_report.ARCHIVE.as_posix(),
               *(f"verify/evidence/{gate}/last-run.json" for gate in ("fuzz", "performance", "kani"))}
    changes = set(git("diff", "--no-renames", "--name-only", base, "HEAD").splitlines())
    if ("Cargo.toml" not in changes or changes - allowed
            or tree_digest(ROOT, base, metadata) != tree_digest(ROOT, "HEAD", metadata)):
        raise ValueError("release differs from approved implementation")
    if not re.search(rf'^version = "{re.escape(tag[1:])}"$', git("show", "HEAD:Cargo.toml"), re.M):
        raise ValueError("tag and package versions differ")
    return base


def candidate(sha):
    def gh(*args):
        return json.loads(subprocess.check_output(["gh", "run", *args], cwd=ROOT))

    def blocked(reason):
        print("BLOCKED candidate qualification", reason, file=sys.stderr)
        raise SystemExit(2)

    try:
        runs = gh("list", "--workflow", "ci.yml", "--event", "workflow_dispatch",
                  "--commit", sha, "--limit", "1", "--json", "databaseId,headSha,conclusion")
        if not isinstance(runs, list) or len(runs) != 1 or runs[0]["headSha"] != sha:
            blocked(f"require CI dispatch for {sha}")
        run_id = runs[0]["databaseId"]
        if type(run_id) is not int or run_id <= 0:
            blocked("invalid dispatch ID")
        run = gh("view", str(run_id), "--json", "headSha,jobs")
        if run["headSha"] != sha or not isinstance(run["jobs"], list):
            blocked("stale or incomplete dispatch")
    except (KeyError, TypeError, ValueError, OSError, subprocess.CalledProcessError) as error:
        blocked(str(error))

    # The aggregate job also exits nonzero for a missing prerequisite.
    # Only a failed underlying job demonstrates a verification failure.
    jobs = run["jobs"]
    failed = [job["name"] for job in jobs if isinstance(job, dict)
              and job.get("name") and job["name"] != "candidate-qualification"
              and job.get("conclusion") == "failure"]
    if failed:
        print("FAIL candidate qualification", failed, file=sys.stderr)
        raise SystemExit(1)
    if any(not isinstance(job, dict) or not job.get("name") for job in jobs):
        blocked("invalid job data")
    decisions = [job.get("conclusion") for job in jobs if job["name"] == "candidate-qualification"]
    if runs[0].get("conclusion") != "success" or decisions != ["success"]:
        blocked("require successful dispatch and one successful decision")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    group = parser.add_mutually_exclusive_group(required=True)
    group.add_argument("--reference", type=Path)
    group.add_argument("--mutations", type=Path)
    group.add_argument("--candidate")
    group.add_argument("--release")
    parser.add_argument(
        "--local",
        action="store_true",
        help="with --release: keep the tag/diff verification and skip only the CI dispatch check",
    )
    group.add_argument("--shard", nargs=3, metavar=("STAGE", "INDEX", "REVISION"))
    args = parser.parse_args()
    if args.local and not args.release:
        parser.error("--local only applies to --release")
    if args.shard:
        capture_shard(*args.shard)
    elif args.release:
        base = release_candidate(args.release)
        if not args.local:
            candidate(base)
    elif args.candidate:
        candidate(args.candidate)
    elif args.reference:
        audit(args.reference)
    else:
        print("Production mutation kills and viable assignments", campaign(args.mutations))
