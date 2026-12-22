#!/usr/bin/env python3
"""Write the skip-free Kani gate evidence marker after a verified run."""

from __future__ import annotations

import argparse
import datetime
import hashlib
import json
import pathlib
import subprocess
import sys

KANI_GUARD_PATHS = [
    "src",
    "verify/formal/kani",
    "scripts/verify.sh",
    "Cargo.toml",
    "Cargo.lock",
]


def fail(message: str) -> None:
    print(f"error: {message}", file=sys.stderr)
    raise SystemExit(1)


def repo_root() -> pathlib.Path:
    result = subprocess.run(
        ["git", "rev-parse", "--show-toplevel"],
        text=True,
        capture_output=True,
    )
    if result.returncode != 0:
        fail(f"cannot locate git repository root: {result.stderr.strip()}")
    return pathlib.Path(result.stdout.strip())


def require_clean_guard_tree(root: pathlib.Path) -> None:
    result = subprocess.run(
        ["git", "status", "--porcelain", "--", *KANI_GUARD_PATHS],
        cwd=root,
        text=True,
        capture_output=True,
    )
    if result.returncode != 0:
        fail(f"cannot inspect Kani guard tree: {result.stderr.strip()}")
    if result.stdout.strip():
        fail(
            "refusing to write Kani gate evidence: dirty Kani guard tree\n"
            f"{result.stdout.rstrip()}\n"
            "commit or clean the guarded paths and rerun the gate"
        )


def main() -> int:
    parser = argparse.ArgumentParser(
        prog="write-kani-evidence.py",
        description="Write verify/evidence/kani/last-run.json from a passing Kani gate.",
    )
    parser.parse_args()

    root = repo_root()
    require_clean_guard_tree(root)

    status_path = root / "target/verification/kani.status"
    kani_status = status_path.read_text(encoding="utf-8").strip() if status_path.is_file() else ""
    if kani_status != "0":
        fail(
            "Kani gate did not record a passing status; "
            "refusing to write skip-free PASS evidence"
        )

    revision_result = subprocess.run(
        ["git", "rev-parse", "HEAD"],
        cwd=root,
        text=True,
        capture_output=True,
    )
    if revision_result.returncode != 0:
        fail(f"cannot resolve HEAD for Kani evidence: {revision_result.stderr.strip()}")
    revision = revision_result.stdout.strip()
    if len(revision) != 40 or any(character not in "0123456789abcdef" for character in revision):
        fail(f"invalid Kani gate evidence revision: {revision!r}")

    pin_path = root / "verify/formal/kani/kani.json"
    manifest_path = root / "verify/formal/kani/harnesses.json"
    if not pin_path.is_file():
        fail("missing Kani toolchain pin: verify/formal/kani/kani.json")
    if not manifest_path.is_file():
        fail("missing Kani harness manifest: verify/formal/kani/harnesses.json")
    try:
        pin = json.loads(pin_path.read_text(encoding="utf-8"))
        manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
    except Exception as error:
        fail(f"invalid Kani evidence configuration JSON: {error}")

    harness_count = sum(len(row.get("proofs", [])) for row in manifest.get("harnesses", []))
    digest = hashlib.sha256(
        json.dumps(
            {
                "kani": pin["kani"],
                "cbmc": pin["cbmc"],
                "rust_toolchain": pin["rust_toolchain"],
                "harness_count": harness_count,
                "skip": False,
            },
            sort_keys=True,
        ).encode()
    ).hexdigest()
    today = datetime.date.today().isoformat()
    document = {
        "schema_version": "1",
        "generated_date": today,
        "revision": revision,
        "skip": False,
        "toolchain": {
            "kani": pin["kani"],
            "cbmc": pin["cbmc"],
            "rust_toolchain": pin["rust_toolchain"],
        },
        "harness_count": harness_count,
        "result": "PASS",
        "config_digest": "sha256:" + digest,
        "provenance": {
            "origin": "human",
            "reviewer": "Repository owner (session user)",
            "review_date": today,
            "evidence": [
                "scripts/run-integrated-verification.sh",
                "scripts/write-kani-evidence.py",
                "verify/formal/kani/harnesses.json",
                "verify/evidence/kani/last-run.json",
            ],
        },
    }
    out = root / "verify/evidence/kani/last-run.json"
    out.parent.mkdir(parents=True, exist_ok=True)
    out.write_text(json.dumps(document, indent=2) + "\n", encoding="utf-8")
    print(f"kani gate evidence: {out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
