#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Audit the FR-045 unsafe allowlist: every `unsafe` block must sit in one of the
four allowlisted category functions/lines, no unsafe-generating derives/macros
(zerocopy, bytemuck casts, Pod/Zeroable derives, try_pod_read_unaligned) may
appear, and the audited finding count must match the allowlist.

usage: scripts/check-allowlist.sh

options:
  -h, --help      show this help and exit

notes:
  takes no arguments; any argument is rejected

exit codes:
  0  allowlist holds
  1  violation found
  2  usage error
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# FR-045: safe little-endian codecs own all persistent data interpretation.
# Only writable-file mmap construction and the two lifetime-branding boundaries
# may contain `unsafe`; tests, examples, and benches contain none.
allow_pattern='^src/tx\.rs:253:.*std::mem::transmute|^src/db\.rs:132:.*std::mem::transmute|^src/db\.rs:846:.*map_opts\.map|^src/db\.rs:1420:.*mapping_options.*\.map'

# Literal `unsafe` is not the only source-level way to introduce unsafe code:
# derive/proc-macro attributes can expand to `unsafe impl` or unchecked casts,
# and bytemuck wire casts reinterpret untrusted bytes. Ban those plus zerocopy,
# while allowing the safe zeroing helper `bytemuck::fill_zeroes`.
generated_pattern='zerocopy::|derive\([^)]*(Pod|Zeroable|AnyBitPattern|CheckedBitPattern|TransparentWrapper)|bytemuck::(cast[a-zA-Z0-9_]*|try_cast[a-zA-Z0-9_]*|from_bytes[a-zA-Z0-9_]*|try_from_bytes[a-zA-Z0-9_]*|try_pod_read_unaligned|pod_read_unaligned)'

violations="$(grep -RInE '\bunsafe\b' src tests examples benches --exclude-dir=target || true)"
generated="$(grep -RInE "$generated_pattern" src tests examples benches --exclude-dir=target || true)"
allowlisted="$(printf '%s\n' "$violations" | grep -E "$allow_pattern" || true)"
unauthorized="$(printf '%s\n' "$violations" | grep -vE "$allow_pattern" || true)"

if [[ -n "$generated" ]]; then
  echo "Unsafe-generating derive/macro findings:" >&2
  printf '%s\n' "$generated" >&2
  exit 1
fi

if [[ -n "$unauthorized" ]]; then
  echo "Unauthorized unsafe findings:" >&2
  printf '%s\n' "$unauthorized" >&2
  exit 1
fi

enclosing_fn() {
  local file="$1" line="$2"
  awk -v target="$line" '
    /^[[:space:]]*(pub(\([^)]*\))?[[:space:]]+)?(async[[:space:]]+)?(unsafe[[:space:]]+)?fn[[:space:]]+/ {
      fn=$0
      sub(/^[[:space:]]*/, "", fn)
      sub(/^pub(\([^)]*\))?[[:space:]]+/, "", fn)
      sub(/^(async|unsafe)[[:space:]]+/, "", fn)
      sub(/^fn[[:space:]]+/, "", fn)
      sub(/[^A-Za-z0-9_].*$/, "", fn)
      owner=fn
    }
    NR==target { print owner; exit }
  ' "$file"
}

check_allowed_site() {
  local file="$1" line="$2" expected_fn="$3" category="$4"
  local actual
  actual="$(enclosing_fn "$file" "$line")"
  if [[ "$actual" != "$expected_fn" ]]; then
    echo "FR-045 allowlist drift: $file:$line is in function '${actual:-<none>}', expected '$expected_fn' ($category)" >&2
    exit 1
  fi
}

check_allowed_site src/tx.rs 253 byte_alloc "writable-transaction arena lifetime branding"
check_allowed_site src/db.rs 132 slice_tx "committed-snapshot lifetime branding"
check_allowed_site src/db.rs 846 new "initial writable-file mapping construction"
check_allowed_site src/db.rs 1410 build_mapping "commit replacement mapping construction"

allowlisted_count="$(printf '%s\n' "$allowlisted" | grep -c . || true)"
if [[ "$allowlisted_count" -ne 4 ]]; then
  echo "FR-045 allowlist drift: expected 4 audited findings, found $allowlisted_count" >&2
  printf '%s\n' "$allowlisted" >&2
  echo "hint: re-audit the findings above, then update the pinned count in scripts/check-allowlist.sh" >&2
  exit 1
fi
