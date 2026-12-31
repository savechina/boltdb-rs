# Unsafe inventory

`scripts/check-allowlist.sh` permits exactly four source sites. Everything else
in the crate is safe Rust. Crate-internal `unsafe` belongs to dependency
implementations and is not part of this inventory.

| Site | Function | Invariant |
|---|---|---|
| `src/tx.rs:253` | `byte_alloc` | Lifetime/alignment/aliasing (writable-transaction arena branding): the transaction owns an append-only `bumpalo::Bump`; every handle holds `Arc<RawTx>` for `'tx`, allocations are copied into the arena and never freed or moved during the transaction, and prior slices are not mutably aliased. The returned byte slice has alignment 1 and is only ever read through safe byte codecs; the lifetime extension is the transaction's sole arena branding boundary. |
| `src/db.rs:132` | `MappingSnapshot::slice_tx` | Lifetime/bounds/aliasing (committed-snapshot branding): the caller holds a cloned `Arc<MappingSnapshot>` for `'tx`; the requested offset/length is checked against the snapshot length before branding; old generation reachable pages are immutable under COW plus the writer lock, the mapping is not unmapped while any snapshot owner exists, and the returned slice is never mutably aliased. Byte reads are alignment-1 safe codecs. |
| `src/db.rs:846` | `RawDB::new` initial mapping | Lifetime/alignment/truncation-remap/aliasing (initial writable-file mapping construction): the file is a locked regular database, mapped length comes from the checked file length/page-size calculation, and all page access is bounds-checked against committed `datasz`. `&[u8]` access assumes only byte alignment and never casts whole mapped structs; the writer lock excludes mutable aliasing, and COW leaves committed pages immutable. Initial mapping failure returns an actionable error and exposes no handle. |
| `src/db.rs:1420` | `RawDB::build_mapping` | Lifetime/alignment/truncation-remap/aliasing (commit replacement mapping construction): the writer lock and cross-process file lock exclude database writers; the file is grown/checked to at least `new_len` before `MmapOptions::map`, access remains bounds-checked, and the replacement snapshot is constructed before metadata publication so truncation/remap failure preserves the previous generation. Byte reads are alignment-1 safe codecs; COW plus metadata publication keep old snapshots' reachable pages immutable, and no mutable alias to mapped bytes exists. |

## Required properties

- No `unsafe` may be added without updating this table and the allowlist count.
- Each site keeps its `SAFETY(FR-045)` comment adjacent to the block, and
  `scripts/check-allowlist.sh` binds each allowed site to its category function
  and source line.
- Mapping and arena lifetimes are the only permitted lifetime-branding
  boundaries: the four categories are initial writable-file mapping
  construction, commit replacement mapping construction, committed-snapshot
  lifetime branding, and writable-transaction arena lifetime branding.
- Every retained boundary documents lifetime, alignment, bounds,
  truncation/remap, and mutable-aliasing invariants. Mapped bytes are read only
  as alignment-1 byte slices through checked little-endian codecs; no whole
  struct or typed-pointer cast is permitted. Remap/truncation failure preserves
  the previous generation, and mapped/arena bytes are never mutably aliased
  while a snapshot or arena slice is live.
- `bytemuck::Pod`/`Zeroable` derives, `zerocopy::`, typed casts, and
  `bytemuck::try_pod_read_unaligned` are prohibited.

## Dynamic gates

- Nightly Miri runs pure codec and arena unit tests under stacked borrows.
- Nightly libFuzzer runs with the address sanitizer and leak detection enabled.
- `scripts/check-allowlist.sh` fails on any fifth site or stale allowances.
- `tests/verification_contract.rs` pins this inventory, the allowlist count, and
  the CI job names.

## Migrating borrowed reads (0.0.2)

Bind the bucket or cursor to a local variable before borrowing from it. For
example, use `let bucket = tx.bucket(b"data")?;` in an Option-returning
function and consume `bucket.get(key)` while the bucket lives. Copy with
`.map(<[u8]>::to_vec)` if the value must escape. A closed transaction clone
can keep pages pinned until the last handle drops. Drop all handles before
reopening the file. Managed callbacks return their result to the manager.
Manual completion through a clone returns `Error::TxManaged`.
