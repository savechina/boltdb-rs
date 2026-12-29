# Kani bounded harnesses

This directory is the canonical Kani tree for the production crate. Each
`<feature>.rs` file contains the bounded harness for that feature; there is no
separate `samples/` tree. Harnesses are mounted into the root crate from
`src/lib.rs` only under `#[cfg(kani)]`, so Kani compiles the real production
crate while the Verus sidecar remains independent.

## Toolchain pin

The release gate requires the exact versions in `kani.json`:

| Tool | Version |
| --- | --- |
| Kani | 0.68.0 |
| CBMC | 6.11.0 |
| Rust | 1.95.0 |

`scripts/verify.sh kani` fails rather than skipping when the toolchain is
missing or the installed versions do not match the pin.

## Canonical harness paths

| Feature | Canonical path | Module | Proofs | Bounds |
| --- | --- | --- | --- | --- |
| Page format | `verify/formal/kani/page_format.rs` | `kani_page_format` | 4 | 16-byte header; one leaf/branch element with arbitrary spans in a 128-byte page |
| Meta format | `verify/formal/kani/meta_format.rs` | `kani_meta_format` | 7 | 80-byte body; arbitrary fields; real FNV-1a checksum; dual-slot selection |
| Inode format | `verify/formal/kani/inode_format.rs` | `kani_inode_format` | 7 | one fixed leaf/branch element; symbolic 1-byte key/value; 64-byte buffers |
| Bucket header | `verify/formal/kani/bucket_header.rs` | `kani_bucket_header` | 2 | arbitrary root/sequence; buffer length 0..15 |
| Freelist format | `verify/formal/kani/freelist_format.rs` | `kani_freelist_format` | 4 | up to 4 IDs; 128-byte pages; `u16::MAX` boundary; truncated decode rejection, arbitrary u64 reader gap membership |
| Node arena | `verify/formal/kani/node_arena.rs` | `kani_node_arena` | 4 | uniform leaf split domain in `harnesses.json`, invalid handles and singleton root collapse |
| Transaction state | `verify/formal/kani/tx_state.rs` | `kani_tx_state` | 2 | nonzero u32 page size; arbitrary pgid/overflow; `i16` stat inputs |

The authoritative inventory, requirements, bounds, and owners are in
`harnesses.json`. The `tests/verification_contract.rs` suite rejects duplicate
feature/path/proof names, missing files or proofs, unregistered harness files,
and any `#[kani::proof]` under `verify/formal/src/`.

## Invocation

Run the complete fail-closed gate:

```sh
scripts/verify.sh kani
```

The gate verifies the pinned versions, runs `cargo kani list --format json`,
and requires discovery to match `harnesses.json` exactly before executing every
registered proof. To run one proof directly:

```sh
cargo kani --harness page_header_round_trips_every_bounded_value --exact --output-format terse
```

## Adding a harness

1. Add the proof to `verify/formal/kani/<feature>.rs`.
2. Mount the module in `src/lib.rs` under `#[cfg(kani)]`.
3. Register the feature, path, module, proof names, requirements, bounds, and
   owner in `harnesses.json`.
4. Run `scripts/verify.sh kani` and the verification-contract suite.

Do not add a second Kani tree, a `samples/` subtree, or harnesses under
`verify/formal/src/`.
