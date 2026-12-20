# Internal B+tree Engine Contract

**Status**: design (updated 2026-12-06, `$speckit-plan`). Internal (`pub(crate)`) contract for the live engine that satisfies Constitution IV. The **public** contract is unchanged (`api-contract.md`); the durable byte contract is unchanged (`file-format.md`). Reference: etcd-io/bbolt `node.go`/`cursor.go`/`bucket.go`/`tx.go` @ `0d51685`. **2026-12-14 remediation**: the rules marked *remediation* are required by `spec.md §Engineering Review Findings` under either shape of ED3 and either alternative of ED4; the reference-port shape is the ED3 decision the owner confirmed on 2026-12-14.

## Naming taxonomy

Canonical names are: public bare handles (`DB`/`Tx`/`Bucket`/`Cursor`), private shared state (`RawDB`/`RawTx`/`RawBucket`/`RawCursor`), live tree types (`NodeArena`/`NodeId`/`Node`/`Inode`), cursor stack frames (`ElemRef`), page codecs (`Page`/`OwnedPage`/`BranchPageElement`/`LeafPageElement`/`InBucket`/`Meta`), staging (`*Stage`), and spill payloads (`NodeData`). `RawTx` uses `byte_arena` for transaction-lifetime byte slices and `node_arena` for the live `NodeArena`. New types MUST NOT use `*Inner`, `*Impl`, generic unqualified `*Tree` wrappers, `RawPage`, `RawNode`, `NodeEntry`, `NodeItem`, `NodeElem`, or `BTreeArena`; preserve bbolt names `Inode`, `InBucket`, and `ElemRef`.

## Mechanics constants

- FR-066a (CD-10, Phase 42 T361): the fill percent is per bucket (`RawBucket::fill_percent: f64`, default 0.5, clamp at use) and both thresholds are computed in `f64` like Go; `Bucket::fill_percent` / `Bucket::set_fill_percent` are public.
- `DEFAULT_FILL_PERCENT` is `0.5` (owned by `src/common/types.rs` under ED10 Shape A); internal fill percentages passed to `NodeArena::split`/`rebalance` are clamped to `MIN_FILL_PERCENT..=MAX_FILL_PERCENT` (`0.1..=1.0`). `Bucket.FillPercent` is provided (`Bucket::fill_percent` / `Bucket::set_fill_percent`); `src/tx.rs` uses the per-path value with `DEFAULT_FILL_PERCENT` as the default/fallback.
- `MIN_KEYS_PER_PAGE` is `2`; a node with at most `MIN_KEYS_PER_PAGE × 2` entries is never split, leaves and branches alike (*remediation*, ERF-011); a root may contain fewer keys after collapse.
- The nominal split threshold is `page_size * fill_percent`; node size uses one branch/leaf element header per inode plus its key/value payload.
- Branch inodes store child page IDs and traverse children; leaf inodes store record or inline-bucket values and are the only namespace materialization leaves.
- A parent separator is inserted or replaced only after the child page exists; a branch inode never holds page id 0 (*remediation*, ERF-003).
- Only dirty nodes are rewritten during spill. Structural changes — merge, removal, root collapse, split — mark their surviving nodes for rewrite inside the arena; callers never set the flag for them (*remediation*, ERF-002).
- The rebalance threshold is `page_size × fill_percent / REBALANCE_THRESHOLD_DIVISOR` (`2.0`) using the clamped fill percent passed into `rebalance` (`DEFAULT_FILL_PERCENT` from `src/tx.rs`), the same parameter that drives the split threshold (*remediation*, ERF-011).

## NodeArena / NodeId

```rust
pub(crate) struct NodeArena { /* Vec<NodeSlot>, free list, len */ }
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) struct NodeId { index: u32, generation: u32 }

impl NodeArena {
    fn insert(&mut self, node: Node) -> NodeId;
    fn get(&self, id: NodeId) -> Option<&Node>;        // stale generation -> None
    fn get_mut(&mut self, id: NodeId) -> Option<&mut Node>;
    fn remove(&mut self, id: NodeId) -> Option<Node>;  // bumps generation
}
```

Invariant: a removed/reused slot invalidates prior `NodeId`s (use-after-free prevention). No `unsafe`.

Implementation policy: `NodeArena` is hand-written for the foundation. Defer `slab`, `slotmap`, and `generational-arena` until concrete longer-lived/shared handles, measured allocator pressure, or maintenance-cost evidence exists. A later upgrade must preserve stale-handle invalidation and prefer a generation-native container over raw `slab`.

## Node (owns in-memory tree changes)

```rust
pub(crate) struct Node {
    is_leaf: bool, pgid: PgId,
    key: Vec<u8>, // the separator this node occupies in its parent; equals its first inode key after spill (remediation, ERF-001)
    parent: Option<NodeId>, children: Vec<NodeId>,
    inodes: Vec<Inode>, unbalanced: bool, spilled: bool,
}
```

Operations (arena-mediated; `&mut Node` + arena access under tree locks):
- `put(old_key, new_key, value, pgid, flags)` / `del(key)` (sets `unbalanced`).
- `size()`, `size_less_than(v)`, `min_keys()`, `page_element_size()`.
- `child_at(index)` resolves `inodes[index].pgid` through a transaction-backed `NodeSource` (`materialize(parent, pgid)` + `evict(pgid)`, with `materialize` checking `arena.contains(id)`); `child_index(child)` is the first parent inode whose key is ≥ `child.key`; `next_sibling()` and `prev_sibling()` come from parent inode order, never from the order in which children were first accessed (*remediation*, ERF-001, ERF-023); `remove_child(target)` changes spill tracking only.
- `split(page_size) -> Vec<NodeId>` / `split_two` / `split_index(threshold)` — MinKeysPerPage=2, FillPercent clamp; creates parent on root split; branch+leaf; inserts no parent separator by itself.
- `spill() -> Result<()>` — children sorted by key and spilled first; split; for each part: free old pgid, allocate, write, then insert or replace the parent separator with the page id; a new root is spilled last; inline-aware.
- `rebalance(id, page_size, fill_percent, source)` — empty-node removal, merge with the key-adjacent sibling (`child_index == 0` selects the next sibling, otherwise the previous), root collapse (materializing the lone remaining child through `NodeSource` if untouched), upward propagation; surviving nodes are marked for rewrite, removed/collapsed nodes are evicted from `NodeSource` (`evict(pgid)`), and their page ids are returned to the caller (*remediation*, ERF-001, ERF-002, ERF-004, ERF-023).
- `read(page)` / `write(page)` — reuse `common` codecs.
- Implemented arena surface: `release(id) -> Option<Node>` clears a slot and bumps its generation; `merge_into(left, right, source, sink)`, `remove_node(node, source, sink)`, and `collapse_root(root, source, sink)` perform structural rewrites, evict released/collapsed pages through `NodeSource`, and free them through `SpillSink`; `split(id, page_size, fill_percent)`, `rebalance(id, page_size, fill_percent, source, sink)`, and `spill(root, page_size, fill_percent, source, sink)` are the live rewrite operations, and `Node` owns `put`/`del`.

## Bucket (lazy materialization)

```rust
pub(crate) struct RawBucket {
    root: PgId, root_node: Option<NodeId>,
    nodes: HashMap<PgId, NodeId>, sequence: u64,
    // inline page view for root==0 buckets
}
impl RawBucket {
    fn node(&mut self, pgid: PgId, parent: Option<NodeId>) -> NodeId; // lazy + cache
    fn inlineable(&self) -> bool;
    fn max_inline_bucket_size(&self) -> usize;
}
```

`put/get/delete` materialize the root node then edit inodes. Nested buckets are child sub-trees; `delete_bucket` frees the sub-tree's pages from the transaction's live state at delete time, each page exactly once (*remediation*, ERF-007). A bucket move validates that the destination is not the moved bucket or one of its descendants before it changes anything.

## Cursor (page/node-stack traversal)

```rust
pub(crate) enum ElemRef<'tx> { Node { node: NodeId, index: usize }, Mapped { page: MappedPage<'tx>, index: usize } }
pub(crate) struct RawCursor { bucket: /* ref */, stack: Vec<ElemRef> } // one algorithm for both variants (remediation, ERF-005/006/018)
```

- `search(key, pgid)` pushes frames descending branch→leaf; `search_node`/`nsearch` binary search.
- `first/last/next/prev/seek` navigate the stack; `key_value()` reads the top leaf frame.
- Boundary rules (*remediation*, ERF-005, ERF-006): `Seek` continues with `next` when the leaf index equals the count; `First` continues with `next` when the edge leaf is empty; `Last` continues with `prev` while the edge leaf is empty; `next` and `prev` skip emptied leaves and keep the edge position when exhausted; `delete` leaves the stack on the deleted slot so the following `next` returns the record now on that slot.
- Nested-bucket entry → `value == None`; `delete` rejects positioned bucket (`IncompatibleValue`) and read-only tx.
- Complexity O(log n + steps); mutation invalidates position.

## Read-only mapped cursor (default zero-copy)

`RawTx` captures `MappingSnapshot(Arc<Mmap>)` at begin. A read cursor stores a transaction-owned mapped page view plus positional indices, not owned `Inode` copies. Decode functions use safe checked codecs to return:

```rust
pub(crate) struct MappedElemRef<'tx> {
    key: &'tx [u8],
    value: Option<&'tx [u8]>, // None identifies a nested-bucket entry
    flags: u32,
}
```

`first/last/seek/next/prev` are the same algorithm as the writable node cursor, operating on `ElemRef::Mapped`; lookups and seeks on committed pages are binary searches (*remediation*, ERF-018). A read path may allocate its initial stack but MUST NOT allocate or copy bytes per record. Bounds checks compare against the captured mapping length; a stale page ID outside the snapshot returns `Error::Invalid`, never out-of-bounds access.

## Commit integration (tx)

`commit → root.rebalance() → root.spill() → free old root + old freelist → write freelist → fsync data (unless no_sync) → create replacement mapping (if grown; growth sync routed through sync_file) → write non-active meta slot + fsync → publish datasz + atomically swap current mapping snapshot → close`. The data sync precedes the metadata write on every commit, including one that does not grow the file (*remediation*, ERF-008; reference `tx.write` then `tx.writeMeta`). `datasz` advances only after `write_meta` succeeds, and the written meta slot is always the non-active physical slot so parity-free recovery never overwrites or zeroes the sole valid meta copy (*remediation*, ERF-020). A read transaction registers its page pin in the same critical section that takes its snapshot (*remediation*, ERF-009; ED4 confirmed 2026-12-14). Retain freelist pending/release/pins + pre-commit snapshot restore on failure. Only dirty nodes spilled (incremental COW). Mapping construction precedes metadata publication so mapping failure cannot publish a new generation; existing read snapshots remain untouched.

## Acceptance (mechanic-level, FR-026)

- Split produces ≥2 page-sized nodes; branch split increases depth; fanout is bounded by page size and element size.
- Rebalance merges underfilled siblings and collapses single-child root branch.
- Spill frees only dirty old pages; multi-level tree round-trips through Go (interop).
- Cursor traverses a multi-level tree in order in O(log n + steps); seek/next/prev/first/last correct at boundaries.
- An inline namespace contains no child namespaces, its leaf payload is at most `page_size / 4`, its durable value begins with the 16-byte `InBucket` header and preserves `sequence`; exceeding that threshold spills its root and replaces the parent's `BUCKET_LEAF_FLAG` value with the new page ID. Inline output remains readable by Go.
- Deep-tree acceptance uses 1,000 records with 96-byte values, requires durable `BucketStats.depth >= 3`, reopens without missing/reordered content, and checks all records. Incremental-spill acceptance seeds the same shape and proves a single-record edit writes fewer than 8 pages (`tx_stats.write` delta), then reopens with exact content.
- A read transaction holding views across multiple writer remaps observes only its original generation with zero per-record mapping-byte copies; the writer is not blocked by that reader.
- Mapping open/remap failure preserves the previous generation and returns an actionable error without file fallback.
- Library, tests, examples, and benches contain no unsafe outside the FR-045 mapping/arena allowlist, and the source audit finds zero unauthorized findings.

## Remediation rules (2026-12-14)

Required behavior from `spec.md §Engineering Review Findings`. Each rule is proved by the named regression in `plan.md` "Measured baseline" and by the reference consistency check on the written file.

| Rule | Findings | Proof |
|---|---|---|
| Siblings are key-adjacent: the merged pair is a node and the previous or next inode of its parent, whatever the access order. | ERF-001 | R1 |
| A node that absorbs another node's records is rewritten at the next spill. | ERF-002 | R2 |
| No branch inode references page 0 or a page outside the file after any split. | ERF-003 | R5 |
| Every page removed by a merge, a removal, or a root collapse reaches the free space once; no live page is freed. | ERF-004, ERF-007 | R2, R6, R9 |
| `Seek` returns the smallest key ≥ the sought key wherever it lives. | ERF-005 | R4 |
| Traversal inside a transaction visits every record of that transaction's view. | ERF-006 | R3 |
| Pages of a deleted or moved tree are freed from the live state; a promoted bucket is resolvable; a move into itself or a descendant changes nothing. | ERF-007 | R6–R9 |
| Data pages reach stable storage before the metadata page on every commit. | ERF-008 | `tests/commit_order.rs` |
| A reader's snapshot and pin are one step relative to page release. | ERF-009 | Shuttle schedule |
| Split and rebalance use `MIN_KEYS_PER_PAGE × 2` and the clamped internal fill percent. | ERF-011 | arena mechanic tests |
| Lookups and seeks on committed pages are binary searches. | ERF-018 | `src/common/page.rs` unit + Miri test |
| Failure-injection hooks are disabled in release builds; parity-free meta recovery preserves the active slot and `datasz` advances only after `write_meta`. | ERF-019, ERF-020 | `tests/recovery.rs`, `src/db.rs` unit test, `tests/verification_contract.rs` |
| Structural node removal/collapse evicts `RawBucket.nodes` and materializes untouched children before root collapse. | ERF-023 | `src/node.rs::engine_tests` |

