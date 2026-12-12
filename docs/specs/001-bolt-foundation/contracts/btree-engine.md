# Internal B+tree Engine Contract

**Status**: design (updated 2026-12-06, `$speckit-plan`). Internal (`pub(crate)`) contract for the live engine that satisfies Constitution IV. The **public** contract is unchanged (`api-contract.md`); the durable byte contract is unchanged (`file-format.md`). Reference: etcd-io/bbolt `node.go`/`cursor.go`/`bucket.go` @ `0d51685`.

## Naming taxonomy

Canonical names are: public bare handles (`DB`/`Tx`/`Bucket`/`Cursor`), private shared state (`RawDB`/`RawTx`/`RawBucket`/`RawCursor`), live tree types (`NodeArena`/`NodeId`/`Node`/`Inode`), cursor stack frames (`ElemRef`), page codecs (`Page`/`OwnedPage`/`BranchPageElement`/`LeafPageElement`/`InBucket`/`Meta`), staging (`*Stage`), and spill payloads (`NodeData`). `RawTx` uses `byte_arena` for transaction-lifetime byte slices and `node_arena` for the live `NodeArena`. New types MUST NOT use `*Inner`, `*Impl`, generic unqualified `*Tree` wrappers, `RawPage`, `RawNode`, `NodeEntry`, `NodeItem`, `NodeElem`, or `BTreeArena`; preserve bbolt names `Inode`, `InBucket`, and `ElemRef`.

## Mechanics constants

- `DEFAULT_FILL_PERCENT` is `0.5`; caller fill percentages are clamped to `0.1..=1.0`.
- `MIN_KEYS_PER_PAGE` is `2`; a root may contain fewer keys after collapse.
- The nominal split threshold is `page_size * fill_percent`; node size uses one branch/leaf element header per inode plus its key/value payload.
- Branch inodes store child page IDs and traverse children; leaf inodes store record or inline-bucket values and are the only namespace materialization leaves.
- Parent-inode insertion and new-root propagation occur after split; dirty nodes only are freed/rewritten during spill.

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
    is_leaf: bool, pgid: PgId, key: Vec<u8>,
    parent: Option<NodeId>, children: Vec<NodeId>,
    inodes: Vec<Inode>, unbalanced: bool, spilled: bool,
}
```

Operations (arena-mediated; `&mut Node` + arena access under tree locks):
- `put(old_key, new_key, value, pgid, flags)` / `del(key)` (sets `unbalanced`).
- `size()`, `size_less_than(v)`, `min_keys()`, `page_element_size()`.
- `child_at(index)`, `child_index(child)`, `next_sibling()`, `prev_sibling()`, `remove_child(target)`.
- `split(page_size) -> Vec<NodeId>` / `split_two` / `split_index(threshold)` — MinKeysPerPage=2, FillPercent clamp; creates parent on root split; branch+leaf.
- `spill() -> Result<()>` — recursive, dirty-tracked, free old pgid, allocate, write, parent inode insert, new-root propagation, inline-aware.
- `rebalance()` — sibling merge, root collapse, upward propagation.
- `read(page)` / `write(page)` — reuse `common` codecs.
- `dereference()` / `free()`.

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

`put/get/delete` materialize the root node then edit inodes. Nested buckets are child sub-trees; `delete_bucket` frees the sub-tree.

## Cursor (page/node-stack traversal)

```rust
pub(crate) struct ElemRef { node: NodeId, index: usize }
pub(crate) struct RawCursor { bucket: /* ref */, stack: Vec<ElemRef> }
```

- `search(key, pgid)` pushes frames descending branch→leaf; `search_node`/`nsearch` binary search.
- `first/last/next/prev/seek` navigate the stack; `key_value()` reads the top leaf frame.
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

`first/last/seek/next/prev` walk mapped branch/leaf pages with the same binary-search and stack semantics as the writable node cursor. A read path may allocate its initial stack but MUST NOT allocate or copy bytes per record. Bounds checks compare against the captured mapping length; a stale page ID outside the snapshot returns `Error::Invalid`, never out-of-bounds access.

## Commit integration (tx)

`commit → root.rebalance() → root.spill() → free old root + old freelist → write freelist → publish datasz → create replacement mapping → alternate meta + fsync → atomically swap current mapping snapshot → close`. Retain freelist pending/release/pins + pre-commit snapshot restore on failure. Only dirty nodes spilled (incremental COW). Mapping construction precedes metadata publication so mapping failure cannot publish a new generation; existing read snapshots remain untouched.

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
