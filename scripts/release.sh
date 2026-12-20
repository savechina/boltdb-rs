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
  3. bump Cargo.toml, Cargo.lock, README, and docs version references
  4. commit the bump and refresh the verification evidence revision
  5. run release gates, tag vX.Y.Z, push, publish to crates.io,
     and create the GitHub release with notes from the new CHANGELOG section

usage: scripts/release.sh (--version <x.y.z> | --bump <level>) [--dry-run] [-h|--help]

options:
  --version <x.y.z>   release version MAJOR.MINOR.PATCH, or a bump level
                      (major|minor|patch) computed from Cargo.toml; the target
                      must be greater than the current version
  --bump <level>      compute the next version from Cargo.toml:
                      major 0.1.1 -> 1.0.0, minor 0.1.1 -> 0.2.0,
                      patch 0.1.1 -> 0.1.2
  --dry-run           run preflight checks and print the plan without
                      modifying the repository, tagging, or publishing
  -h, --help          show this help and exit

exit codes: 0 success; 1 check/environment failure; 2 usage error
USAGE
}

REQUESTED_VERSION=""
BUMP_LEVEL=""
DRY_RUN=0

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --version)
      [[ $# -ge 2 ]] || { echo "error: --version requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      REQUESTED_VERSION="$2"; shift 2 ;;
    --bump)
      [[ $# -ge 2 ]] || { echo "error: --bump requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      BUMP_LEVEL="$2"; shift 2 ;;
    --dry-run) DRY_RUN=1; shift ;;
    *) echo "error: unknown argument: $1" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

if [[ -n "$REQUESTED_VERSION" && -n "$BUMP_LEVEL" ]]; then
  echo "error: use either --version or --bump, not both" >&2
  exit 2
fi

case "$BUMP_LEVEL" in
  ""|major|minor|patch) ;;
  *) echo "error: --bump must be major, minor, or patch (got: $BUMP_LEVEL)" >&2; exit 2 ;;
esac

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

if [[ -z "$REQUESTED_VERSION" && -z "$BUMP_LEVEL" ]]; then
  echo "error: one of --version <x.y.z> or --bump <major|minor|patch> is required" >&2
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

if git rev-parse -q --verify "refs/tags/v$VERSION" >/dev/null 2>&1; then
  echo "error: local tag v$VERSION already exists" >&2
  exit 1
fi
if [[ -n "$(git ls-remote --tags origin "refs/tags/v$VERSION" 2>/dev/null || true)" ]]; then
  echo "error: remote tag v$VERSION already exists on origin" >&2
  exit 1
fi

if ! python3 - <<'PY'
import re
import sys
from pathlib import Path

text = Path("CHANGELOG.md").read_text(encoding="utf-8")
match = re.search(r'(?ms)^## \[Unreleased\][ \t]*\n(.*?)(?=^## \[|\Z)', text)
sys.exit(0 if match and match.group(1).strip() else 1)
PY
then
  echo "error: CHANGELOG.md has no release notes under ## [Unreleased]; add entries before releasing" >&2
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
  TODAY="$(date +%Y-%m-%d)"
  cat <<EOF
[dry-run] release v$VERSION (current $CURRENT_VERSION) from branch $BRANCH
  1. CHANGELOG.md: roll ## [Unreleased] into "## [$VERSION] - $TODAY"
  2. bump version references in Cargo.toml, Cargo.lock, README.md, SECURITY.md, docs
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

lock_path = Path("Cargo.lock")
lock = lock_path.read_text(encoding="utf-8")
pattern = re.compile(r'(name = "boltdb-rs"\nversion = ")' + re.escape(old) + r'(")')
lock, count = pattern.subn(lambda match: match.group(1) + new + match.group(2), lock, count=1)
if count != 1:
    sys.exit("error: could not find the boltdb-rs package entry in Cargo.lock")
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

git add Cargo.toml Cargo.lock CHANGELOG.md README.md SECURITY.md \
  docs/getting-started.md docs/src/introduction.md docs/src/getting-started.md docs/src/diagnostics.md
git commit -m "chore(release): v$VERSION"

echo "== refreshing verification evidence revision"
python3 scripts/make-verification-datasets.py
python3 - <<'PY'
import hashlib
import json
import subprocess
from pathlib import Path

manifest_path = Path("verify/evidence/manifest.json")
manifest = json.loads(manifest_path.read_text(encoding="utf-8"))
revision = manifest.get("package", {}).get("revision", "")
head = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
if revision != head:
    raise SystemExit(f"error: manifest revision {revision!r} does not match HEAD {head!r}")
report_path = Path("verify/evidence/verification-report.json")
report = json.loads(report_path.read_text(encoding="utf-8"))
report.setdefault("package", {})["revision"] = revision
report.setdefault("inputs", {})["manifest_sha256"] = (
    "sha256:" + hashlib.sha256(manifest_path.read_bytes()).hexdigest()
)
report_path.write_text(
    json.dumps(report, indent=2, ensure_ascii=False) + "\n", encoding="utf-8"
)
PY
git add verify/evidence
if git diff --cached --quiet; then
  echo "warning: verification evidence already points at the release tree" >&2
else
  git commit -m "chore: refresh verification evidence" \
    -m "Bind the PASS report and manifest to $(git rev-parse --short HEAD) after the v$VERSION bump."
fi

echo "== running release gates"
cargo fmt --check
cargo clippy --all-targets -- -D warnings
scripts/check-allowlist.sh
scripts/check-panic-allowlist.sh
scripts/check-doc-comments.sh
cargo nextest run
cargo test --doc
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --quiet
python3 scripts/validate-verification.py --strict --require-fuzz

echo "== tagging v$VERSION and pushing to origin"
git tag -a "v$VERSION" -m "v$VERSION"
git push origin "refs/heads/$BRANCH:refs/heads/$BRANCH"
git push origin "refs/tags/v$VERSION"

echo "== publishing boltdb-rs v$VERSION to crates.io"
cargo publish --locked

echo "== creating GitHub release v$VERSION"
NOTES_FILE="$(mktemp "${TMPDIR:-/tmp}/boltdb-rs-release-notes.XXXXXX")"
trap 'rm -f "$NOTES_FILE"' EXIT
python3 - "$VERSION" >"$NOTES_FILE" <<'PY'
import sys
from pathlib import Path

version = sys.argv[1]
text = Path("CHANGELOG.md").read_text(encoding="utf-8")
marker = f"## [{version}]"
start = text.find(marker)
if start == -1:
    raise SystemExit(f"error: CHANGELOG.md lacks a {marker} section")
start = text.find("\n", start)
if start == -1:
    raise SystemExit(f"error: CHANGELOG.md {marker} section has no body")
start += 1
next_heading = text.find("\n## [", start)
section = text[start:] if next_heading == -1 else text[start:next_heading]
print(section.strip())
PY
gh release create "v$VERSION" --verify-tag --title "v$VERSION" --notes-file "$NOTES_FILE"

echo "== released boltdb-rs v$VERSION"
echo "crate:   https://crates.io/crates/boltdb-rs/$VERSION"
echo "release: https://github.com/savechina/boltdb-rs/releases/tag/v$VERSION"
