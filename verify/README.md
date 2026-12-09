# verify/

Verification sources: the formal proofs/models plus the executable compatibility
evidence bundle (datasets, schema, ledger, report).

```text
verify/
  formal/                One formal-verification crate (crate name boltdb-formal)
    Cargo.toml           [workspace] + [package.metadata.verus] verify = true
    verus.json           Pinned Verus toolchain (version, rustup toolchain, sha256)
    src/                 Verus specs/proofs: page_verify, page_element_verify, page_index_verify, node_order_verify, tx_state_verify, bucket_verify, trusted
    kani/                Kani bounded harnesses, mounted into the root crate under cfg(kani)
      kani.json          Pinned Kani/CBMC/Rust toolchain
      harnesses.json     Named harness inventory
      <feature>.rs       One feature harness (also the canonical sample)
  specs/
    Bolt.tla, Bolt.cfg   TLA+ model of the bbolt commit protocol
  evidence/              Dataset/schema/ledger/report compatibility bundle
```

Why one crate with a `kani/` subdir rather than two crates: Verus must be a lone
out-of-workspace crate processed only by `cargo verus verify`, while Kani must
compile *inside the real crate* under `cfg(kani)` to model-check production
code. `verify/formal/kani/page_format.rs` is therefore `#[path]`-mounted by
`src/lib.rs`, and is deliberately not part of the Verus crate's module tree.

- Verus proofs run via `scripts/verify.sh verus` (pinned release under
  `~/.verus`, overridable with `VERUS_HOME`); `src/formal_pin.rs` mounts the
  same physical mirrors under plain `cargo test` and pins them to the
  production `PageHeader`/`InBucket` and mapped page-element span boundaries.
  `verify/formal/src/page_element_verify.rs` proves checked leaf/branch
  key/value span arithmetic for all page lengths; `page_index_verify.rs` proves
  the preceding `index < count` and fixed element-header span checks.
  `node_order_verify.rs` proves lexicographic key totality, split/merge
  partition preservation, parent-separator removal, and the raw split-index
  bound. `tx_state_verify.rs` proves the transaction lifecycle transition
  outcomes (begin/commit/rollback/drop, read-only rejection, txid publication).
  `formal_pin` pins these mirrors to production `split_node_index`,
  `NodeArena::split`/`rebalance`, `MappedPage` element indices, and
  `DB`/`Tx` lifecycle behavior.
- Kani harnesses live only at `verify/formal/kani/<feature>.rs`, are listed in
  `verify/formal/kani/harnesses.json`, and are mounted into the root crate only
  under `cfg(kani)`. `scripts/verify.sh kani` verifies the `kani.json` pin,
  compares `cargo kani list --format json` bidirectionally with the manifest,
  and runs the registered harnesses. The release/integrated gate fails closed
  when Kani is absent or mismatched; a local run may skip only with
  `BOLTDB_KANI_ALLOW_SKIP=1`, and that skip is not release evidence.
- `verify/formal/src/` remains Verus-only. No Kani proof may live there, and no
  `verify/formal/kani/samples/` tree exists: each feature harness is its own
  canonical sample.
- `verify/specs/Bolt.tla` models parity-free highest-valid metadata selection,
  atomic commit/rollback, torn writes, reader-pinned freelist pages, immutable
  mapping snapshots, fixed lock order, stale handles, and abstract B+tree
  split/merge/rebalance/spill/repair. The TLC toolchain is pinned in
  `verify/specs/tla2tools.json`; run the fail-closed `scripts/verify.sh tla`
  gate per `verify/specs/README.md`.
- The whole tree is driven end-to-end by
  `scripts/run-integrated-verification.sh` (Verus + congruence + property + DST
  + fuzz + evidence contract + Kani gate); it widens the inline `tests/`
  property/DST budgets in place rather than keeping separate wrapper scripts,
  and `verify/evidence/` is validated by
  `scripts/validate-verification.py --strict`.
