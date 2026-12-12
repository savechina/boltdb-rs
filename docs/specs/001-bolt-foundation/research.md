# Research: Bolt Foundation

## 1. Public API architecture

**Decision** (re-simplified 2026-12-01, constitution I): Use **concrete public structs with inherent methods** (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`) — no public traits, no `dyn` trait objects. Internally use ONE private backend trait seam at the durable-page/staged-node boundary for future backend evolution; ship one file backend. Read-only enforcement is a runtime check (`TxNotWritable`/`DatabaseReadOnly`), matching the reference. (FR-034/FR-040; see §16.)

**Rationale**: The bbolt-rs sealed-trait pattern (§15) was adopted then re-evaluated against constitution I (Occam). Its ~26 traits are justified by multi-backend/multi-handle/public-extension scope we do not have. Concrete structs + one private seam give the smallest design that satisfies the contract; soundness comes from ownership (Arc + locks + arena + lifetimes), not from a trait ecosystem.

**Alternatives considered**:

- bbolt-rs sealed public traits + Rw split + `*IApi` + sealing (§15): superseded 2026-12-01 as over-engineering for the foundation scope.
- Open public traits: rejected — open extension surface, no consumer.
- Compile-time read-only type-state: deferred — additive, SemVer-reviewed enhancement; runtime check matches reference now.

## 2. Rust ownership and error model

**Decision**: Use `Result<T, Error>` for expected I/O and validation failures, `Option` for absent lookup results, and transaction-borrowed byte views. Expected paths must not panic. A managed `update`/`view` closure cannot manually commit or roll back; manual transactions roll back on drop unless explicitly committed.

**Rationale**: This preserves bbolt semantics while matching Rust resource and failure conventions. `Option` preserves the distinction between “missing” and “operation failed.” Drop-based rollback prevents abandoned writes from remaining ambiguous.

**Alternatives considered**:

- Return Go-style nil values for failures: rejected because it loses actionable failure context.
- Panic after managed-closure misuse: rejected because expected misuse must return an error.
- Copy every returned key/value: rejected because it changes the transaction-local zero-copy contract and adds allocations before correctness.

## 3. Thread and aliasing model

**Decision**: `DB` is `Send + Sync + Clone`; clones share one database and close state cooperatively. `Tx`, `Bucket`, and `Cursor` are `Send + Sync`; clones share transaction state protected by sound internal synchronization with documented lock ordering (FR-032). Public keys/values borrow the transaction lifetime. (Corrected 2026-12-01: the earlier `Send`-but-not-`Sync` draft contradicted the clarified spec FR-032 and api-contract §2.)

**Rationale**: This models multiple database users and concurrent read transactions while serializing shared-handle mutation through internal locks rather than unsynchronized cells. Lifetime bounds keep public byte views transaction-scoped.

**Alternatives considered**:

- Make transaction handles `Sync` with internal locking: adopted (clarified spec FR-032); the earlier rejection was superseded by the shared-handle `&self` decision.
- Return owned key/value buffers everywhere: rejected because it weakens the Bolt zero-copy model.
- Provide unchecked accessor lifetimes: rejected because it creates undefined-use risk.

## 4. Reference and fixture compatibility

**Decision**: Pin acceptance to etcd-io/bbolt v1.4.0 at commit `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`. Generate and store fixtures under `tests/fixtures/bbolt/v1.4.0/` from that revision. Any reference change is an explicit compatibility review.

**Rationale**: A revision pin makes error, limit, commit, and byte-layout assertions reproducible. Checked-in fixtures avoid making every Rust test depend on rebuilding the reference.

**Alternatives considered**:

- Track upstream HEAD: rejected because acceptance would change without review.
- Use only Rust-created files: rejected because it cannot prove readability of old bbolt files.
- Use an unversioned local path as the source of truth: rejected because the path is not reproducible in review or CI.

## 5. Platform and endianness scope

**Decision**: This foundation claims compatibility on 64-bit little-endian Linux, macOS, and Windows. Big-endian and 32-bit targets are unsupported until represented by fixtures and explicit platform tests. `mlock` is accepted by options and returns `Error::UnsupportedPlatform` where the pinned reference does not support it, rather than panicking.

**Rationale**: The reference page structures and existing compatibility corpus target native little-endian storage. Explicitly limiting claims prevents accidental byte-layout drift. Erroring on unsupported options satisfies the panic-free contract.

**Alternatives considered**:

- Claim all bbolt host platforms immediately: rejected because endianness, locking, mapping, and `mlock` differences are not yet fixture-covered.
- Silently ignore `mlock`: rejected because it conceals an unavailable durability/performance expectation.
- Introduce a new portable file encoding: rejected because it violates format compatibility.

## 6. Dependency policy

**Decision** (updated 2026-12-10; T248; amended by §19): reuse already-declared crates as the safe-codec backbone: std little-endian field readers/writers (safe checked decoding), `memmap2` (mature mapping boundary), `fs4` (locking), `parking_lot` (poison-free internal locks), `thiserror`, local FNV-1a, `page_size`, `bitflags`, `bumpalo` for the transaction byte arena, `log` for internal diagnostics, and existing Criterion for the mandatory post-correctness benchmark suite. Replace redundant infrastructure (`once_cell` → `std::sync::OnceLock`, `memoffset` → `core::mem::offset_of!`, stable since 1.77 < MSRV 1.85). **Retain `bytemuck`, `bytes`, and `fnv` by explicit user decision** as manual-code/future-use dependencies; they are not on the active codec path (`bytemuck::Pod`/`Zeroable` derives remain prohibited, `OwnedPage` still uses `Vec<u8>`, and the metadata checksum still uses the local FNV-1a function). No new async/runtime/ORM/serialization/storage dependency is required by the snapshot design.

**Rationale**: The engine already owns storage structures. Added abstractions would increase format and API risk without satisfying a current state/transition need.

**Alternatives considered**:

- Add serde/logging/async frameworks: rejected because those workflows are out of scope.
- Replace typed whole-struct casting: adopted 2026-12-01, revised 2026-12-06 — the implementation review found alignment/bounds safety defects, and final zero-unsafe policy requires explicit little-endian field readers/writers rather than `Pod` implementations.
- Add a new benchmark dependency now: rejected; Criterion is already present and correctness gates still precede benchmarks.

## 7. Standard API scope

**Decision**: Include database/bucket/transaction statistics, explicit sync, copy-to-writer, and copy-to-file workflows. Exclude deep inspection, page metadata, repair/surgery, consistency-check APIs, compaction, pluggable logging, and command-line tools. Exclude deprecated reference aliases in favor of one non-deprecated workflow.

**Rationale**: Statistics and copy/export are ordinary application workflows. Inspection and repair expose durable page structure or operational maintenance and are outside the clarified foundation.

**Alternatives considered**:

- Include every exported reference symbol: rejected because it imports diagnostics and deprecated surface.
- Exclude all statistics/copy: rejected because the clarification explicitly includes them.
- Preserve deprecated aliases for source compatibility: rejected because the crate is pre-release and duplicate aliases add maintenance risk.

## 8. Options and configuration

**Decision**: Expose a private-field builder `Options` with timeout, durability, freelist, read-only, mapping-size/page-size, `mlock`, and platform mapping-flag controls. Do not expose pluggable logging or the reference’s custom file-opener hook in v1. DB-level runtime controls are limited to documented synchronization, batch, allocation, read-only, and statistics behavior.

**Rationale**: A builder gives defaults and additive evolution without leaking mutable public fields. Logging and custom open hooks are implementation/test extensions rather than engine workflows.

**Alternatives considered**:

- Public mutable option fields: rejected because invalid combinations become harder to review and evolve.
- Expose `Logger`: rejected by scope clarification.
- Preserve Go’s custom `OpenFile` callback: rejected because it couples the portable API to host file-mode semantics.

## 9. Verification strategy

**Decision**: Verify in this order: API/sample compilation and behavior; deterministic tree edge cases; 10,000 randomized model-compared operations with reopen and invariant checks; transaction and recovery scenarios; cross-implementation fixtures; concurrency; format/lint/build/doc gates. Formal layers are specified in §21: the release gate runs the canonical Kani harness set fail-closed, while local runs may skip it. Run performance measurement only after those gates and only for measured need.

**Rationale**: This resolves the highest-risk correctness and data-format issues before tuning. The independent ordered model can detect missing/reordered/duplicated records and invalid cursor/tree transitions.

**Alternatives considered**:

- Benchmark during early design: rejected because tuning without correctness changes measurements into moving targets.
- Test only through hand-written samples: rejected because small samples miss restructuring faults.
- Test only internals directly: rejected because it can preserve a broken public boundary.

## 10. Toolchain

**Decision**: Declare Rust edition 2024 and MSRV 1.85. Local verification uses Rust 1.95.0, cargo-nextest 0.9.106, Go 1.25.5, rustfmt 1.9.0, and Clippy 0.1.95. The release Kani gate pins Kani 0.68.0 with CBMC 6.11.0 under Rust 1.95.0; ordinary library builds and tests do not require Kani. CI must not require an newer-than-MSRV compiler for library correctness.

**Rationale**: Edition 2024 requires 1.85; the current installed tools exercise current lint behavior without becoming the compatibility floor.

**Alternatives considered**:

- Leave MSRV implicit: rejected because the open crate contract requires a deliberate compatibility floor.
- Require Rust 1.95: rejected because no observed design requires newer language behavior.

## 11. Port-conversion exemplars

**Decision**: Model public ergonomics on established Rust embedded-store ports — redb (`&self` + `Result`, consuming `commit()`, drop-rollback, lifetime-bound guards), heed (`RoTxn<'env>`/`RwTxn<'env>`, `Option<&[u8]>` zero-copy gets), sled (`Clone + Send + Sync` handle, `Option` for absent, named trees) — while keeping bbolt as the behavioral and file-format oracle. Do not transliterate Go pointer/shared-cell internals.

**Rationale**: These crates demonstrate the idiomatic Rust shape the clarified contract already chose (lifetime-borrowed zero-copy reads, `Option`/`Result` split, RAII rollback, builder options, concrete public types). Learning their patterns reduces design risk without adding dependencies.

**Alternatives considered**:

- Literal Go→Rust translation of `*Bucket`/`*Tx` pointer graphs: rejected — produces the raw-pointer/shared-cell unsoundness found in the review.
- Copying redb/sled storage internals: rejected — they use different file formats; only the API/ownership patterns transfer, not the durable layout.

## 12. Rust-native internal design and performance-by-design

**Decision**: Implement internals Rust-natively: a transaction-scoped node arena (slab + generational IDs, `PgId`-keyed) replaces raw pointers; public handles are `Arc` over `parking_lot`-protected state (`Send + Sync` by construction); reads are `&'tx [u8]` slice borrows into immutable mapped pages; writes stage owned `Vec<u8>` pages with copy-on-write commit; stats are plain `i64` snapshot value types. Performance comes from design defaults — contiguous arena/page locality, `Vec::with_capacity`, zero-copy read borrows, short critical sections, ascending dirty-page writes — not from premature tuning.

**Rationale**: This satisfies FR-031/032/033 soundness and the user's "not a literal translation / optimize by design / less unsafe" direction while honoring FR-025 (correctness gates before any benchmark-driven change).

**Alternatives considered**:

- Keep `RefCell` + `unsafe impl Send/Sync`: rejected — unsound (review P1).
- Add `criterion` and tune now: rejected — FR-025/SC-011 forbid benchmark-driven changes before correctness; baseline only after gates pass and a measured need exists.
- Generational arena vs `Rc<RefCell>` graph: arena chosen — no shared mutable cells, no reference cycles, stable IDs survive spill/rebalance.

## 13. Feature-to-dependency-crate support matrix

**Decision**: Each engine feature names its supporting crate(s); engine crates are always-on in the v0 foundation (no optional Cargo features). std covers the ordered tree, arena, cursors, and statistics with no extra crate. (FR-039; clarified 2026-12-01.)

| Feature | Supporting crate(s) | Role |
|---|---|---|
| Durable page/meta/element codec | std | safe little-endian field readers/writers with explicit bounds/count checks |
| File mapping (mmap reads / growth) | `memmap2` | safe `Mmap`/`MmapMut`; unsafe confined to the dependency |
| Cross-process file locking | `fs4` | shared/exclusive flock, timeout behavior |
| Internal synchronization | `parking_lot` | poison-free `Mutex`/`RwLock` (no poisoning panic paths) |
| Public error type | `thiserror` | `Error` derive, `Io(#[from] io::Error)` source preservation |
| Metadata checksum | std (local `fnv1a64`) | FNV-1a 64 over meta bytes 0..56; `fnv` is retained by explicit user decision for manual code/future use, not the active checksum path |
| Host page-size discovery | `page_size` | OS page size default |
| Page-type flags | `bitflags` | `PageFlags` bitset |
| Owned-page buffer | std (`Vec<u8>`) | `OwnedPage` owns a mutable page buffer; `bytes` is retained by explicit user decision for manual code/future use, not the active page-buffer path |
| Internal diagnostics | `log` | logging facade (not a public pluggable Logger); `env_logger` in tests |
| Per-transaction arena allocation | `bumpalo` for transaction-lifetime byte slices; hand-written `NodeArena` over std `Vec` (generational `NodeId`) for live nodes; external `slab`/`slotmap`/`generational-arena` deferred | `bumpalo` is the current byte-arena implementation; an external node-handle container remains a measured/need-driven upgrade (FR-025) |
| Ordered tree / cursors / stats | std (`Vec`/`HashMap`/slices/`i64`) | no extra crate |
| Manual-code / future-use dependencies | `bytemuck`, `bytes`, `fnv` | retained by explicit user decision (T248); not on the active codec path; `bytemuck::Pod`/`Zeroable` derives remain prohibited; `cargo machete` ignores exactly these three via `[package.metadata.cargo-machete]` (T299) |
| Test temp storage / runner | `tempfile` / `cargo-nextest` (dev) | temp DB files / test execution |

**Rationale** (amended 2026-12-10; T248): the table matches the actual `Cargo.toml`, including the three user-approved retained dependencies. Safe field decoding plus the retained mapping/arena boundaries confine crate-owned unsafe (FR-045/§19) and avoid unnecessary entities (constitution I). `bytemuck`/`bytes`/`fnv` remain available for manual code and future use but do not replace the safe codecs: `bytemuck` derives are prohibited, `OwnedPage` uses `Vec<u8>`, and metadata FNV-1a is a local total function. `log` remains for internal diagnostics. Always-on avoids a second compatibility surface of feature combinations; additive feature gates are deferred to SemVer-reviewed evolution (constitution II).

**Alternatives considered**:

- Optional Cargo features per backend (e.g. `parking_lot` vs std locks): rejected for v0 — feature-matrix testing burden and API drift without a current need.
- `zerocopy`/`bytemuck` typed casting: rejected for completion — trait derives/impls introduce crate-owned unsafe and a second casting entity. `bytemuck` remains an unused manual-code dependency by explicit user decision (T248), not an approved codec path.
- Hand-written unsafe casting: rejected — review found alignment/bounds UB.
- Pure-safe field decoding: adopted — explicit bounds checks and little-endian conversion have no unsafe and map directly to the pinned layout.

## 14. Struct lifecycle management model

**Decision**: Define creation/sharing/mutation/teardown for every public handle and raw internal struct (authoritative table in data-model.md). Public handles are `Arc`-shared and lifetime-tagged (`Send + Sync` by construction over `parking_lot`), never `&'tx Tx` stack borrows, so consuming `commit(self)`/`rollback(self)` compiles with live handles that then return `TxClosed`. `Tx` rolls back on `Drop` unless committed. Durable views are plain value representations decoded with safe little-endian field readers; writable transactions stage owned `Vec<u8>` pages copy-on-write. Tree state is a transaction arena with generational `NodeId`; the freelist is an enum backend owned by `RawDB`.

**Rationale**: A single explicit lifecycle model prevents the raw-pointer/shared-cell unsoundness found in the review and guarantees sound teardown (no leaked mapping/lock, drop-rollback, stale-handle errors) per FR-018/FR-031/FR-032/FR-033/FR-039.

**Alternatives considered**:

- `Rc<RefCell>` graph (single-threaded): rejected — fails `Send + Sync` contract.
- Handles as `&'tx Tx` borrows: rejected — blocks consuming commit/rollback with live handles.
- Live atomic stats handles: rejected — stats are snapshot value types (FR-038).

## 15. Layered trait & handle architecture (bbolt-rs pattern) — SUPERSEDED by §16

**Decision**: Adopt the ambaxter/bbolt-rs layered design (FR-040), reconciled with the constitution by sealing public traits.

| Layer | Public | Private |
|---|---|---|
| Database | `DbApi: Clone+Send+Sync`, `DbRwApi: DbApi` + concrete `DB` | `DbIApi`/`DbMutIApi`, `Backend: Send+Sync` seam |
| Transaction | `TxApi<'tx>`, `TxRwApi<'tx>` + concrete `Tx`/`TxRw` | `TxIApi`/`TxRwIApi`, `UnsealTx`/`UnsealRwTx` |
| Bucket | `BucketApi<'tx>`, `BucketRwApi<'tx>` + concrete `Bucket`/`BucketRw` | `BucketIApi`/`BucketRwIApi` |
| Cursor | `CursorApi`, `CursorRwApi` + concrete `Cursor`/`CursorRw` | `CursorIApi`/`CursorRwIApi` |

Principles:
- **Read/write capability split**: write traits extend read traits; a read-only handle has no mutating method at compile time (strengthens FR-005).
- **Sealing / escape prevention**: public traits are blanket-implemented over private sealed internal traits; `'tx` lifetimes + sealing keep transaction-dependent resources from escaping the transaction (FR-018).
- **Small Copy handles**: handles are small `Copy` structs wrapping a shared thread-safe cell (bbolt-rs `TxCell`/`BCell`/`SplitRef<R,B,W>`), exposing controlled read/write/bound access rather than raw shared mutable state.
- **Per-transaction byte arena**: `bumpalo` owns transaction-lifetime byte slices; live B+tree nodes use the hand-written generational `NodeArena` over `Vec` and are discarded wholesale at tx end.
- **Thread-safe handles**: `parking_lot` `RwLock`-based transactions; `Arc`-shared state; `Send + Sync` by construction.
- **Safe field decoding**: explicit little-endian readers/writers; no crate unsafe and no Miri-only reliance.

**Rationale**: Proven, Miri-tested bbolt-compatible port; gives a clean public/private development abstraction, compile-time read-only safety, small fast handles, and arena performance while sealing preserves the compatibility boundary.

**Alternatives considered**:

- Concrete-only (our original): superseded by user preference; sealing resolves the compatibility concern.
- `Rc<RefCell>` single-thread handles: rejected — fails `Send + Sync`.
- std slab arena instead of bumpalo: viable for arena mechanics, but bumpalo is the proven bbolt-rs choice for byte allocation. [Superseded for node ownership by §17.1: hand-written generational `NodeArena`; external slab/slotmap deferred.]

## 16. Design simplification decision (2026-12-01; arena mechanism superseded by §17.1)

**Decision**: Simplify the architecture to concrete public structs + inherent methods, runtime read-only checks, `Arc` + `parking_lot` ownership, ONE private backend seam, a transaction-scoped byte arena plus generational `NodeArena`, and `'tx` lifetime escape prevention. Drop the public-trait ecosystem, read/write trait split, `*IApi` layers, sealing machinery, `SplitRef` cell generics, and multiple handle flavors; defer compile-time type-state. (Revises FR-034/FR-040; supersedes §15. The arena mechanism is now the hand-written generational `NodeArena` defined by §17.1.)

**Rationale**: Constitution I (Occam) is non-negotiable: every trait/export must map to a verified need. The bbolt-rs pattern's ~91 entities serve multi-backend/multi-handle/public-extension needs absent from our single-file-backend foundation. Applying SRP/KISS/LSP/cohesion/coupling/clean-architecture and the Rule of Three, the only justified abstraction is the single private backend seam. Soundness is preserved by ownership primitives, not trait layers. See plan.md "Design Simplification Review" for the full scorecard and trade-offs.

**Alternatives considered**:

- Keep the full bbolt-rs pattern: rejected — over-engineering (constitution I violation), larger surface, slower MVP.
- Keep public traits but sealed: rejected — still an unused abstraction layer without a consumer.
- Hybrid (concrete public + private `*IApi` trait layers): rejected — private layers add coupling without a second concrete use; modules + one seam suffice.

## 17. Complete B+tree engine design decisions (2026-12-02, `$speckit-plan`)

Resolves the architecture gap found by the 2026-12-02 analyze (K1–K7): the shipped engine was an ordered-map staging simplification, violating Constitution IV ("node owns in-memory tree changes", "cursor owns traversal", "a sorted B+tree"). Reference: etcd-io/bbolt `node.go`/`cursor.go`/`bucket.go`/`tx.go` @ `0d51685`.

### 17.1 In-memory tree ownership
- **Decision**: transaction-owned hand-written generational slab `NodeArena` [historical name `BTreeArena`] (`Vec<NodeSlot>` + free list) with `NodeId { index, generation }`; `Node` carries `parent: Option<NodeId>`, `children: Vec<NodeId>`, `inodes: Vec<Inode>`, `pgid`, `key`, `is_leaf`, `unbalanced`, `spilled`. Per-bucket `HashMap<PgId, NodeId>` cache + root node.
- **Rationale**: a mutable B+tree needs stable parent/child/sibling links and in-place split/merge; Rust forbids the reference's raw `*node` graph. A generational arena gives stable handles, use-after-free detection, no `unsafe`, and `Sync` under the buckets mutex. This is the previously-deleted arena — now wired (Constitution IV requires it; its deletion misapplied Occam over a MUST).
- **Alternatives**: (a) `Rc<RefCell<Node>>` graph — runtime borrow panics, `!Send`, reference cycles; rejected. (b) `slab`/`typed-arena` crates — `slab` lacks generational stale-handle detection; `typed-arena` is append-only (no removal/rebalance); a small hand-rolled generational slab is the minimal sound fit, no new dependency. (c) keep `BTreeMap` staging — violates IV; rejected.
- **Follow-up policy**: keep the hand-written slab in v0; do not add `slab`, `slotmap`, or `generational-arena` merely for implementation variety. Re-evaluate only if node handles become longer-lived or shared across arenas, allocator pressure/perf becomes measurable, or the custom slot/generation lifecycle becomes harder to maintain than an external container. If migration is justified later, prefer a generation-native container (`slotmap` or `generational-arena`) over raw `slab`, because raw `slab` still requires tombstones/generation bookkeeping.

### 17.2 Lazy materialization
- **Decision**: `bucket.node(pgid, parent)` reads a page into an arena node on first access and caches it (port of `bucket.go`); both read and write txs materialize lazily. Remove load-all-at-begin.
- **Rationale**: O(touched) memory/begin-cost instead of O(DB); matches reference; fixes K6.
- **Alternatives**: eager load-all (current) — simple but O(DB); rejected for fidelity/perf.

### 17.3 Cursor traversal
- **Decision**: page/node-stack cursor (`Vec<ElemRef{node,index}>`), `search`/`nsearch` binary descent, stack-based `next/prev` (port of `cursor.go`). Node-based primary design.
- **Rationale**: O(log n + steps) traversal; "cursor owns traversal" (IV); fixes K8 O(n²).
- **Alternatives**: map-key iteration (current) — O(n²); rejected. Zero-copy page-borrow cursor was deferred in the 2026-12-02 draft, but is now default under research §18 via transaction-owned `Arc<Mmap>` snapshots (the held read-guard variant is superseded).

### 17.4 Split / spill / rebalance
- **Decision**: port `node.split/split_two/split_index` (`MinKeysPerPage=2`, `FillPercent` default 0.5 clamp 0.1..1.0, branch+leaf), recursive dirty-tracked `spill` (children-first, free old pgid, allocate, write, parent inode insert, new-root propagation, inline-aware), and `rebalance` (sibling merge, root collapse, upward propagation).
- **Rationale**: fanout-bounded multi-level balance (fixes K4 depth-2), incremental COW write-amplification O(dirty) (fixes K7), and FR-026 split/merge/rebalance mechanics (fixes K5).
- **Alternatives**: bulk `spill_leaves` depth-2 re-pack (current) — not a balanced B+tree, O(DB) writes; rejected.

### 17.5 Inline buckets
- **Decision**: implement `inlineable()`/`max_inline_bucket_size()` and inline spill into the parent leaf value (root=0), port of `bucket.go`.
- **Rationale**: reference write-layout fidelity (fixes K10); reduces page count for small buckets. Read path already decodes inline.
- **Alternatives**: always allocate root (current) — compatible but divergent layout; rejected for fidelity.

### 17.6 Commit integration
- **Decision**: `commit → root.rebalance → root.spill → free old root/freelist → write freelist → publish datasz → create replacement mapping → alternate meta+fsync → atomically swap mapping → close`. Retain freelist pending/release/pins/restore (T069–T071) and pre-commit snapshot recovery. Creating the mapping before metadata publication preserves the failed-remap rollback boundary.
- **Rationale**: incremental COW with the proven durability/recovery ordering; only dirty pages rewritten.
- **Alternatives**: full re-spill (current) — O(DB) write amplification; rejected.

### 17.7 Public API & format stability
- **Decision**: `api-contract.md` public surface and `contracts/file-format.md` byte layout unchanged; re-architecture is internal only.
- **Rationale**: SemVer-safe (II), format compatibility preserved (III); interop must remain 11/11.
- **Alternatives**: none — mandated.

### 17.8 Spec correction (process)
- **Decision**: revert FR-031's map-staging revision to node-tree ownership via `$speckit-clarify`/`$speckit-specify`; a clarification cannot dilute Constitution IV (MUST). Update `data-model.md` runtime model.
- **Rationale**: constitution authority is non-negotiable within analyze/plan; principle changes require an explicit constitution update, not a spec workaround.

## 18. Default zero-copy snapshot and safe-mapping decision (2026-12-06, `$speckit-plan`)

### 18.1 Mapping ownership
- **Decision**: replace the optional tx-lifetime `ArcRwLockReadGuard` design with a default `MappingSnapshot(Arc<Mmap>)`. `RawDB` stores the current snapshot behind a lock held only to clone/swap the `Arc`; every read transaction clones its snapshot at begin. Decode reads return `&'tx [u8]` from that snapshot. Writers build the replacement mapping outside the lock, atomically publish it after metadata/freelist success, and do not wait for old transactions. Release occurs when the last `RawTx` drops its snapshot.
- **Rationale**: This preserves Rust aliasing rules without blocking remap; it makes reads O(touched), removes per-record mapping-byte copies, and keeps every reader isolated to the metadata generation observed at begin.
- **Alternatives**: (a) hold the current `RwLock` read guard for tx lifetime — sound but makes writers wait and fails full-suite churn gates; rejected by FR-043. (b) copy bytes into owned nodes — simpler but violates default zero-copy and adds allocations; rejected. (c) map-per-reader — adds OS mapping pressure and duplicate file reservations; rejected. (d) raw mapped pointers — requires crate unsafe; rejected by FR-045.

### 18.2 Read/write split
- **Decision**: read cursors decode mapped branch/leaf elements in place into transaction-borrowed views. Only write paths materialize owned `Node`/`Inode` state for touched pages, then spill through the existing COW/rebalance model. The read path must have zero per-record mapping-byte copies; cursor stack setup may allocate, but iteration must not allocate per record.
- **Rationale**: matches the borrowed public API and avoids an arena replica of the whole read snapshot.
- **Alternatives**: shared copy-on-read `Node` arena for read txs — contradicts no-copy acceptance; rejected.

### 18.3 Failure boundary
- **Decision**: mapping is mandatory. Open fails with an actionable mapping error. During commit, build the replacement mapping after durable data/freelist preparation but before alternate-metadata publication; if construction fails, roll back metadata/freelist state and return an error. After metadata publication, atomically swap the already-created mapping (a non-I/O operation). Existing mappings stay valid. No file fallback.
- **Rationale**: preserves atomic metadata semantics and prevents divergent read paths.
- **Alternatives**: silent file fallback — creates two behavioral modes and can mask resource exhaustion; rejected. Automatic retry — hides persistent resource failures and complicates commit latency; rejected.

### 18.4 Safe mapping/page abstraction
- **Decision**: [SUPERSEDED 2026-12-06 by §19] keep `memmap2::Mmap` as the only mapping abstraction and use its safe slice access; decode page headers/elements with pure-safe little-endian field readers. Remove every non-mapping/arena crate-owned `unsafe`; enforce an allowlist audit rather than `#![forbid(unsafe_code)]` in src/lib.rs. Internal unsafe in dependencies is allowed.
- **Rationale**: memory safety is compiler-enforced rather than relying on manual proof; safe checked decoding preserves malformed-file panic-free behavior.
- **Alternatives**: hand-written pointer casting with proofs — allowed only during migration, not completion; rejected as final architecture. Reimplement mmap — unnecessary and platform-risky; rejected.

### 18.5 Performance evidence
- **Decision**: after correctness/recovery/compatibility/safety gates, record Criterion release baseline `zero-copy-v1` on one host for point get, ordered scan, update/commit, remap churn, and 32-reader/one-writer churn. Add an allocation-counting integration test proving zero per-record allocations after cursor setup; add timing/concurrency assertions proving writer commit completes while old readers retain views. Compare same-host reruns and fail if any required scenario regresses more than 5%.
- **Rationale**: host-local baselines avoid meaningless cross-machine/Go-compiler comparisons while still enforcing an objective budget. Structural no-copy checks plus allocation counters make the requirement executable.
- **Alternatives**: universal Go parity target — hardware/toolchain sensitive and not portable; rejected. Advisory-only bench — does not satisfy FR-044; rejected.

## 19. mmap dependency supply-chain decision (2026-12-06, `$speckit-clarify`)

### 19.1 Selection criteria

- **Decision**: rank a mapping dependency by sustained supply-chain maturity first and API ergonomics second. Require durable maintenance history, substantial independent adoption, stable SemVer/MSRV policy, real multi-platform database usage, and a small auditable dependency graph. A “safe constructor” claim alone is insufficient when the object is a regular writable database file that is truncated, grown, and remapped while old snapshots remain alive.
- **Rationale**: a database mapping is a long-lived soundness boundary. Replacing one small local `unsafe` with an immature dependency can increase both supply-chain risk and platform risk without improving the actual invariant coverage.
- **Alternatives**: selecting solely on a safe-looking constructor — rejected because safety claims still require ownership models and platform behavior that take time to validate.

### 19.2 Candidate comparison

| Candidate | Decision | Evidence |
|---|---|---|
| `memmap2` | **Keep** | Created 2020; roughly 470M total and 137M recent downloads as of 2026-12-06; current 0.9 line is maintained with MSRV 1.65; runtime graph is effectively `libc` plus one optional support crate. Its writable regular-file constructor is honestly `unsafe`, matching the OS contract rather than hiding truncation/remap hazards. |
| `memmap3` | Reject for v0 | First release 2025-09-27 and only 0.1.0; about 4.2K total downloads and 1K recent downloads; MSRV 1.89 exceeds the crate’s documented 1.85; wraps `memmap2`; adds proc-macro, global-state, hashing, and optional serialization dependencies. Adoption and independent platform validation are not yet database-grade. |
| `tiverse-mmap` | Reject for v0 | Single 1.0.0 release in 2025-10-30 with roughly 1K total downloads; much smaller adoption and platform exposure than `memmap2`; earlier local evaluation also failed to build on macOS. |
| Other safe-mmap experiments | Rejected | `rs-mmap` requires MSRV 1.99; `mmap-guard`, `mmap-rs`, and `safe-mmap` are either too new, immutable-file-only, platform-limited, or still expose `unsafe` for a writable regular file. |

### 19.3 Architecture consequence

- **Decision**: retain `memmap2` and reduce crate-owned `unsafe` to the minimal enumerated mapping-construction and transaction-arena lifetime-branding boundaries. Safe little-endian page, metadata, freelist, and node codecs remain mandatory. Do not add a wrapper crate merely to move those invariants out of the repository.
- **Rationale**: this keeps the best-understood mapping implementation, preserves bbolt’s mmap/remap architecture, and makes the remaining local invariants explicit and testable.
- **Alternatives**: rewrite mmap — unnecessary platform risk; immutable-only safe mmap — incompatible with bbolt writable files and concurrent remap; switch to `memmap3` — immature supply chain and higher MSRV/dependency count.

## 20. Industrial equivalence, package identity, and public examples (2026-12-06)

### 20.1 Package and library identity

- **Decision**: keep the Cargo package name `boltdb-rs`; add `[lib] name = "boltdb"`; use `boltdb::DB` as the public import path and reserve `boltdb_rs` for no supported surface.
- **Rationale**: `boltdb` is already occupied on crates.io, while users should not see Rust underscore normalization in the documented API. Cargo permits distinct package and library target names, and the repository directory need not change.
- **Alternatives**: rename package to an unavailable registry name — cannot publish; keep `boltdb_rs` imports — violates the agreed user-facing naming contract; publish a second package only as an alias — adds ownership, support, and SemVer burden.

### 20.2 Conversion-equivalence model

- **Decision**: build an authoritative machine-readable conversion ledger from the existing 282-row parity matrix. Require every in-scope reference entry point/dataset/workflow/module boundary to map to executable Rust evidence or FR-010 exclusion. Permit broad Rust artifacts to represent multiple related cases, but require all covered source contracts to be listed.
- **Rationale**: industry database ports prioritize behavior/file-format equivalence and traceability over mechanical file-for-file translation. The ledger makes broad coverage auditable while avoiding duplicated, low-value tests.
- **Alternatives**: literal source/test port for everything — inflates task count without proving cross-implementation compatibility; prose matrix only — cannot be externally validated or consumed by CI; proof-only equivalence — cannot cover I/O, platform behavior, or Go observable compatibility.

### 20.3 External verification bundle

- **Decision**: publish deterministic JSON dataset manifests, JSON Schema result/comparator definitions, pinned Go/Rust commands, and a shell runner that emits a machine-readable report. Exact byte comparison applies to file-format outputs; semantic-event and error-kind comparison applies to API workflows.
- **Rationale**: an external user must reproduce the oracle without reverse-engineering tests. Deterministic datasets make mismatches reproducible; explicit comparator modes prevent accidental claims that idiomatic Rust internals must equal Go internals.
- **Alternatives**: only repository CI — does not satisfy external verification; embed all evidence in markdown — not machine-readable; require identical stdout for every language — brittle and weaker than asserting semantic outcomes; transfer benchmark times — hardware/language-sensitive and already excluded by FR-044.

### 20.4 Direct and grouped examples

- **Decision**: add ten distinct runnable Rust examples for the ten in-scope Go `Example...` functions, plus four grouped workflows for related clusters. Existing `foundation.rs` remains an onboarding sample and does not count toward the direct set.
- **Rationale**: tests prove behavior but are not consumer-visible usage. Direct examples satisfy external users who copy a workflow; grouped examples show lifecycle context without reducing direct parity.
- **Alternatives**: map examples only to integration tests — violates the clarified public-sample contract; combine all ten into one binary with subcommands — hides normal setup and weakens copyability; remove grouped samples — loses related-example context selected by the user.

### 20.5 LLM provenance and evidence ladder

- **Decision**: treat model-assisted implementation, fixtures, tests, proofs, and docs as candidates that must carry provenance and pass the same contract extraction, differential/model comparison, recovery/compatibility checks, invariant-specific formal/bounded/DST gates, human review, and ledger update as human work.
- **Rationale**: generation may accelerate drafting but cannot establish correctness, format compatibility, memory safety, or Go equivalence. Recorded provenance supports audit and re-review when contracts or tools change.
- **Alternatives**: exempt generated tests from review — allows circular/weak validation; require a separate formal proof for every generated line — disproportionate and beyond available Verus/Kani/TLA+ coverage; hide prompt/task details — makes industrial audit non-reproducible.

### 20.6 Tool and artifact policy

- **Decision**: use JSON plus the existing Python 3/shell environment for deterministic manifests, schemas, hashing, and report generation; use `cargo metadata` to audit Cargo targets; use a shell loop/script to execute every direct/grouped example.
- **Rationale**: these are already practical local/build tools and add no library dependency. The data format is externally inspectable and sufficiently expressive for versioned datasets and reports.
- **Alternatives**: add serde_json as a runtime/library dependency — the library does not need JSON; use SQLite/JSONL for the ledger — adds tooling for no current scale need; implement the runner in Rust — complicates bootstrap and couples verification tooling to the library target.

## 21. Kani feature coverage, layout, manifest, and release gate (2026-12-06, `$speckit-plan`)

### 21.1 Coverage scope

- **Decision**: Every Kani-eligible foundational feature behavior receives a bounded harness. The minimum inventory is page (header + element-span), meta, inode/`NodeData`, and bucket-header codecs; overflow/truncation handling; freelist page encoding plus array-backend local accounting assertions; node-arena generation/ownership and split-index arithmetic; and the pure transaction subset (mapped-page span arithmetic and signed stats difference). Features that depend on real file I/O, mapping construction/remap, file locking, cursor traversal, B+tree structural repair, or thread schedules remain owned by Verus, TLA+/PlusCal, fuzz, Shuttle/ffs, and integration tests; they are explicitly labelled non-Kani rather than represented by stubbed “proofs.”
- **Rationale**: FR-048 assigns Kani to local panic, overflow, bounds, and UB assertions in selected decoding/arena functions. Expanding that into I/O or concurrency would substitute a model for real behavior and create false completion evidence. The FR-047 inventory supplies the authoritative state/transition set, and FR-062 makes the Kani subset explicit.
- **Alternatives**: one Kani harness per FR-001–FR-061 — impossible for file I/O, mmap, and thread scheduling, and duplicates Verus/TLA+/fuzz evidence; Kani only for the existing page header — leaves the clarified “all feature” requirement unsatisfied; Kani for every public API workflow — produces shallow compile-only harnesses that do not prove a bounded invariant.

### 21.2 Harness and sample location

- **Decision**: Kani harnesses live only at `verify/formal/kani/<feature>.rs`. Each file is mounted into the root production crate from `src/lib.rs` under `#[cfg(kani)]`. `verify/formal/src/` remains the Verus proof-mirror tree and contains no Kani harnesses. Each feature harness is also the canonical Kani sample; no `samples/` subtree is created. `verify/formal/kani/README.md` documents the reference harness and invocation.
- **Rationale**: The Kani tool must compile the real production crate, while the `boltdb-formal` Verus sidecar deliberately has no path dependency on it. The dedicated `kani/` subdirectory preserves the existing one-formal-tree layout, keeps Verus and Kani toolchains isolated, and avoids duplicate sample proofs that the manifest would not execute.
- **Alternatives**: inline `#[cfg(kani)] mod verification` next to each production module — the official Kani pattern, but it mixes formal harnesses into the library source and conflicts with the repository’s formal-artifact boundary; `tests/kani_harnesses.rs` — valid Kani layout, but separates harnesses from the formal tree and requires `--tests`/dev-dependency handling; `verify/formal/src/<feature>.rs` — breaks the Verus sidecar because it cannot compile Kani-only code or depend on the production crate; a new top-level `verify/kani/` tree — adds a second formal workspace without benefit.

### 21.3 Named harness manifest

- **Decision**: `verify/formal/kani/harnesses.json` is the named inventory. Each row records `feature`, `path`, `module`, `proofs`, `requirements`, `bounds`, and `owner`. `tests/verification_contract.rs` parses the manifest with the existing `serde_json` dev dependency, rejects duplicate feature/path/proof names, verifies every file and proof exists, rejects any `verify/formal/kani/*.rs` not registered, rejects any `#[kani::proof]` under `verify/formal/src/`, and replaces the hardcoded `count == 2` assertion.
- **Rationale**: A named manifest ties every harness to a feature and FR, prevents orphan proofs, and makes coverage reviewable without brittle total counts. The ordinary test can discover proof names with a source scan and compare them to the manifest, so adding a harness is additive rather than a test edit. The release gate additionally uses Kani's authoritative `cargo kani list --format json` output and compares that set bidirectionally with the manifest; `cargo kani list` never fails on zero harnesses, so the explicit set difference is mandatory.
- **Alternatives**: minimum proof count — still permits a missing feature; exact count — forces a contract edit for every harness and says nothing about which features are covered; file-existence only — accepts harnesses that do not compile or prove the named invariant; generated manifest at build time — hides review intent and makes drift harder to detect.

### 21.4 Toolchain pin and release gate

- **Decision**: Pin Kani and its solver in `verify/formal/kani.json` (`kani = 0.68.0`, `cbmc = 6.11.0`, `rust_toolchain = 1.95.0`). `scripts/verify.sh kani` verifies `cargo kani --version` against the pin, compares `cargo kani list --format json` with the manifest, and runs the registered harnesses (all at once or with `--harness <name> --exact`). The release/integrated verification runner MUST invoke the Kani gate and MUST fail if Kani is unavailable, version-mismatched, or the discovered/registered sets differ. Local developer runs MAY skip Kani after printing an explicit skip reason; that skip is not release evidence.
- **Rationale**: FR-048 requires pinned, reproducible formal commands. A version pin mirrors `verus.json`, prevents silent solver drift, and keeps ordinary library consumers independent of the formal toolchain. The clarified gate policy requires release failure, not a silent skip.
- **Alternatives**: no version pin — proof results become toolchain-dependent; make Kani a normal `cargo test` dependency — impossible because Kani supplies its own MIR backend and is not a portable library dependency; require Kani in every local edit loop — slows development without improving release evidence.

### 21.5 Delivery and verification order

- **Decision**: Write the manifest/schema and contract discovery first; then add or extend each feature harness with a failing/ bounded proof; then wire the pin and release gate; then update `verify/README.md`, `docs/project-layout.md`, `docs/arch.md`, and `tests/verification_contract.rs`; finally run the full release gate. A harness is accepted only when its named bounded property passes, its FR mapping is recorded, and its manifest row is current.
- **Rationale**: The contract and manifest define acceptance before harnesses multiply, preventing orphan files and count-based drift. Documentation is updated with the layout change, and the release gate is the final proof that the canonical set executes.
- **Alternatives**: add all harnesses first and reconcile contracts later — guarantees a temporarily red gate and duplicate/untracked files; update docs before the manifest — documents an inventory that may change; treat manifest registration as optional — defeats the “all feature” guarantee.
