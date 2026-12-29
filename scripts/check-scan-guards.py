#!/usr/bin/env python3
"""Replay scan omissions and BoltBranch counterexamples on disposable Rust sources."""

import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parents[1]
# Match the failing assertion as well as the test name. A compiler error,
# setup panic or missing test is never a successful negative control.
CASES = [
    (
        "node.rs",
        "page_size as f64 * fill_percent / REBALANCE_THRESHOLD_DIVISOR",
        "page_size as f64 * fill_percent.clamp(MIN_FILL_PERCENT, MAX_FILL_PERCENT) / REBALANCE_THRESHOLD_DIVISOR",
        "rebalance_uses_unclamped_fill_like_go",
        "rebalance fill 0.05",
    ),
    (
        "cursor.rs",
        "entry = self.state.mapped_advance(false)?;",
        "entry = self.state.mapped_advance(false).ok().flatten();",
        "damaged_top_level_leaf_aborts_transaction_iteration",
        "assertion failed: db.view(",
    ),
    (
        "check.rs",
        "let value = element.value()?;",
        "if !element.is_bucket() { return Ok(()); } let value = element.value()?;",
        "damaged_inline_value_fails_check_and_compaction",
        "assertion failed: !tx.check(Default::default()).is_empty()",
    ),
    (
        "db.rs",
        "walk_compact(bucket, &mut vec![name.to_vec()], &mut visit)",
        "walk_compact(bucket, &mut vec![name.to_vec()], &mut visit).or(Ok(()))",
        "damaged_scan_never_commits_a_successful_prefix",
        "value limit=0 record=0",
    ),
]


ARENA = "node::node_observations::branch_publication_preserves_separator_page_pairs"
ROUTING = "branch_routing_after_rollback_merge_and_collapse_matches_bbolt"
BRANCH_CASES = {
    # Rust stores key and page together. Retain the retired page in an
    # otherwise well-sized inode table to exercise the ownership check.
    "KeepRemovedPage": (
        "node.rs",
        "parent_node.del(&right_key);",
        "parent_node.del(&right_key); parent_node.inodes.last_mut().unwrap().set_pgid(right_pgid);",
        ARENA, "published child page is not live",
    ),
    "CacheSibling": (
        "node.rs",
        "self.child_at(parent, sibling_index, source)?",
        "parent_node.children.get(sibling_index).copied()",
        ARENA, "wrong merge neighbour",
    ),
    "StaleSeparator": (
        "node.rs",
        "parent_node.put(&old_key, &new_key, &[], new_pgid, 0);",
        "parent_node.put(&old_key, &old_key, &[], new_pgid, 0);",
        ARENA, "stale published separator",
    ),
    "LeakOnlyChild": (
        "node.rs", "sink.free(child_page)?;", "let _ = child_page;",
        ARENA, "page accounting",
    ),
    "RouteEqualLeft": (
        "tx.rs",
        "let exact = index < count && page.branch_element(index).ok()?.key().ok()? == key;",
        "let exact = false;",
        ROUTING, "wrong lookup route at key",
    ),
}


def branch_cases(repo):
    matrix = json.loads((repo / "verify/specs/outcomes.json").read_text())
    defects = [r["defects"] for r in matrix["runs"]
               if r["model"] == "BoltBranch" and r["expect"] == "violation"]
    if sorted(defects) != sorted([name] for name in BRANCH_CASES):
        raise SystemExit("BoltBranch defects and Rust negative controls differ")
    return list(BRANCH_CASES.values())


def run(repo, test, assertion=None):
    target, location = {
        ARENA: (["--lib"], "tests/reference/node.rs"),
        ROUTING: (["--test", "interop"], "tests/interop.rs"),
    }.get(test, (["--test", "transaction"], "tests/transaction.rs"))
    result = subprocess.run(
        ["cargo", "test", "--locked", *target, "--",
         "--exact", test, "--nocapture", "--test-threads=1"],
        cwd=repo,
        env={**os.environ, "CARGO_TARGET_DIR": str(repo / "target")},
        stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True, timeout=300,
    )
    output = result.stdout
    if assertion is None:
        ok = result.returncode == 0 and "test result: ok. 1 passed;" in output
    else:
        ok = (
            result.returncode == 101
            and f"thread '{test}'" in output
            and (f"panicked at {location}:" in output
                 or (test == ARENA and f"panicked at src/../{location}:" in output))
            and assertion in output
            and "test result: FAILED. 0 passed; 1 failed;" in output
        )
    if not ok:
        raise SystemExit(f"Unexpected outcome for {test} (expected {assertion or 'pass'})\n{output}")
    print(f"{test}: {('caught ' + assertion) if assertion else 'control passed'}", flush=True)


def main():
    subprocess.run(
        [sys.executable, "scripts/evidence_guard.py", "check-clean", "manifest"],
        cwd=ROOT, check=True,
    )
    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    print(f"Scan guards for {revision}", flush=True)
    with tempfile.TemporaryDirectory(prefix="boltdb-scan-") as directory:
        repo = Path(directory)
        subprocess.run(["git", "clone", "--quiet", "--local", "--no-checkout",
                        str(ROOT), directory], check=True)
        subprocess.run(["git", "checkout", "--quiet", "--detach", revision], cwd=repo, check=True)
        cases = CASES + branch_cases(repo)
        tests = sorted({case[3] for case in cases})
        for test in tests:
            run(repo, test)
        for name, original, mutant, test, assertion in cases:
            path = repo / "src" / name
            source = path.read_text()
            if source.count(original) != 1:
                raise SystemExit(f"Expected one mutation site in {name} for {test}")
            path.write_text(source.replace(original, mutant))
            try:
                run(repo, test, assertion)
            finally:
                path.write_text(source)
        subprocess.run(["git", "diff", "--exit-code", "HEAD", "--", "src"], cwd=repo, check=True)
        for test in tests:
            run(repo, test)


if __name__ == "__main__":
    main()
