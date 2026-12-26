# Data Model: Bolt Foundation

## Durable entities

### Database file

- Represents one local bbolt file and the root namespace.
- Contains two candidate metadata pages, bucket tree pages, record pages, overflow pages, and freelist pages.
- Identity: pinned magic `0xED0CDAED`, format version `2`, and the selected metadata transaction ID.
- Invariants: page size divides file size; page IDs are below the high-water mark; all reachable pages are structurally valid; free pages are unreachable from live buckets; exactly one valid metadata copy is sufficient for open.

### Metadata

- Selects the valid database generation and defines the root bucket, high-water page ID, freelist page, page size, transaction ID, and checksum.
- Checksum is FNV-1a 64 over all metadata bytes before the checksum field.
- Metadata pages alternate by transaction ID parity. Commit selects the next parity only after durable data/freelist writes; rejection or interruption before that boundary leaves the prior generation selected.

### Page

- Common 16-byte header: page ID, type flags, element count, and overflow count.
- Types: metadata (`0x04`), branch (`0x01`), leaf (`0x02`), and freelist (`0x10`).
- Invariants: one type flag per page; overflow chains preserve logical page size; page IDs do not form cycles.

### Ordered tree

- A bucket is represented by a root page or inline leaf data; branch pages route by keys and leaf pages contain records or nested-bucket values.
- Keys are non-empty byte strings, unique within one bucket namespace, and ordered by raw byte comparison.
- Leaf values are either byte values or bucket headers. `BUCKET_LEAF_FLAG = 0x01` distinguishes nested buckets.
- In-memory nodes may replace pages during a writable transaction, then spill/rebalance/split into pages before commit.
- Invariants: after every accepted operation sequence, traversal matches an independent ordered key/value model; root-to-leaf depth is finite; split/merge/rebalance preserve all entries and nested namespaces.

### Bucket header

- Persisted nested-bucket value begins with a 16-byte root page ID/sequence header and may contain an inline page.
- Root page ID zero denotes inline storage. Sequence is retained independently from record keys.

### Freelist

- Records free and pending page IDs so allocation reuses durable free space without live-page aliasing.
- Supports the pinned array encoding and hashmap encoding. A freelist page whose count field is `0xFFFF` stores the real count in the first payload element.
- No-freelist mode uses the sentinel page ID `u64::MAX` and requires reconstruction according to reference behavior.

## Runtime entities

### Database handle

- Owns or shares database state, file lock, mapping, metadata, freelist, writer state, and aggregate statistics.
- States: `Opening`, `Open`, `Closing`, `Closed`, `Failed`.
- Shared clones observe closed state; use after close returns `DatabaseNotOpen`.

### Transaction

- States: `ActiveReadOnly`, `ActiveWritable`, `Committing`, `Committed`, `RolledBack`, `Failed`.
- Read transactions observe one metadata generation and immutable mapped pages for their lifetime.
- Writable transactions are globally serialized. Commit is all-or-nothing; rollback and drop discard pending mutations and release writer state.

### Bucket

- A named namespace within a transaction. Top-level buckets belong to the root bucket; nested buckets belong to another bucket.
- Lifecycle: `Missing`, `Found`, `Created`, `Modified`, `Deleted`. Deletion removes descendants and pending pages safely.

### Record

- A unique non-empty key associated with one byte value in one bucket namespace.
- Limits: key length at most 32,768 bytes; value length at most `(1 << 31) - 2` bytes.
- Replacement preserves uniqueness and key order; deletion of an absent key is not an error.

### Cursor

- A transaction-bounded traversal position over records and nested-bucket namespaces.
- States: `Unpositioned`, `Positioned(entry)`, `BeforeStart`, `AfterEnd`, `Closed`.
- Movement uses deterministic first/last/next/previous/seek semantics. A nested bucket yields its key with no byte value. Delete is valid only for a positioned record in a writable transaction.

### Statistics

- Database, transaction, and bucket statistics are snapshots/copies, not live handles to internal counters.
- Counters never invalidate database state; statistics APIs are read-only.

## Required transitions

1. Open existing file: lock compatible access → read page size → validate metadata copies → select highest valid transaction ID → load freelist according to options → expose root namespace.
2. Create new file: acquire lock → initialize four-page minimum / two metadata pages and root namespace → sync according to selected options → return open database.
3. Read workflow: acquire read snapshot → expose records/cursors → release on completion/drop.
4. Write workflow: acquire writer → mutate in-memory nodes and freelist pending state → spill/rebalance/split → allocate/grow if needed (`alloc_size` threshold + `mmap_size` rounding) → write dirty pages/freelist in page order → sync data when not disabled → write alternate metadata → sync metadata when not disabled → run commit callbacks.
5. Recovery: reject unsafe files without mutation; when one metadata copy is valid, recover that generation without overwriting the other until a new successful commit.
6. Close: wait for active transaction completion according to reference behavior → release mapping/lock or mark closed if forced → subsequent use returns an error.

## Compatibility limits

- Maximum key length: `32 * 1024` bytes.
- Maximum value length: `(1 << 31) - 2` bytes.
- Maximum single allocation chunk used by commit write path follows the pinned `0x0FFFFFFF` page-alloc limit.
- Maximum mapping size follows the pinned platform limits: 2 GiB on 32-bit-supported hosts and 256 TiB on 64-bit hosts; this foundation only claims 64-bit little-endian platforms.

## Representation & ownership design (Rust-native, 2026-12-01)

Concrete internal model implementing the durable entities above with safe codecs and only the FR-045 mapping/arena unsafe allowlist at completion. Private (`pub(crate)`); not public API.

### Durable structs (plain value types, `#[repr(C)]`, little-endian)

| Struct | Size | Fields |
|---|---:|---|
| `PageHeader` | 16 | `id: u64`, `flags: u16`, `count: u16`, `overflow: u32` |
| `BranchElement` | 16 | `pos: u32`, `ksize: u32`, `pgid: u64` |
| `LeafElement` | 16 | `flags: u32`, `pos: u32`, `ksize: u32`, `vsize: u32` |
| `InBucket` | 16 | `root: u64`, `sequence: u64` |
| `Meta` | 64 | `magic/version/page_size/flags: u32`, `root: InBucket`, `freelist/pgid/txid/checksum: u64` |

Decoding contract: constructors/readers use only `u*::from_le_bytes` after explicit offset and length checks; encoders use `u*::to_le_bytes`. `PageHeader::parse(buf)` requires `len >= 16`; exactly one type flag. Element `key = base[pos .. pos+ksize]`, leaf `value = base[pos+ksize .. pos+ksize+vsize]`, all bounds-checked. Freelist overflow (`count == 0xFFFF`): real count is the first payload element value; IDs start after it. Meta checksum = FNV-1a 64 over metadata bytes `0..56`; no pointer/whole-struct casting.

### Runtime ownership (transaction arena)

- `RawTx` owns transaction-lifetime bytes in `byte_arena` and live B+tree nodes in `node_arena: NodeArena`; the bucket registry stores `RawBucket` state and exposes top-level buckets by path.
- `NodeArena` is a hand-written transaction-scoped generational slab (`Vec<NodeSlot>` plus a free list). It owns mutable `Node`s and issues `NodeId { index, generation }` handles; slot reuse invalidates stale handles without `unsafe`. External `slab`, `slotmap`, and `generational-arena` containers are deliberately deferred until a concrete lifetime, sharing, allocator-pressure, or maintenance need exists.
- `NodeData { is_leaf, pgid, inodes: Vec<Inode> }` is the owned spill payload; `Inode { flags: u32, pgid: u64, key: Vec<u8>, value: Vec<u8> }` is the owned ordered node entry. Live tree structure is stored through `NodeId` parent/child links, not a staging map.
- Public handles: `DB(Arc<RawDB>)`, `Tx<'tx>(Arc<RawTx>)`, `Bucket<'tx>`, `Cursor<'tx>` share lock-protected state → `Send + Sync` by construction; no `unsafe impl`, no raw pointers, no fabricated `&'tx`.
- Every committed read transaction owns a `MappingSnapshot(Arc<Mmap>)` captured at begin; returned keys/values are `&'tx [u8]` into that immutable snapshot. Writes stage owned `Vec<u8>` pages (`OwnedPage`) and copy-on-write at commit.

### Synchronization & lock ordering

`parking_lot` writer lock (no poisoning) + interior locks. Documented acquisition order: writer → trees → node_arena → meta → {freelist, dataref, file, stats}; dataref → file during remap. The mapping lock is held only to clone the current snapshot or atomically replace it; it is never held across tree traversal, unrelated I/O, or a transaction lifetime. Tree navigation uses only the `trees → node_arena` prefix. Lock ordering is tested (FR-032).

### Unsafe boundary

Completion requires pure-safe little-endian field decoding and an unsafe allowlist audit across library, tests, examples, and benches. `memmap2`/`fs4` are the mature platform boundaries; only documented writable-file mapping construction and transaction-arena lifetime branding may remain. Any future replacement boundary must prove supply-chain maturity, platform validation, and compatible ownership semantics, and must carry lifetime/alignment/bounds/truncation/remap/aliasing documentation with executable tests.

## Struct lifecycle management (FR-039, 2026-12-01)

Authoritative creation/sharing/mutation/teardown for public handles and raw internal structs. Public surface per `api-contract.md §1`; raw structs stay `pub(crate)` (FR-030).

### Public structs

| Struct | Kind | Create | Share | Mutate | Teardown |
|---|---|---|---|---|---|
| `DB` | handle | `DB::open`/`open_with` → `Arc<RawDB>` | `Clone` (Arc) | `&self` via locks | `close(self)` cooperative; last-clone Drop unmaps/unlocks |
| `Tx<'tx>` | handle | `db.begin`/`begin_writable` → `Arc<RawTx>` | `Clone`, lifetime-tagged | `&self` via locks | `commit(self)`/`rollback(self)`; Drop rolls back if active |
| `Bucket<'tx>` | handle | `tx.bucket`/`create_bucket` → Arc share + namespace | `Clone` | `&self` via tx locks | invalidated on tx end → `TxClosed` |
| `Cursor<'tx>` | handle | `bucket.cursor()` → Arc share + stack | `Clone` | `&self` | invalidated on tx end |
| `Entry<'tx>` | borrowed view | `cursor.first/next/seek` | `&'tx [u8]` | immutable | ends with tx |
| `Options` | value | `Options::default()` builder | `Clone` | builder `self -> Self` | dropped after open |
| `Stats`/`TxStats`/`BucketStats` | value | `stats()` snapshot | `Clone`/`Copy` | immutable snapshot | plain value |
| `Error`/`Result` | value | from failures | not `Clone` (io payload) | n/a | n/a |
| `FreelistType` | enum | `Options` | `Copy` | n/a | n/a |

### Raw internal structs (`pub(crate)`)

| Struct | Kind | Create | Share | Mutate | Teardown |
|---|---|---|---|---|---|
| `RawDB` | shared state + current mapping | `DB::open` | `Arc` | `parking_lot` locks | Drop unmap (`memmap2`) + unlock (`fs4`) |
| `RawTx` | shared state + mapping snapshot | `begin` clones `MappingSnapshot(Arc<Mmap>)` | `Arc` | locks | Drop rollback; release writer; drop snapshot |
| `PageHeader`/`BranchElement`/`LeafElement`/`InBucket`/`Meta` | durable value | decode fields from bytes with safe little-endian readers | borrowed immutable view | owned staged copy for write | borrow ends with tx/mmap |
| `OwnedPage` | staged write | `Vec<u8>` | owned by tx | mutable | freed on commit/rollback |
| `RawBucket`/`RawCursor` | live engine state | tx registry / cursor handle | `Arc` / transaction-bound stack | locks | dropped at tx end |
| `NodeArena`/`NodeSlot`/`NodeId`/`Node`/`Inode`/`NodeData` | live B+tree runtime | `node_arena` insertion / lazy page materialization | arena-owned transaction state | `&mut` under `node_arena` lock | arena cleared at tx end |
| `byte_arena` | stable bytes | `byte_alloc` | tx-owned | `&mut` under locks | dropped on tx end |
| `Freelist` (`Array`/`HashMap`) | page accounting | open/load | owned by `RawDB` | under writer lock | persisted/freed at commit |

**Sound-teardown invariants (tested)**: no leaked mapping or file lock after close/Drop; active `Tx` Drop rolls back; bucket/cursor use after tx end returns `TxClosed`; consuming commit/rollback compiles with live handles; read views never outlive `'tx`.

## Complete B+tree engine model (2026-12-02, `$speckit-plan`)

Supersedes the "ordered map staging" runtime model (which conflicted with Constitution IV). Reference: bbolt `node.go`/`cursor.go`/`bucket.go`. Public handles (`DB/Tx/Bucket/Cursor/Entry`) and durable structs are unchanged; only the transactional tree internals change.

### Runtime entities (live engine)

| Entity | Fields | Relationships | Owner / lifetime |
|---|---|---|---|
| `NodeArena` | `node_slots: Vec<NodeSlot>`, `free: Vec<usize>`, `len` | owns all `Node`s | tx (`RawTx`); dropped at tx end |
| `NodeId` | `index: u32`, `generation: u32` | generational handle into arena | `Copy`; stale handles fail to resolve |
| `Node` | `is_leaf: bool`, `pgid: PgId`, `key: Vec<u8>`, `parent_key: Vec<u8>`, `parent: Option<NodeId>`, `children: Vec<NodeId>`, `inodes: Vec<Inode>`, `unbalanced: bool`, `spilled: bool` | parent/children by `NodeId`; inodes ordered | arena slot; mutated under buckets mutex |
| `Inode` | `flags: u32`, `pgid: PgId`, `key: Vec<u8>`, `value: Vec<u8>` | leaf record or branch child pointer | owned by `Node` |
| `RawBucket` | `root: PgId`, `root_node: Option<NodeId>`, `nodes: HashMap<PgId, NodeId>`, `inline_page: Option<...>`, `sequence: u64` | lazy node cache; nested buckets are child sub-trees | tx; invalidated at tx end |
| `RawCursor` | `bucket`, `stack: Vec<ElemRef>` | `ElemRef { node: NodeId, index: usize }` | tx; reposition after mutation |
| `RawTx` | `mapping_snapshot: Option<MappingSnapshot>`, `byte_arena`, `node_arena: Mutex<NodeArena>`, trees registry, `meta`, writable-state guard, pins, stats | owns one immutable mapping snapshot, write-path stable bytes/live nodes, and bucket caches | `Arc`; drop-rollback; old snapshot dropped last |

### State transitions (node lifecycle)

1. **Materialize**: `bucket.node(pgid, parent)` → if cached return `NodeId`; else read page → `Node` in arena, link parent/child, cache `pgid→NodeId` (lazy, O(touched)).
2. **Mutate**: `node.put` inserts/replaces an inode; `node.del` removes and sets `unbalanced`.
3. **Split**: `node.split(page_size)` → `split_two`/`split_index` (threshold = pageSize×FillPercent, MinKeysPerPage=2); creates parent branch if root; applies to branch and leaf.
4. **Rebalance**: `node.rebalance` merges underfilled node with sibling, reparents children, collapses single-child root branch, propagates to parent.
5. **Spill**: `node.spill` (dirty-tracked) → children first → split → free old pgid (pending) → allocate → write page → insert into parent inodes → propagate new root; inline small buckets into parent value.
6. **Dereference/free**: tx end drops arena nodes; spilled old pages released by freelist pins model.

### Validation rules

- Branch inodes point to child pages (`pgid`); leaf inodes carry records or bucket headers (`BUCKET_LEAF_FLAG`).
- `MinKeysPerPage = 2`; FillPercent default 0.5 (clamp 0.1..1.0); root may have fewer. FR-066a (CD-10, Phase 42): the Rust port stores the value on the per-bucket transaction state as `f64` (`Bucket::fill_percent`/`set_fill_percent`) and computes both thresholds in `f64` exactly like Go.
- Tree depth is fanout-bounded (≈ log_fanout N), not fixed depth-2.
- Cursor stack frames reference live nodes; mutation invalidates position (reposition required).
- All node links are `NodeId` (no raw pointers/cycles/shared cells) — FR-031 invariants.

### Synchronization

Arena allocation and node mutation are serialized by their mutexes after `trees`. Writable transactions own their writer-state guard, so `RawDB`/`RawTx` derive thread traits without unsafe opt-outs. Lock order: writer → trees → node_arena → meta → {freelist, dataref, file, stats}. Read transactions clone their `MappingSnapshot(Arc<Mmap>)` under a short dataref lock at begin; writer remap briefly swaps the current snapshot and never waits for an old read transaction. See “Zero-copy mapping generation model” below.

## Zero-copy mapping generation model (FR-033/FR-043–FR-046, 2026-12-06)

### Entities

| Entity | State / fields | Owner | Invariant |
|---|---|---|---|
| `MappingSnapshot` | immutable `Arc<Mmap>` plus mapped length/page bounds | one `RawTx` (cloned) or `RawDB` (current) | bytes never mutate; all page accesses bounds-check against this snapshot |
| `RawDB.current_mapping` | current committed mapping snapshot | shared DB state | replaced only after a successful commit publication; short lock, never held across I/O |
| `RawTx.mapping_snapshot` | generation observed at begin | one read transaction | remains unchanged even if current mapping advances |
| `MappedBranchElement` / `MappedLeafElement` | decoded in-place byte ranges | read cursor | borrow `'tx` from snapshot; no owned key/value copy |
| `Node` / `Inode` / `NodeData` | mutable write-path state | writable transaction | created only for touched paths; spilled through COW |

### Transitions

1. **Open**: lock file → validate metadata → create mandatory mapping → store current snapshot; any failure closes resources and returns an actionable error.
2. **Begin read**: briefly lock current mapping → clone `Arc` into `RawTx.mapping_snapshot` → use it for all page/record views. No later remap changes this snapshot.
3. **Read access**: decode header/branch/leaf ranges from the snapshot with checked bounds; return keys/values as `&'tx [u8]`. No record-byte copy or allocation per visited record.
4. **Begin write**: acquire serialized writer; write-path page reads may use the current snapshot but mutable tree state is owned.
5. **Commit success**: rebalance/spill → write pages/freelist → build replacement mapping → publish metadata → atomically swap `current_mapping` → release writer. Old readers keep old `Arc`. Building before metadata publication means mapping failure cannot strand a new metadata generation.
6. **Commit remap failure**: roll back transactional metadata/freelist changes and release writer; do not publish new metadata or replace current mapping; old readers remain valid.
7. **Teardown**: dropping the last read-transaction/handle owner drops its snapshot (`RawTx::close` marks the transaction closed but keeps `mapping_snapshot` alive for `'tx` borrows); mapping memory releases when the last owner drops. Close releases DB resources only after cooperative close semantics.

### Validation

- A read transaction spanning growth/remap observes only pages covered by its snapshot; a page ID outside it is `Invalid`, never an out-of-bounds read.
- Failed open leaves no database handle; failed remap leaves the previous mapping generation and selected metadata unchanged.
- Old-reader key/value/cursor views match the pre-commit snapshot after concurrent writers complete.
- Old mapping storage is released when the last transaction/handle owner drops its `Arc<MappingSnapshot>` (not earlier at `RawTx::close`, because stale handles may still borrow `'tx` slices); `old_mapping_generation_drops_with_last_transaction_owner` proves the previous generation survives a replacement commit only while that owner lives and is unmapped after the last owner drops.
- No crate-owned `unsafe` appears in any target; malformed pages return errors without panic.

## ElemRef lifecycle (cursor stack frames)

`ElemRef` (`src/cursor.rs`) is a cursor stack frame that represents one level
of the B+tree descent. It has two variants:

```rust
pub(crate) enum ElemRef<'tx> {
    Node { node: NodeId, index: usize },
    Mapped { page: MappedPage<'tx>, index: usize },
}
```

### Lifecycle

1. **Creation**: Cursor movement (`first`/`last`/`next`/`prev`) pushes `ElemRef`
   frames onto the stack. Writable cursors push `ElemRef::Node` (arena-backed);
   read-only cursors push `ElemRef::Mapped` (page-backed).
2. **Usage**: The cursor reads the element at `index` from the node or page.
   Nested bucket entries have `value = None`.
3. **Lifetime**: `ElemRef::Mapped` borrows from the transaction's
   `MappingSnapshot` for `'tx`. `ElemRef::Node` borrows the arena via `NodeId`.
4. **Clearing**: Transaction close does not clear the cursor stack.
   `RawTx::close` only marks the shared transaction closed; stale cursor
   operations fail closed (`TxClosed` on `delete`, `None` from
   `Option`-returning movement methods). The stack is replaced only by cursor
   movement or `Clone`.

### Invariants

- Cursor stack is `None` (uninitialized) or `Some(Vec<ElemRef>)`.
- `ElemRef::Node` references a live `NodeId` in the arena.
- `ElemRef::Mapped` references a valid page in the transaction's snapshot.
- Cursor clone copies the stack.

### Verification

`tests/cursor_contract.rs`, `fuzz/fuzz_targets/cursor_order.rs`.

## SpillSink seam (commit spill boundary)

The `SpillSink` trait (`src/node.rs`) abstracts the commit operations required
by `NodeArena::spill`. The tree layer remains independent of transaction/storage
state.

```rust
pub(crate) trait SpillSink {
    fn allocate(&mut self, count: usize) -> PgId;
    fn write(&mut self, pgid: PgId, data: &NodeData) -> Result<()>;
    fn free(&mut self, pgid: PgId);
}
```

### Implementation

`TxSpillSink` (`src/tx.rs`) wraps `RawTx` and `Meta`, delegating to
`RawTx::alloc`, `RawTx::write_node_timed`, and `Freelist::free`.

### Historical note

Earlier drafts referenced a `Backend` seam. The actual implementation uses
`SpillSink` for the commit spill boundary. There is no separate `Backend` trait
in the current codebase.

## Historical and superseded types

The following types were referenced in earlier design documents but do not exist
in the current implementation:

- **`BucketStage`**: Superseded by `RawBucket` with lazy node cache
  (`root_node`, `nodes`, `inline_page`).
- **`OwnedNode`**: Superseded by arena-owned `Node` with `NodeId` handles.
- **`OwnedInode`**: Superseded by `Inode` (value type) owned by `Node::inodes`.
- **`Backend` trait**: Superseded by `SpillSink` trait for commit spill.

These names may appear in historical design discussions or early drafts. The
current implementation uses the names documented above.

## Industrial verification and example model (FR-057–FR-061, 2026-12-06)

### Entities

| Entity | Key fields / state | Owner | Invariants |
|---|---|---|---|
| Package identity | `package.name = boltdb-rs`, `library.name = boltdb`, repository directory unchanged | Cargo manifest / public docs | dependency declaration and import path are separately stable; no supported `boltdb_rs` surface |
| ConversionLedgerRow | id, kind, pinned reference, contracts, inputs, Rust artifacts, coverage class, comparator, verification, provenance | `verify/evidence/conversion-ledger.json` | unique id; pinned bbolt revision; no in-scope unmapped row; direct/grouped example rows name one Go source each |
| VerificationDataset | deterministic seed, operations/fixture, options, expected outcome/error/invariants, SHA-256 | `verify/evidence/datasets/*.json` | regeneration is deterministic; timing is metadata/baseline only, never cross-language correctness |
| ComparatorRule | id, mode (`file-bytes`, `semantic-event`, `error-kind`), schema, normalization rules | `verify/evidence/schemas/*.json` | mode and schema are explicit; comparison cannot silently default |
| VerificationReport | bundle hashes, tool versions, row statuses, expected/actual evidence, failure reproduction, final verdict | generated `verification-report.json` | release only when every in-scope row passes or cites FR-010; failures retain reproducible evidence |
| ExternalVerificationBundle | pinned revisions, manifest, datasets, schemas, commands, ledger links, report | `verify/evidence/` | user can run both implementations without reading source; all command inputs/version requirements are visible |
| DirectUsageExample | Go entry, Rust file, public imports, deterministic temp data, expected output/assertions, ledger id, latest run | `examples/*.rs` | one direct target per in-scope Go example; ten direct targets exist; no private API or `boltdb_rs` import |
| GroupedUsageExample | related Go cluster, Rust file, combined workflow, ledger links, latest run | `examples/grouped_*.rs` | covers related clusters; supplemental only; never removes/replaces a direct mapping |
| LLMProvenance | artifact, origin, model/tool/version, task/prompt digest, reviewer/date, evidence links | ledger row / provenance schema | materially model-assisted work is identified; no acceptance without completed evidence and human review |

### States and transitions

1. **Inventory**: parse pinned bbolt entry points, datasets, workflows, and module boundaries; seed from parity matrix.
2. **Map**: assign each inventory row to direct Rust evidence, broad represented evidence, benchmark-derived data, or FR-010 exclusion; name comparator and artifacts.
3. **Generate**: build deterministic fixtures/datasets from seeds; record hashes and expected result schemas.
4. **Execute**: run Rust dynamic/property/bounded/DST/formal owners and pinned Go harness; capture outputs and resource state.
5. **Compare**: classify byte, semantic-event, and error-kind comparisons; emit row pass/fail with normalized evidence.
6. **Audit**: validate schema, uniqueness, artifact existence, provenance, Cargo/example identity, and absence of stale `latest = pending`.
7. **Publish**: produce external bundle/report; a release verdict passes only when all release rows are green, exclusions are explicit, and failure evidence is reproducible.
8. **Evolve**: any contract, source revision, dataset, proof, or generated artifact change resets affected rows to pending and requires re-execution/review.

### Validation rules

- No Go behavior row may use an unnamed comparator or rely on “looks equivalent.”
- Direct examples are public deliverables; tests are additional evidence, not substitutes.
- Grouped examples must identify every related source row they combine.
- Broad representation must enumerate all represented contracts, not merely a source filename.
- LLM-assisted status cannot bypass or reduce any FR-047–FR-055 gate.
- Package display/library identity checks must distinguish Cargo dependency name from Rust import path.

## Kani harness model (FR-062, 2026-12-06)

### Entities

| Entity | Key fields / state | Owner | Invariants |
|---|---|---|---|
| KaniHarness | feature, canonical path, mounted module, proof names, requirements, bounded scope, owner, status | `verify/formal/kani/<feature>.rs` | one canonical path per feature; at least one named `#[kani::proof]`; proof names unique; file registered in the manifest |
| KaniManifest | schema version, ordered harness rows | `verify/formal/kani/harnesses.json` | every row names a unique feature/path/proof set; no unregistered harness file; no retired row remains; every row names an FR and bounded scope |
| KaniToolchainPin | Kani version, CBMC version, Rust toolchain | `verify/formal/kani.json` | release gate matches all pinned versions; ordinary library builds do not require the toolchain |
| NonKaniFeatureMapping | feature/behavior, reason Kani is unsuitable, owning layer (Verus/TLA+/fuzz/DST/integration), artifact | plan/data-model/contracts | every Kani-ineligible FR-047 row has an explicit owner; no stubbed proof is used as coverage |
| KaniInventory | union of manifest rows and non-Kani mappings | manifest + plan | 100% of Kani-eligible feature behaviors have a harness; 100% of non-Kani features have an explicit mapping |

### States and transitions

1. **Inventory**: derive Kani-eligible behaviors from FR-047/FR-048/FR-062 and the production codec/arena surfaces.
2. **Register**: add a manifest row with feature/path/module/proofs/requirements/bounds before or with the harness.
3. **Mount**: add the `#[path]` module under `#[cfg(kani)]` in `src/lib.rs`.
4. **Prove**: write the bounded proof and run it locally.
5. **Contract**: `tests/verification_contract.rs` validates manifest/file/proof equality and rejects orphans or duplicates.
6. **Gate**: the release/integrated runner verifies the pinned toolchain and runs all registered harnesses.
7. **Retire**: remove the harness, its manifest row, the `#[path]` mount, and any documentation reference in one slice.
8. **Drift response**: an unregistered proof, a file missing from disk, a stale proof name, or a version mismatch resets release acceptance to blocked.

### Validation rules

- `verify/formal/kani/` is the only Kani harness location; `verify/formal/src/` is Verus-only.
- A separate `samples/` tree is prohibited; the feature harness is the sample.
- Manifest proof sets MUST equal the `#[kani::proof]` names discovered in the file.
- No hardcoded total proof count may be used as coverage evidence.
- Non-Kani features MUST name their owning layer and executable artifact; “Kani can’t do it” without an owner is invalid.
- The release gate MUST fail when Kani is absent or mismatched; a local skip is not release evidence.

## Remediation model (2026-12-14, `$speckit-plan`)

Covers the 2026-12-14 engineering review findings (ERF-001–ERF-023): merge/survivor/page-freeing mechanics (ERF-001–ERF-004, ERF-011), cursor boundaries (ERF-005, ERF-006), bucket namespace (ERF-007), commit order and reader pin (ERF-008, ERF-009), replay/differential records (ERF-015), TLA+ defect names (ERF-012), page-graph report (ERF-004, ERF-016), and the release-hook, slot-tracking, and constants entities (ERF-019–ERF-022). Public handles, durable structs, and the file format are unchanged. The node, cursor, bucket-namespace, buffer/type-alias, and commit-order rules below supersede the corresponding rows of the 2026-12-02 model where they differ. Items marked **ED3**/**ED9**/**ED10** apply under the owner-confirmed decisions of 2026-12-14.

### Entities

| Entity | Fields (change only) | Relationships | Owner / lifetime |
|---|---|---|---|
| `Node` (ED3) | `key: Vec<u8>` is the separator this node occupies in its parent (equals the first inode key in reference-written files); `parent_key` is removed; `children` is spill tracking only, sorted by key before spill | parent by `NodeId`; children resolved through parent `inodes[i].pgid` | arena slot |
| `NodeSource` (ED3, ERF-023) | `materialize(parent, pgid) -> Option<NodeId>` (verifies `arena.contains(id)` before returning a cached handle) and `evict(pgid)` (deletes released/collapsed pages from `RawBucket.nodes`) | implemented by `RawTx` (node cache, then mapping snapshot) | borrowed by one arena operation |
| `ElemRef` | `Node { node, index }` or `Mapped { page, index }` with `is_leaf`, `count`, `child(i)`, `leaf(i)` | one cursor stack frame; both variants follow one algorithm | cursor |
| `RawTx` pin state | `pin: Option<TxId>` registered in the same critical section as the snapshot | snapshot and pin become atomic relative to pending release | `RawTx::load`, `close` |
| `RawDB` meta slot state (ERF-020) | `meta0`, `meta1` hold both decoded disk slots at open; `active_meta_slot: AtomicU8` tracks the selected physical slot (`0` or `1`) | commit always writes the non-active physical slot (`active ^ 1`), preserving parity-free recovery and backup slots | `RawDB` |
| `common::types` aliases & constants (ED9, ED10) | `PageBuf = bytes::BytesMut` (backs `OwnedPage`), `SharedBytes = bytes::Bytes` (backs immutable `RawBucket::inline_page`), `Byte = u8`, `Key`/`Value = Vec<Byte>`; owns all cross-module format/engine constants (Shape A) | public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` re-exported via `bucket`/`lib`; codec-private `*_OFFSET` stay local to `common/{page,meta,bucket}.rs` | crate-internal `src/common/types.rs` |
| Replay operation | `kind`, `path`, `key`, `value`, `sequence` (JSON line) | consumed in order by the Rust driver and the reference `replay` mode | test only |
| Replay step record | `step`, `kind`, `outcome` (`ok` with `key`, `value`, `view`, or `error` with the variant name) | one per operation; a snapshot record follows each commit | test only |
| Page-graph report | `references: Vec<(pgid, referrer)>`, `reachable`, `free`, `violations: Vec<String>` | built from a file image by the independent checker | test only |

### State transitions

1. **Materialize & Evict (ED3, ERF-023)**: `NodeSource::materialize(parent, pgid)` checks `RawBucket.nodes` AND `arena.contains(id)` before returning a cached `NodeId`; otherwise it reads the page into the arena with `key` = the parent inode's key, links the parent, and registers `(pgid, id)`. `NodeSource::evict(pgid)` removes released or collapsed pages from `RawBucket.nodes` so stale `NodeId`s cannot be returned.
2. **Structural operations (ED3, ERF-023)** — the only code that marks survivors for rewrite: `merge_into(left, right)` moves `right.inodes` and materialized children to `left`, marks `left`, evicts `right.pgid`, and returns `right`'s page; `remove_node(node)` unlinks it from its parent, deletes the parent separator, marks the parent, evicts `node.pgid`, and returns the page; `collapse_root(root, source)` materializes the lone remaining child through `NodeSource` if untouched, adopts its inodes and children, marks `root`, evicts `child.pgid`, and returns `child`'s page; `split_node(node)` divides the inodes at the reference index, marks both halves and the parent, and creates no parent separator.
3. **Rebalance (ED3)**: `unbalanced` and below `page_size × fill / 2` entries or at the minimum key count → empty node takes path 2; otherwise merge with the key-adjacent sibling (`childIndex == 0` selects the next sibling, else the previous); a root with one child takes path 2; repeat on the parent.
4. **Spill (ED3)**: children first → split → for each part: free the old page to `pending`, allocate, write, then insert or replace the parent separator with the page id → a new root is spilled last. No separator with page id 0 exists at any point.
5. **Cursor**: `search` sets frame indices down to a leaf; `First`/`Last` descend to an edge and continue with `next`/`prev` when that leaf is empty; `Seek` continues with `next` when the leaf index equals the count; `next`/`prev` skip empty leaves and keep the edge position when exhausted; `delete` removes the positioned record and leaves the stack in place.
6. **Bucket delete**: the subtree's pages go to `pending[txid]` from the live state at delete time (materialized nodes give their old page, unmaterialized pages give themselves and their children, nested headers give their subtree); the header inode is removed from the parent leaf; the namespace and its descendants leave the registry.
7. **Bucket move**: validated first (source exists, destination free or same kind, destination is not the moved bucket or one of its descendants), then the header inode moves from the source leaf to the destination leaf; no page changes owner; registry paths are rewritten.
8. **Commit order (ERF-008, ERF-020)**: data and freelist pages written → data sync (unless `no_sync`) → mapping replacement if grown (growth sync routed through `sync_file()` with `Ordering::Acquire`) → non-active metadata slot written → metadata sync → `publish_datasz` + mapping swap + `active_meta_slot` flip. A failure before or during the metadata write restores the freelist snapshot and leaves `datasz` and the active metadata slot untouched.
9. **Reader begin**: under the mapping read lock: clone the snapshot, read the metadata, register the pin; on any failure unregister before releasing the lock.

### Validation rules

- A parent inode's key equals its child's first inode key after every spill (reference separator convention); a parent inode never holds page id 0.
- A page removed from the live tree appears in exactly one `pending` entry and nowhere else; after commit, the free set equals the pages unreachable from the published root (checked by the page-graph checker and the reference consistency check).
- A cursor in a writable transaction sees every record of its transaction's view regardless of earlier deletes in that transaction.
- A read transaction's pin txid equals its snapshot's txid, established before any page release can observe the snapshot.
- A committed file contains no page referenced twice, no page both reachable and free, and strictly ordered keys in every node.
- A replay step is equal when its kind, outcome class, key, value, and view match; error classes follow `api-contract.md §8`. Two steps are excluded by name (cursor `delete` then `next`; move into a descendant).

### Synchronization

Unchanged lock order. The reader-begin critical section uses the existing mapping read lock; it adds no lock and is held only for the snapshot clone, the metadata copy, and the pin registration.

## Documentation-comment model (FR-063/SC-033, 2026-12-15, `$speckit-plan`)

### Entities

| Entity | Key fields / state | Owner | Invariants |
|---|---|---|---|
| ProductionSourceFile | path under `src/`, included/excluded flag, exclusion reason | repository source tree | included unless `src/testing.rs`, `src/formal_pin.rs`, or an item/field guarded only by `#[cfg(test)]`; tests/examples/benches/fuzz/formal helpers are outside scope |
| ItemClass | exported public item, struct, struct field, or excluded helper/trait-impl/macro-generated item | `contracts/documentation-coverage.md` | every production struct and every field is required regardless of visibility; exported public items are derived from `src/lib.rs` `pub use` definitions and inherent public methods on exported types |
| DocumentedItem | path, line, kind, name, visibility/export status, attached doc state (`documented`/`missing`) | source declaration | required items must have a directly attached non-empty outer doc form (`///`, `/** ... */`, or `#[doc = "..."]`); ordinary `//` comments, empty docs, and `#[doc(hidden)]` do not count |
| DocumentationAuditRun | root, scanned files, required item count, missing items, diagnostics, exit status | `scripts/check-doc-comments.sh` | sorts source paths; skips only the contract exclusions; rejects missing items with `path:line: missing documentation for <kind> <name>`; no allowlist or count pin can bypass it |
| DocumentationGate | audit script, fixture/repository test, CI `lint` wiring, independent rustdoc warning gate | `tests/documentation_contract.rs`, `tests/verification_contract.rs`, `.github/workflows/ci.yml` | audit fails CI on any missing required comment; the `doc` job with `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps` remains independently green and unchanged |

### States and transitions

1. **Scan**: enumerate production `src/**/*.rs` files and skip the contract exclusions.
2. **Classify**: identify structs (all visibilities), all named/tuple fields, and exported public API items (including exported enum variants and public inherent methods); classify non-exported crate-private functions/constants/type aliases and standard-trait impl methods as excluded.
3. **Evaluate**: attach the preceding attribute/comment block to each item and mark it `documented` only when a non-empty accepted doc form is present.
4. **Report**: exit `0` with the audited item summary when `missing` is empty; otherwise exit nonzero with one diagnostic per missing item.
5. **Drift response**: any missing required comment, false-negative suppression, or removal of the CI/rustdoc wiring blocks acceptance; adding a comment moves the item to `documented` without changing any signature or behavior.

### Validation rules

- Every production struct under `src/` is required regardless of visibility; every named and tuple field is required, including `pub(crate)` and private fields.
- Exported public API items cover purpose plus observable behavior, errors, and transaction/lifetime/ownership/thread constraints where applicable; structs and fields cover role, invariants, units, and ownership/lifetime where applicable.
- `src/testing.rs`, `src/formal_pin.rs`, `#[cfg(test)]` blocks/items/fields, tests, examples, benches, fuzz targets, and formal-helper crates are excluded from the audit.
- `bitflags!` struct declarations are in scope for the type-level comment; generated `bits` and flag-associated constants are not struct fields.
- No item-count baseline is pinned; a planning inventory is not acceptance evidence.
- No public API signature, behavior, or on-disk format changes are part of this feature.

## Convergence and release-readiness model (CER-001–CER-012, 2026-12-15, `$speckit-plan`)

### Entities

| Entity | Fields | Owner | Role |
|---|---|---|---|
| `RawDB.meta_lock` | `RwLock<()>` (parking_lot) | `src/db.rs` | bbolt `metalock` equivalent: excludes the writer's pending-page release from a reader's snapshot→pin window (CD-1). Not a data container; the guard is the state. |
| Reader-begin state | `Idle → MetaLocked → SnapshotTaken → MetaRead → Pinned → Active` | `RawDB::begin_read`, `RawTx::load` | Transition `SnapshotTaken → Pinned` happens under the `meta_lock` read guard; `Pinned` registers `txid` in the freelist's `readonly_txids`. |
| Writer-begin state | `Idle → WriterLocked → MetaLocked → PendingReleased → Loaded` | `tx::load_writable` | `PendingReleased` (`freelist.release_pending_pages`) happens under the `meta_lock` write guard; the guard drops when `RawTx::load` returns. |
| `BucketStats` source | per page: `Committed(pgid)` \| `Materialized(NodeId)` \| `Inline(page bytes)` | `RawTx::bucket_stats` | `Committed` pages are measured from the mapping snapshot (used bytes, overflow, depth) like `Bucket.forEachPage`; `Materialized` pages substitute the node's `NodeData` numbers (writable-transaction staged deviation); `Inline` keeps `inline_bucket_n`/`inline_bucket_inuse` (CD-2). |
| `MutationEvidence` | `schema_version`, `generated_date`, `tool{cargo_mutants, rustc}`, `scope[]`, `budget{named_ratio, overall_ratio}`, `summary{total, caught, missed, timeout, unviable}`, `named{functions[], caught, total, ratio}`, `overall{caught, total, ratio}`, `missed[]{file, function, name, line}`, `mode: baseline\|enforced` | `verify/evidence/mutation/last-run.json` | Scheduled mutation run result; `baseline` is written by the first run, `enforced` by every later one and fails below budget (CD-5). |
| `PackageManifest` | `[package]` metadata keys + `include[]` | `Cargo.toml` | crates.io identity and the packaged file allow-list; the contract test pins both (CD-6). |

### States and transitions

```text
reader begin   : Idle ──meta_lock.read──► MetaLocked ──mapping.read──► SnapshotTaken
                 ──meta()──► MetaRead ──fl.lock(add_readonly_txid)──► Pinned ──drop meta_lock──► Active
writer begin   : Idle ──rwlock──► WriterLocked ──meta_lock.write──► MetaLocked
                 ──release_pending_pages──► PendingReleased ──RawTx::load──► Loaded ──drop meta_lock──► Active
stats per page : root==0 → Inline ; pgid ∈ nodes cache → Materialized ; else → Committed (page walk)
evidence       : Absent → baseline(first run) → enforced ; Recorded(clean) ✓ | Recorded(dirty tree at HEAD) ✗
```

### Validation rules

- `meta_lock` is never taken while holding `current_mapping`, a meta-slot lock, or the freelist lock; the writer lock precedes it; `publish_meta_with_mapping` and `close` never take it.
- A reader in `SnapshotTaken`/`MetaRead` blocks `PendingReleased`; a reader in `Active` is visible to `release_pending_pages` through `readonly_txids`.
- `BucketStats` on a read transaction equals the reference on identical bytes; `leaf_alloc = (leaf_page_n + leaf_overflow_n) × page_size`, `branch_alloc` likewise; `depth = local depth + max child depth`.
- `MutationEvidence.mode == enforced` requires `named.ratio ≥ 0.90` and `overall.ratio ≥ 0.85`; `missed[]` is bounded to 200 rows.
- `PackageManifest` requires `description`, `license`, `repository`, `documentation`, `readme`, `keywords` (≤ 5), `categories`, and `include`; `cargo package --list` emits no path outside `include`.

### Synchronization

- Lock order (`docs/arch.md` §7a): `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist`. Readers and the writer-begin path share the order; no cycle exists because no path acquires `meta_lock` while holding a later lock.
- The page walk reads only the transaction's `MappingSnapshot`; materialized pages are read under the `node_arena` lock as today.

## Logging, file-opening, and parity-port model (FR-067/FR-068, 2026-12-18, `$speckit-plan`)

### Entities

- **`Logger`** (public trait, `Send + Sync`): six required methods taking `fmt::Arguments<'_>` (`debug`, `error`, `info`, `warning`, `fatal`, `panic`), six defaulted `*f` aliases, and `is_discard() -> bool` (default `false`). No state.
- **`DefaultLogger`** (public struct): `writer: Mutex<Box<dyn Write + Send>>` (stderr by default), `timestamps: AtomicBool` (UTC `YYYY/MM/DD HH:MM:SS ` prefix), `debug_enabled: AtomicBool` (debug lines off by default). Lines are `LEVEL: message\n`; `fatal`/`fatalf` exit with status 1 after writing; `panic`/`panicf` panic with the message after writing.
- **`DiscardLogger`** (crate-private singleton): `is_discard() == true`; writes nothing; returned by `DB::logger()` when no logger is installed.
- **`Level`** (crate-private enum): `Debug`, `Info`, `Warning`, `Error` — the only levels the engine emits.
- **`Options.logger: Option<Arc<dyn Logger>>`**, **`RawDB.logger: Option<Arc<dyn Logger>>`**, **`Options.open_file: Option<OpenFileHook>`** (`Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>`), **`open_flags::{O_RDONLY, O_RDWR, O_CREAT}`** (Go `syscall` values per host).
- **Transaction write flag**: `write_flag: i32` on the transaction state (default 0); read by `write_to`/`copy_file`.
- **Parity ports (FR-068)**: `examples/bbolt.rs` (stateless command parser over public `DB`), `boltdb::surgery` (feature-gated; operates on raw pages of a file opened for exclusive writing), `tests/common/powerfailure.rs::FaultyFile` (test-only `File` wrapper with a `Schedule`), debug fault hooks (`cfg(any(test, debug_assertions))`).

### States and transitions

```
diagnostic dispatch (one helper, src/logger.rs):
  logger installed (is_discard() == false) ──► logger.<level>(args)          facade silent
  logger unset     (is_discard() == true)  ──► log::log!(target: "boltdb", …)  silent until a backend exists
  engine never calls fatal/panic

write_to copy path:
  write_flag == 0    ──► pinned snapshot read (unchanged bytes)
  write_flag != 0    ──► open_file(path, O_RDONLY | flag, 0) → stream data pages (page-aligned buffer)

power-loss harness:
  schedule armed ──► writes forwarded/dropped/shortened/errored per stage ──► schedule released ──► reopen without hook
```

### Validation rules

- Installing a logger changes no durable byte; the default build emits nothing without a backend.
- `fatal`/`panic` are user-invoked only; `scripts/check-panic-allowlist.sh` carries one audited entry (`DefaultLogger::panic`).
- `open_file` receives `O_RDWR | O_CREAT` (writable) or `O_RDONLY` (read-only) and `Options::mode`; the lock is still taken on the returned file; unset keeps the `OpenOptions` path byte-identical.
- Every surgery product must pass the Go `check`; every power-loss schedule must leave a committed, `check`-clean generation; the matrix has 282 mapped / 0 excluded rows.

### Synchronization

- `Logger: Send + Sync`; `DefaultLogger` serializes lines behind the writer mutex and reads its flags with `AtomicBool`; the `log` facade is process-global, so facade tests live in their own test binary with a once-installed capture.
- `FaultyFile` is `Send + Sync` and deterministic (schedule index, no clocks); debug hooks are reset after each test.

## Cross-references

- [`hidden-state-inventory.md`](hidden-state-inventory.md) — FR-047/SC-021
  hidden-state and transition inventory.
- [`docs/arch.md`](../../../docs/arch.md) — internal architecture and module
  ownership.
- [`contracts/file-format.md`](contracts/file-format.md) — normative durable
  byte layout.
