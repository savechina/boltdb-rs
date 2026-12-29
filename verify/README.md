# verify/

Verification sources: the formal proofs/models plus the executable compatibility
evidence bundle (datasets, schema, ledger, report).

```text
verify/
  formal/                One formal-verification crate (crate name boltdb-formal)
    Cargo.toml           [workspace] + [package.metadata.verus] verify = true
    verus.json           Pinned Verus toolchain (version, rustup toolchain, sha256)
    src/                 Verus specs/proofs: bucket_verify, freelist_verify, node_arena_verify,
                         node_order_verify, page_verify, page_element_verify, page_index_verify,
                         tx_state_verify, unsafe_boundary_verify, trusted
    kani/                Kani bounded harnesses, mounted into the root crate under cfg(kani)
      kani.json          Pinned Kani/CBMC/Rust toolchain
      harnesses.json     Named harness inventory
      <feature>.rs       One feature harness (also the canonical sample)
  specs/
    BoltCommon.tla, BoltCommit.tla/.cfg, BoltBtree.tla/.cfg
                         Coupled TLA+ models of commit/freelist/pins and B+tree state
    outcomes.json        Declared defect-matrix outcomes
    tla2tools.json       Pinned TLC toolchain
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
  partition preservation, deletion of the matching separator and page ID,
  and both minimum split sizes for a splittable node. `tx_state_verify.rs` proves the transaction lifecycle transition
  outcomes (begin/commit/rollback/drop, read-only rejection, txid publication).
  `formal_pin` pins these mirrors to production `split_node_index`,
  `NodeArena::split`/`rebalance`, `MappedPage` element indices, and
  `DB`/`Tx` lifecycle behavior. `freelist_verify.rs`, `node_arena_verify.rs`,
  and `unsafe_boundary_verify.rs` prove freelist accounting, arena
  generation/ownership, and the FR-045 unsafe-boundary contracts alongside the
  format, order, and lifecycle mirrors.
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
- `verify/specs/BoltCommon.tla`, `BoltCommit.tla` (+ `BoltCommit.cfg`), and
  `BoltBtree.tla` (+ `BoltBtree.cfg`) are coupled TLA+ models of parity-free
  highest-valid metadata selection, atomic commit/rollback, torn writes,
  reader-pinned freelist pages, immutable mapping snapshots, fixed lock order,
  stale handles, and B+tree split/merge/rebalance/spill/repair.
  `verify/specs/outcomes.json` declares the defect matrix and
  `verify/specs/tla2tools.json` pins the TLC toolchain; `scripts/verify.sh tla`
  verifies Java and the pinned jar checksum, runs the defect matrix, and fails
  closed when Java or the pinned jar is missing, unfetchable, or mismatched (no
  silent skip).
- The whole tree is driven end-to-end by
  `scripts/run-integrated-verification.sh` (Verus + congruence + property + DST
  + fuzz + evidence contract + Kani gate); it widens the inline `tests/`
  property/DST budgets in place rather than keeping separate wrapper scripts,
  and `verify/evidence/` is validated by
  `scripts/validate-verification.py --strict`.


## B+tree review against bbolt v1.4.0

Run the following in a clean checkout with the pinned bbolt path in
`BBOLT_ROOT` and the verification tools installed.

```sh
python3 scripts/qualification.py --reference "$BBOLT_ROOT"
cargo test --test formal_coverage_contract
cargo test --lib node::node_observations
cargo test --test interop branch_routing_after_rollback_merge_and_collapse_matches_bbolt
cargo test --test transaction rebalance_uses_unclamped_fill_like_go
python3 scripts/check-scan-guards.py
scripts/run-integrated-verification.sh
```

Verus checks ordered sequences and paired branch inodes under explicit
preconditions. Kani runs the production split and root-collapse helpers
within the bounds in `formal/kani/harnesses.json`. The Rust suite exercises
each uniform split input again without a model checker.

TLC checks publication and routing on three leaves in all six cache
orders. The negative controls edit disposable Rust copies and require
the corresponding assertion to fail. The interop test starts from a
Go image, exercises rollback, merge and root collapse with both freelists,
and checks the reopened contents with Go. These checks leave unbounded
sequences of disk operations on arbitrary trees outside the proof.

For release qualification, run the release profile and then
`python3 scripts/check-invariants.py target/verification`. The checker
requires the TLC witnesses, the paired bbolt case and both complete Rust suites.
