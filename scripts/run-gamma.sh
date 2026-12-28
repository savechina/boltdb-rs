#!/usr/bin/env bash
# Cargo Gamma instruments both the manifest and Rust sources. Check the
# unmodified checkout before letting the instrumented binaries judge mutants.
set -euo pipefail
cd "$(dirname "$0")/.."
unset CARGO_GAMMA
jobs=${GAMMA_JOBS-3}
case "$jobs" in
  3|4) ;;
  *) echo "GAMMA_JOBS must be 3 or 4" >&2; exit 2 ;;
esac

if [[ ${1-} == --module ]]; then
  module=${2-}
  case "$module" in
    all|cursor|db|logger|tx) ;;
    *) echo "expected all, cursor, db, logger or tx" >&2; exit 2 ;;
  esac
  [[ $# == 2 ]] || { echo "unexpected module options" >&2; exit 2; }
  args=()
  source scripts/gamma-focus.sh
  filter=mutation_guard_
  if [[ $module != all ]]; then filter+="$module"; fi
  mkdir -p target/gamma-modules
  out=$(mktemp -d "target/gamma-modules/$module.XXXXXX")
  echo "Checking $module. Raw Gamma output: $out/gamma.log"
  cargo gamma run -j "$jobs" --test-lib "${args[@]}" --artifact-dir "$out" \
    --progress never -- "$filter" >"$out/gamma.log" 2>&1 || {
      status=$?
      cat "$out/gamma.log" >&2
      exit "$status"
    }
  python3 scripts/check-gamma-focus.py "$module" "$out/gamma-report.json" || {
    cat "$out/gamma.log" >&2
    exit 1
  }
  # The checker prints the reviewed survivors. Keep all other Gamma output.
  awk '!/^[[:space:]]*SURVIVED /' "$out/gamma.log"
  ln -sfn "${out##*/}" "target/gamma-modules/latest-$module"
  exec cargo gamma hints
fi

# Only promote from the default workspace and cache after a real run.
promote=true
for arg in "$@"; do
  case "$arg" in
    --) break ;;
    --jobs|--jobs=*|-j*) echo "set GAMMA_JOBS to 3 or 4" >&2; exit 2 ;;
    --dry-run|--cache-dir*|--dir*|-d*) promote=false ;;
  esac
done
cargo nextest run --no-tests fail --test verification_contract --test release_contract \
  --test api_contract --test documentation_contract

# These six tests inspect exact source positions, package contents or copies
# of the release tree. Their assertions run above, before instrumentation.
checkout_tests=(
  crate_manifest_metadata_and_package_include_are_complete
  memory_safety_inventory_and_allowlist_are_pinned
  release_bump_commit_tag_notes_and_errors
  release_finish_requires_release_commit_and_annotated_tag
  release_finish_resumes_from_failed_push_without_rebumping
  release_finish_skips_push_when_remote_tag_already_exists
)
args=()
for test in "${checkout_tests[@]}"; do
  args+=("--cargo-test-arg=--skip=$test")
done
cargo gamma run -j "$jobs" "${args[@]}" "$@"
if "$promote"; then cargo gamma hints; fi
