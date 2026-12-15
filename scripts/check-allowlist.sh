#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

# FR-045: safe little-endian codecs own all persistent data interpretation.
# Only writable-file mmap construction and the two lifetime-branding boundaries
# may contain `unsafe`; tests, examples, and benches contain none.
allow_pattern='^src/db\.rs:[0-9]+:.*(SAFETY\(FR-045\)|std::mem::transmute|map_opts\.map|memmap2::Mmap::map)|^src/tx\.rs:[0-9]+:.*(SAFETY\(FR-045\)|std::mem::transmute)'

# Literal `unsafe` is not the only source-level way to introduce unsafe code:
# derive/proc-macro attributes can expand to `unsafe impl` or unchecked casts,
# and bytemuck wire casts reinterpret untrusted bytes. Ban those plus zerocopy,
# while allowing the safe zeroing helper `bytemuck::fill_zeroes`.
generated_pattern='zerocopy::|derive\([^)]*(Pod|Zeroable|AnyBitPattern|CheckedBitPattern|TransparentWrapper)|bytemuck::(cast[a-zA-Z0-9_]*|try_cast[a-zA-Z0-9_]*|from_bytes[a-zA-Z0-9_]*|try_from_bytes[a-zA-Z0-9_]*|pod_read_unaligned)'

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

allowlisted_count="$(printf '%s\n' "$allowlisted" | grep -c . || true)"
if [[ "$allowlisted_count" -ne 4 ]]; then
  echo "FR-045 allowlist drift: expected 4 audited findings, found $allowlisted_count" >&2
  printf '%s\n' "$allowlisted" >&2
  exit 1
fi
