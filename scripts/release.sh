#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

usage() {
  cat <<'USAGE'
Create a crates.io + GitHub release for boltdb-rs.

steps:
  1. validate clean tree, version, tag availability, and tool auth
  2. roll CHANGELOG.md [Unreleased] into a dated version section
  3. bump Cargo.toml, Cargo.lock, fuzz/Cargo.lock, README, and docs version references
  4. commit the bump and refresh the verification evidence revision
  5. run release gates, tag vX.Y.Z, push, publish to crates.io,
     and create the GitHub release with installation, changes, and links

usage:
  scripts/release.sh (--version <x.y.z> | --bump <level>) [--dry-run] [--local] [-h|--help]
  scripts/release.sh --finish <vX.Y.Z> [--dry-run] [--local]

options:
  --version <x.y.z>   release version MAJOR.MINOR.PATCH, or a bump level
                      (major|minor|patch) computed from Cargo.toml; the target
                      must be greater than the current version
  --bump <level>      compute the next version from Cargo.toml:
                      major 0.1.1 -> 1.0.0, minor 0.1.1 -> 0.2.0,
                      patch 0.1.1 -> 0.1.2
  --finish <vX.Y.Z>   resume a tagged release after a post-tag failure: verify
                      the bump and evidence commits plus the annotated tag, then
                      continue with the remaining stages (git push, cargo publish,
                      gh release create) without redoing the bump or evidence
  --local             publish from this workstation's gates: skip the CI
                      candidate qualification (the workflow_dispatch receipt)
                      and rely on the full local gate list below. Every other
                      check, including the strict evidence validation before
                      and after the bump, still runs. An explicit operator
                      decision for hosts without a qualified CI runner.
  --dry-run           run preflight checks and print the plan without
                      modifying the repository, tagging, or publishing
  -h, --help          show this help and exit

resume:
  if a release fails after tagging (push, crates.io publish, or GitHub release),
  fix the cause and run:
    scripts/release.sh --finish vX.Y.Z
  A failing remote-tag preflight (git ls-remote) exits 1 before any write.

exit codes: 0 success; 1 check/environment failure; 2 usage error
USAGE
}

REQUESTED_VERSION=""
BUMP_LEVEL=""
FINISH_VERSION=""
DRY_RUN=0
LOCAL=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --version)
      [[ $# -ge 2 ]] || { echo "error: --version requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      REQUESTED_VERSION="$2"; shift 2 ;;
    --bump)
      [[ $# -ge 2 ]] || { echo "error: --bump requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      BUMP_LEVEL="$2"; shift 2 ;;
    --finish)
      [[ $# -ge 2 ]] || { echo "error: --finish requires a value (vX.Y.Z)" >&2; echo "run with --help for usage" >&2; exit 2; }
      FINISH_VERSION="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    --local) LOCAL=1; shift ;;
    *) echo "error: unknown argument: $1" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

if [[ -n "$REQUESTED_VERSION" && -n "$BUMP_LEVEL" ]]; then
  echo "error: use either --version or --bump, not both" >&2
  exit 2
fi

if [[ -n "$FINISH_VERSION" && ( -n "$REQUESTED_VERSION" || -n "$BUMP_LEVEL" ) ]]; then
  echo "error: use either --finish or --version/--bump, not both" >&2
  exit 2
fi

case "$BUMP_LEVEL" in
  ""|major|minor|patch) ;;
  *) echo "error: --bump must be major, minor, or patch (got: $BUMP_LEVEL)" >&2; exit 2 ;;
esac

if [[ -n "$FINISH_VERSION" ]]; then
  if [[ ! "$FINISH_VERSION" =~ ^v?[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
    echo "error: --finish must be vMAJOR.MINOR.PATCH (got: $FINISH_VERSION)" >&2
    exit 2
  fi
  FINISH_VERSION="${FINISH_VERSION#v}"
fi

if [[ -n "$REQUESTED_VERSION" ]]; then
  case "$REQUESTED_VERSION" in
    major|minor|patch)
      BUMP_LEVEL="$REQUESTED_VERSION"
      REQUESTED_VERSION="" ;;
    *)
      if [[ ! "$REQUESTED_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
        echo "error: --version must be MAJOR.MINOR.PATCH or major|minor|patch (got: $REQUESTED_VERSION)" >&2
        exit 2
      fi ;;
  esac
fi

if [[ -z "$REQUESTED_VERSION" && -z "$BUMP_LEVEL" && -z "$FINISH_VERSION" ]]; then
  echo "error: one of --version <x.y.z>, --bump <major|minor|patch>, or --finish <vX.Y.Z> is required" >&2
  echo "run with --help for usage" >&2
  exit 2
fi

for tool in git cargo python3 gh; do
  if ! command -v "$tool" >/dev/null 2>&1; then
    echo "error: required tool not found on PATH: $tool" >&2
    exit 1
  fi
done

if [[ -n "$(git status --porcelain)" ]]; then
  echo "error: working tree is dirty; commit or stash changes before releasing" >&2
  git status --short >&2
  exit 1
fi

BRANCH="$(git rev-parse --abbrev-ref HEAD)"
if [[ "$BRANCH" == "HEAD" ]]; then
  echo "error: detached HEAD; check out a branch before releasing" >&2
  exit 1
fi
case "$BRANCH" in
  master|main) ;;
  *) echo "warning: releasing from branch '$BRANCH' (not master/main)" >&2 ;;
esac

CURRENT_VERSION="$(python3 - <<'PY'
import re
from pathlib import Path

text = Path("Cargo.toml").read_text(encoding="utf-8")
match = re.search(r'(?m)^version = "([^"]+)"$', text)
print(match.group(1) if match else "")
PY
)"
if [[ -z "$CURRENT_VERSION" ]]; then
  echo "error: could not read the current package version from Cargo.toml" >&2
  exit 1
fi
if [[ ! "$CURRENT_VERSION" =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]]; then
  echo "error: current Cargo.toml version must be MAJOR.MINOR.PATCH (got: $CURRENT_VERSION)" >&2
  exit 1
fi

require_supported_version() {
  if [[ "$1" =~ ^0+\.0+\.0*[01]$ ]]; then
    echo "error: minimum release is 0.0.2 (borrowed read migration)" >&2
    exit 1
  fi
}

REMOTE_TAG=""

if [[ -n "$FINISH_VERSION" ]]; then
  VERSION="$FINISH_VERSION"
  if [[ "$CURRENT_VERSION" != "$VERSION" ]]; then
    echo "error: Cargo.toml is at $CURRENT_VERSION, not $VERSION; --finish resumes an already-bumped release" >&2
    exit 1
  fi
  HEAD_SUBJECT="$(git log -1 --format=%s)"
  PARENT_SUBJECT="$(git log -2 --format=%s | tail -n 1)"
  case "$HEAD_SUBJECT" in
    "chore(release): v$VERSION") ;;
    "chore: refresh verification evidence")
      if [[ "$PARENT_SUBJECT" != "chore(release): v$VERSION" ]]; then
        echo "error: --finish expects the evidence refresh commit on top of 'chore(release): v$VERSION' (found parent: $PARENT_SUBJECT)" >&2
        exit 1
      fi ;;
    *)
      echo "error: --finish expects HEAD to be the 'chore(release): v$VERSION' or evidence refresh commit (got: $HEAD_SUBJECT)" >&2
      exit 1 ;;
  esac
  require_supported_version "$VERSION"
  if [[ "$(git cat-file -t "refs/tags/v$VERSION" 2>/dev/null || true)" != "tag" ]]; then
    echo "error: annotated tag v$VERSION is missing; run a full release instead of --finish" >&2
    exit 1
  fi
  if [[ "$(git rev-parse "refs/tags/v$VERSION^{commit}")" != "$(git rev-parse HEAD)" ]]; then
    echo "error: tag v$VERSION does not point at HEAD; --finish only resumes the current tagged release" >&2
    exit 1
  fi
  if ! REMOTE_TAG="$(git ls-remote --tags origin "refs/tags/v$VERSION")"; then
    echo "error: could not query origin for tag v$VERSION; check the remote and network" >&2
    exit 1
  fi
  if [[ -n "$REMOTE_TAG" && "$REMOTE_TAG" != "$(git rev-parse "refs/tags/v$VERSION")"$'\t'"refs/tags/v$VERSION" ]]; then
    echo "error: remote tag differs from local annotated tag v$VERSION" >&2
    exit 1
  fi
  if ! gh auth status >/dev/null 2>&1; then
    echo "error: gh is not authenticated; run: gh auth login" >&2
    exit 1
  fi
  if [[ -z "${CARGO_REGISTRY_TOKEN:-}" ]]; then
    if ! grep -q 'token' "${HOME}/.cargo/credentials.toml" 2>/dev/null \
      && ! grep -q 'token' "${HOME}/.cargo/credentials" 2>/dev/null; then
      echo "error: no crates.io token found; run: cargo login" >&2
      exit 1
    fi
  fi
  if [[ "$DRY_RUN" -eq 1 ]]; then
    if [[ -n "$REMOTE_TAG" ]]; then
      REMOTE_STATE="already on origin (push skipped)"
    else
      REMOTE_STATE="not on origin (will push)"
    fi
    cat <<EOF
[dry-run] resume release v$VERSION
  remote tag: $REMOTE_STATE
  CI candidate qualification: $( ((LOCAL)) && echo "skipped (--local)" || echo "required" )
  1. git push branch + tag (skipped when the tag is already on origin)
  2. cargo publish --locked
  3. gh release create v$VERSION --verify-tag (skipped when the release exists)
[dry-run] no changes made
EOF
    exit 0
  fi
else
  if [[ -n "$BUMP_LEVEL" ]]; then
    VERSION="$(python3 - "$CURRENT_VERSION" "$BUMP_LEVEL" <<'PY'
import sys

major, minor, patch = (int(part) for part in sys.argv[1].split("."))
level = sys.argv[2]
if level == "major":
    print(f"{major + 1}.0.0")
elif level == "minor":
    print(f"{major}.{minor + 1}.0")
else:
    print(f"{major}.{minor}.{patch + 1}")
PY
)"
  else
    VERSION="$REQUESTED_VERSION"
  fi

  if ! python3 - "$CURRENT_VERSION" "$VERSION" <<'PY'
import sys


def parts(value: str) -> tuple[int, ...]:
    return tuple(int(part) for part in value.split("."))


sys.exit(0 if parts(sys.argv[2]) > parts(sys.argv[1]) else 1)
PY
  then
    echo "error: target version $VERSION must be greater than the current Cargo.toml version $CURRENT_VERSION" >&2
    exit 1
  fi

  require_supported_version "$VERSION"
  if git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null 2>&1; then
    echo "error: local tag v$VERSION already exists" >&2
    exit 1
  fi
  if ! REMOTE_TAG="$(git ls-remote --tags origin "refs/tags/v$VERSION")"; then
    echo "error: could not query origin for tag v$VERSION; check the remote and network" >&2
    exit 1
  fi
  if [[ -n "$REMOTE_TAG" ]]; then
    echo "error: remote tag v$VERSION already exists on origin" >&2
    exit 1
  fi

  python3 scripts/release_notes.py "$VERSION" --unreleased >/dev/null

  if ! gh auth status >/dev/null 2>&1; then
    echo "error: gh is not authenticated; run: gh auth login" >&2
    exit 1
  fi

  if [[ -z "${CARGO_REGISTRY_TOKEN:-}" ]]; then
    if ! grep -q 'token' "${HOME}/.cargo/credentials.toml" 2>/dev/null \
      && ! grep -q 'token' "${HOME}/.cargo/credentials" 2>/dev/null; then
      echo "error: no crates.io token found; run: cargo login" >&2
      exit 1
    fi
  fi

  if [[ "$DRY_RUN" -eq 1 ]]; then
    TODAY="$(date +%Y-%m-%d)"
    cat <<EOF
[dry-run] release v$VERSION (current $CURRENT_VERSION) from branch $BRANCH
  0. validate existing evidence before mutation (CI candidate qualification: $( ((LOCAL)) && echo "skipped, --local" || echo "required" ))
  1. CHANGELOG.md: roll ## [Unreleased] into "## [$VERSION] - $TODAY"
  2. bump version references in Cargo.toml, Cargo.lock, fuzz/Cargo.lock, README.md, SECURITY.md, docs
  3. commit "chore(release): v$VERSION"
  4. refresh verify/evidence manifest + verification-report revision and commit
  5. run gates: fmt --check, clippy, allowlist audits, nextest, doctest, rustdoc, validate-verification
  6. tag -a v$VERSION and push branch + tag to origin
  7. cargo publish --locked
  8. gh release create v$VERSION --verify-tag (notes from CHANGELOG.md)
[dry-run] no changes made
EOF
    exit 0
  fi
fi

if [[ -z "$FINISH_VERSION" ]]; then
  # Reject an unverified implementation while the original release tree
  # is still intact. The post-bump check validates the refreshed bundle.
  echo "== validating evidence before the version bump"
  python3 scripts/validate-verification.py --strict --require-fuzz
  if ((LOCAL)); then
    echo "warning: --local skips CI candidate qualification; the local gates below are the release proof" >&2
  else
    python3 scripts/qualification.py --candidate "$(git rev-parse HEAD)"
  fi
  echo "== bumping boltdb-rs $CURRENT_VERSION -> $VERSION"
  python3 - "$CURRENT_VERSION" "$VERSION" <<'PY'
import re
import sys
from datetime import date
from pathlib import Path

old, new = sys.argv[1], sys.argv[2]

cargo_path = Path("Cargo.toml")
cargo = cargo_path.read_text(encoding="utf-8")
pattern = re.compile(r'(?m)^version = "' + re.escape(old) + r'"$')
cargo, count = pattern.subn(f'version = "{new}"', cargo, count=1)
if count != 1:
    sys.exit("error: could not find the package version line in Cargo.toml")
cargo_path.write_text(cargo, encoding="utf-8")

for lock_path in (Path("Cargo.lock"), Path("fuzz/Cargo.lock")):
    lock = lock_path.read_text(encoding="utf-8")
    pattern = re.compile(r'(name = "boltdb-rs"\nversion = ")' + re.escape(old) + r'(")')
    lock, count = pattern.subn(lambda match: match.group(1) + new + match.group(2), lock, count=1)
    if count != 1:
        sys.exit(f"error: could not find the boltdb-rs package entry in {lock_path}")
    lock_path.write_text(lock, encoding="utf-8")

for rel in [
    "README.md",
    "SECURITY.md",
    "docs/getting-started.md",
    "docs/src/introduction.md",
    "docs/src/getting-started.md",
    "docs/src/diagnostics.md",
]:
    path = Path(rel)
    text = path.read_text(encoding="utf-8")
    updated = text.replace(old, new)
    if updated == text:
        sys.exit(f"error: no version reference to {old} found in {rel}")
    path.write_text(updated, encoding="utf-8")

changelog_path = Path("CHANGELOG.md")
changelog = changelog_path.read_text(encoding="utf-8")
heading = "## [Unreleased]"
index = changelog.find(heading)
if index == -1:
    sys.exit("error: CHANGELOG.md lacks a ## [Unreleased] heading")
rest = changelog[index + len(heading):]
if not rest.strip():
    sys.exit("error: CHANGELOG.md has no release notes under ## [Unreleased]")
stamp = date.today().isoformat()
changelog = changelog[:index] + heading + f"\n\n## [{new}] - {stamp}" + rest
changelog_path.write_text(changelog, encoding="utf-8")
PY

  git add Cargo.toml Cargo.lock fuzz/Cargo.lock CHANGELOG.md README.md SECURITY.md \
    docs/getting-started.md docs/src/introduction.md docs/src/getting-started.md docs/src/diagnostics.md
  git commit -m "chore(release): v$VERSION"

  echo "== refreshing verification evidence revision"
  # A version bump preserves the validated datasets. Re-mining them here
  # would introduce untested inputs and a source download after the commit.
  python3 scripts/refresh-verification-evidence.py
  git add verify/evidence
  if git diff --cached --quiet; then
    echo "warning: verification evidence already points at the release tree" >&2
  else
    git commit -m "chore: refresh verification evidence" \
      -m "Bind the PASS report and manifest to $(git rev-parse --short HEAD) after the v$VERSION bump."
  fi

  echo "== running release gates"
  if [[ -z "${BBOLT_ROOT:-}" ]]; then
    echo "error: BBOLT_ROOT must point at the pinned bbolt v1.4.0 checkout for CLI parity" >&2
    exit 1
  fi
  if [[ ! -d "$BBOLT_ROOT" ]]; then
    echo "error: BBOLT_ROOT directory does not exist: $BBOLT_ROOT" >&2
    exit 1
  fi
  cargo fmt --check
  cargo clippy --all-targets -- -D warnings
  cargo clippy --all-targets --all-features -- -D warnings
  scripts/check-allowlist.sh
  scripts/check-panic-allowlist.sh
  scripts/check-doc-comments.sh
  cargo nextest run
  cargo nextest run --features surgery
  cargo test --doc
  cargo test --doc --features surgery
  RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --quiet
  RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features --quiet
  python3 scripts/validate-verification.py --strict --require-fuzz

  cargo --locked publish --dry-run
  echo "== tagging v$VERSION"
  git tag -a "v$VERSION" -m "v$VERSION"
else
  echo "== resuming boltdb-rs v$VERSION from tag"
  if ((LOCAL)); then
    echo "warning: --local skips CI candidate qualification; the strict evidence check below is the release proof" >&2
    python3 scripts/qualification.py --release "v$VERSION" --local
  else
    python3 scripts/qualification.py --release "v$VERSION"
  fi
  python3 scripts/validate-verification.py --strict --require-fuzz
fi

published=0
if [[ -n "$FINISH_VERSION" ]]; then
  registry_tmp="$(mktemp -d)"
  trap 'rm -rf "$registry_tmp"' EXIT
  status="$(curl -o "$registry_tmp/index" -sS --max-time 30 -w '%{http_code}' https://index.crates.io/bo/lt/boltdb-rs)"
  case "$status" in
    404) ;; # No crate yet.
    200)
      checksum="$(python3 - "$registry_tmp/index" "$VERSION" <<'INDEX'
import json, re, sys
with open(sys.argv[1], encoding="utf-8") as stream:
    rows = [json.loads(line) for line in stream]
if not rows or any(row["name"] != "boltdb-rs" for row in rows):
    sys.exit("error: unexpected registry response")
matches = [row for row in rows if row["vers"] == sys.argv[2]]
if matches:
    if len(matches) != 1 or matches[0].get("yanked") or not re.fullmatch("[a-f0-9]{64}", matches[0]["cksum"]):
        sys.exit("error: conflicting or invalid registry entry")
    print(matches[0]["cksum"])
INDEX
)"
      if [[ -n "$checksum" ]]; then
        CARGO_TARGET_DIR="$registry_tmp" cargo package --locked --no-verify
        digest="$(shasum -a 256 "$registry_tmp/package/boltdb-rs-$VERSION.crate")"
        if [[ "${digest%% *}" != "$checksum" ]]; then
          echo "error: registry checksum differs from tagged package" >&2
          exit 1
        fi
        published=1
      fi ;;
    *) echo "error: unexpected registry HTTP status $status" >&2; exit 1 ;;
  esac
  rm -rf "$registry_tmp"
  trap - EXIT
fi

echo "== pushing v$VERSION to origin"
if [[ -n "$REMOTE_TAG" ]]; then
  echo "== tag v$VERSION already on origin; skipping push"
else
  git push origin "refs/heads/$BRANCH:refs/heads/$BRANCH"
  git push origin "refs/tags/v$VERSION"
fi

if [[ "$published" == 1 ]]; then
  echo "== matching package already published, skipping"
else
  echo "== publishing boltdb-rs v$VERSION to crates.io"
  cargo publish --locked
fi

echo "== creating GitHub release v$VERSION"
if [[ -n "$FINISH_VERSION" ]] && gh release view "v$VERSION" >/dev/null 2>&1; then
  echo "== GitHub release v$VERSION already exists; skipping"
else
  NOTES_FILE="$(mktemp "${TMPDIR:-/tmp}/boltdb-rs-release-notes.XXXXXX")"
  trap 'rm -f "$NOTES_FILE"' EXIT
  python3 scripts/release_notes.py "$VERSION" >"$NOTES_FILE"
  gh release create "v$VERSION" --verify-tag --title "v$VERSION" --notes-file "$NOTES_FILE"
fi

echo "== released boltdb-rs v$VERSION"
echo "crate:   https://crates.io/crates/boltdb-rs/$VERSION"
echo "release: https://github.com/savechina/boltdb-rs/releases/tag/v$VERSION"
