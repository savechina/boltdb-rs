#!/usr/bin/env python3
"""Refresh revision and hash metadata across a clean verification-evidence bundle.

This script never invents verification results or replaces a stale guarded-tree
digest. It requires every artifact to have been produced for the currently
checked-out guarded trees, then aligns the recorded implementation revision and
the cross-file hashes (manifest/report/fuzz) so a code change cannot leave the
bundle internally inconsistent after the gates have actually been rerun.
"""

from __future__ import annotations

import argparse
import io
import hashlib
import json
import subprocess
import sys
from pathlib import Path
from typing import Any

SCRIPT_DIR = Path(__file__).resolve().parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

import verification_report  # noqa: E402
import evidence_guard  # noqa: E402

ROOT = SCRIPT_DIR.parent

REQUIRED_ARTIFACTS = {
    "manifest": "verify/evidence/manifest.json",
    "report": verification_report.ARCHIVE.as_posix(),
    "fuzz": "verify/evidence/fuzz/last-run.json",
    "kani": "verify/evidence/kani/last-run.json",
    "performance": "verify/evidence/performance/last-run.json",
}

RERUN_COMMANDS = {
    "manifest": "scripts/run-verification.sh --bbolt-dir <pinned-bbolt> --profile release",
    "report": "scripts/run-verification.sh --bbolt-dir <pinned-bbolt> --profile release",
    "fuzz": "scripts/run-fuzz.sh",
    "kani": "scripts/verify.sh kani && python3 scripts/write-kani-evidence.py",
    "performance": "scripts/run-performance-profile.sh",
}


def _load(path: Path) -> dict[str, Any]:
    try:
        document = verification_report.load(path) if path.suffix == ".gz" else json.loads(path.read_bytes())
    except (OSError, ValueError) as error:
        raise SystemExit(f"error: cannot read {path}: {error}") from error
    if not isinstance(document, dict):
        raise SystemExit(f"error: {path} must contain a JSON object")
    return document


def _write(path: Path, document: dict[str, Any]) -> None:
    path.write_text(
        json.dumps(document, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
    )


def _sha256(path: Path) -> str:
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()


def _aggregate_dataset_sha256(root: Path) -> str:
    digest = hashlib.sha256()
    for path in sorted((root / "verify/evidence/datasets").glob("*.json")):
        digest.update(path.name.encode())
        digest.update(path.read_bytes())
    return "sha256:" + digest.hexdigest()


def _head_revision(root: Path) -> str:
    try:
        revision = subprocess.check_output(
            ["git", "rev-parse", "HEAD"], cwd=root, text=True
        ).strip()
    except (OSError, subprocess.CalledProcessError) as error:
        raise SystemExit(f"error: cannot resolve HEAD: {error}") from error
    if len(revision) != 40 or any(character not in "0123456789abcdef" for character in revision):
        raise SystemExit(f"error: invalid HEAD revision: {revision!r}")
    return revision


def _require_clean_trees(root: Path) -> None:
    guard_paths: list[str] = []
    for paths in evidence_guard.GUARD_SETS.values():
        for path in paths:
            if path not in guard_paths:
                guard_paths.append(path)
    try:
        dirty = evidence_guard.dirty_paths(root, guard_paths)
    except SystemExit as error:
        raise SystemExit(f"error: cannot inspect guarded tree: {error}") from error
    if dirty:
        raise SystemExit(
            "error: verification evidence must be refreshed on a clean guarded tree:\n"
            f"{dirty}\n"
            "commit the guarded changes first, then rerun the verification commands "
            "and refresh evidence"
        )


def _require_tree_digest(
    document: dict[str, Any],
    *,
    label: str,
    field: str,
    expected: str,
) -> None:
    recorded = document.get(field)
    if not isinstance(recorded, str) or recorded != expected:
        raise SystemExit(
            f"error: {label} {field} is stale at HEAD: "
            f"recorded {recorded!r}, current guarded tree {expected!r}; "
            f"rerun {RERUN_COMMANDS[label]} before refreshing evidence"
        )


def refresh(root: Path = ROOT) -> str:
    root = root.resolve()
    _require_clean_trees(root)
    revision = _head_revision(root)

    paths: dict[str, Path] = {}
    documents: dict[str, dict[str, Any]] = {}
    for name, relative in REQUIRED_ARTIFACTS.items():
        path = root / relative
        if not path.is_file():
            raise SystemExit(
                f"error: missing {name} evidence {relative}; rerun {RERUN_COMMANDS[name]}"
            )
        paths[name] = path
        documents[name] = _load(path)

    manifest_digest = evidence_guard.tree_digest(
        root, "HEAD", evidence_guard.MANIFEST_GUARD_PATHS
    )
    manifest_package = documents["manifest"].setdefault("package", {})
    _require_tree_digest(
        manifest_package,
        label="manifest",
        field="implementation_tree_digest",
        expected=manifest_digest,
    )
    report = documents["report"]
    if report.get("verdict") != "PASS":
        raise SystemExit(
            "error: verification-report.json.gz verdict is not PASS; "
            f"rerun {RERUN_COMMANDS['report']} before refreshing evidence"
        )
    report_package = report.setdefault("package", {})
    _require_tree_digest(
        report_package,
        label="report",
        field="implementation_tree_digest",
        expected=manifest_digest,
    )
    _require_tree_digest(
        documents["fuzz"],
        label="fuzz",
        field="implementation_tree_digest",
        expected=evidence_guard.tree_digest(root, "HEAD", evidence_guard.FUZZ_GUARD_PATHS),
    )
    _require_tree_digest(
        documents["kani"],
        label="kani",
        field="implementation_tree_digest",
        expected=evidence_guard.tree_digest(root, "HEAD", evidence_guard.KANI_GUARD_PATHS),
    )
    _require_tree_digest(
        documents["performance"],
        label="performance",
        field="implementation_tree_digest",
        expected=evidence_guard.tree_digest(root, "HEAD", evidence_guard.PERF_GUARD_PATHS),
    )

    manifest_package["revision"] = revision
    _write(paths["manifest"], documents["manifest"])

    for name in ("fuzz", "kani", "performance"):
        documents[name]["revision"] = revision
        _write(paths[name], documents[name])

    report_package["revision"] = revision
    inputs = report.setdefault("inputs", {})
    inputs["manifest_sha256"] = _sha256(paths["manifest"])
    inputs["ledger_sha256"] = _sha256(root / "verify/evidence/conversion-ledger.json")
    inputs["dataset_sha256"] = _aggregate_dataset_sha256(root)
    pinned = report.setdefault("run_evidence", {}).setdefault("pinned_revisions", {})
    pinned["boltdb_rs"] = revision
    fuzz_block = report.get("fuzz_evidence")
    if isinstance(fuzz_block, dict):
        fuzz_block["sha256"] = _sha256(paths["fuzz"])
    payload = (json.dumps(report, indent=2, ensure_ascii=False) + "\n").encode()
    verification_report.publish(paths["report"], io.BytesIO(payload))
    return revision


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="refresh-verification-evidence.py",
        description=(
            "Rebind revision and cross-file hashes after every verification artifact "
            "matches the current clean guarded tree; fail closed on stale artifacts."
        ),
    )
    parser.add_argument(
        "--root",
        type=Path,
        default=ROOT,
        help="repository root (default: this checkout)",
    )
    args = parser.parse_args()
    revision = refresh(args.root)
    print(f"refreshed verification evidence metadata at {revision}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
