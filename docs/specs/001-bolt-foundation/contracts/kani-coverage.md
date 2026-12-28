# Kani Coverage Contract (FR-062)

This contract defines the canonical Kani harness inventory, manifest, layout, and
release gate for `boltdb-rs`. It is subordinate to `spec.md` FR-048, FR-062,
SC-022, and SC-032, and to `contracts/industrial-verification.md` for the
cross-layer verification ledger.

## 1. Coverage boundary

Kani owns bounded local properties only: decoding bounds, overflow and
truncation rejection, element-span arithmetic, checksum/flag validity, freelist
accounting, and node-arena generation/ownership transitions. Kani is not an
I/O, mmap, file-locking, thread-scheduling, or cross-process oracle. Every
feature outside the Kani boundary MUST be labelled non-Kani and mapped to Verus,
TLA+/PlusCal, fuzz, Shuttle, DST, or integration tests; it MUST NOT be
represented by a stubbed `#[kani::proof]`. Fork-based `ffs` is deferred and not
retained in this foundation (FR-055, SC-025).

The canonical harness inventory is:

| Feature | Canonical path | Kani-eligible obligation |
|---|---|---|
| `page_format` | `verify/formal/kani/page_format.rs` | page-header round-trip, flag/truncation rejection, and leaf/branch element span bounds |
| `meta_format` | `verify/formal/kani/meta_format.rs` | metadata field encoding, checksum, truncation, and dual-slot selection bounds |
| `inode_format` | `verify/formal/kani/inode_format.rs` | inode payloads through `NodeData` leaf/branch encode/decode, offset/span arithmetic, truncation |
| `bucket_header` | `verify/formal/kani/bucket_header.rs` | `InBucket` 16-byte header round-trip and short-buffer rejection |
| `freelist_format` | `verify/formal/kani/freelist_format.rs` | Array/HashMap page codec bounds plus array-backend free/allocate/rollback local assertions |
| `node_arena` | `verify/formal/kani/node_arena.rs` | generation/ownership assertions, stale-handle rejection, split-index arithmetic |
| `tx_state` | `verify/formal/kani/tx_state.rs` | mapped-page span arithmetic and signed `TxStats` difference without saturation |

The exact set MAY grow only through this contract and the manifest. Features
such as DB open/close, mapping construction/remap, file locking, cross-process
behavior, commit I/O, cursor traversal, B+tree structural repair, and thread
interleavings are non-Kani by definition.

Current inventory: **7 features / 29 proofs** (`page_format` 4, `meta_format`
7, `inode_format` 7, `bucket_header` 2, `freelist_format` 3, `node_arena` 4,
`tx_state` 2). `harnesses.json` is authoritative; the count is descriptive and
is never used as coverage evidence.

## 2. Canonical layout

```text
verify/formal/
  src/                         # Verus proof mirrors only; no Kani harnesses
  kani/
    README.md                  # reference harness and invocation
    kani.json                  # pinned toolchain
    harnesses.json             # named harness inventory
    page_format.rs
    meta_format.rs
    ...
```

- Every Kani harness MUST live at `verify/formal/kani/<feature>.rs`.
- `src/lib.rs` MUST mount each harness into the production crate under
  `#[cfg(kani)]`.
- `verify/formal/src/` MUST NOT contain `#[kani::proof]`.
- A separate `verify/formal/kani/samples/` tree MUST NOT exist. Each feature
  harness is also the canonical sample; `verify/formal/kani/README.md` MAY
  show the reference invocation.

## 3. Toolchain pin

`verify/formal/kani.json` MUST record:

```json
{
  "kani": "0.68.0",
  "cbmc": "6.11.0",
  "rust_toolchain": "1.95.0"
}
```

`scripts/verify.sh kani` MUST verify `cargo kani --version` against this pin
before running the harness set. An ordinary library build, `cargo test`, or
`cargo nextest run` MUST NOT require Kani.

## 4. Harness manifest

`verify/formal/kani/harnesses.json` MUST contain one row per feature:

```json
{
  "schema_version": 1,
  "harnesses": [
    {
      "feature": "page_format",
      "path": "verify/formal/kani/page_format.rs",
      "module": "kani_page_format",
      "proofs": [
        "page_header_round_trips_every_bounded_value",
        "truncated_page_header_is_rejected_without_out_of_bounds_access"
      ],
      "requirements": ["FR-002", "FR-005", "FR-048", "FR-062"],
      "bounds": "PAGE_HEADER_SIZE; all u16 flags; four page types",
      "owner": "format"
    }
  ]
}
```

Rules:

- `schema_version` MUST be `1`.
- `feature`, `path`, and every `proofs` entry MUST be unique across the manifest.
- `path` MUST be canonical, relative to the repository root, end in `.rs`, and
  exist under `verify/formal/kani/`.
- `module` MUST match the `#[path]`-mounted module name in `src/lib.rs`.
- `proofs` entries are unqualified function names. Every listed proof MUST exist
  in the named file with `#[kani::proof]`.
- The proof names discovered in the file MUST exactly equal the manifest row;
  extra or missing proofs are contract failures.
- Every `verify/formal/kani/*.rs` harness file MUST be registered; unregistered
  files are contract failures.
- Every row MUST name at least one FR and a bounded property/test scope.
- Retired harnesses and proof names MUST be removed, not left as dead rows.
- Release discovery compares the final `::` segment of each
  `cargo kani list --format json` harness name with the manifest; duplicate
  unqualified names are a contract failure rather than an ambiguous match.

## 5. Verification contract

`tests/verification_contract.rs` MUST:

1. parse `verify/formal/kani/harnesses.json` with the existing `serde_json`
   dev dependency;
2. validate schema version, uniqueness, canonical paths, and proof-name matches;
3. discover `#[kani::proof]` names from every harness file by static scan and
   compare them to the manifest (this keeps the ordinary test Kani-free);
4. reject unregistered files under `verify/formal/kani/`, duplicate proof names,
   and any `#[kani::proof]` under `verify/formal/src/`;
5. reject a `verify/formal/kani/samples/` directory;
6. require the pinned `kani.json` fields and the `scripts/verify.sh kani`
   dispatch;
7. MUST NOT assert a hardcoded total `#[kani::proof]` count.

The release gate MUST additionally use Kani's authoritative discovery output:
`cargo kani list --format json` MUST be compared bidirectionally with the
manifest. A harness discovered by Kani but absent from the manifest fails as
unregistered; a manifest row absent from discovery fails as missing/retired.
`cargo kani list` never fails merely because it found zero harnesses, so the
set comparison is mandatory.

## 6. Release gate

The release/integrated verification runner MUST invoke the Kani gate after the
ordinary Rust correctness gates and before the final release verdict. The gate
MUST run `cargo kani list --format json`, compare the discovered set with the
manifest, and then run the registered harnesses (all at once or with
`--harness <name> --exact`; exact selection fails if a registered name matches
nothing). Missing Kani, a version mismatch, a missing manifest row, an
unregistered proof, a duplicate proof name, or a failing bounded proof MUST fail
release.

A local developer run MAY skip Kani only by printing an explicit reason. That
skip MUST NOT appear as a passing row in `verify/evidence/` and MUST NOT be
accepted as release evidence.

The skip-free marker is written by `scripts/write-kani-evidence.py`, which
refuses to write `verify/evidence/kani/last-run.json` when any Kani guard path
(`src`, `verify/formal/kani`, `scripts/verify.sh`, `Cargo.toml`, `Cargo.lock`) is
dirty. `scripts/validate-verification.py` applies the same dirty-tree guard to
HEAD-recorded Kani and fuzz markers, and `tests/verification_contract.rs` pins
the writer and validator refusals with temporary-repository negative probes.

## 7. Documentation obligations

`verify/README.md`, `docs/project-layout.md`, `docs/arch.md`, and
`tests/verification_contract.rs` MUST describe the same canonical layout,
manifest, gate policy, and non-Kani feature mappings. A change to the harness
set MUST update the manifest and contract in the same slice.

## 8. Panic-source gate

`src/lib.rs` denies `clippy::unwrap_used`, `clippy::expect_used`, `clippy::panic`,
`clippy::unreachable`, `clippy::todo`, and `clippy::unimplemented` whenever the
library target is compiled without `cfg(test)`. Retained non-test
`expect`/`panic` sites are limited to internal B+tree arena invariants and carry
`#[allow(...)]` plus an `// INVARIANT:` rationale.

Non-debug `assert!`/`assert_eq!`/`assert_ne!` are separately fail-closed by
`scripts/check-panic-allowlist.sh`, which skips `#[cfg(test)]` modules and
requires every production assert to carry an adjacent `PANIC-ALLOW` marker. A
marker without an adjacent assert is a stale allowance and fails the gate. The
CI `lint` job runs the script, and `tests/verification_contract.rs` pins the lint
set, script, and CI wiring. `debug_assert!` remains allowed for debug-only
invariants.
