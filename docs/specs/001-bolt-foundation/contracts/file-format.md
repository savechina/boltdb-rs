# File Format Compatibility Contract

**Status**: Normative for the 64-bit little-endian foundation
**Reference**: etcd-io/bbolt v1.4.0, commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`

## Core constants

| Item | Value |
|---|---|
| Magic | `0xED0CDAED` |
| Format version | `2` |
| Bucket leaf flag | `0x01` |
| Branch page flag | `0x01` |
| Leaf page flag | `0x02` |
| Metadata page flag | `0x04` |
| Freelist page flag | `0x10` |
| No-freelist sentinel | `u64::MAX` |
| Maximum key length | 32,768 bytes |
| Maximum value length | `(1 << 31) - 2` bytes |
| Maximum page allocation chunk | `0x0FFFFFFF` |
| Maximum 64-bit mapping size | 256 TiB |

All integers in this contract are stored in the pinned reference's little-endian representation. Opening a big-endian or 32-bit file is outside the claimed compatibility matrix in this foundation.

## Page header

Every page begins with a 16-byte header:

| Offset | Width | Field |
|---|---:|---|
| 0 | 8 | Page ID |
| 8 | 2 | Flags |
| 10 | 2 | Element count |
| 12 | 4 | Overflow page count |

Exactly one page-type flag must be set. Overflow count extends a logical page by additional equal-sized physical pages.

## Metadata page

Metadata begins at page offset 16 and is 64 bytes:

| Metadata offset | Width | Field |
|---|---:|---|
| 0 | 4 | Magic |
| 4 | 4 | Format version |
| 8 | 4 | Page size |
| 12 | 4 | Metadata flags |
| 16 | 8 | Root bucket page ID |
| 24 | 8 | Root bucket sequence |
| 32 | 8 | Freelist page ID |
| 40 | 8 | High-water page ID |
| 48 | 8 | Transaction ID |
| 56 | 8 | Checksum |

The metadata checksum is FNV-1a 64 over metadata offsets 0 through 55, excluding the 8-byte checksum itself at offsets 56–63. Metadata transaction parity selects physical page 0 for even IDs and page 1 for odd IDs.

Open accepts the highest transaction ID whose magic, version, page identity, and checksum validate. If the other metadata page is invalid or older, it remains untouched until the next successful commit. Both invalid metadata copies cause open failure without file mutation.

## Branch and leaf elements

Branch elements follow the page header and are 16 bytes:

| Width | Field |
|---:|---|
| 4 | Key-data position |
| 4 | Key length |
| 8 | Child page ID |

Leaf elements follow the page header and are 16 bytes:

| Width | Field |
|---:|---|
| 4 | Flags |
| 4 | Key-data position |
| 4 | Key length |
| 4 | Value length |

Element key/value bytes are positioned relative to the element. Keys are non-empty and sorted by raw byte order. `flags & BUCKET_LEAF_FLAG` identifies a nested-bucket value; otherwise the value is a record value.

## Bucket header

A bucket value begins with 16 bytes:

| Width | Field |
|---:|---|
| 8 | Root page ID (zero means inline) |
| 8 | Bucket sequence |

For an inline bucket, the remaining bucket value contains the inline page representation. Sequence changes are durable with the owning bucket and are independent of record keys.

## Freelist encoding

Freelist pages contain a sequence of page IDs after the page header. If element count is `0xFFFF`, the first payload element is the real count and page IDs begin after it. Freelist persistence and reconstruction follow the selected array/hashmap and no-freelist options of the pinned revision. Live and pending pages must never be allocated simultaneously.

## Commit and durability ordering

Normal durability mode commits in this order:

1. Finish tree rebalance/spill and freelist accounting.
2. Allocate/grow the file to cover the new high-water page.
3. Write dirty database pages in ascending page-ID order, including the fresh freelist page when enabled.
4. Sync data when durability is enabled.
5. Create the replacement mapping that covers the new high-water page. A mapping-creation failure must abort before alternate-metadata publication and roll back transactional state.
6. Write the alternate metadata page representing the new transaction.
7. Sync the metadata page.
8. Atomically publish the already-created replacement mapping as the database's current snapshot.
9. Release transaction state and invoke commit callbacks.

With no-sync options, writes may skip corresponding syncs but must preserve ordering and atomic metadata selection. An interruption before successful metadata sync must reopen as the prior generation; an interruption after metadata sync must reopen as the new generation. Mapping replacement itself is an in-memory pointer publication after durable metadata selection and cannot leave a third mixed generation.

## Fixture requirements

- Generate fixtures from the pinned revision.
- Store each fixture with a manifest identifying generator command, revision, platform encoding, page size, bucket nesting, inline/non-inline roots, freelist encoding, record count, and expected content.
- Cover empty, new, reference-created, implementation-created, corrupted metadata, version mismatch, invalid magic/checksum, nested buckets, inline buckets, overflow, freelist, sequence, and deleted-space states.
- Tests must prove both directions: reference-created files open in this implementation, and implementation-created files open in the reference.

## Reference constant ownership (v1.4.0 → Rust)

Status: normative target updated 2026-12-14 (ED10 Shape A; T335). All cross-module format and engine
constants are defined once in `src/common/types.rs` (with public size limits re-exported by
`src/bucket.rs` and `src/lib.rs`); codec-private wire field offsets (`*_OFFSET`) remain encapsulated
in their owning codec module (`src/common/{page,meta,bucket}.rs`) and are compile-time pinned to the
sizes in `src/common/types.rs`. "No counterpart" is intentional and needs no Rust constant.
Reference file paths are relative to the pinned bbolt checkout.

Fill percent is transaction-local and per bucket, not a persisted format field: `RawBucket.fill_percent` defaults to `DEFAULT_FILL_PERCENT` (`0.5`), and split/rebalance/branch thresholds use that bucket's clamped `f64` value (`[0.1, 1.0]`) exactly like Go (`int(page_size × fill)` and `int(page_size × fill / 2)`). The file format and wire constants are unchanged.

### Reference-declared constants

| Reference constant | Value | Rust owner | Status |
|---|---|---|---|
| `bucket.MaxKeySize` | 32768 | `common::types::MAX_KEY_SIZE` (`pub use` via `bucket`, `lib`) | Named (ED10 Shape A) |
| `bucket.MaxValueSize` | `(1 << 31) - 2` | `common::types::MAX_VALUE_SIZE` (`pub use` via `bucket`, `lib`) | Named (ED10 Shape A) |
| `bucket.minFillPercent` | 0.1 (`f64`) | `common::types::MIN_FILL_PERCENT` | Named (ED10 Shape A); per-bucket threshold parameter |
| `bucket.maxFillPercent` | 1.0 (`f64`) | `common::types::MAX_FILL_PERCENT` | Named (ED10 Shape A); per-bucket threshold parameter |
| `bucket.DefaultFillPercent` | 0.5 (`f64`) | `common::types::DEFAULT_FILL_PERCENT` | Named (ED10 Shape A); default of each bucket handle |
| `node.rebalance` divisor | `2.0` (`f64`) | `common::types::REBALANCE_THRESHOLD_DIVISOR` | Named (ED10 Shape A); per-bucket threshold parameter |
| `common.MaxMmapStep` | `1 << 30` | `common::types::MAX_MMAP_STEP` | Named |
| `common.Version` | 2 | `common::types::VERSION` | Named |
| `common.Magic` | `0xED0CDAED` | `common::types::MAGIC` | Named |
| `common.PgidNoFreelist` | `0xFFFFFFFFFFFFFFFF` | `common::types::PGID_NO_FREELIST` | Named |
| `common.DefaultMaxBatchSize` | 1000 | `common::types::DEFAULT_MAX_BATCH_SIZE` | Named |
| `common.DefaultMaxBatchDelay` | 10 ms | `common::types::DEFAULT_MAX_BATCH_DELAY` | Named |
| `common.DefaultAllocSize` | 16 MiB | `common::types::DEFAULT_ALLOC_SIZE` | Named |
| `common.DefaultPageSize` | host page size | `common::types::default_page_size()` | Named |
| `common.PageHeaderSize` | `size_of(Page)` = 16 | `common::types::PAGE_HEADER_SIZE` | Named; compile-time pinned (ED10 Shape A) |
| `common.MinKeysPerPage` | 2 | `common::types::MIN_KEYS_PER_PAGE` | Named (ED10 Shape A) |
| `common.BranchPageElementSize` | 16 | `common::types::BRANCH_PAGE_ELEMENT_SIZE` | Named; compile-time pinned (ED10 Shape A) |
| `common.LeafPageElementSize` | 16 | `common::types::LEAF_PAGE_ELEMENT_SIZE` | Named; compile-time pinned (ED10 Shape A) |
| `common.pgidSize` | 8 | `common::types::PGID_SIZE` | Named (ED10 Shape A) |
| `common.BranchPageFlag` | `0x01` | `PageFlags::BRANCH_PAGE` | Named |
| `common.LeafPageFlag` | `0x02` | `PageFlags::LEAF_PAGE` | Named |
| `common.MetaPageFlag` | `0x04` | `PageFlags::META_PAGE` | Named |
| `common.FreelistPageFlag` | `0x10` | `PageFlags::FREELIST_PAGE` | Named |
| `common.BucketLeafFlag` | `0x01` | `common::types::BUCKET_LEAF_FLAG` | Named (ED10 Shape A) |
| `common.BucketHeaderSize` | 16 | `common::types::BUCKET_HEADER_SIZE` | Named; compile-time pinned (ED10 Shape A) |
| `hash/fnv` `New64a()` | offset `14695981039346656037`, prime `1099511628211` | `fnv::FnvHasher` in `common::meta::fnv1a64` | Verified crate (ED9) |
| `maxMapSize` (per arch) | 256 TB / 512 GB / 2 GB / 1 GB | `os::MAX_MAP_SIZE` (`pub(crate)`) | Aligned by architecture (PF-15/T301/T336) |
| `flockRetryTimeout` | 50 ms | `common::types::FLOCK_RETRY_INTERVAL` = 5 ms | Bounded timing deviation (PF-16/D11/T301/T335) |
| Linux `MAP_POPULATE` | `0x8000` | `common::types::LINUX_MAP_POPULATE` | Named (ERF-022/T335) |
| `common.pageMaxAllocSize` | `0xFFFFFFF` | none | No counterpart: Go unsafe array bound only, no semantic check |
| `maxAllocSize` (per arch) | `0x7FFFFFFF` / `0xFFFFFFF` | none | No counterpart: Go pointer-arithmetic bound only |
| `common.IgnoreNoSync` | `GOOS == "openbsd"` | none | No counterpart: vestigial in v1.4.0; OpenBSD is not a declared target |
| `db.FreelistArrayType` / `FreelistMapType` | `"array"` / `"hashmap"` | `db::FreelistType` enum | No counterpart: the Rust option takes an enum, not a string |
| `logger.calldepth` | 2 | none | No counterpart: logging surface is provided via FR-067a (`Logger`/`DefaultLogger`); not a durable format field |

bbolt `main` (`36ef9ce`) keeps every format constant above identical to v1.4.0 and only removes the
per-arch `maxMapSize`/`maxAllocSize` declarations, so it creates no additional requirement.

### Layout values expressed as struct fields in the reference

The reference names these through its `Page`, `leafPageElement`, `branchPageElement`, `InBucket`, and
`meta` structs. The Rust port uses safe field codecs instead of typed casts, so each field became a
byte offset; under ED10 (Shape A), shared sizes/sentinels live in `common::types` while field byte
offsets stay private to their owning codec module and compile-time pinned to `common::types`:

| Group | Values | Owning module | Current form |
|---|---|---|---|
| Page header fields | id `0`, flags `8`, count `10`, overflow `12` | `common::page` | Codec-local named offsets (`PAGE_*_OFFSET`) |
| Leaf element fields | flags `0`, pos `4`, ksize `8`, vsize `12` | `common::page` | Codec-local named offsets (`LEAF_ELEM_*_OFFSET`) |
| Branch element fields | pos `0`, ksize `4`, pgid `8` | `common::page` | Codec-local named offsets (`BRANCH_ELEM_*_OFFSET`) |
| Bucket header fields | root `0`, sequence `8` | `common::bucket` | Codec-local named offsets (`BUCKET_ROOT_OFFSET`, `BUCKET_SEQ_OFFSET`) |
| Meta body fields | magic `0`, version `4`, page size `8`, flags `12`, root `16`, freelist `32`, high-water `40`, txid `48`, checksum `56`; checksum span `56` | `common::meta` | Codec-local named offsets (`META_*_OFFSET`, `META_PAGE_SIZE` in `common::types`) |
| Meta slot selection | two slots; parity `txid % META_SLOT_COUNT` | `common::types` + `common::meta` | `META_SLOT_COUNT` in `common::types`; `meta_page_id` in `common::meta` (no `% 2` in `db.rs`) |
| Initial file image | freelist page `2` (`FIRST_DATA_PGID`), root leaf page `3`, high-water `4`, four pages | `common::types` | `INITIAL_*` constants in `common::types` |
| Reserved page ids | pages `0`/`1` are never freed; data starts at `2` | `common::types` | `FIRST_DATA_PGID` |
| Count sentinel | `0xFFFF` marks a continued count | `common::types` | `PAGE_COUNT_SENTINEL` |
| Inline-bucket threshold | `page_size / 4` | `common::types` | `INLINE_BUCKET_THRESHOLD_DIVISOR` |
| Meta error preference | version mismatch > checksum > invalid | `common::meta` | Shared `meta_error_rank` helper (reused by `db.rs::discover_meta`) |
