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
       scripts/run-fuzz.sh seeds
       scripts/run-fuzz.sh minimize <target> <artifact>

targets:
  kv_model nested_bucket_model cursor_order transaction_export
  freelist_churn writer_serialization malformed_file_recovery
  meta_semantic_constraints durable_reopen regime_model

modes:
  (no positional)   run every fuzz target with regression replay
  cov|coverage      collect coverage for the given targets (default: all)
  seeds             (re)generate the persistent seed corpus under fuzz/corpus
  minimize          reduce a failing artifact and persist it as a regression
                    under fuzz/regressions/<target>/ (FR-052)

options:
  -h, --help        show this help and exit

environment:
  FUZZ_REQUIRE_ASAN set to 1 to reject unsanitized fallback runs
  FUZZ_RUNS         libFuzzer -runs budget (default: 256)
  FUZZ_MAX_TOTAL_TIME optional per-target wall-clock cap in seconds
                    (libFuzzer -max_total_time); keeps hosted jobs bounded
                    as corpora grow instead of relying on the run count
  FUZZ_SEED         libFuzzer -seed (default: 20261208)
  FUZZ_RUN_KIND     ci or weekly_extended (default: ci)
  FUZZ_EVIDENCE_PATH output path for fuzz evidence
                    (default: verify/evidence/fuzz/last-run.json)
  FUZZ_WORKFLOW_RUN optional workflow run URL recorded in provenance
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
elif [[ "${1:-}" == "seeds" ]]; then
  mode="seeds"
  shift
elif [[ "${1:-}" == "minimize" ]]; then
  mode="minimize"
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

if [[ "$mode" == run ]]; then
  revision="$(git rev-parse HEAD)"
  python3 scripts/evidence_guard.py check-clean fuzz
  tree_digest="$(python3 scripts/evidence_guard.py digest fuzz --revision "$revision")"
fi

runs="${FUZZ_RUNS:-256}"
max_total_time="${FUZZ_MAX_TOTAL_TIME:-}"
seed="${FUZZ_SEED:-20261208}"
run_kind="${FUZZ_RUN_KIND:-ci}"
evidence_path="${FUZZ_EVIDENCE_PATH:-verify/evidence/fuzz/last-run.json}"
workflow_run="${FUZZ_WORKFLOW_RUN:-}"
regressions="fuzz/regressions"
fuzz_extra=("-runs=$runs")
if [[ -n "$max_total_time" ]]; then
  if ! [[ "$max_total_time" =~ ^[1-9][0-9]*$ ]]; then
    echo "FUZZ_MAX_TOTAL_TIME must be a positive integer number of seconds" >&2
    exit 2
  fi
  fuzz_extra+=("-max_total_time=$max_total_time")
fi
if [[ -n "$seed" ]]; then
  fuzz_extra+=("-seed=$seed")
fi
if [[ "$runs" -ge 200000 && "$run_kind" == "ci" ]]; then
  run_kind="weekly_extended"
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

if [[ "${FUZZ_REQUIRE_ASAN:-0}" == 1 && ( "$have_cargo_fuzz" != true || "$have_nightly" != true ) ]]; then
  echo "ASan requires cargo-fuzz and nightly" >&2
  exit 1
fi

stub_obj=""
fuzz_records="$(mktemp "${TMPDIR:-/tmp}/boltdb-fuzz-records.XXXXXX")"
marker_dir="$(mktemp -d "${TMPDIR:-/tmp}/boltdb-fuzz-markers.XXXXXX")"
overall_status=0
cleanup() {
  [[ -n "$stub_obj" ]] && rm -f "$stub_obj"
  rm -f "$fuzz_records"
  rm -rf "$marker_dir"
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

if [[ "$mode" == "seeds" ]]; then
  cargo run --quiet --manifest-path fuzz/Cargo.toml --bin seedgen -- fuzz/corpus
  echo "persistent seed corpus present: fuzz/corpus/<target>/seed-*"
  exit 0
fi

if [[ "$mode" == "minimize" ]]; then
  if [[ $# -ne 2 ]]; then
    echo "usage: scripts/run-fuzz.sh minimize <target> <artifact>" >&2
    exit 2
  fi
  target="$1"
  artifact="$2"
  known=false
  for candidate in "${targets[@]}"; do
    [[ "$target" == "$candidate" ]] && known=true && break
  done
  if [[ "$known" != true ]]; then
    echo "error: unknown fuzz target: $target" >&2
    exit 2
  fi
  if [[ ! -f "$artifact" ]]; then
    echo "error: artifact not found: $artifact" >&2
    exit 2
  fi
  replay() {
    cargo run --quiet --manifest-path fuzz/Cargo.toml --bin replay -- "$1" "$2" >/dev/null 2>&1
  }
  if replay "$target" "$artifact"; then
    echo "minimize: artifact does not fail; nothing to minimize: $artifact" >&2
    exit 1
  fi
  workdir="$(mktemp -d "${TMPDIR:-/tmp}/boltdb-fuzz-minimize.XXXXXX")"
  current="$workdir/current"
  cp "$artifact" "$current"
  size="$(wc -c < "$current" | tr -d ' ')"
  changed=true
  while [[ "$changed" == true ]] && [[ "$size" -gt 1 ]]; do
    changed=false
    half=$(( size / 2 ))
    for chunk in "$half" 1; do
      offset=0
      while [[ "$offset" -lt "$size" ]]; do
        head_bytes="$offset"
        tail_skip=$(( offset + chunk ))
        head -c "$head_bytes" "$current" > "$workdir/candidate" 2>/dev/null || true
        tail -c +"$(( tail_skip + 1 ))" "$current" >> "$workdir/candidate" 2>/dev/null || true
        candidate_size="$(wc -c < "$workdir/candidate" | tr -d ' ')"
        if [[ "$candidate_size" -eq 0 || "$candidate_size" -ge "$size" ]]; then
          offset=$(( offset + chunk ))
          continue
        fi
        if ! replay "$target" "$workdir/candidate"; then
          mv "$workdir/candidate" "$current"
          size="$(wc -c < "$current" | tr -d ' ')"
          changed=true
        else
          offset=$(( offset + chunk ))
        fi
      done
    done
  done
  digest="$(shasum -a 256 "$current" | cut -c1-16)"
  regressions="fuzz/regressions/$target"
  mkdir -p "$regressions"
  destination="$regressions/minimized-$digest"
  cp "$current" "$destination"
  rm -rf "$workdir"
  echo "minimize: $size-byte regression persisted: $destination"
  echo "minimize: fix the defect, then replay with:"
  echo "  cargo run --manifest-path fuzz/Cargo.toml --bin replay -- $target $destination"
  exit 0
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
    cargo run --quiet --manifest-path fuzz/Cargo.toml --bin replay -- "$target" "$input"
  done
}

restore_seeds() {
  local target="$1"
  local dir="fuzz/corpus/$target"
  if [[ ! -d "$dir" ]] || [[ -z "$(ls -A "$dir" 2>/dev/null)" ]]; then
    echo "seeds: restoring persistent seed corpus for $target"
    cargo run --quiet --manifest-path fuzz/Cargo.toml --bin seedgen -- fuzz/corpus
  fi
}

for target in "${selected[@]}"; do
  restore_seeds "$target"
  replay_regressions "$target"
  rm -f "$marker_dir/invariants_checked" "$marker_dir/model_compared" "$marker_dir/oracle_checked"
  command_status=0
  if [[ "$have_cargo_fuzz" == true ]]; then
    if [[ "$have_nightly" == true ]]; then
      echo "fuzz: $target ($runs runs, address sanitizer)"
      BOLTDB_FUZZ_MARKER_DIR="$marker_dir" RUSTUP_TOOLCHAIN=nightly \
        cargo fuzz run --sanitizer address --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
    else
      echo "fuzz (stable fallback): $target ($runs runs, sanitizer none)"
      if [[ -n "$stub_rustflags" ]]; then
        BOLTDB_FUZZ_MARKER_DIR="$marker_dir" RUSTFLAGS="${RUSTFLAGS:-}$stub_rustflags" \
          cargo fuzz run --sanitizer none --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
      else
        BOLTDB_FUZZ_MARKER_DIR="$marker_dir" \
          cargo fuzz run --sanitizer none --debug-assertions "$target" -- "${fuzz_extra[@]}" || command_status=$?
      fi
    fi
  else
    echo "fuzz fallback (cargo-fuzz unavailable): $target ($runs runs)"
    BOLTDB_FUZZ_MARKER_DIR="$marker_dir" \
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
  invariants_checked=false
  [[ -f "$marker_dir/invariants_checked" ]] && invariants_checked=true
  model_compared=false
  [[ -f "$marker_dir/model_compared" ]] && model_compared=true
  oracle_checked=false
  [[ -f "$marker_dir/oracle_checked" ]] && oracle_checked=true
  printf '%s|%s|%s|%s|%s\n' \
    "$target" "$record_status" "$invariants_checked" "$model_compared" "$oracle_checked" >> "$fuzz_records"
done

sanitizer="none"
if [[ "$have_cargo_fuzz" == true && "$have_nightly" == true ]]; then
  sanitizer="address"
fi
cargo_fuzz_version="$(cargo fuzz --version 2>/dev/null || echo unavailable)"
if [[ "$sanitizer" == address ]]; then
  rustc_version="$(rustup run nightly rustc --version)"
else
  rustc_version="$(rustc --version)"
fi
python3 scripts/evidence_guard.py check-clean fuzz
if [[ "$(git rev-parse HEAD)" != "$revision" ]]; then
  echo "fuzz inputs changed revision during verification" >&2
  exit 1
fi
coverage_guided=false
if [[ "$have_cargo_fuzz" == true ]]; then
  coverage_guided=true
fi
python3 - "$fuzz_records" "$runs" "$max_total_time" "${seed:-}" "$sanitizer" "$cargo_fuzz_version" "$rustc_version" "$revision" "$tree_digest" "$coverage_guided" "$run_kind" "$workflow_run" "$evidence_path" "${selected[@]}" <<'RUNFUZZ_JSON'
import datetime
import json
import pathlib
import sys

(
    records_path,
    runs,
    max_total_time,
    seed,
    sanitizer,
    cargo_fuzz,
    rustc,
    revision,
    tree_digest,
    coverage_guided,
    run_kind,
    workflow_run,
    evidence_path,
) = sys.argv[1:14]
selected_targets = sys.argv[14:]
runs = int(runs)
budget = {"run_limit": runs}
if max_total_time.strip():
    budget["max_total_time"] = int(max_total_time)
if not seed.strip():
    print("fuzz evidence: FUZZ_SEED must be non-empty", file=sys.stderr)
    sys.exit(2)
records = []
for line in pathlib.Path(records_path).read_text().splitlines():
    target, status, invariants_checked, model_compared, oracle_checked = line.split("|", 4)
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
            "instrumentation": {
                "coverage_guided": coverage_guided == "true",
                "invariants_checked": invariants_checked == "true",
                "model_compared": model_compared == "true",
                "oracle_checked": oracle_checked == "true",
            },
        }
    )
document = {
    "schema_version": "1",
    "generated_date": datetime.date.today().isoformat(),
    "revision": revision.strip(),
    "digest_version": 2,
    "implementation_tree_digest": tree_digest.strip(),
    "run_kind": run_kind.strip(),
    "toolchain": {
        "cargo_fuzz": cargo_fuzz.strip(),
        "sanitizer": sanitizer,
        "rustc": rustc.strip(),
    },
    "budget": budget,
    "scope": {
        "targets": selected_targets,
        "seed": seed,
        "corpus_root": "fuzz/corpus",
    },
    "provenance": {
        "origin": "automated",
        "evidence": [
            "scripts/run-fuzz.sh",
            "fuzz/corpus",
            evidence_path,
        ],
    },
    "runs": records,
}
if workflow_run.strip():
    document["workflow_run"] = workflow_run.strip()
out = pathlib.Path(evidence_path)
out.parent.mkdir(parents=True, exist_ok=True)
out.write_text(json.dumps(document, indent=2) + "\n")
print(f"fuzz evidence: {out}")
RUNFUZZ_JSON
exit "$overall_status"
