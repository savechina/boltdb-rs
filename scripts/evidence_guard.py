#!/usr/bin/env python3
"""Single source of truth for verification-evidence guard paths and digests.

Evidence records the SHA-256 digest of the git tree entries for the exact
inputs that can change its result. Commits that leave those inputs byte-identical
(docs, CI, developer tooling, rebases, or an evidence-only commit) keep the
evidence fresh; changing an input changes the digest.
"""

from __future__ import annotations

import argparse
import hashlib
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]

# Release verification manifest/report inputs: the crate, its tests/examples,
# the formal inputs exercised by run-verification.sh, and only the scripts that
# generate or validate that report. Developer facades and unrelated scripts do
# not invalidate the report.
MANIFEST_GUARD_PATHS = [
    "src",
    "tests",
    "examples",
    "Cargo.toml",
    "Cargo.lock",
    "verify/formal",
    "verify/specs",
    "docs/specs/001-bolt-foundation/parity-matrix.md",
    "scripts/run-verification.sh",
    "scripts/run-examples.sh",
    "scripts/make-verification-datasets.py",
    "scripts/build-conversion-ledger.py",
    "scripts/build-verification-report.py",
    "scripts/verification_report.py",
    "scripts/paired_outputs.py",
    "scripts/freelist_cases.py",
    "scripts/power_cases.py",
    "scripts/validate-verification.py",
    "scripts/_schema_validate.py",
    "scripts/verify.sh",
    "scripts/evidence_guard.py",
]

# Fuzz evidence inputs: the library, fuzz workspace/targets, and the fuzz runner.
FUZZ_GUARD_PATHS = [
    "src",
    "fuzz",
    "Cargo.toml",
    "Cargo.lock",
    "scripts/run-fuzz.sh",
    "scripts/evidence_guard.py",
]

# Performance evidence inputs: allocation/lock probes, Criterion bench, runner.
PERF_GUARD_PATHS = [
    "src",
    "benches",
    "tests/zero_copy_read.rs",
    "Cargo.toml",
    "Cargo.lock",
    "scripts/run-performance-profile.sh",
    "scripts/run-bench.sh",
    "scripts/evidence_guard.py",
]

# Kani gate inputs: mounted harness sources, harness manifest/toolchain pin,
# the Kani runner and marker writer.
KANI_GUARD_PATHS = [
    "src",
    "verify/formal/kani",
    "scripts/verify.sh",
    "scripts/write-kani-evidence.py",
    "scripts/evidence_guard.py",
    "Cargo.toml",
    "Cargo.lock",
]

GUARD_SETS = {
    "manifest": MANIFEST_GUARD_PATHS,
    "fuzz": FUZZ_GUARD_PATHS,
    "performance": PERF_GUARD_PATHS,
    "kani": KANI_GUARD_PATHS,
}


def guard_paths(name: str) -> list[str]:
    try:
        return list(GUARD_SETS[name])
    except KeyError as error:
        raise SystemExit(f"unknown guard set {name!r}; choose from {sorted(GUARD_SETS)}") from error


def _normalize_package_version(path: str, data: bytes) -> bytes:
    """Normalize package-version metadata that cannot change verification results."""
    text = data.decode("utf-8")
    if path == "Cargo.toml":
        text = re.sub(r'(?m)^version = "[^"]*"$', 'version = "<package-version>"', text)
    elif path in ("Cargo.lock", "fuzz/Cargo.lock"):
        text = re.sub(
            r'(?m)^(name = "boltdb-rs"\nversion = ")[^"]*(")',
            r"\1<package-version>\2",
            text,
            count=1,
        )
    return text.encode("utf-8")


def tree_digest(root: Path, revision: str, paths: list[str], *,
                normalize_fuzz_lock: bool = True) -> str:
    """SHA-256 over guarded git tree entries at revision, ignoring package-version metadata."""
    try:
        output = subprocess.check_output(
            ["git", "ls-tree", "-r", "-z", revision, "--", *paths],
            cwd=root,
        )
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"cannot compute tree digest at {revision}: {error}") from error
    digest = hashlib.sha256()
    for entry in output.split(b"\0"):
        if not entry:
            continue
        meta, path = entry.split(b"\t", 1)
        if path in (b"Cargo.toml", b"Cargo.lock") or (normalize_fuzz_lock and path == b"fuzz/Cargo.lock"):
            try:
                content = subprocess.check_output(
                    ["git", "show", f"{revision}:{path.decode()}"], cwd=root
                )
            except (OSError, subprocess.CalledProcessError) as error:
                raise SystemExit(f"cannot read {path.decode()} at {revision}: {error}") from error
            mode, object_type, _ = meta.split(b" ", 2)
            normalized = _normalize_package_version(path.decode(), content)
            object_id = b"sha256:" + hashlib.sha256(normalized).hexdigest().encode()
            entry = mode + b" " + object_type + b" " + object_id + b"\t" + path
        digest.update(entry + b"\0")
    return "sha256:" + digest.hexdigest()


def dirty_paths(root: Path, paths: list[str]) -> str:
    """Return `git status --porcelain` for the given guard paths."""
    result = subprocess.run(
        ["git", "status", "--porcelain", "--", *paths],
        cwd=root,
        text=True,
        capture_output=True,
    )
    if result.returncode != 0:
        raise SystemExit(f"cannot inspect git tree: {result.stderr.strip()}")
    return result.stdout.strip()


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="evidence_guard.py",
        description="Print guard paths, compute guarded tree digests, or check clean trees.",
    )
    parser.add_argument("action", choices=["paths", "digest", "check-clean"])
    parser.add_argument("set", choices=sorted(GUARD_SETS))
    parser.add_argument("--revision", default="HEAD")
    args = parser.parse_args()

    paths = guard_paths(args.set)
    if args.action == "paths":
        print("\n".join(paths))
        return 0
    if args.action == "digest":
        print(tree_digest(ROOT, args.revision, paths))
        return 0
    dirty = dirty_paths(ROOT, paths)
    if dirty:
        print(dirty, file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
