#!/usr/bin/env python3
"""Verify the public transaction regressions detect three silent omissions."""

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


def run(repo, test, assertion=None):
    result = subprocess.run(
        ["cargo", "test", "--locked", "--test", "transaction", "--",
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
            and "panicked at tests/transaction.rs:" in output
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
        for _, _, _, test, _ in CASES:
            run(repo, test)
        for name, original, mutant, test, assertion in CASES:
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
        for _, _, _, test, _ in CASES:
            run(repo, test)


if __name__ == "__main__":
    main()
