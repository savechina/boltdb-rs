#!/usr/bin/env bash
set -euo pipefail

targets=(
  kv_model
  nested_bucket_model
  cursor_order
  transaction_export
  freelist_churn
  writer_serialization
  malformed_file_recovery
  meta_semantic_constraints
  durable_reopen
  regime_model
)

usage() {
  cat <<'USAGE'
Run the structured public-API fuzz targets (cargo-fuzz/libFuzzer with
regression replay) and write verify/evidence/fuzz/last-run.json.

usage: scripts/run-fuzz.sh [target ...]
       scripts/run-fuzz.sh cov|coverage [target ...]

targets:
  kv_model nested_bucket_model cursor_order transaction_export
  freelist_churn writer_serialization malformed_file_recovery
  meta_semantic_constraints durable_reopen regime_model

modes:
  (no positional)   run every fuzz target with regression replay
  cov|coverage      collect coverage for the given targets (default: all)

options:
  -h, --help        show this help and exit

environment:
  FUZZ_RUNS         libFuzzer -runs budget (default: 256)
  FUZZ_SEED         libFuzzer -seed (default: 20261208)
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    -*) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

mode="run"
if [[ "${1:-}" == "cov" || "${1:-}" == "coverage" ]]; then
  mode="cov"
  shift
fi

for target in "$@"; do
  ok=false
  for known in "${targets[@]}"; do
    if [[ "$target" == "$known" ]]; then
      ok=true
      break
    fi
  done
  if [[ "$ok" != true ]]; then
    echo "error: unknown fuzz target: $target" >&2
    echo "valid targets: ${targets[*]}" >&2
    echo "run with --help for usage" >&2
    exit 2
  fi
done

if [[ $# -gt 0 ]]; then
  selected=("$@")
else
  selected=("${targets[@]}")
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

runs="${FUZZ_RUNS:-256}"
seed="${FUZZ_SEED:-20261208}"
regressions="fuzz/regressions"
fuzz_extra=("-runs=$runs")
if [[ -n "$seed" ]]; then
  fuzz_extra+=("-seed=$seed")
fi

# cargo-fuzz drives libFuzzer. On nightly it uses the address sanitizer and
# coverage-guided mutations. On stable, `--sanitizer none` still builds the
# sancov-instrumented harness, so the fallback remains coverage-guided instead
# of failing or reporting "not instrumented for coverage". Weak stubs for
# libFuzzer's optional sanitizer hooks keep the no-sanitizer startup free of
# dlsym warnings; a real sanitizer runtime overrides them. Run cargo-fuzz from
# the repository root (never inside fuzz/) so it resolves fuzz/Cargo.toml.
have_cargo_fuzz=false
if cargo fuzz --version >/dev/null 2>&1; then
  have_cargo_fuzz=true
fi
have_nightly=false
if rustup run nightly rustc --version >/dev/null 2>&1; then
  have_nightly=true
fi

stub_obj=""
fuzz_records="$(mktemp "${TMPDIR:-/tmp}/boltdb-fuzz-records.XXXXXX")"
overall_status=0
cleanup() {
  [[ -n "$stub_obj" ]] && rm -f "$stub_obj"
  rm -f "$fuzz_records"
}
trap cleanup EXIT
if [[ "$have_cargo_fuzz" == true && "$have_nightly" != true ]] &&
  command -v cc >/dev/null 2>&1; then
  stub_obj="$(mktemp "${TMPDIR:-/tmp}/boltdb-fuzz-sanitizer-stubs.XXXXXX")"
  if ! cc -c fuzz/sanitizer_stubs.c -o "$stub_obj"; then
    rm -f "$stub_obj"
    stub_obj=""
  fi
fi
stub_rustflags=""
if [[ -n "$stub_obj" ]]; then
  stub_rustflags=" -C link-arg=$stub_obj"
  if [[ "$(uname -s)" == "Darwin" ]]; then
    stub_rustflags="$stub_rustflags -C link-arg=-Wl,-export_dynamic"
  fi
fi

if [[ "$mode" == "cov" ]]; then
  if [[ "$have_cargo_fuzz" != true ]]; then
    echo "cargo-fuzz is required for coverage" >&2
    exit 1
  fi
  cov_targets=("${selected[@]}")
  for target in "${cov_targets[@]}"; do
    echo "fuzz coverage: $target"
    if [[ "$have_nightly" == true ]]; then
      RUSTUP_TOOLCHAIN=nightly cargo fuzz cov "$target"
    elif [[ -n "$stub_rustflags" ]]; then
      RUSTFLAGS="${RUSTFLAGS:-}$stub_rustflags" \
        cargo fuzz cov "$target" --sanitizer none
    else
      cargo fuzz cov "$target" --sanitizer none
    fi
  done
  exit 0
fi

replay_regressions() {
  local target="$1"
  local dir="$regressions/$target"
  [[ -d "$dir" ]] || return 0
  local input
  for input in "$dir"/*; do
    [[ -f "$input" ]] || continue
    echo "fuzz regression: $target $(basename "$input")"
    cargo run --quiet --manifest-path fuzz/Cargo.toml --bin "$target" -- "$input"
  done
}

for target in "${selected[@]}"; do
  replay_regressions "$target"
  command_status=0
  if [[ "$have_cargo_fuzz" == true ]]; then
    if [[ "$have_nightly" == true ]]; then
      echo "fuzz: $target ($runs runs, address sanitizer)"
      RUSTUP_TOOLCHAIN=nightly cargo fuzz run --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
    else
      echo "fuzz (stable fallback): $target ($runs runs, sanitizer none)"
      if [[ -n "$stub_rustflags" ]]; then
        RUSTFLAGS="${RUSTFLAGS:-}$stub_rustflags" \
          cargo fuzz run --sanitizer none --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
      else
        cargo fuzz run --sanitizer none --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
      fi
    fi
  else
    echo "fuzz fallback (cargo-fuzz unavailable): $target ($runs runs)"
    cargo run --quiet --manifest-path fuzz/Cargo.toml --bin "$target" -- "${fuzz_extra[@]}" || command_status=$?
  fi
  if [[ "$command_status" == "0" ]]; then
    record_status=PASS
  elif [[ "$command_status" == "124" ]]; then
    record_status=TIMEOUT
    overall_status=1
  else
    record_status=FAIL
    overall_status=1
  fi
  printf '%s|%s\n' "$target" "$record_status" >> "$fuzz_records"
done

sanitizer="none"
if [[ "$have_cargo_fuzz" == true && "$have_nightly" == true ]]; then
  sanitizer="address"
fi
cargo_fuzz_version="$(cargo fuzz --version 2>/dev/null || echo unavailable)"
rustc_version="$(rustc --version)"
python3 - "$fuzz_records" "$runs" "${seed:-}" "$sanitizer" "$cargo_fuzz_version" "$rustc_version" <<'RUNFUZZ_JSON'
import datetime
import json
import pathlib
import sys

records_path, runs, seed, sanitizer, cargo_fuzz, rustc = sys.argv[1:7]
runs = int(runs)
if not seed.strip():
    print("fuzz evidence: FUZZ_SEED must be non-empty", file=sys.stderr)
    sys.exit(2)
records = []
for line in pathlib.Path(records_path).read_text().splitlines():
    target, status = line.split("|", 1)
    artifacts = pathlib.Path("fuzz/artifacts") / target
    minimized = sorted(str(path) for path in artifacts.glob("*") if path.is_file()) if artifacts.is_dir() else []
    corpus = f"fuzz/corpus/{target}"
    records.append(
        {
            "target": target,
            "seed": seed,
            "run_limit": runs,
            "sanitizer": sanitizer,
            "status": status,
            "corpus": corpus if pathlib.Path(corpus).is_dir() else "",
            "minimized_failures": minimized,
        }
    )
document = {
    "schema_version": "1",
    "generated_date": datetime.date.today().isoformat(),
    "toolchain": {
        "cargo_fuzz": cargo_fuzz.strip(),
        "sanitizer": sanitizer,
        "rustc": rustc.strip(),
    },
    "runs": records,
}
out = pathlib.Path("verify/evidence/fuzz/last-run.json")
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(json.dumps(document, indent=2) + "\n")
print(f"fuzz evidence: {out}")
RUNFUZZ_JSON
exit "$overall_status"
