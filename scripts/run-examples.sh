#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Run every in-scope bbolt v1.4.0 usage example (ten direct samples plus four
grouped workflows) via `cargo run --example`, in conversion-ledger order.

usage: scripts/run-examples.sh

options:
  -h, --help      show this help and exit

notes:
  takes no arguments; any argument is rejected
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$ROOT"

direct_ids=(
  bbolt-example-bucket-put
  bbolt-example-bucket-delete
  bbolt-example-bucket-for-each
  bbolt-example-cursor
  bbolt-example-cursor-reverse
  bbolt-example-db-update
  bbolt-example-db-view
  bbolt-example-db-begin
  bbolt-example-tx-rollback
  bbolt-example-tx-copy-file
)
direct_examples=(
  bucket_put
  bucket_delete
  bucket_for_each
  cursor
  cursor_reverse
  db_update
  db_view
  db_begin
  tx_rollback
  tx_copy_file
)
grouped_ids=(grouped-bucket-workflow grouped-cursor-workflow grouped-db-transaction-workflow grouped-tx-durability-workflow)
grouped_examples=(
  grouped_bucket_workflow
  grouped_cursor_workflow
  grouped_db_transaction_workflow
  grouped_tx_durability_workflow
)

for id in "${direct_ids[@]}" "${grouped_ids[@]}"; do
  echo "ledger: $id"
done

for index in "${!direct_examples[@]}"; do
  target="${direct_examples[$index]}"
  echo "RUN direct ${direct_ids[$index]}: cargo run --example $target"
  cargo run --example "$target"
done

for index in "${!grouped_examples[@]}"; do
  target="${grouped_examples[$index]}"
  echo "RUN grouped ${grouped_ids[$index]}: cargo run --example $target"
  cargo run --example "$target"
done
