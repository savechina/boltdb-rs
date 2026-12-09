//! Verus contract model for the four retained FR-045 `unsafe` boundary
//! categories in `src/db.rs` and `src/tx.rs`.
//!
//! Verus cannot model Rust lifetimes, `mmap` ownership, or `transmute` directly.
//! Each retained boundary therefore gets an explicit *contract model*: named
//! preconditions (lifetime, bounds, alignment, truncation/remap, aliasing) and
//! proofs that the documented conditions imply the safety obligation the
//! `SAFETY(FR-045)` comment claims. The ledger links every model to the source
//! boundary, the allowlist audit (`scripts/check-allowlist.sh`), and the dynamic
//! ownership/concurrency/malformed-input tests.
//!
//! Categories:
//! 1. initial writable-file mapping construction (`db.rs` `map_opts.map`);
//! 2. commit replacement mapping construction (`db.rs` `Mmap::map`);
//! 3. committed-snapshot lifetime branding (`db.rs` `MappingSnapshot::slice_tx`);
//! 4. writable-transaction arena lifetime branding (`tx.rs` `byte_alloc`).

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::prelude::*;

verus! {

/// A byte span `[off, end)` lies inside a mapping of length `mapped_len`.
pub open spec fn access_within(off: int, end: int, mapped_len: int) -> bool {
    0 <= off && off <= end && end <= mapped_len
}

/// Multiplication helper that gives the alignment existential a usable trigger.
pub open spec fn mult(k: int, align: int) -> int {
    k * align
}

/// An offset is `align`-aligned when it is an integer multiple of `align`.
pub open spec fn aligned(offset: int, align: int) -> bool {
    align > 0 && exists|k: int| #[trigger] mult(k, align) == offset
}

// ---------------------------------------------------------------------------
// Category 1: initial writable-file mapping construction.
// ---------------------------------------------------------------------------

/// Preconditions of the initial mapping: the database file is locked, the mapped
/// length is non-negative and never exceeds the checked file length.
pub open spec fn initial_mapping_wf(file_locked: bool, mapped_len: int, file_len: int) -> bool {
    file_locked && 0 <= mapped_len && mapped_len <= file_len
}

/// Any access accepted inside the mapping is also inside the underlying file.
pub proof fn lemma_initial_access_within_file(
    file_locked: bool,
    mapped_len: int,
    file_len: int,
    off: int,
    end: int,
)
    requires
        initial_mapping_wf(file_locked, mapped_len, file_len),
        access_within(off, end, mapped_len),
    ensures
        end <= file_len,
{
}

/// A page start computed as `pgid * page_size` is page-size aligned.
pub proof fn lemma_page_start_aligned(pgid: int, page_size: int)
    requires
        page_size > 0,
    ensures
        aligned(pgid * page_size, page_size),
{
    assert(mult(pgid, page_size) == pgid * page_size);
    assert(aligned(pgid * page_size, page_size));
}

// ---------------------------------------------------------------------------
// Category 2: commit replacement mapping construction.
// ---------------------------------------------------------------------------

/// Preconditions of a replacement mapping: it was constructed before
/// publication, covers the required high-water mark, and stays within the
/// platform maximum.
pub open spec fn replacement_mapping_wf(
    constructed: bool,
    new_len: int,
    need: int,
    max_map: int,
) -> bool {
    constructed && 0 <= need && need <= new_len && new_len <= max_map
}

/// A replacement mapping covers the required size.
pub proof fn lemma_replacement_covers_need(
    constructed: bool,
    new_len: int,
    need: int,
    max_map: int,
)
    requires
        replacement_mapping_wf(constructed, new_len, need, max_map),
    ensures
        need <= new_len,
        new_len <= max_map,
{
}

/// Metadata is never published before its replacement mapping exists, so a
/// remap failure aborts without publishing (truncation/remap precondition).
pub open spec fn publish_order(mapping_built: bool, metadata_published: bool) -> bool {
    metadata_published ==> mapping_built
}

pub proof fn lemma_publish_requires_built(mapping_built: bool, metadata_published: bool)
    requires
        publish_order(mapping_built, metadata_published),
        metadata_published,
    ensures
        mapping_built,
{
}

// ---------------------------------------------------------------------------
// Category 3: committed-snapshot lifetime branding.
// ---------------------------------------------------------------------------

/// Preconditions of the `MappingSnapshot::slice_tx` branding: the owning `Arc`
/// stays alive for `'tx`, the span was checked against the snapshot length, the
/// reachable pages are immutable under copy-on-write plus the writer lock, and
/// no mutable alias to the mapping exists.
pub open spec fn snapshot_branding_wf(
    owner_arc_alive: bool,
    span_checked: bool,
    immutable: bool,
    mutable_alias: bool,
) -> bool {
    owner_arc_alive && span_checked && immutable && !mutable_alias
}

/// The branded reference keeps its owner alive and aliases only immutable bytes.
pub proof fn lemma_snapshot_branding_safe(
    owner_arc_alive: bool,
    span_checked: bool,
    immutable: bool,
    mutable_alias: bool,
)
    requires
        snapshot_branding_wf(owner_arc_alive, span_checked, immutable, mutable_alias),
    ensures
        owner_arc_alive,
        !mutable_alias,
{
}

/// A branded span remains within the snapshot's committed length.
pub proof fn lemma_snapshot_branded_bounds(
    owner_arc_alive: bool,
    span_checked: bool,
    immutable: bool,
    mutable_alias: bool,
    off: int,
    end: int,
    committed_len: int,
)
    requires
        snapshot_branding_wf(owner_arc_alive, span_checked, immutable, mutable_alias),
        access_within(off, end, committed_len),
    ensures
        end <= committed_len,
{
}

// ---------------------------------------------------------------------------
// Category 4: writable-transaction arena lifetime branding.
// ---------------------------------------------------------------------------

/// Preconditions of the `byte_alloc` branding: the append-only arena is owned by
/// `RawTx` for `'tx`, allocations are append-only and never freed during `'tx`,
/// and the returned slice has no mutable alias.
pub open spec fn arena_branding_wf(
    arena_owned_for_tx: bool,
    append_only: bool,
    not_freed: bool,
    mutable_alias: bool,
) -> bool {
    arena_owned_for_tx && append_only && not_freed && !mutable_alias
}

/// The branded arena slice points into storage that lives for the transaction
/// and is never mutated through another alias.
pub proof fn lemma_arena_branding_safe(
    arena_owned_for_tx: bool,
    append_only: bool,
    not_freed: bool,
    mutable_alias: bool,
)
    requires
        arena_branding_wf(arena_owned_for_tx, append_only, not_freed, mutable_alias),
    ensures
        arena_owned_for_tx,
        append_only,
        not_freed,
        !mutable_alias,
{
}

// ---------------------------------------------------------------------------
// Executable mirrors — plain-cargo congruence pins in `src/formal_pin.rs`.
// ---------------------------------------------------------------------------

/// Executable bounds check: `[off, end)` lies inside a mapping of `mapped_len`.
pub exec fn access_within_exec(off: usize, end: usize, mapped_len: usize) -> (ok: bool) {
    off <= end && end <= mapped_len
}

/// Executable publish-order check: metadata publication requires the mapping
/// to have been built first.
pub exec fn publish_order_exec(mapping_built: bool, metadata_published: bool) -> (ok: bool)
    ensures
        ok == publish_order(mapping_built, metadata_published),
{
    !metadata_published || mapping_built
}

/// Executable snapshot-branding precondition check.
pub exec fn snapshot_branding_check(
    owner_arc_alive: bool,
    span_checked: bool,
    immutable: bool,
    mutable_alias: bool,
) -> (ok: bool)
    ensures
        ok == snapshot_branding_wf(owner_arc_alive, span_checked, immutable, mutable_alias),
{
    owner_arc_alive && span_checked && immutable && !mutable_alias
}

/// Executable arena-branding precondition check.
pub exec fn arena_branding_check(
    arena_owned_for_tx: bool,
    append_only: bool,
    not_freed: bool,
    mutable_alias: bool,
) -> (ok: bool)
    ensures
        ok == arena_branding_wf(arena_owned_for_tx, append_only, not_freed, mutable_alias),
{
    arena_owned_for_tx && append_only && not_freed && !mutable_alias
}

} // verus!
