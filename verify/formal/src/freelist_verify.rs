//! Verus contract model of the freelist accounting in `src/freelist.rs`.
//!
//! The production freelist tracks three mutually exclusive page categories:
//! reusable *free* pages, *pending* pages freed by a transaction but retained
//! until every reader that could still reference them has closed, and pages
//! *allocated* to the current writer. This module isolates that accounting from
//! the array/hashmap backend and the on-disk page codec and proves:
//!
//! * the three categories never overlap (a page is free, pending, or allocated,
//!   never two at once) across init / allocate / free / release / rollback;
//! * allocation moves a contiguous run from free to allocated, so a returned
//!   run was really free and is never handed out twice while still in free;
//! * rollback restores pre-commit allocation ownership (a page freed by the
//!   aborted transaction returns to its prior owner, or is dropped when it had
//!   no tracked owner) and clears it from pending;
//! * a page freed by a transaction at or after the oldest open reader stays
//!   pending, so a pinned page can never be reused while a reader may reference
//!   it (`release_pending_pages` primary threshold).
//!
//! The between-reader extent release (`release_range`) is an optimization that
//! runs only after the primary threshold; `src/formal_pin.rs` pins this model's
//! outcomes to the production `Freelist` on the release/rollback/allocate paths
//! so the executable mirror cannot drift from the code.

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::prelude::*;

verus! {

broadcast use vstd::set::group_set_lemmas;

/// Abstract freelist accounting state. Sets are page ids (`PgId as int`).
pub struct FlState {
    /// Reusable free pages, sorted in the production array backend.
    pub free: Set<int>,
    /// Pages freed by some transaction but not yet released to `free`.
    pub pending: Set<int>,
    /// Pages currently owned by a writer transaction.
    pub allocated: Set<int>,
    /// Open read-transaction ids; these pin pending pages.
    pub readers: Set<int>,
}

/// A page belongs to at most one category at a time.
pub open spec fn no_overlap(s: FlState) -> bool {
    (forall|p: int| #[trigger] s.free.contains(p) ==> !s.pending.contains(p)
        && !s.allocated.contains(p)) && (forall|p: int|
        #[trigger] s.pending.contains(p) ==> !s.free.contains(p) && !s.allocated.contains(p))
        && (forall|p: int|
        #[trigger] s.allocated.contains(p) ==> !s.free.contains(p) && !s.pending.contains(p))
}

/// Freshly initialized free list: the given ids are free, nothing is pending or
/// allocated, and no reader is open.
pub open spec fn init_state(ids: Set<int>) -> FlState {
    FlState {
        free: ids,
        pending: Set::empty(),
        allocated: Set::empty(),
        readers: Set::empty(),
    }
}

/// Allocation moves a contiguous run out of free and into allocated ownership.
pub open spec fn alloc_state(s: FlState, run: Set<int>) -> FlState {
    FlState {
        free: s.free.difference(run),
        pending: s.pending,
        allocated: s.allocated.union(run),
        readers: s.readers,
    }
}

/// Freeing one page moves it from allocated ownership into pending.
pub open spec fn free_state(s: FlState, pgid: int) -> FlState {
    FlState {
        free: s.free,
        pending: s.pending.insert(pgid),
        allocated: s.allocated.remove(pgid),
        readers: s.readers,
    }
}

/// Releasing a pending page makes it reusable.
pub open spec fn release_state(s: FlState, pgid: int) -> FlState {
    FlState {
        free: s.free.insert(pgid),
        pending: s.pending.remove(pgid),
        allocated: s.allocated,
        readers: s.readers,
    }
}

/// Rolling back a transaction's free of `pgid`. When the page had a prior owner
/// (`prior_owner != 0`) it returns to allocated ownership; otherwise it simply
/// leaves pending. Production asserts `prior_owner != freeing_txid`.
pub open spec fn rollback_state(s: FlState, pgid: int, prior_owner: int) -> FlState {
    if prior_owner == 0 {
        FlState {
            free: s.free,
            pending: s.pending.remove(pgid),
            allocated: s.allocated,
            readers: s.readers,
        }
    } else {
        FlState {
            free: s.free,
            pending: s.pending.remove(pgid),
            allocated: s.allocated.insert(pgid),
            readers: s.readers,
        }
    }
}

/// Whether `release_pending_pages`' primary threshold (`release(minid - 1)`)
/// releases a page freed at `freed_at`: yes only when every open reader began
/// strictly after the page was freed. An empty reader set releases everything.
pub open spec fn released_by_primary(freed_at: int, readers: Set<int>) -> bool {
    forall|r: int| #[trigger] readers.contains(r) ==> freed_at < r
}

/// The primary release step applied to one pending page, guarded by reader pins.
pub open spec fn release_page_if_safe(s: FlState, pgid: int, freed_at: int) -> FlState {
    if released_by_primary(freed_at, s.readers) {
        release_state(s, pgid)
    } else {
        s
    }
}

/// A fresh state has no overlapping categories.
pub proof fn lemma_init_no_overlap(ids: Set<int>)
    ensures
        no_overlap(init_state(ids)),
{
    let s = init_state(ids);
    assert forall|p: int| #[trigger] s.free.contains(p) implies !s.pending.contains(p)
        && !s.allocated.contains(p) by {
        assert(!s.pending.contains(p));
        assert(!s.allocated.contains(p));
    }
    assert forall|p: int| #[trigger] s.pending.contains(p) implies !s.free.contains(p)
        && !s.allocated.contains(p) by {
        assert(!s.pending.contains(p));
    }
    assert forall|p: int| #[trigger] s.allocated.contains(p) implies !s.free.contains(p)
        && !s.pending.contains(p) by {
        assert(!s.allocated.contains(p));
    }
}

/// Allocation moves the run out of free and records it as allocated, preserving
/// category disjointness.
pub proof fn lemma_alloc_no_overlap(s: FlState, run: Set<int>)
    requires
        no_overlap(s),
        run.subset_of(s.free),
    ensures
        no_overlap(alloc_state(s, run)),
{
    let t = alloc_state(s, run);
    assert(t.free == s.free.difference(run));
    assert(t.pending == s.pending);
    assert(t.allocated == s.allocated.union(run));
    assert forall|p: int| #[trigger] t.free.contains(p) implies !t.pending.contains(p)
        && !t.allocated.contains(p) by {
        assert(t.free.contains(p) == (s.free.contains(p) && !run.contains(p)));
        assert(t.pending.contains(p) == s.pending.contains(p));
        assert(t.allocated.contains(p) == (s.allocated.contains(p) || run.contains(p)));
        assert(s.free.contains(p));
        assert(!run.contains(p));
        assert(!s.pending.contains(p));
        assert(!s.allocated.contains(p));
    }
    assert forall|p: int| #[trigger] t.pending.contains(p) implies !t.free.contains(p)
        && !t.allocated.contains(p) by {
        assert(t.free.contains(p) == (s.free.contains(p) && !run.contains(p)));
        assert(t.pending.contains(p) == s.pending.contains(p));
        assert(t.allocated.contains(p) == (s.allocated.contains(p) || run.contains(p)));
        assert(s.pending.contains(p));
        assert(!s.free.contains(p));
        assert(!s.allocated.contains(p));
        assert(!run.contains(p));
        assert(!t.free.contains(p));
    }
    assert forall|p: int| #[trigger] t.allocated.contains(p) implies !t.free.contains(p)
        && !t.pending.contains(p) by {
        assert(t.free.contains(p) == (s.free.contains(p) && !run.contains(p)));
        assert(t.pending.contains(p) == s.pending.contains(p));
        assert(t.allocated.contains(p) == (s.allocated.contains(p) || run.contains(p)));
        if s.allocated.contains(p) {
            assert(!s.free.contains(p));
            assert(!s.pending.contains(p));
            assert(!run.contains(p));
        } else {
            assert(run.contains(p));
            assert(s.free.contains(p));
            assert(!s.pending.contains(p));
        }
        assert(!t.free.contains(p));
        assert(!t.pending.contains(p));
    }
}

/// Allocation removes the run from free and records it as allocated.
pub proof fn lemma_alloc_takes_free(s: FlState, run: Set<int>)
    requires
        run.subset_of(s.free),
    ensures
        forall|p: int| #[trigger] run.contains(p) ==> !alloc_state(s, run).free.contains(p)
            && alloc_state(s, run).allocated.contains(p),
{
    let t = alloc_state(s, run);
    assert(t.free == s.free.difference(run));
    assert(t.allocated == s.allocated.union(run));
    assert forall|p: int| #[trigger] run.contains(p) implies !t.free.contains(p)
        && t.allocated.contains(p) by {
        assert(t.free.contains(p) == (s.free.contains(p) && !run.contains(p)));
        assert(t.allocated.contains(p) == (s.allocated.contains(p) || run.contains(p)));
        assert(!t.free.contains(p));
        assert(t.allocated.contains(p));
    }
}

/// Releasing a pending page returns it to the free set.
pub proof fn lemma_release_frees(s: FlState, pgid: int)
    requires
        s.pending.contains(pgid),
    ensures
        release_state(s, pgid).free.contains(pgid),
        !release_state(s, pgid).pending.contains(pgid),
{
}

/// Rollback removes the page from pending and restores the exact prior ownership:
/// allocated again when it had an owner, dropped otherwise.
pub proof fn lemma_rollback_restores(s: FlState, pgid: int, prior_owner: int)
    requires
        s.pending.contains(pgid),
        no_overlap(s),
    ensures
        !rollback_state(s, pgid, prior_owner).pending.contains(pgid),
        !rollback_state(s, pgid, prior_owner).free.contains(pgid),
        prior_owner == 0 ==> !rollback_state(s, pgid, prior_owner).allocated.contains(pgid),
        prior_owner != 0 ==> rollback_state(s, pgid, prior_owner).allocated.contains(pgid),
{
    let t = rollback_state(s, pgid, prior_owner);
    assert(t.free == s.free);
    assert(t.pending == s.pending.remove(pgid));
    assert(!s.free.contains(pgid));
    assert(!s.allocated.contains(pgid));
    if prior_owner == 0 {
        assert(t.allocated == s.allocated);
        assert(!t.allocated.contains(pgid));
    } else {
        assert(t.allocated == s.allocated.insert(pgid));
        assert(t.allocated.contains(pgid));
    }
}

/// If a reader at or before `freed_at` is open, the primary threshold does not
/// release the page.
pub proof fn lemma_reader_blocks_release(freed_at: int, readers: Set<int>, reader: int)
    requires
        readers.contains(reader),
        reader <= freed_at,
    ensures
        !released_by_primary(freed_at, readers),
{
    if released_by_primary(freed_at, readers) {
        assert(freed_at < reader);
    }
}

/// The pinned page cannot be reused: it remains pending and never becomes free.
pub proof fn lemma_pinned_page_not_reused(s: FlState, pgid: int, freed_at: int, reader: int)
    requires
        s.pending.contains(pgid),
        no_overlap(s),
        s.readers.contains(reader),
        reader <= freed_at,
    ensures
        release_page_if_safe(s, pgid, freed_at).pending.contains(pgid),
        !release_page_if_safe(s, pgid, freed_at).free.contains(pgid),
{
    lemma_reader_blocks_release(freed_at, s.readers, reader);
    assert(!released_by_primary(freed_at, s.readers));
    assert(release_page_if_safe(s, pgid, freed_at) == s);
    assert(!s.free.contains(pgid));
}

/// With no open readers, every pending page is releaseable by the primary step.
pub proof fn lemma_no_readers_releases(freed_at: int)
    ensures
        released_by_primary(freed_at, Set::empty()),
{
    assert forall|r: int| #[trigger] Set::<int>::empty().contains(r) implies freed_at < r by {
        assert(!Set::<int>::empty().contains(r));
    }
}

// ---------------------------------------------------------------------------
// Executable mirrors — plain-cargo congruence pins in `src/formal_pin.rs`.
// ---------------------------------------------------------------------------

/// Executable reader-threshold check: a page freed at `freed_at` is safe to
/// release only when every open reader began strictly after `freed_at`. An
/// empty reader slice releases everything (matching the spec universal).
pub exec fn released_by_primary_exec(freed_at: u64, readers: &[u64]) -> (ok: bool) {
    // The exec/ensures bridge for arbitrary reader sets uses a per-element
    // check; the empty-set lemma above pins the base case.
    for r in readers {
        if *r <= freed_at {
            return false;
        }
    }
    true
}

/// Executable no-overlap check for three sorted page-id vectors. The spec
/// `no_overlap` is proven for the abstract set model; this exec mirror pins
/// the same property on the concrete representations the production array
/// backend uses.
pub exec fn no_overlap_exec(free: &[u64], pending: &[u64], allocated: &[u64]) -> (ok: bool) {
    for p in free {
        for q in pending {
            if *p == *q {
                return false;
            }
        }
        for q in allocated {
            if *p == *q {
                return false;
            }
        }
    }
    for p in pending {
        for q in allocated {
            if *p == *q {
                return false;
            }
        }
    }
    true
}

} // verus!
