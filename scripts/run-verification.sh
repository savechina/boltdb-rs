#!/usr/bin/env bash
set -euo pipefail
ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

usage() {
  cat <<'USAGE'
Run the external equivalence verification against a pinned Go bbolt checkout:
build datasets and the conversion ledger, run Rust and Go test suites plus the
usage examples, then build and validate the verification report.

usage: scripts/run-verification.sh --bbolt-dir <dir> [--output-dir <dir>] [--profile <profile>]

options:
  --bbolt-dir <dir>    absolute path to the pinned bbolt Go module (required;
                       must contain go.mod)
  --output-dir <dir>   output directory for logs and reports
                       (default: target/verification)
  --profile <name>     verification profile: smoke or release (default: smoke)
  -h, --help           show this help and exit
USAGE
}

BBOLT_DIR=""
OUTPUT_DIR="target/verification"
PROFILE="smoke"

while [[ $# -gt 0 ]]; do
  case "$1" in
    -h|--help) usage; exit 0 ;;
    --bbolt-dir)
      [[ $# -ge 2 ]] || { echo "error: --bbolt-dir requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      BBOLT_DIR="$2"; shift 2 ;;
    --output-dir)
      [[ $# -ge 2 ]] || { echo "error: --output-dir requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      OUTPUT_DIR="$2"; shift 2 ;;
    --profile)
      [[ $# -ge 2 ]] || { echo "error: --profile requires a value" >&2; echo "run with --help for usage" >&2; exit 2; }
      PROFILE="$2"; shift 2 ;;
    *) echo "error: unknown argument: $1" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

[[ -n "$BBOLT_DIR" ]] || { echo "--bbolt-dir is required" >&2; exit 2; }
[[ "$PROFILE" == "smoke" || "$PROFILE" == "release" ]] || { echo "--profile must be smoke or release" >&2; exit 2; }
if [[ ! -f "$BBOLT_DIR/go.mod" ]]; then
  echo "pinned bbolt directory is not a Go module: $BBOLT_DIR" >&2
  exit 2
fi

python3 scripts/make-verification-datasets.py
python3 scripts/build-conversion-ledger.py
python3 scripts/validate-verification.py

cargo metadata --no-deps --format-version 1 | python3 -c '
import json, sys
metadata = json.load(sys.stdin)
package = metadata["packages"][0]
assert package["name"] == "boltdb-rs", package["name"]
assert any(target["name"] == "boltdb" and "lib" in target["kind"] for target in package["targets"])
'

RUST_LOG_FILE="$OUTPUT_DIR/rust.log"
GO_LOG_FILE="$OUTPUT_DIR/go.log"
EXAMPLE_LOG_FILE="$OUTPUT_DIR/examples.log"
INTEROP_LOG_FILE="$OUTPUT_DIR/interop.log"
mkdir -p "$OUTPUT_DIR"

(cd tests/go && go build -o bin/interop ./interop)
cargo test --test interop 2>&1 | tee "$INTEROP_LOG_FILE"

if [[ "$PROFILE" == "release" ]]; then
  # The release ledger is pending until this runner publishes the report, so
  # the verification-contract suite runs immediately after report publication.
  cargo nextest run -E 'not (test(all_direct_and_grouped_example_rows_pass_latest)) and not (test(conversion_ledger_has_unique_complete_pinned_rows)) and not (test(external_release_report_passes_without_pending_rows)) and not (test(ledger_artifacts_comparators_and_schemas_exist)) and not (test(llm_assisted_rows_have_complete_provenance)) and not (test(verification_manifest_pins_both_implementations_and_report_contract))' 2>&1 | tee "$RUST_LOG_FILE"
else
  cargo test --test examples_contract 2>&1 | tee "$RUST_LOG_FILE"
fi

scripts/run-examples.sh 2>&1 | tee "$EXAMPLE_LOG_FILE"

(
  cd "$BBOLT_DIR"
  BBOLT_VERIFY=all TEST_FREELIST_TYPE=array go test -short -timeout 10m . ./internal/...
) 2>&1 | tee "$GO_LOG_FILE"

if [[ "$PROFILE" == "release" ]]; then
  scripts/verify.sh tla
fi

python3 scripts/build-verification-report.py \
  --bbolt-dir "$BBOLT_DIR" \
  --output-dir "$OUTPUT_DIR" \
  --rust-log "profile=$PROFILE see $(basename "$RUST_LOG_FILE")" \
  --go-log "$GO_LOG_FILE"

# The complete verification contract can pass only after the runner publishes
# the report and updates the latest evidence in the ledger.
cargo nextest run --test verification_contract 2>&1 | tee "$OUTPUT_DIR/verification-contract.log"
if [[ "$PROFILE" == "release" ]]; then
  python3 scripts/validate-verification.py --strict --require-fuzz
else
  python3 scripts/validate-verification.py --strict
fi
