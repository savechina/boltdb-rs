# Research: Bolt Foundation

## 1. Public API architecture

**Decision** (re-simplified 2026-12-01, constitution I; narrowed exception CD-13 on 2026-12-18): Use **concrete public structs with inherent methods** (`DB`, `Tx`, `Bucket`, `Cursor`, `Entry`) — no general public trait ecosystem or `dyn` surfaces, except the two reference-mandated extension points `Logger` and `OpenFileHook` (FR-034/CD-13; §26). Internally use ONE private backend trait seam at the durable-page/staged-node boundary for future backend evolution; ship one file backend. Read-only enforcement is a runtime check (`TxNotWritable`/`DatabaseReadOnly`), matching the reference. (FR-034/FR-040; see §16.)

**Rationale**: The bbolt-rs sealed-trait pattern (§15) was adopted then re-evaluated against constitution I (Occam). Its ~26 traits are justified by multi-backend/multi-handle/public-extension scope we do not have. Concrete structs + one private seam give the smallest design that satisfies the contract; soundness comes from ownership (Arc + locks + arena + lifetimes), not from a trait ecosystem.

**Alternatives considered**:

- bbolt-rs sealed public traits + Rw split + `*IApi` + sealing (§15): superseded 2026-12-01 as over-engineering for the foundation scope.
- Open public traits: rejected as a general extension surface — no consumer; the two reference-required `Logger` and `OpenFileHook` exception points are recorded in CD-13 and §26.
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

**Decision** (updated 2026-12-14; ED9): reuse already-declared verified crates as the safe-codec and buffer backbone: std little-endian field readers/writers (safe checked decoding), `memmap2` (mature mapping boundary), `fs4` (locking), `parking_lot` (poison-free internal locks), `thiserror`, `fnv` (`fnv::FnvHasher` for metadata FNV-1a 64 checksum), `bytes` (`BytesMut`/`Bytes` in `common::types::{PageBuf, SharedBytes}` backing `OwnedPage` and `RawBucket::inline_page`), non-derive `bytemuck` (`bytemuck::fill_zeroes` for page/slot zeroing; `Pod`/`Zeroable` derives and wire typed-casts remain prohibited), `page_size`, `bitflags`, `bumpalo` for the transaction byte arena, `log` for internal diagnostics, and Criterion for post-correctness benchmarks. Replace redundant infrastructure (`once_cell` → `std::sync::OnceLock`, `memoffset` → `core::mem::offset_of!`, stable since 1.77 < MSRV 1.85). All declared production crates are actively wired with zero `cargo-machete` ignores; no new dependency is introduced.

**Rationale**: The engine already owns storage structures. Added abstractions would increase format and API risk without satisfying a current state/transition need.

**Alternatives considered**:

- Add serde/async frameworks: rejected because those workflows are out of scope; logging integration uses the existing `log` facade plus the FR-067 parity `Logger` extension points without adding a backend dependency.
- Replace typed whole-struct casting: adopted 2026-12-01, revised 2026-12-06 — the implementation review found alignment/bounds safety defects, and final zero-unsafe policy requires explicit little-endian field readers/writers rather than `Pod` implementations.
- Add a new benchmark dependency now: rejected; Criterion is already present and correctness gates still precede benchmarks.

## 7. Standard API scope

**Decision** (2026-12-01 baseline): Include database/bucket/transaction statistics, explicit sync, copy-to-writer, and copy-to-file workflows. Exclude deep inspection, page metadata, repair/surgery, consistency-check APIs, compaction, pluggable logging, and command-line tools. Exclude deprecated reference aliases in favor of one non-deprecated workflow. (Historical scope: superseded by CD-10/CD-12/CD-15 — current scope provides inspection, page information, consistency check, strict mode, compaction, logging, `Tx::copy`, and the example CLI/opt-in surgery ports; see §25–§27 and current `spec.md`.)

**Rationale**: Statistics and copy/export are ordinary application workflows. Inspection and repair expose durable page structure or operational maintenance and are outside the clarified foundation.

**Alternatives considered**:

- Include every exported reference symbol: rejected because it imports diagnostics and deprecated surface.
- Exclude all statistics/copy: rejected because the clarification explicitly includes them.
- Preserve deprecated aliases for source compatibility: rejected because the crate is pre-release and duplicate aliases add maintenance risk.

## 8. Options and configuration

**Decision** (amended 2026-12-18 for FR-067/CD-13): Expose a private-field builder `Options` with timeout, durability, freelist, read-only, mapping-size/page-size, `mlock`, platform mapping-flag controls, creation mode (`Options::mode(u32)`), logger, and open-file hook. DB-level runtime controls are limited to documented synchronization, batch, allocation, read-only, and statistics behavior. `Options::logger` installs the public `Logger` extension point (`DefaultLogger` writes `LEVEL: message` lines; an unset logger routes diagnostics to the `log` facade at target `boltdb`), and `Options::open_file` installs the public `OpenFileHook` extension point using exported Go-style `open_flags`.

**Rationale**: A builder gives defaults and additive evolution without leaking mutable public fields. The initial 2026-12-01 baseline excluded pluggable logging and the reference’s custom file-opener hook; the 2026-12-18 FR-067/CD-13 parity amendment superseded that exclusion to provide `Logger`, `DefaultLogger`, and `Options::open_file` (both logged surfaces are the only public `dyn` exceptions under FR-034/CD-13). The typed `OpenFileHook` returns a `std::fs::File` and keeps file-lock and mode behavior unchanged.

**Alternatives considered**:

- Public mutable option fields: rejected because invalid combinations become harder to review and evolve.
- Expose `Logger`: rejected at the 2026-12-01 scope clarification, then superseded by FR-067/CD-13 because the reference's public `Logger`/`DefaultLogger` surface is part of the compatibility claim; the trait retains the reference method names and both extension points remain the only public `dyn` surfaces.
- Preserve Go’s custom `OpenFile` callback: rejected at the 2026-12-01 baseline because it couples the portable API to host file-mode semantics; superseded by the typed `OpenFileHook` (`&Path`, `i32` flags, `u32` mode -> `io::Result<File>`) used by `Options::open_file` in `Open` and `WriteTo` re-open.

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
| Metadata checksum | `fnv` (`fnv::FnvHasher`) | Exact FNV-1a 64 over meta bytes 0..56 (zero-alloc, iterator-based, Kani/Miri safe; ED9/T336) |
| Host page-size discovery | `page_size` | OS page size default |
| Page-type flags | `bitflags` | `PageFlags` bitset |
| Owned-page & inline-page buffers | `bytes` (`BytesMut`, `Bytes`) | `common::types::{PageBuf, SharedBytes}` backs `OwnedPage` (`BytesMut::zeroed`) and immutable `RawBucket::inline_page` (`Bytes`); committed reads remain zero-copy `&'tx [u8]` (ED9/T336) |
| Internal diagnostics | `log` | logging facade at target `boltdb` when `Options::logger` is unset; public `Logger`/`DefaultLogger` and `Options::open_file` (`OpenFileHook` + `open_flags`) provide FR-067/CD-13 reference parity; `env_logger` in tests |
| Per-transaction arena allocation | `bumpalo` for transaction-lifetime byte slices; hand-written `NodeArena` over std `Vec` (generational `NodeId`) for live nodes; external `slab`/`slotmap`/`generational-arena` deferred | `bumpalo` is the current byte-arena implementation; an external node-handle container remains a measured/need-driven upgrade (FR-025) |
| Ordered tree / cursors / stats | std (`Vec`/`HashMap`/slices/`i64`) | no extra crate |
| Page/slot zeroing helper | `bytemuck` (no `derive` feature) | `bytemuck::fill_zeroes(&mut [u8])` for zeroing page/meta buffers with zero `unsafe impl` derives and zero `cargo-machete` ignores; `Pod`/`Zeroable` derives and wire typed-casts remain prohibited (ED9/T336) |
| Test temp storage / runner | `tempfile` / `cargo-nextest` (dev) | temp DB files / test execution |

**Rationale** (amended 2026-12-14; ED9): every production dependency in `Cargo.toml` is actively exercised through a verified, safe, non-casting API, eliminating the FR-045 declared-vs-unused/prohibited contradiction and removing `[package.metadata.cargo-machete]` ignores. `fnv::FnvHasher` matches Go `hash/fnv.New64a()` bit-for-bit (`0xcbf29ce484222325`, `0x100000001b3`) with zero allocation; `bytes::BytesMut`/`Bytes` fit `OwnedPage` and immutable inline-page snapshots without disturbing `&'tx [u8]` zero-copy reads or `Inode`'s `Vec<Byte>` Verus/Kani mirrors; `bytemuck` without `derive` drops the `bytemuck_derive` proc-macro while `bytemuck::fill_zeroes` remains endian-independent and free of crate-level `unsafe`. Always-on avoids a second compatibility surface of feature combinations; additive feature gates are deferred to SemVer-reviewed evolution (constitution II).

**Alternatives considered**:

- Optional Cargo features per backend (e.g. `parking_lot` vs std locks): rejected for v0 — feature-matrix testing burden and API drift without a current need.
- `zerocopy`/`bytemuck` typed casting & `Pod`/`Zeroable` derives: rejected for completion — trait derives/impls introduce crate-owned unsafe and host-endianness risk on wire structs. Non-derive `bytemuck::fill_zeroes` on `[u8]` is endian-independent and safe (ED9).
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

- **Decision**: Every Kani-eligible foundational feature behavior receives a bounded harness. The minimum inventory is page (header + element-span), meta, inode/`NodeData`, and bucket-header codecs; overflow/truncation handling; freelist page encoding plus array-backend local accounting assertions; node-arena generation/ownership and split-index arithmetic; and the pure transaction subset (mapped-page span arithmetic and signed stats difference). Features that depend on real file I/O, mapping construction/remap, file locking, cursor traversal, B+tree structural repair, or thread schedules remain owned by Verus, TLA+/PlusCal, fuzz, Shuttle, and integration tests (fork-based `ffs` is deferred and not retained per FR-055/SC-025); they are explicitly labelled non-Kani rather than represented by stubbed “proofs.”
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

## 22. Remediation of the 2026-12-14 engineering review findings (2026-12-14, `$speckit-plan`)

Decisions ED2–ED8 in `spec.md §Engineering Review Findings` were confirmed by the owner on 2026-12-14 with the recommended defaults. Each subsection records the research, the default that was confirmed, and the alternative that was not chosen.

### 22.1 Measured defect baseline

- **Decision**: Every release-blocking finding is reproduced with a deterministic probe at `page_size(1024)` before any fix is designed; the probes become the regression tests of Phase 38 (`plan.md` "Measured baseline", R1–R10).
- **Evidence** (2026-12-14, commit `99b33dc`, scratch crate against the public API, reference check through `tests/go/bin/interop check`): R1 53 of 55 records remain after reading the last leaf and deleting `k0016..=k0020`; R2 45 of 47 after reopen and 16 of 47 visible to a new cursor in the same transaction; R3 12 of 47 in the same transaction, 47 after reopen; R4 13 of 99 boundary seeks report "not found" in read-only and writable transactions while the reference reports one; R6 `Error::Invalid` when a child bucket and then its parent are deleted; R7 and R8 a persisted nested bucket promoted to the root is not found; R9 a bucket moved into its own descendant is lost and the reference check reports `page 4: unreachable unfreed`; R10 a single-record edit writes `N + 3` pages and takes 4.0 ms at N = 5 top-level buckets and 15.9 ms at N = 20 (5,000 records each).
- **Rationale**: A fix without a reproducing test cannot be shown to fix the finding, and the existing suite is blind to all of them (ERF-014). The same probes decide whether a randomized gate is strong enough: reverting a fix must turn at least one gate red.
- **Alternatives**: fix from the finding text and rely on the existing suite — the suite passes at `99b33dc` with the defects present; add the reproductions only to the fuzz corpus — fuzz targets are not part of the default gate.

### 22.2 Root cause against the reference node model

- **Decision**: Treat the findings as seven deviations (V1–V7, `plan.md` "Root cause"), not as seven unrelated bugs: sibling position from an access-ordered `children` list (V1), `spilled` doubling as the dirty flag (V2), page-0 placeholder separators (V3), page ids dropped on removal and non-reference thresholds (V4), freeing from the transaction-start snapshot (V5), two cursor implementations without the reference boundary rules (V6), missing data sync and two-step reader pin (V7).
- **Rationale**: Each deviation was located by reading `node.go`, `cursor.go`, `bucket.go`, `tx.go`, and `db.go` at `0d51685` next to the arena code. V1 explains R1 and R2 (`leaf_for_key` pushes a child on first access; `child_position` searches by identity); V2 explains the lost records in R2 (`is_dirty` is `spilled`, which only `put`, `del`, and `split` set); V3 explains R5 (`split_node_id` inserts `pgid = 0` and `write_dirty_node` de-duplicates); V4 explains `unreachable unfreed`; V5 explains R6–R9 (`free_old_tree` walks `mapping_snapshot`); V6 explains R3 and R4; V7 is by code reading (`write_committed` calls `publish_meta_with_mapping` without a data sync; `RawTx::load` pins after `begin_mapping_meta` returns).
- **Alternatives**: patch each symptom where it was observed — fixes the probe, leaves the deviation that produced it; rewrite the engine from the reference — the durable layers are interop-proven and Constitution I forbids replacing working structure.

### 22.3 ED3 — engine fix shape

- **Decision (recommended)**: Port the reference mechanics into the existing `NodeArena` (closes ERF-001, ERF-002 merge-survivor rewrite, ERF-003 page-0 placeholder separators, ERF-004 page freeing, ERF-011 thresholds): one `key` field equal to the parent's separator; siblings from parent inode order (`childIndex` by key); `rebalance` as `merge_into`, `remove_node`, `collapse_root`, plus `split_node`, each marking survivors for rewrite and returning removed page ids; `spill` in the reference order with the parent separator inserted only after the page exists; reference thresholds (`MinKeysPerPage × 2`, bucket fill percent); one `NodeSource` seam for materializing siblings.
- **Rationale**: The reference mechanics are the behavior the spec requires (ERF-001 to ERF-004, ERF-011), they have been exercised for years by the reference corpus, and each mechanic can be tested at the arena level without a file. The arena's generational slots stay, so no ownership model changes.
- **Alternatives**: minimal arena patch (sort `children` by key, survivor flag, collect page ids in `release`, filter page-0 entries at parent write) — smaller, but the write-time filter converts an unreplaced placeholder into a silently lost subtree, `children` order must be maintained at every mutation site instead of being derived, the dual key convention stays, and ERF-011 remains open; a full rewrite of the commit driver at the same time — that is ED8, and doing it here enlarges the blast radius of the correctness slices.

### 22.4 Rewrite rule under the port

- **Decision**: Keep "a node is rewritten when it is dirty". Only the four structural arena operations may mark survivors; a mechanic test asserts it after each operation.
- **Rationale**: The reference rewrites every node materialized in a writable transaction (`node.spill` returns early only when `spilled` is set). The current commit driver materializes every page of every bucket (ERF-017, R10), so the reference rule would rewrite the whole file on every commit until the ED8 slice lands. Dirty tracking with arena-internal marking is sound because every parent-visible change (page id, separator, membership) is produced by one of those four operations or by `put` and `del`, which already mark the node.
- **Alternatives**: reference rule now — whole-file rewrite per commit until ED8; caller-side marking — the discipline that failed in ERF-002.

### 22.5 Cursor rules and the measured delete-then-next behavior

- **Decision**: One traversal algorithm over `ElemRef` (`Node` or `Mapped`) ported from `cursor.go` `v1.4.0` (closes ERF-005 seek at leaf end and ERF-006 traversal across leaves emptied in the transaction): `search` and `nsearch` lower bound, `Seek` continues with `next` at leaf end, `First` continues with `next` on an empty leaf, `Last` continues with `prev` on an empty leaf, `next` and `prev` skip emptied leaves, exhausted boundaries keep the edge position. Binary search on committed pages (ERF-018). Keep the Rust rule that `next` after `delete` returns the record now on the deleted slot.
- **Evidence**: The reference is inconsistent for delete-then-next. With a page-backed leaf frame it visits the successor: `TestCursor_Delete` deletes 500 of 1,000 keys through `First`, `Delete`, `Next` and asserts `KeyN == 501` (passes locally with Go 1.25.5). With a node-backed leaf frame it skips the successor: `Seek("b")`, `Delete`, `Next` returns `"d"` in a bucket created in the same transaction (probe, `go run` against `go.etcd.io/bbolt v1.4.0`). The difference is that `Cursor.Delete` edits the materialized node while the stack frame still counts the unchanged page.
- **Rationale**: Two implementations produced the same boundary bug twice (R4 in both modes). One algorithm removes the duplication and makes the reference rules testable once. The delete-then-next rule is already the Rust contract (`cursor_delete_preserves_position_for_next_and_prev`); matching the reference's node-backed skip would delete every other record in the common delete-while-iterating idiom.
- **Alternatives**: keep two implementations and patch both — keeps the duplication that let the bug exist twice; adopt the skip — breaks the idiom and the existing tests.

### 22.6 Bucket delete and move in the reference

- **Decision**: Free a deleted bucket's tree from the transaction's live state at delete time (reference `Bucket.free` over `forEachPageNode`): materialized nodes give their old page once, unmaterialized pages give themselves and their overflow span, nested headers give their subtree. Resolve root-level bucket existence from the live top-level tree. Reject a move into the moved bucket or one of its descendants with `Error::SameBuckets` before any change.
- **Rationale**: The reference frees exactly once because it walks nodes and pages of the current transaction (`pageNode`). The snapshot walk in `free_old_tree` double-frees R6 and frees live pages after a move. The reference accepts a move into a descendant and loses the bucket (R9); the spec requires an error with no change, and `SameBuckets` already exists, so no public surface grows.
- **Alternatives**: keep the snapshot walk and de-duplicate page ids — hides the lost-page case after a move and cannot know which pages are live; add a new error variant — public API growth for one condition that `SameBuckets` already names.

### 22.7 ED4 — durability and reader pin

- **Decision (recommended)**: Full parity (closes ERF-008 missing data sync and ERF-009 two-step reader pin). Add a data sync (all data and freelist pages) before the metadata write when `no_sync` is off, matching `tx.write` then `tx.writeMeta`. Register the reader pin under the mapping read lock together with the snapshot.
- **Rationale**: `tx.write` calls `fdatasync` after the page writes and `writeMeta` calls it again after the metadata write; `NoGrowSync` only affects the grow sync. In Rust the only data sync today is inside `build_mapping`, which runs only when the file grows. In the reference, `beginTx` holds `metalock` across the meta copy and `AddReadonlyTXID`, and `beginRWTx` holds it across `ReleasePendingPages`; in Rust the snapshot is taken under `current_mapping.read()` and the pin is added later under the freelist lock, so a writer's release can run between them.
- **Alternatives**: data sync only and record ERF-009 as a known issue — leaves a snapshot-isolation violation (FR-007) with torn reads on reallocated pages; a new lock for pending release — unnecessary, because metadata publication precedes the writer-lock handoff.

### 22.8 ED2 — differential harness (ERF-015)

- **Decision (recommended)**: Extend the existing harness: `tests/common/replay.rs` (protocol v2, generator, reducer, error classes), a `replay` mode in `tests/go/interop/main.go`, `tests/differential_replay.rs`, `tests/corpus/differential/`, and the existing entry script.
- **Rationale**: The existing differential run compares end-state snapshots of single-operation transactions (`DiffOp` kinds `create`, `put`, `delete`, `delete_bucket`, `set_sequence`, one `db.Update` per op). It cannot express two mutations in one transaction, a cursor stop, a rollback, or a bucket move, which is exactly where R1–R9 live. The oracle binary, the `go_check` helper, the snapshot shape, and the build helper already exist; a second tree would duplicate all four.
- **Alternatives**: new `tests-compat/` workspace with its own Go program and Rust harness — duplicates the oracle, the driver, and the entry script (Constitution I); compare only final snapshots — cannot locate the step that diverges and cannot shrink.

### 22.9 ED6 — small-page regimes, checker, Miri, mutation testing

- **Decision (recommended)**: All four.
  - Regimes: *merge* (1 KiB pages, 47-byte values, 5-byte keys: a 512-byte threshold holds 7 records per leaf, so 60 records span 9 leaves and a range delete merges), *deep* (1 KiB pages, 200-byte values: 2 records per leaf, so 120–600 records reach depth 3 and split branches), *prepend* (R5: 200 × 70-byte records, then 500 smaller keys in a second transaction, which splits the root branch). Each regime asserts `depth ≥ 2` and `leaf_page_n ≥ 3` after reopen.
  - Page-graph checker: independent decoder from `contracts/file-format.md`; the checks mirror the reference `tx_check.go` messages (`already freed`, `unreachable unfreed`, `out of range`, `out of bounds`, `multiple references`, `reachable freed`, key order against the ancestor) and add "no page-0 reference".
  - Miri: `node::engine_tests`, `freelist::tests`, and the checker core are pure; I/O-backed cursor and transaction tests stay outside.
  - Mutation testing: `cargo-mutants` on `src/node.rs`, `src/cursor.rs`, `src/freelist.rs` with `cargo nextest run`, weekly and on demand; budget stated in the workflow.
- **Rationale**: The property test runs at most 32 operations of 2-byte keys and 4-byte values at 4 KiB pages (about 700 bytes of records, below one leaf), and the fuzz targets use 2-byte keys and 3-byte values; no regime reaches a second leaf, so ERF-001 to ERF-007 pass every randomized gate. A wrong comparison operator or threshold passes every current check (ERF-016); mutation testing is the only listed method that measures assertion strength.
- **Alternatives**: regimes and checker only — leaves ERF-016 open; Miri on every test — file I/O, mmap, and threads are outside Miri's support; mutation testing on every pull request — too slow for the default gate.

### 22.10 ED5 — TLA+ structure

- **Decision (recommended)**: Two coupled models sharing `BoltCommon.tla`: `BoltCommit` (commit protocol, slot by `txid % 2`, three transactions, two readers) and `BoltBtree` (extends the commit state; node-level split, merge, removal, collapse, spill, publish). A `Defects` constant enables one defective step variant at a time; the gate requires a violation with each defect and none without.
- **Rationale**: `Bolt.tla` today has two leaves and two keys, `MaxTxid = 1`, one reader, a tree state that no commit action reads, a `RepairTree` action the reference does not have, and a slot selection without parity; TLC reports 7,386,670 states and cannot distinguish R1 from a correct tree. Coupling the tree model to the commit state makes "pages unreachable from the published root are exactly the freed pages" and "the metadata is never ahead of the data" checkable. The defect variants prove the invariants are not vacuous: the model must fail when the defect that produced ERF-001 is enabled.
- **Alternatives**: one model extended in place — about twenty commit variables plus node state in one module; keep `Bolt.tla` and add a second disconnected model — the disconnection is the finding.

### 22.11 ED7 — checklist remediation

- **Decision (recommended)**: Un-tick the 17 contradicted items with the finding and the evidence required (ERF-013); rewrite the two copied rows; make every cited invariant, proof, and test name resolvable in `tests/hidden_state_inventory.rs`.
- **Rationale**: All 130 items are ticked while 17 are contradicted by ERF-001 to ERF-012; `hidden-state-inventory.md` cites `MetaParity`, `CurIsMax`, and `NodeArena::adopt`, none of which exists, and the validation test only checks that cells are non-empty. A tick that cannot point at an existing artifact is not evidence.
- **Alternatives**: fix copied rows and stale citations only — leaves 17 contradicted ticks in place.

### 22.12 ED8 — commit cost

- **Decision (recommended)**: Defer one slice. Record R10 as a baseline now; after the correctness gates, replace the commit driver with the reference bucket recursion (`rebalance` over materialized nodes and opened child buckets, `spill` children first then the bucket root) and delete `bucket_snapshot` and the full per-bucket walk.
- **Rationale**: R10 shows `page_count = N + 3` and a 4× time increase for 4× data on a single-record edit: every top-level bucket root is rewritten although only one bucket changed (FR-033 "touched paths"). The driver touches the same functions as the ED3 port; changing both at once would make a regression unattributable.
- **Alternatives**: with ED3 — one larger slice; leave as is — violates FR-033 and grows with database size.

### 22.13 ERF-010 — evidence regeneration policy

- **Decision**: Regenerate the verification evidence at the checked-out revision only after ERF-001 to ERF-009 are fixed and the ED6 regimes are in place; until then the stale-revision guard stays red by decision.
- **Rationale**: Regenerating now would re-certify an engine with known data-loss defects and turn the one red test green without fixing anything.
- **Alternatives**: regenerate now — produces evidence for a broken engine; disable the guard — weakens a gate.

### 22.14 Tools and dependencies

- **Decision**: No new crate dependency. `cargo-mutants` is installed in the scheduled workflow only (`taiki-e/install-action`); the replay protocol uses the existing `serde_json` dev dependency; TLA+ keeps the pinned `tla2tools` jar.
- **Rationale**: Constitution I admits a dependency only for a verified need; every new artifact here is test, verification, or CI code.
- **Alternatives**: add `cargo-mutants` to `[dev-dependencies]` — it is a binary, not a library; a property-test crate for the regimes — `proptest` is already a dev dependency.

### 22.15 ED9 — Verified-crate usage (`bytes`, `fnv`, `bytemuck`) and Rust hygiene (ERF-022)

- **Decision (owner confirmed 2026-12-14)**: Keep `bytes`, `bytemuck` (dropping `features = ["derive"]`), and `fnv` in `[dependencies]` and actively wire verified safe APIs: `src/common/types.rs` defines `PageBuf = bytes::BytesMut` (backing `OwnedPage` via `BytesMut::zeroed`) and `SharedBytes = bytes::Bytes` (backing `RawBucket::inline_page`); `src/common/meta.rs::fnv1a64` uses `fnv::FnvHasher` (exact FNV-1a 64-bit, zero-alloc, safe iterator loop); and `bytemuck::fill_zeroes` zeroes page/meta buffers without `derive(Pod|Zeroable)` or wire casts. Remove all `[package.metadata.cargo-machete]` ignores. Simultaneously clean crate-wide `#![allow(clippy::mut_from_ref, ...)]`, doc-fence `#![cfg_attr]` splice, blanket `#![allow(dead_code)]` in `src/node.rs`, non-FFI `#[repr(C)]` on `Inode`/`BucketStats`, legacy `extern crate`, `pub const MAX_MAP_SIZE`, and unchecked offset/index casts.
- **Rationale**: Verified directly in installed crate sources (`fnv-1.0.7/lib.rs`, `bytes-1.12.2/src/bytes_mut.rs:300`, `bytemuck-1.25.2/src/lib.rs:564`): `FnvHasher` uses identical FNV-1a constants and zero heap allocation; `BytesMut::zeroed` and `Bytes` simplify owned/inline page buffers while preserving `&'tx [u8]` zero-copy reads and `Inode`'s `Vec<Byte>` Verus/Kani mirrors; `bytemuck` without `derive` drops the proc-macro and closes the FR-045 declared-vs-prohibited contradiction.
- **Alternatives**: remove all three crates — rejected by owner decision ED9; use `bytes::Bytes` for `Inode::key`/`value` — adds atomic refcount overhead per staged inode and breaks existing Verus/Kani slice mirrors; enable `bytemuck::Pod` derives — prohibited by FR-045 and host-endian-unsafe for durable wire structs.

### 22.16 ED10 — Common constants layout (`src/common/types.rs`, Shape A)

- **Decision (owner confirmed 2026-12-14)**: Adopt **Shape A**. Define all cross-module format and engine constants once in `src/common/types.rs` (`MAGIC`, `VERSION`, `MAX_KEY_SIZE`, `MAX_VALUE_SIZE`, `MIN_KEYS_PER_PAGE`, `DEFAULT_FILL_PERCENT`, `MIN_FILL_PERCENT`, `MAX_FILL_PERCENT`, `REBALANCE_THRESHOLD_DIVISOR`, `PAGE_HEADER_SIZE`, `BRANCH_PAGE_ELEMENT_SIZE`, `LEAF_PAGE_ELEMENT_SIZE`, `BUCKET_HEADER_SIZE`, `META_PAGE_SIZE`, `META_SLOT_COUNT`, `PGID_SIZE`, `PAGE_COUNT_SENTINEL`, `BUCKET_LEAF_FLAG`, `PGID_NO_FREELIST`, `FIRST_DATA_PGID`, `INITIAL_*`, `INLINE_BUCKET_THRESHOLD_DIVISOR`, `MAX_MMAP_STEP`, `DEFAULT_MAX_BATCH_*`, `DEFAULT_ALLOC_SIZE`, `FLOCK_RETRY_INTERVAL`, `LINUX_MAP_POPULATE`), re-exporting public `MAX_KEY_SIZE`/`MAX_VALUE_SIZE` via `src/bucket.rs` and `src/lib.rs`. Keep codec-private wire byte offsets (`*_OFFSET`) encapsulated in `src/common/{page,meta,bucket}.rs` and compile-time pinned to `types.rs`. Replace brittle `include_str!` checks in `tests/format_constants.rs` with compiled value/layout assertions, share `meta_error_rank` (`src/common/meta.rs`) and `checked_page_offset` (`src/common/page.rs`), and remove the 7 residual layout literals.
- **Rationale**: Gives contributors one authoritative module for shared constants (mirroring Go `bbolt/internal/common/`) without leaking wire field offsets outside their owning codecs (deep-module principle, Constitution I/IV).
- **Alternatives**: Shape B (move every `*_OFFSET` into `types.rs`) — leaks codec-internal wire layout across modules; keep current 7-file scatter — leaves cross-module constants duplicated/fragmented and `tests/format_constants.rs` coupled to exact source formatting.

### 22.17 Pre-implementation audit findings (ERF-019, ERF-020, ERF-021, ERF-023)

- **Decision**: Before starting Phase 38 implementation, incorporate four audit findings into Phase 38: (1) gate `BOLTDB_TEST_MAPPING_FAILURE` behind `#[cfg(any(test, debug_assertions))]` (`ERF-019`); (2) cache both disk meta slots at open, write to the non-active physical slot, advance `datasz` only after `write_meta` succeeds, and route growth sync through `sync_file()` (`ERF-020`); (3) fix CI branch `master`, add `scripts/check-allowlist.sh` to `lint`, reorder `release-gate` before report hashing with `--require-fuzz`, drop global `-Zmiri-disable-isolation`, and raise Kani `split_index_is_bounded` to `count <= 5` (`ERF-021`); (4) add `NodeSource::evict(pgid)`, unmaterialized `collapse_root` child materialization, Kani/`formal_pin` sync, `FR-049`/`B5` retention in `BoltCommit.tla`, `verification_contract`/`formal-coverage-ledger`/`hidden_state_inventory` updates in `T324`, and `src/common/page.rs` placement for `T305` unit tests (`ERF-023`).
- **Rationale**: Every item was verified by direct code/CI inspection at `99b33dc`; fixing them in spec/plan/tasks before coding prevents mid-flight breakage of Kani, `formal_pin`, `verification_contract`, and release builds.

## 23. Documentation-comment coverage design (FR-063/SC-033, 2026-12-15, `$speckit-plan`)

### 23.1 Scope and exclusions

- **Decision**: Audit the library crate's production source under `src/` only. Required items are every exported public API item (derived from `src/lib.rs` `pub use` definitions plus public inherent methods/variants on exported types) and every struct under `src/` plus every named/tuple field, including `pub(crate)` and private items. Exclude `src/testing.rs`, `src/formal_pin.rs`, modules/items/fields guarded only by `#[cfg(test)]`, and all tests/examples/benches/fuzz/formal-helper crates.
- **Rationale**: FR-063 and the 2026-12-15 clarifications explicitly extend coverage beyond public rustdoc to internal structs and fields; the test-only modules and integration trees are not production library source. This mirrors the existing panic allowlist scanner, which already identifies `testing.rs`/`formal_pin.rs` and `#[cfg(test)]` blocks as test-only.
- **Alternatives**: Audit the whole repository — forces contract docs on test fixtures and helper structs and contradicts the clarified scope; rely on public `missing_docs` compiler lint alone — misses `pub(crate)`/private structs and fields.

### 23.2 Audit implementation

- **Decision**: Add `scripts/check-doc-comments.sh` (bash wrapper with embedded Python) modeled on `scripts/check-panic-allowlist.sh`: scan sorted `src/**/*.rs`, skip contract exclusions and `#[cfg(test)]` blocks, tokenize comments/strings/attributes/braces, derive export names from `src/lib.rs` `pub use` statements, classify structs/fields/exported items, require a non-empty attached outer doc form, print diagnostics, and exit nonzero on missing items. Support `--root <path>` for synthetic fixture tests and do not pin an item count.
- **Rationale**: This is the repo's established zero-dependency source-audit pattern (`check-allowlist.sh`, `check-panic-allowlist.sh`); it can cover private items that `missing_docs` cannot and can be invoked independently in CI and from tests. A tokenizer-style state machine avoids false positives from declarations inside comments, strings, or attributes and handles tuple fields and `bitflags!` declarations.
- **Alternatives**: Add `syn` as a dev-dependency — no direct parser dependency exists today, and Constitution I prefers the existing lightweight audit pattern; run a manual review only — not fail-closed; use `#![deny(missing_docs)]` alone — does not cover private structs/fields and is not a repository contract test.

### 23.3 Accepted documentation forms and content

- **Decision**: Count only directly attached non-empty outer rustdoc forms: `///`, `/** ... */`, or `#[doc = "..."]`; reject ordinary `//`/`/* */` comments, empty docs, and `#[doc(hidden)]`. Require exported items to explain purpose plus observable behavior, errors, and transaction/lifetime/ownership/thread constraints where applicable; require structs and fields to explain role, invariants, units, and ownership/lifetime where applicable. CI enforces presence/non-empty presence; semantic completeness is a review obligation recorded in `contracts/documentation-coverage.md`.
- **Rationale**: Existing `Options` fields use ordinary `//` comments and several structs lack comments, so the gate must distinguish documentation from ordinary internal notes. Content requirements match FR-063 without pretending a source scanner can judge prose quality.
- **Alternatives**: Accept ordinary `//` comments — would let undocumented public API pass; enforce rigid section keywords mechanically — brittle for private fields and short variants, and would create false failures.

### 23.4 Fail-closed CI wiring

- **Decision**: Run `scripts/check-doc-comments.sh` in the CI `lint` job; add `tests/documentation_contract.rs` to run the script on the repository and on synthetic fixture roots that prove missing-public, missing-variant, missing-private-field, ordinary-comment, excluded-test, and accepted-doc cases. Extend `tests/verification_contract.rs` to pin the script in `lint` and keep the existing `doc` job (`RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`) independently pinned. Do not weaken or merge the rustdoc warning gate or `cargo test --doc`.
- **Rationale**: The `doc` job catches broken rustdoc links/warnings, not missing docs; FR-063 requires an independent automated source audit. Wiring into `lint` keeps `release-gate` (`needs: [format, lint, msrv, test, doc, examples]`) fail-closed without a new job.
- **Alternatives**: Add a new CI job — unnecessary extra entity because `lint` already hosts source audits; invoke the script only locally — not a CI gate; add adapter/exemption lists — violates the no-allowlist requirement.

### 23.5 Backfill order and baseline

- **Decision**: Land the contract, scanner, and synthetic fixture tests first; then backfill documentation in two disjoint file lanes (public facade files `src/db.rs`, `src/tx.rs`, `src/bucket.rs`, `src/cursor.rs`, `src/errors.rs`; internal codec/tree files `src/common/*.rs`, `src/node.rs`, `src/freelist.rs`, `src/os.rs`); finally enable the repository audit test/CI pin and close the traceability/docs tasks. Use `///` for every required comment, converting existing `//` field descriptions where appropriate and adding invariant/lifetime notes for internal structs.
- **Rationale**: A planning declaration scan found 37 production struct declarations across 10 files (including `PageFlags` inside `bitflags!`) after excluding `TestDb` and the `#[cfg(test)]` helper structs; many public methods already have `///`, while `Options` fields, `DB`'s tuple field, and numerous private/internal fields are undocumented. The source audit must recompute its own baseline; item counts are not pinned acceptance evidence.
- **Alternatives**: One huge mechanical commit — hard to review and conflicts with small-slice guidance; add docs to tests/examples — expands scope beyond the clarified source boundary.

## 24. Convergence and release-readiness design (CER-001–CER-012, 2026-12-15, `$speckit-plan`)

### 24.1 CD-1 — reader-pin exclusion lock

- **Decision**: Add `RawDB.meta_lock: RwLock<()>` (parking_lot). `begin_read` takes it (read) before the mapping read lock and holds it across snapshot, metadata read, and the freelist pin; `load_writable` takes it (write) across `release_pending_pages()` and `RawTx::load`, releasing it before the writer does any work. Lock order becomes `rwlock → meta_lock → current_mapping → meta0/meta1 → freelist`; no path takes `meta_lock` while holding a mapping, meta-slot, or freelist lock.
- **Rationale**: bbolt uses one `metalock` for both sides — `beginTx` holds it across `init` + `AddReadonlyTXID` (`db.go:772-805`) and `beginRWTx` holds it across `ReleasePendingPages` (`db.go:828-847`). Phase 38 made the reader side atomic under `current_mapping.read()` but left the writer's release under the writer lock only (`src/tx.rs:1777-1781`), so a reader preempted between `meta()` and `add_readonly_txid` can be passed by a release. A dedicated lock keeps one meaning per lock (Constitution IV) and keeps the critical sections as short as the reference's.
- **Alternatives**: Reuse `current_mapping.write()` for the release — rejected because `publish_meta_with_mapping` holds that lock across `write_meta` (including the fsync), so readers would block on every commit; hold the freelist lock across the whole reader begin — rejected because `meta()` takes meta-slot locks inside and would invert the leaf-lock order; accept the window and document it — rejected because FR-007 requires snapshot isolation and the TLA+ `PinWithSnapshot` invariant is the stated protocol.

### 24.2 CD-1a — deterministic test seam for the pin window

- **Decision**: Add two test hooks compiled under `cfg(any(test, debug_assertions))`, the same class as `BOLTDB_TEST_IO_FAILURE`: when `BOLTDB_TEST_PARK_BEGIN_READ=before_pin`, `begin_read` parks (1 ms sleep-poll, 30 s bound) after the snapshot and metadata read and before the pin until the file named by `BOLTDB_TEST_PARK_BEGIN_READ_RELEASE` exists. The regression runs through the existing child-process pattern (`tests/commit_order.rs` `spawn_child`): the child parks a reader thread inside `begin()`, then calls `begin_writable()` under a 2 s watchdog — it must not complete until the release file is created; before the fix it completes inside the watchdog and the child exits with a distinctive code. A Shuttle scenario (`scenario_pending_release_cannot_pass_an_unpinned_snapshot`) adds the data-level check: two generations with `pending[txid-1]` holding pages reachable from the reader's snapshot, a writer begin that releases and reallocates them, and the reader asserting its snapshot.
- **Rationale**: The existing DST scenario starts the writer only after the reader's `begin()` returns, so Shuttle never explores the window; the env hooks are process-global, so the child process isolates them from parallel tests; a file-based release avoids `set_var` racing the polling reader. The watchdog assertion is a negative check (no completion), which is deterministic under the lock and fails deterministically without it.
- **Alternatives**: A `cfg(test)` condvar static — unreachable from integration tests through the public API; Shuttle only — nondeterministic and cannot prove the lock; a production (always-compiled) hook — prohibited as the ERF-019 class of backdoor.

### 24.3 CD-2 — `Bucket::stats` source of truth

- **Decision**: For every subtree not materialized in the transaction, `RawTx::bucket_stats` walks the real pages (`MappedPage` via the transaction's mapping snapshot) exactly like `Bucket.forEachPage`: leaf `used = PAGE_HEADER_SIZE + LEAF_PAGE_ELEMENT_SIZE × (count − 1) + last.pos + last.ksize + last.vsize` (`count == 0 → PAGE_HEADER_SIZE`), branch `used = PAGE_HEADER_SIZE + BRANCH_PAGE_ELEMENT_SIZE × (count − 1) + last.pos + last.ksize`, `overflow` from the page header, `depth = max(depth, page depth + 1)`, nested-bucket elements recursed as `subStats`, `depth += subStats.depth`. For a page id present in the bucket's materialized node cache, the same numbers come from the node's `NodeData` so the documented writable-transaction staged-edit deviation (`writable_bucket_stats_include_staged_edits`) is preserved; read transactions have an empty cache and therefore report the file exactly. Inline buckets (`root == 0`) keep the inline-page accounting. The Go oracle gains `tests/go/interop` mode `stats <db>` (JSON `BucketStats` per bucket path from `Bucket.Stats()`), and `tests/interop.rs::bucket_stats_match_go_on_both_implementations_files` compares field by field on the Go-written fixtures and on Rust-written regime files; `TestBucket_Stats` is ported at 4096 and 16384 byte pages. `DB::stats().freelist_inuse` reports 0 when the free and pending sets are empty (CER-003) and otherwise the implementation's own estimate, recorded as a documented deviation (Go reports Go heap accounting of its id sets).
- **Rationale**: The probe showed the engine layout is already reference-identical (Go reads the Rust-written file with the same page counts and in-use bytes as its own); only the statistic was derived from a re-packing model (`NodeData::leaf_groups`), which is correct for staged nodes and wrong for committed pages. Walking the pages is the reference algorithm (`bucket.go:614-693`) and makes the file the single source of truth (Constitution IV).
- **Alternatives**: Keep the model and document the divergence — rejected because SC-015 claims statistics parity and monitoring would read wrong page counts; record page counts at spill time — rejected as a second source of truth that is invalid after reopen or for Go-written files.

### 24.4 CD-3 — statistics counters

- **Decision**: Mirror the reference: `split += 1` each time `NodeArena::split_node_id` returns a right node (`IncSplit`, `node.go:263`); `rebalance += 1` for every node that was unbalanced, before the threshold return (`IncRebalance`, `node.go:372`); `rebalance_time_ns` measured around `rebalance_all` in `rebalance_bucket_live` when at least one rebalance was counted (`IncRebalanceTime`, `tx.go:197`). The arena reports the events through the `SpillSink` trait (`split()`, `rebalanced()` default no-op methods) so `RecordingSink`/`TestNodeSource` test sinks stay unchanged. The D6 exclusion and the "folded into spill" wording are retired in `spec.md`, `api-contract.md`, `arch.md` §7b, and the `TxStats` rustdoc.
- **Rationale**: Since T330 the engine runs an explicit rebalance pass, so the zero counters contradict both the architecture document and the reference; the user-visible statistic is wrong, not merely undocumented.
- **Alternatives**: Keep zeros and fix the wording only — rejected because `split` was never part of the exclusion and the counters are observable API.

### 24.5 CD-4 — evidence provenance

- **Decision**: `verification_evidence_is_not_stale_for_the_checked_out_revision` additionally fails when `recorded == HEAD` and `git status --porcelain -- src tests examples benches fuzz scripts verify Cargo.toml Cargo.lock` is non-empty. `scripts/run-fuzz.sh` defaults `FUZZ_SEED` to the CI seed `20261208` and the evidence writer refuses an empty seed. The regeneration order is fixed: land the implementation commits (T346), run `FUZZ_SEED=20261208 scripts/run-integrated-verification.sh` and `scripts/build-verification-report.py`, commit `verify/evidence/*` so `recorded` names the implementation commit (an ancestor of `HEAD` with no source diff), and only then run the integrated gate as release evidence.
- **Rationale**: The bundle currently pins `99b33dc`, a revision whose code still contains ERF-001–ERF-009, and the staleness test compares revisions only (`tests/verification_contract.rs:362-422`). A commit is the identity the manifest schema already names; a clean-tree guard closes the gap without a second identity scheme.
- **Alternatives**: Record a working-tree hash instead of a commit — rejected because CI checkouts are clean and the manifest schema pins a revision; defer regeneration until the release tag — rejected because the default gate would keep certifying the wrong revision.

### 24.6 CD-5 — mutation evidence format

- **Decision**: Pin `cargo-mutants 27.1.0` in CI (currently a floating `--locked` install; 27.1.0 is the local version). After the run, `scripts/mutation-budget.py target/mutants/mutants.out` reads `outcomes.json` (per-mutant outcomes and summary counts) together with `mutants.json` (function names), cross-checks the `caught.txt`/`missed.txt`/`timeout.txt`/`unviable.txt` lists, computes the named budget (functions matching `rebalance|merge|split|spill|seek|next|prev`: caught / named viable ≥ 90 %) and the overall budget (caught over total−unviable ≥ 85 %), writes `verify/evidence/mutation/last-run.json`, and exits non-zero below budget. The first run without a previous evidence file records a `baseline` marker and does not fail; the schema lives in `verify/evidence/schemas/mutation-evidence.schema.json` and `tests/verification_contract.rs` pins the script, the schema, the CI step, and the two budget constants.
- **Rationale**: The documented `mutants.out` layout is `outcomes.json`, `mutants.json`, `diff/`, `logs/`, and the four list files, and the docs declare the format unstable — hence the version pin. `outcomes.json` carries the summary counts the budget needs without parsing stdout.
- **Alternatives**: Parse the human-readable stdout — unstable across versions; `--in-diff`/`--iterate` — PR-scoped incremental runs, not the scheduled budget.

### 24.7 CD-6 — crate metadata and packaging

- **Decision**: Add `description`, `license = "Apache-2.0"`, `repository = "https://github.com/savechina/boltdb-rs"`, `documentation = "https://docs.rs/boltdb-rs"`, `readme = "README.md"`, `keywords = ["boltdb", "bbolt", "embedded-database", "key-value", "btree"]`, `categories = ["database-implementations"]`, and `include = ["src/**", "examples/**", "LICENSE", "README.md", "Cargo.toml"]`. Add `CHANGELOG.md` (Keep a Changelog; an `## [Unreleased]` section stating the v1.4.0 boundary and every documented deviation — no version heading beyond the `0.0.1` that `Cargo.toml` declares) and `SECURITY.md` (supported versions, private reporting channel, 7-day response target). The version stays `0.0.1`: Phase 39 never bumps `Cargo.toml`'s `version` or README's `boltdb-rs = "0.0.1"`; any later release bump is a separate owner decision outside this phase (owner, 2026-12-16). `tests/verification_contract.rs::crate_manifest_metadata_and_package_include_are_complete` pins the manifest keys and asserts `cargo package --list --allow-dirty` emits nothing outside the include list.
- **Rationale**: `cargo package --list` currently ships 463 files including `verify/` (2.1 MB), `docs/specs`, the Go oracle, and scripts; crates.io renders the description, license, repository, and documentation links; `categories` must come from the crates.io list and keywords are limited to five. An allow-list cannot drift when new evidence trees appear.
- **Alternatives**: An `exclude` deny-list — drifts as new trees are added; publish without metadata — rejected as CER-010.

### 24.8 Tools and dependencies

- **Decision**: No new crate dependency. `cargo-mutants` is pinned to 27.1.0 in CI only. The Go oracle `stats` mode uses the existing `encoding/json` output path.
- **Rationale**: Constitution I/VI; the only new tool input is the already-installed mutation runner.
- **Alternatives**: Add a `toml` dev-dependency to parse the manifest in the contract test — the repo's contract tests already use string-level checks on `Cargo.toml`; keep that pattern.

## 25. Public-surface compatibility repair design (PCA-001–PCA-007, 2026-12-17, `$speckit-clarify` + `$plan-ceo-review` + `$plan-eng-review`)

> **Historical audit snapshot (superseded):** This section records the 2026-12-17 Phase 41/42 baseline (179 provided / 62 excluded before Phase 42; 209 provided / 32 excluded at Phase 42 closure). Phase 43 (CD-12) moved all 32 library symbols into scope, and Phase 44 (CD-15) ported the 44 non-library entry points. Current status is **241 provided / 0 excluded** and **282 mapped / 0 excluded** (see `spec.md` decision record and `contracts/reference-symbols.md`). Statements below that logging, `Tx.WriteFlag`, `OpenFile`, `Compact`, surgery, repair, `Tx.Check`, or CLI remain excluded or are follow-up `002-bolt-admin` work are historical and superseded by Phases 43–44.

**Question.** Is every bbolt v1.4.0 database feature compatible with the Rust port, and is the spec repaired where it is not? The audit enumerated the exported `bbolt` package surface with a Go-source parser (`scripts/build-reference-symbol-ledger.py`) and cross-checked the result against `go doc -all`: 241 symbols — package-level types/functions/constants/vars, public fields, methods, interface methods, and the `bbolt/errors` package aliased by `errors.go`. 179 are provided by the foundation, 62 are excluded. Every engine behavior traced during the audit (`Bucket::get` on a nested-bucket key, read-only `commit`, sequence wrap, freelist transition flush at open, read-only open never creating a file, page-size discovery, statistics fields and `Sub`/`difference` gauge rule) matches the reference. The gaps are at the boundary and in its evidence, not in the engine.

**Why a generated ledger rather than a hand list (CD-8).** CER-009 showed that a hand-maintained §10 drifts: `Tx.WriteFlag`, `Options.String`, `BucketStructure`, `DefaultFillPercent`, `Logger`/`DefaultLogger`, `Bucket.MoveBucket`, `Compact`, and the `Open` mode parameter were all absent while `tests/api_surface.rs` passed, because the test only checked that twelve hard-coded tokens appear in the contract. Alternatives considered:

| Approach | Verdict |
|---|---|
| Keep the hand list and add the missing tokens | Rejected: the same drift recurs at the next bbolt symbol; nothing ties §10 to the oracle |
| Parse the Go oracle live in every CI job | Rejected as the only gate: the oracle checkout is an external dependency of a Rust lint job and fails for reasons unrelated to the crate |
| Generated ledger + bidirectional contract test + optional live `--check` | **Chosen**: the ledger is a committed artifact that the test always verifies; the live check runs only where the oracle exists (`BBOLT_ROOT`) and never fails open |

The classification (symbol → `Provided` form or `Excluded` reason) is a dict inside the generator on purpose: it is the single place a reviewer edits when a decision changes, the generator refuses to run with an unclassified symbol or a stale entry, and `--check` makes the committed ledger byte-reproducible. A YAML sidecar would add a parser without removing the hand-maintained step.

**Creation mode (CD-7).** Go has no default for `Open`'s `mode`; the caller always passes one (`0600` in the README, `0666` in the tests and CLI). Rust `OpenOptions` defaults to `0o666 & !umask`. Defaulting `Options::mode` to `0o666` keeps every existing user's file mode unchanged while giving callers the reference parameter; defaulting to `0o600` would be a silent behavior change for a 0.0.1 crate with users and is not what the reference does. The option is applied only on the create path, so an existing file's mode is never rewritten, a read-only open still cannot create a file (Go `O_RDONLY` without `O_CREATE`), and `Tx::copy_file` keeps preserving the source mode (FR-036). On non-Unix hosts the builder is a no-op, mirroring `Options::mmap_flags` being raw host behavior.

**Parity evidence (CD-9).** FR-058 required "at least one executable Rust validation artifact" per row but not that the artifact exercise the Go assertion; rows 4 and 251 passed with adjacent tests. The amendment requires the assertion class — error kind, return shape, or committed state — and the matrix cites constant-only or adjacent tests explicitly, never alone. `TestBucket_Get_IncompatibleValue` needs the spilled-child variant because the writable path (`leaf_for_key` + `flags() & BUCKET_LEAF_FLAG == 0`) and the read-only path (`MappedPage::is_bucket`) are different code; an inline child would exercise only the parent leaf.

**What the audit did not change.** No engine, format, transaction, concurrency, or error-contract behavior changes; no new dependencies; the crate version stays `0.0.1` (CD-6). `Compact`, surgery, repair, `Tx.Check`, and CLI workflows remain FR-010 exclusions; "compact" in the owner request was read as "compat" and recorded as Clarification Session 2026-12-17 Q1.

### 25.1 Reference feature implementation design (PCA-007, CD-10/CD-11, Phase 42)

**Why these 30 symbols and not the other 32.** The 62 unimplemented symbols split by cost and risk: the engine-adjacent set is format-neutral, testable against the oracle, and needs no new design principle; pluggable logging needs a public trait or callback design (FR-034 reserves the public shape), `Tx.WriteFlag` needs a custom-flags re-open path for one method, and `OpenFile` is a test hook. The owner asked which features to implement; the default implemented the first set and named the second as the follow-up spec `002-bolt-admin` at this Phase 42 checkpoint. (Superseded by CD-12/Phase 43: all 32 are now provided; see §26.)

**Fill percent.** Go stores `FillPercent` on the `Bucket` handle and reads it from `node.bucket` at split/rebalance time (`node.go:237-243`, `:375`). Only the split clamps to `[0.1, 1.0]`. The rebalance threshold uses the original fill. The Rust engine already passes a fill parameter to `NodeArena::split`/`rebalance`; the port stores the value on the per-path transaction state `RawBucket` so every handle of a bucket in one transaction shares it (CT-6 deviation: Go handles are independent). `compact` relies on this: it sets `1.0` on each destination bucket for the densest pages. The threshold is computed in `f64` (`int(page_size × fill)`, `int(page_size × fill / 2)`) to reproduce Go's `float64` arithmetic exactly; the previous `f32` computation was value-identical only for the default.

**Consistency check.** `Tx.Check` walks reachability from both metas and the freelist page, recurses buckets and (optionally) a page subtree, reports pages below the high-water mark that are neither reachable nor freed, and verifies key order per page; its messages (`page %d: already freed`, `page %d: unreachable unreferenced page`, `page %d: key out of order: ...`) are the contract. The Rust port keeps the messages byte-equal, returns a `Vec<CheckError>` instead of a channel (CD-11), and reads through one page view: a writable transaction's staged pages are rendered from the node arena, everything else from the mapping snapshot. The existing `tests/page_graph.rs` checker already proves the same invariants for tests; T366 promotes it into `src/check.rs` so production and tests share one implementation.

**Strict mode.** Go panics (`"check fail: " + joined`) inside `Commit` after the data write and before the meta write, relying on `DB.Update`'s deferred rollback. Rust returns `Error::CheckFailed` with the same text, does not publish the meta generation, and rolls back — the same durable outcome without a panic (FR-015, CD-11).

**Compaction.** `Compact` is a pure public-API workflow (walk + create/put + commit every `txMaxSize` bytes) that produces an ordinary database; the Rust port is a free function `boltdb::compact` with the same error behavior (`BucketExists` for a non-empty destination, first error after rolling back the open destination transaction). Evidence: logical equality via the Go dump harness and `check`, size reduction after churn, multiple commits under a small `tx_max_size`.


## 26. Remaining reference surface: logging, write flag, open hook (PCA-008, 2026-12-18, `$plan-ceo-review` + `$plan-eng-review`)

**Logger.** `logger.go` defines a 12-method interface (`Debug/Debugf`, `Info/Infof`, `Warning/Warningf`, `Error/Errorf`, `Fatal/Fatalf`, `Panic/Panicf`) and a `DefaultLogger` wrapping `*log.Logger` with a `debug` gate; `Open` installs `discardLogger` when `Options.Logger` is nil and every engine site compares against it to skip debug output. The Rust port uses a `Send + Sync` trait with six `fmt::Arguments` methods and six defaulted `*f` aliases (CD-13 FR-034 exception); `DefaultLogger` reproduces the `LEVEL: message` header and `Ldate|Ltime` stamp in UTC. Engine sites: ~60 in `db.go`/`tx.go`/`bucket.go`, including `Errorf` on open/lock/map/mlock/writeAt/fdatasync failures and `Debugf` around Begin/Commit/bucket operations with `%q` keys — ported with a Go-compatible `%q` helper and Go `GOOS`/`GOARCH` names.

**Rust logger crates (CD-14).** Rust libraries emit to the `log` facade and let the application pick a backend; `env_logger`, `log4rs`, `simplelog`, and `femme` are `log` backends, and `tracing` is a separate facade that `tracing-log`'s `LogTracer` feeds from `log` records (text events, levels preserved, no spans). The parity `Logger` trait cannot be replaced by `log::Log` (the 12 reference method names are the contract), so the port keeps the trait for Go-shaped callers and makes the facade the Rust-native default: an unset logger sends the same reference text to `log` at target `boltdb`, silent until a backend exists; an installed logger owns the output and the facade stays silent. No adapter type and no backend dependency. Native `tracing` spans (`txid`, `writable`, bucket/key fields) would need an optional `tracing` dependency and a span design across transaction lifetimes — a documented non-goal of this spec: not a compatibility item and not deferred elsewhere (owner confirmation 2026-12-18e).

**Tx.WriteFlag.** `WriteTo` re-opens the path with `os.O_RDONLY|tx.WriteFlag` so `O_DIRECT` can avoid page-cache trashing for databases larger than RAM; the Rust port keeps the snapshot path for flag 0 and re-opens with Unix `custom_flags` through the open hook otherwise, using a page-aligned staging buffer.

**Options.OpenFile.** `func(string, int, os.FileMode) (*os.File, error)`, documented as "useful for writing hermetic tests"; used by `Open` and the `WriteTo` re-open. The Rust hook is `Arc<dyn Fn(&Path, i32, u32) -> io::Result<File> + Send + Sync>` with Go-style flags exported as `open_flags`.

**Evidence.** No Go test covers these symbols; the oracle gains a `log` mode and the Rust lines must be equal after path normalization (FR-067f).


## 27. Parity completion: CLI example, surgery feature, fault injection (PCA-009, 2026-12-18, `$speckit-clarify`)

**CLI.** `cmd/bbolt` (Cobra) exposes `info`, `stats`, `dump`, `page`, `page-item`, `buckets`, `keys`, `get`, `pages`, `bench`, `compact`, `check`, `inspect`, `version`, and `surgery` subcommands; its tests assert output text, exit codes, and usage/required-flag errors. Porting it as `examples/bbolt.rs` keeps the crate a library while giving every command test a Rust twin that can be diffed against the Go CLI built from the oracle.

**Surgery.** `internal/surgeon` operates on raw pages (`RevertMetaPage`, `CopyPage`, `ClearPage` with overflow handling, freelist abandon/rebuild, meta validate/update) and `xray.go` finds page paths to keys/buckets. Raw page access is outside the default public surface, so the port is the opt-in Cargo feature `surgery` (off by default, no dependency) whose module owns the page casts; `internal/common.Page.Dump` lives there as `xray::dump_page`.

**Failpoints and power loss.** `gofail` injects failures at named points (`mmap`, `munmap`, `mlock`, `ResizeFile`, `fdatasync`, `writeAt`, ENOSPC); the Rust port already has `cfg(any(test, debug_assertions))` fault hooks and T380 extends them so each `TestFailpoint_*` has a twin. `dmflakey` and the robustness rigs need device-mapper; the Rust port injects the same fault classes (drop/short/error writes, failed sync) deterministically through the Phase 43 `Options::open_file` hook, which is exactly the hermetic-opening use the reference documents for `OpenFile`.

**Proof.** `tests/parity_contract.rs` turns the matrix into a gate: 282 rows, zero `Excluded`, every mapping citing an existing Rust artifact.
