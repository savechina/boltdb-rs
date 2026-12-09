//! boltdb-formal — Verus verification sidecar for the boltdb-rs format, B+tree, and transaction lifecycle.
//!
//! NOT a workspace member: no ordinary build path compiles this crate. It is
//! processed exclusively by `cargo verus verify --manifest-path verify/formal/Cargo.toml`
//! (scripts/verify.sh verus), following the zenspace/formal "verified mirror +
//! congruence pin" pattern and bbtree's `src/proof/` trusted-periphery model.
//!
//! Mount discipline (anti-stale-copy): every verified module is a std-only
//! mirror of a production codec. The same physical `*_verify.rs` file is mounted
//! by the in-crate plain-cargo congruence tests in `src/formal_pin.rs` via
//! `#[path]`, so the mirror cannot silently drift from the real implementation.
//!
//! Trusted base: see `trusted.rs` — the ledger of every `external_body` bridge.

#![cfg_attr(verus_only, allow(unused_imports))]

use vstd::prelude::*;

pub mod bucket_verify;

pub mod trusted;

pub mod page_verify;
pub mod page_element_verify;
pub mod page_index_verify;
pub mod node_order_verify;
pub mod tx_state_verify;
pub mod freelist_verify;
pub mod node_arena_verify;
pub mod unsafe_boundary_verify;
