#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

usage() {
  echo "usage: scripts/verify.sh {verus|tla|kani|all}" >&2
}

help() {
  cat <<'USAGE'
Run the pinned formal verification toolchains.

usage: scripts/verify.sh {verus|tla|kani|all}

commands:
  verus   Verus proofs of the page/bucket format codecs (verify/formal/)
  tla     TLA+ commit-protocol model check via pinned tla2tools (TLC)
  kani    fail-closed Kani bounded harness gate
  all     run verus, then tla, then kani

options:
  -h, --help    show this help and exit

environment:
  VERUS_HOME              directory holding the pinned Verus release
                          (default: ~/.verus)
  TLA2TOOLS_JAR           path to the pinned tla2tools jar
  BOLTDB_KANI_ALLOW_SKIP  set to 1 to skip the Kani gate when unavailable
                          locally (not release evidence)
USAGE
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

  # Defect matrix (T322-T324): run both models clean and once per enabled
  # defect. A defective run must violate exactly the invariant declared in
  # verify/specs/outcomes.json; a clean or inert run must find no violation.
  python3 - "$jar" "verify/specs" "verify/specs/outcomes.json" <<'PY'
import json
import os
import re
import subprocess
import sys
import tempfile
from pathlib import Path

jar, specs_dir, outcomes_path = sys.argv[1], sys.argv[2], sys.argv[3]
outcomes = json.load(open(outcomes_path, encoding="utf-8"))
budget = outcomes.get("budget", {})
timeout_s = int(budget.get("minutes_per_run", 10)) * 60


def run_tlc(model, cfg_path, workdir):
    cmd = [
        "java", "-cp", jar, "tlc2.TLC", "-nowarning",
        "-metadir", workdir, "-config", cfg_path,
        os.path.join(specs_dir, f"{model}.tla"),
    ]
    try:
        proc = subprocess.run(cmd, capture_output=True, text=True, timeout=timeout_s)
    except subprocess.TimeoutExpired:
        return "", ["timeout after {}s".format(timeout_s)]
    return proc.stdout + proc.stderr, []


# Every runnable configuration needs a clean check. Each enabled mutation
# needs its own witness in the model that implements it.
runs = outcomes["runs"]
configs = {p.stem for p in Path(specs_dir).glob("*.cfg")}
clean = [r["model"] for r in runs if not r["defects"] and r["expect"] == "no_violation"]
if not configs or sorted(clean) != sorted(configs):
    sys.exit(f"TLA+ clean runs {clean} do not match configurations {sorted(configs)}")
mutations = set()
for model in configs:
    text = (Path(specs_dir) / f"{model}.tla").read_text()
    names = re.findall(r'DefectOn\("(\w+)"\)', text)
    names += re.findall(r'"(\w+)"\s+\\in\s+Defects', text)
    mutations.update((model, name) for name in names)
witnesses = [(r["model"], r["defects"][0]) for r in runs
             if r["expect"] == "violation" and len(r["defects"]) == 1 and r.get("invariant")]
if sorted(witnesses) != sorted(mutations):
    sys.exit(f"TLA+ mutation witness mismatch: {mutations.symmetric_difference(witnesses)}")
if set(outcomes["defects"]) != {name for _, name in mutations}:
    sys.exit("TLA+ defect inventory differs from model sources")
failures = []
for run in runs:
    model = run["model"]
    defects = run.get("defects", [])
    expect = run.get("expect", "no_violation")
    want = run.get("invariant")
    base_cfg = open(os.path.join(specs_dir, f"{model}.cfg"), encoding="utf-8").read()
    defect_line = "Defects = " + ("{" + ", ".join(f'"{d}"' for d in defects) + "}" if defects else "{}")
    patched, n = re.subn(r"Defects\s*=.*", defect_line, base_cfg)
    if n != 1:
        failures.append(f"{model}.cfg must declare exactly one Defects constant line")
        continue
    label = f"{model} defects={{{', '.join(defects)}}}"
    with tempfile.TemporaryDirectory() as tmp:
        cfg_path = os.path.join(tmp, f"{model}.cfg")
        with open(cfg_path, "w", encoding="utf-8") as handle:
            handle.write(patched)
        out, errors = run_tlc(model, cfg_path, os.path.join(tmp, "states"))
    if errors:
        failures.append(f"{label}: {errors[0]}")
        continue
    completed = "Model checking completed. No error has been found." in out
    violated = re.findall(r"Invariant (\w+) is violated", out)
    if expect == "no_violation":
        if violated or not completed:
            failures.append(
                f"{label}: expected a clean run, found violations={sorted(set(violated))}, "
                f"completed={completed}"
            )
        else:
            states = re.search(r"([\d,]+) distinct states found, 0 states left on queue\.", out)
            if not states or int(states[1].replace(",", "")) > budget["states_per_run"]:
                failures.append(f"{label}: state count unavailable or over budget")
            else:
                print(f"PASS {label}: no violation ({states[1]} distinct states)")
    else:
        if want and violated == [want]:
            print(f"PASS {label}: {want} violated as declared")
        else:
            failures.append(
                f"{label}: expected a violation of {want}, found={sorted(set(violated))}, "
                f"completed={completed}"
            )

if failures:
    for failure in failures:
        print(f"FAIL {failure}")
    sys.exit(1)
print("TLA+ defect matrix: all declared outcomes matched")
PY
}

run_kani() {
  local pin="verify/formal/kani/kani.json"
  local manifest="verify/formal/kani/harnesses.json"
  local allow_skip="${BOLTDB_KANI_ALLOW_SKIP:-0}"
  local kani_version revision digest
  mkdir -p target/verification
  # Invalidate old success before discovery, including local skip paths.
  printf 'pending\n' > target/verification/kani.status
  revision="$(git rev-parse HEAD)"
  digest=""
  if python3 scripts/evidence_guard.py check-clean kani; then
    digest="$(python3 scripts/evidence_guard.py digest kani --revision "$revision")"
  else
    echo "Dirty Kani inputs: running locally without recording evidence" >&2
  fi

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
  if [[ -n "$digest" ]]; then
    python3 scripts/evidence_guard.py check-clean kani
    [[ "$(git rev-parse HEAD)" == "$revision" ]] || { echo "Kani revision changed" >&2; exit 1; }
    printf '0 %s %s\n' "$revision" "$digest" > target/verification/kani.status
  fi
}

if [[ $# -gt 1 ]]; then
  echo "error: unexpected argument: $2" >&2
  usage
  exit 2
fi

case "${1:-}" in
  -h|--help) help; exit 0 ;;
  verus) run_verus ;;
  tla) run_tla ;;
  kani) run_kani ;;
  all) run_verus; run_tla; run_kani ;;
  "") usage; exit 2 ;;
  *) echo "error: unknown argument: $1" >&2; usage; exit 2 ;;
esac
