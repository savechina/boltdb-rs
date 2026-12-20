#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Run the pinned cargo-mutants campaign over the core B+tree modules
(src/node.rs, src/cursor.rs, src/freelist.rs) and enforce the mutation-score
budget via scripts/mutation-budget.py.

usage: scripts/run-mutation-budget.sh

options:
  -h, --help      show this help and exit

prerequisites:
  cargo mutants   cargo install cargo-mutants --version 27.1.0 --locked
  cargo nextest
  python3

notes:
  the first run with no prior evidence records a baseline and exits 0
  (see scripts/mutation-budget.py)
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

if ! command -v cargo >/dev/null 2>&1; then
  echo "required tool missing: cargo" >&2
  exit 1
fi
if ! cargo mutants --version >/dev/null 2>&1; then
  echo "required tool missing: cargo-mutants" >&2
  echo "install with: cargo install cargo-mutants --version 27.1.0 --locked" >&2
  exit 1
fi
if ! cargo nextest --version >/dev/null 2>&1; then
  echo "required tool missing: cargo-nextest" >&2
  echo "install with: cargo install cargo-nextest --locked" >&2
  exit 1
fi
if ! command -v python3 >/dev/null 2>&1; then
  echo "required tool missing: python3" >&2
  exit 1
fi

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

mkdir -p target
mutant_status=0
cargo mutants \
  --file src/node.rs \
  --file src/cursor.rs \
  --file src/freelist.rs \
  --timeout 120 \
  --output target/mutants \
  --test-tool nextest || mutant_status=$?

python3 scripts/mutation-budget.py target/mutants/mutants.out

if ((mutant_status != 0)); then
  exit "$mutant_status"
fi
