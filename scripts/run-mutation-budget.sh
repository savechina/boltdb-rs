#!/usr/bin/env bash
set -euo pipefail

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
  -- cargo nextest run || mutant_status=$?

python3 scripts/mutation-budget.py target/mutants/mutants.out

if ((mutant_status != 0)); then
  exit "$mutant_status"
fi
