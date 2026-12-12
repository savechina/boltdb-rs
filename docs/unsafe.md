# Unsafe inventory

`scripts/check-allowlist.sh` permits exactly four source sites. Everything else
in the crate is safe Rust. Crate-internal `unsafe` belongs to dependency
implementations and is not part of this inventory.

| Site | Function | Invariant |
|---|---|---|
| `src/tx.rs:112` | `byte_alloc` | The transaction owns an append-only `bumpalo::Bump`; every handle holds `Arc<RawTx>` for `'tx`, allocations are never freed during the transaction, and the returned slice is copied into that arena. The lifetime extension is the transaction-arena branding boundary. |
| `src/db.rs:80` | `MappingSnapshot::slice_tx` | The caller holds a cloned `Arc<MappingSnapshot>` for `'tx`; the source span was bounds-checked; an old generation's reachable pages are immutable under copy-on-write and the writer lock; the mapping is not unmapped while any snapshot owner exists. |
| `src/db.rs:512` | `RawDB::new` initial mapping | The file is a regular bbolt database, the file is locked, writers are serialized, mapped length is bounded by checked file length, and all access is bounds-checked against committed length. |
| `src/db.rs:800` | `RawDB::remap` replacement mapping | The writer lock and cross-process file lock exclude writers, the descriptor is at least `new_len`, access remains bounded, and copy-on-write plus metadata publication keep old snapshots' pages immutable. |

## Required properties

- No `unsafe` may be added without updating this table and the allowlist count.
- Each site keeps its `SAFETY(FR-045)` comment adjacent to the block.
- Mapping and arena lifetimes are the only permitted lifetime-branding boundaries.
- `bytemuck::Pod`/`Zeroable` derives and typed page casts are prohibited.

## Dynamic gates

- Nightly Miri runs pure codec and arena unit tests under stacked borrows.
- Nightly libFuzzer runs with the address sanitizer and leak detection enabled.
- `scripts/check-allowlist.sh` fails on any fifth site or stale allowances.
- `tests/verification_contract.rs` pins this inventory, the allowlist count, and
  the CI job names.
