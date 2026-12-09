#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

usage() {
  echo "usage: scripts/verify.sh {verus|tla|kani|all}" >&2
}

run_verus() {
  local home pin got
  home="${VERUS_HOME:-$HOME/.verus}"
  export PATH="$home:$PATH"
  pin="$(python3 -c "import json;print(json.load(open('verify/formal/verus.json'))['version'])")"
  if ! command -v verus >/dev/null 2>&1; then
    echo "Verus not found under $home (set VERUS_HOME or install the pinned release there)" >&2
    exit 2
  fi
  if ! command -v cargo-verus >/dev/null 2>&1; then
    echo "cargo-verus not found under $home; install the pinned Verus release there" >&2
    exit 2
  fi
  got="$(verus --version 2>&1 || true)"
  if ! printf '%s\n' "$got" | grep -q "$pin"; then
    echo "Verus version mismatch: want $pin, got ${got:-<none>} in $home — reinstall the pinned release" >&2
    exit 2
  fi
  cargo verus verify --manifest-path verify/formal/Cargo.toml
}

run_tla() {
  local pin version url expected jar actual
  pin="verify/specs/tla2tools.json"
  version="$(python3 -c "import json;print(json.load(open('$pin'))['version'])")"
  url="$(python3 -c "import json;print(json.load(open('$pin'))['url'])")"
  expected="$(python3 -c "import json;print(json.load(open('$pin'))['sha256'])")"
  jar="${TLA2TOOLS_JAR:-target/verification/tla2tools-${version}.jar}"

  if ! command -v java >/dev/null 2>&1; then
    echo "Java not found; release/integrated TLA+ gate fails" >&2
    exit 2
  fi
  mkdir -p "$(dirname "$jar")"
  if [ ! -f "$jar" ]; then
    echo "Fetching pinned tla2tools ${version} -> $jar" >&2
    if ! curl -fsSL --retry 3 --max-time 300 -o "$jar.tmp" "$url"; then
      rm -f "$jar.tmp"
      echo "Unable to fetch pinned tla2tools from $url" >&2
      exit 2
    fi
    mv "$jar.tmp" "$jar"
  fi
  actual="$(python3 -c "import hashlib,sys;print(hashlib.sha256(open(sys.argv[1],'rb').read()).hexdigest())" "$jar")"
  if [ "$actual" != "$expected" ]; then
    echo "TLA+ toolchain checksum mismatch for $jar" >&2
    echo "want $expected" >&2
    echo "got  $actual" >&2
    exit 2
  fi
  java -cp "$jar" tlc2.TLC -nowarning \
    -config verify/specs/Bolt.cfg \
    verify/specs/Bolt.tla
}

run_kani() {
  local pin="verify/formal/kani/kani.json"
  local manifest="verify/formal/kani/harnesses.json"
  local allow_skip="${BOLTDB_KANI_ALLOW_SKIP:-0}"
  local kani_version

  if ! command -v cargo-kani >/dev/null 2>&1 && ! cargo kani --version >/dev/null 2>&1; then
    if [ "$allow_skip" = "1" ]; then
      echo "Kani unavailable; skipping local Kani run (not release evidence)" >&2
      return 0
    fi
    echo "Kani unavailable; release/integrated Kani gate fails" >&2
    exit 2
  fi

  kani_version="$(cargo kani --version 2>&1 || true)"
  if ! KANI_VERSION="$kani_version" RUSTC_VERSION="$(rustc --version 2>&1)" \
    python3 - "$pin" <<'PY'
import json
import os
import re
import sys

pin = json.load(open(sys.argv[1], encoding="utf-8"))
kani_output = os.environ["KANI_VERSION"]
rust_output = os.environ["RUSTC_VERSION"]


def capture(pattern, text, label):
    match = re.search(pattern, text)
    if not match:
        raise SystemExit(f"could not determine {label} from toolchain output: {text!r}")
    return match.group(1)


kani = capture(r"Kani Rust Verifier (\S+)", kani_output, "Kani")
cbmc = capture(r"CBMC (\S+)", kani_output, "CBMC")
rust = capture(r"rustc (\S+)", rust_output, "rustc")
expected = {
    "kani": pin["kani"],
    "cbmc": pin["cbmc"],
    "rust_toolchain": pin["rust_toolchain"],
}
actual = {"kani": kani, "cbmc": cbmc, "rust_toolchain": rust}
if actual != expected:
    raise SystemExit(
        "Kani toolchain mismatch: "
        f"want {expected}, got {actual}; update verify/formal/kani/kani.json or install the pinned toolchain"
    )
PY
  then
    if [ "$allow_skip" = "1" ]; then
      echo "Kani toolchain mismatch; skipping local Kani run (not release evidence)" >&2
      return 0
    fi
    echo "Kani toolchain does not match $pin; release/integrated Kani gate fails" >&2
    exit 2
  fi

  rm -f kani-list.json
  if ! cargo kani list --format json >/dev/null; then
    rm -f kani-list.json
    echo "Kani harness discovery failed" >&2
    exit 2
  fi
  if ! python3 - "$manifest" kani-list.json <<'PY'
import json
import sys

manifest = json.load(open(sys.argv[1], encoding="utf-8"))
discovery = json.load(open(sys.argv[2], encoding="utf-8"))
expected = {}
for row in manifest.get("harnesses", []):
    feature = row["feature"]
    for proof in row["proofs"]:
        if proof in expected:
            raise SystemExit(f"duplicate manifest proof {proof} ({feature}, {expected[proof]})")
        expected[proof] = feature
if not expected:
    raise SystemExit("Kani manifest registers no proofs")

discovered = {}
for names in discovery.get("standard-harnesses", {}).values():
    for qualified in names:
        proof = qualified.rsplit("::", 1)[-1]
        if proof in discovered:
            raise SystemExit(f"duplicate discovered proof {proof}: {discovered[proof]}, {qualified}")
        discovered[proof] = qualified

missing = sorted(set(expected) - set(discovered))
extra = sorted(set(discovered) - set(expected))
if missing:
    raise SystemExit("Kani manifest rows absent from discovery: " + ", ".join(missing))
if extra:
    raise SystemExit("Kani proofs absent from manifest: " + ", ".join(extra))
print(f"Kani discovery matches manifest: {len(expected)} proofs")
PY
  then
    rm -f kani-list.json
    echo "Kani discovery does not match $manifest" >&2
    exit 2
  fi
  rm -f kani-list.json

  local harnesses
  harnesses="$(mktemp)"
  python3 - "$manifest" >"$harnesses" <<'PY'
import json
import sys

manifest = json.load(open(sys.argv[1], encoding="utf-8"))
for row in manifest.get("harnesses", []):
    for proof in row["proofs"]:
        print(f"{row['module']}::{proof}")
PY
  while IFS= read -r harness; do
    cargo kani --harness "$harness" --exact --output-format terse
  done <"$harnesses"
  rm -f "$harnesses"
}

case "${1:-}" in
  verus) run_verus ;;
  tla) run_tla ;;
  kani) run_kani ;;
  all) run_verus; run_tla; run_kani ;;
  *) usage; exit 2 ;;
esac
