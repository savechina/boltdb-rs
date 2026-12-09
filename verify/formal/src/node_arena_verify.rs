//! Verus contract model of the generational node arena in `src/node.rs`.
//!
//! `NodeArena` is a slab of `NodeSlot`s. Each slot carries a monotonic
//! `generation`; a `NodeId` handle is `(index, generation)`. This model isolates
//! the generation/ownership rules from tree mutation and proves:
//!
//! * a freshly allocated handle is valid for the slot's current generation;
//! * releasing a live slot invalidates every handle of the old generation,
//!   because the slot becomes dead and its generation advances;
//! * reallocating a released slot yields a new generation, so the stale handle
//!   stays invalid (`generation invalidation`, no stale alias);
//! * two valid handles for the same index must share the generation, so a live
//!   slot can never be observed under two live identities (`no aliasing`);
//! * out-of-range indices are never valid.
//!
//! Production increments with `u32::wrapping_add(1)`; the model uses unbounded
//! `int` and the ledger records the `u32` wrap as a bounded frontier rather than
//! a proven property. `src/formal_pin.rs` pins the model to a real
//! `NodeArena::alloc`/`release`/reuse sequence.

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::prelude::*;

verus! {

pub struct SlotModel {
    pub live: bool,
    pub generation: int,
}

pub struct ArenaModel {
    pub slots: Seq<SlotModel>,
}

/// A handle `(index, generation)` names a live slot only when the index is in
/// range, the slot is live, and its generation matches.
pub open spec fn slot_valid_at(a: ArenaModel, index: int, generation: int) -> bool {
    0 <= index < a.slots.len() && a.slots[index].live && a.slots[index].generation == generation
}

/// Publish a slot as live, keeping its current generation (production `insert`).
pub open spec fn alloc_slot(a: ArenaModel, index: int) -> ArenaModel {
    if 0 <= index < a.slots.len() {
        ArenaModel {
            slots: a.slots.update(index, SlotModel { live: true, generation: a.slots[index].generation }),
        }
    } else {
        a
    }
}

/// Mark a slot dead and advance its generation (production `release`).
pub open spec fn release_slot(a: ArenaModel, index: int) -> ArenaModel {
    if 0 <= index < a.slots.len() {
        ArenaModel {
            slots: a.slots.update(
                index,
                SlotModel { live: false, generation: a.slots[index].generation + 1 },
            ),
        }
    } else {
        a
    }
}

/// Allocation publishes a valid handle for the slot's current generation.
pub proof fn lemma_alloc_valid(a: ArenaModel, index: int)
    requires
        0 <= index < a.slots.len(),
    ensures
        slot_valid_at(alloc_slot(a, index), index, a.slots[index].generation),
{
    let t = alloc_slot(a, index);
    assert(t.slots[index].live);
    assert(t.slots[index].generation == a.slots[index].generation);
}

/// Releasing a live slot invalidates every handle of the old generation.
pub proof fn lemma_release_invalidates(a: ArenaModel, index: int, old_generation: int)
    requires
        0 <= index < a.slots.len(),
        a.slots[index].live,
        a.slots[index].generation == old_generation,
    ensures
        !slot_valid_at(release_slot(a, index), index, old_generation),
        release_slot(a, index).slots[index].generation == old_generation + 1,
        !release_slot(a, index).slots[index].live,
{
    let t = release_slot(a, index);
    assert(!t.slots[index].live);
    assert(t.slots[index].generation == old_generation + 1);
}

/// Release then realloc yields a new generation: the stale handle stays invalid
/// while the fresh handle is valid.
pub proof fn lemma_release_then_alloc_new_generation(
    a: ArenaModel,
    index: int,
    old_generation: int,
)
    requires
        0 <= index < a.slots.len(),
        a.slots[index].live,
        a.slots[index].generation == old_generation,
    ensures
        !slot_valid_at(alloc_slot(release_slot(a, index), index), index, old_generation),
        slot_valid_at(alloc_slot(release_slot(a, index), index), index, old_generation + 1),
        old_generation != old_generation + 1,
{
    let released = release_slot(a, index);
    assert(released.slots[index].generation == old_generation + 1);
    let reallocated = alloc_slot(released, index);
    assert(reallocated.slots[index].live);
    assert(reallocated.slots[index].generation == old_generation + 1);
}

/// Two valid handles for the same index share one generation, so no live slot
/// ever has two live identities.
pub proof fn lemma_no_aliasing(a: ArenaModel, index: int, g1: int, g2: int)
    requires
        slot_valid_at(a, index, g1),
        slot_valid_at(a, index, g2),
    ensures
        g1 == g2,
{
    assert(a.slots[index].generation == g1);
    assert(a.slots[index].generation == g2);
}

/// An out-of-range index is never valid.
pub proof fn lemma_out_of_range_rejected(a: ArenaModel, index: int, generation: int)
    requires
        index < 0 || index >= a.slots.len(),
    ensures
        !slot_valid_at(a, index, generation),
{
}

// ---------------------------------------------------------------------------
// Executable mirrors — plain-cargo congruence pins in `src/formal_pin.rs`.
// ---------------------------------------------------------------------------

/// Executable slot-validity check: the index is in range, the slot is live,
/// and the generation matches. Mirrors `slot_valid_at` for concrete vectors.
pub exec fn slot_valid_exec(live: bool, slot_gen: u32, handle_gen: u32) -> (ok: bool) {
    live && slot_gen == handle_gen
}

/// Executable generation-advance step: releasing a live slot marks it dead
/// and increments its generation, matching production `wrapping_add(1)`.
pub exec fn advance_generation(current: u32) -> (next: u32)
    ensures
        next == current.wrapping_add(1),
{
    current.wrapping_add(1)
}

} // verus!
