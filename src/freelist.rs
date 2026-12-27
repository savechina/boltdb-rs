//! Freelist: free/pending page accounting (T013). Array and hashmap backends
//! share pending/alloc/cache state and the on-disk page encoding, matching
//! etcd-io/bbolt `internal/freelist` (array.go / hashmap.go / shared.go).

use std::collections::{HashMap, HashSet};

use crate::common::page::{PAGE_COUNT_SENTINEL, PAGE_HEADER_SIZE, PGID_SIZE, encode_freelist_page};
use crate::common::types::FIRST_DATA_PGID;
use crate::common::{PgId, TxId};
use crate::db::FreelistType;
use crate::errors::{Error, Result};

/// Merge page IDs without losing multiplicity. Only the reusable set
/// deduplicates, after sorting both existing and incoming IDs.
pub(crate) fn merge_page_ids(store: &mut Vec<PgId>, incoming: Vec<PgId>) {
    store.extend(incoming);
    store.sort_unstable();
}

/// Pages freed by a transaction, awaiting release once no reader needs them,
/// mirroring bbolt v1.4.0 `freelist.txPending`
/// (`internal/freelist/shared.go`).
#[derive(Debug, Default, Clone)]
pub(crate) struct TxPending {
    /// Page ids freed by this pending entry, including overflow extents;
    /// they become reusable only after reader-pin release.
    pub ids: Vec<PgId>,
    /// Transaction id that originally allocated each parallel `ids` entry
    /// (zero when ownership predates tracking), used by rollback and range
    /// release.
    pub alloctx: Vec<TxId>,
    /// Last range-release begin txid applied to this entry, keeping repeated
    /// `release_range` calls for the same begin idempotent.
    pub last_release_begin: TxId,
}

/// Pre-commit freelist state used to recover from a failed commit (T071).
#[derive(Clone)]
pub(crate) struct FreelistSnapshot {
    /// Sorted reusable free page ids captured before the commit attempt.
    free_ids: Vec<PgId>,
    /// Pending frees keyed by freeing transaction id, copied for rollback.
    pending: HashMap<TxId, TxPending>,
    /// Allocation ownership map from page id to allocating transaction id,
    /// copied for rollback restoration.
    allocs: HashMap<PgId, TxId>,
}

enum Backend {
    Array {
        ids: Vec<PgId>,
    },
    HashMap {
        free_pages_count: u64,
        freemaps: HashMap<u64, HashSet<PgId>>,
        forward: HashMap<PgId, u64>,
        backward: HashMap<PgId, u64>,
    },
}

/// A freelist with a selectable backend and shared pending/alloc/cache state,
/// mirroring bbolt v1.4.0 `freelist.shared`
/// (`internal/freelist/shared.go`) with Rust enum-backed storage.
pub(crate) struct Freelist {
    /// Selected free-page storage backend (`Array` or `HashMap`) that owns
    /// the reusable page set.
    backend: Backend,
    /// Pending frees keyed by freeing transaction id; withheld until no
    /// reader can reference the pages.
    pending: HashMap<TxId, TxPending>,
    /// Allocation ownership map from page id to the transaction id that
    /// allocated it, used by rollback and range release.
    allocs: HashMap<PgId, TxId>,
    /// Membership set of currently free and pending page ids, used to reject
    /// double frees and answer `freed` checks quickly.
    cache: HashSet<PgId>,
    /// Open read-transaction ids pinning pending pages; removed when readers
    /// close so `release_pending_pages` can reclaim their snapshots.
    readonly_txids: Vec<TxId>,
}

/// Inclusive transaction IDs strictly between two reader pins, or after the last.
pub(crate) fn reader_gap(after: TxId, before: Option<TxId>) -> Option<(TxId, TxId)> {
    let begin = after.checked_add(1)?;
    let end = match before {
        Some(next) => next.checked_sub(1)?,
        None => TxId::MAX,
    };
    (begin <= end).then_some((begin, end))
}

fn add_span(
    free_pages_count: &mut u64,
    freemaps: &mut HashMap<u64, HashSet<PgId>>,
    forward: &mut HashMap<PgId, u64>,
    backward: &mut HashMap<PgId, u64>,
    start: PgId,
    size: u64,
) {
    forward.insert(start, size);
    backward.insert(start + size - 1, size);
    freemaps.entry(size).or_default().insert(start);
    *free_pages_count += size;
}

fn del_span(
    free_pages_count: &mut u64,
    freemaps: &mut HashMap<u64, HashSet<PgId>>,
    forward: &mut HashMap<PgId, u64>,
    backward: &mut HashMap<PgId, u64>,
    start: PgId,
    size: u64,
) {
    forward.remove(&start);
    backward.remove(&(start + size - 1));
    if let Some(set) = freemaps.get_mut(&size) {
        set.remove(&start);
        if set.is_empty() {
            freemaps.remove(&size);
        }
    }
    *free_pages_count -= size;
}

fn allocate_array(ids: &mut Vec<PgId>, n: usize) -> PgId {
    if ids.is_empty() {
        return 0;
    }
    let mut initial: PgId = 0;
    let mut previd: PgId = 0;
    for (i, id) in ids.iter().copied().enumerate() {
        // INVARIANT: the free set never contains reserved page ids (PANIC-ALLOW).
        assert!(id >= FIRST_DATA_PGID, "invalid page allocation: {id}");
        if previd == 0 || id - previd != 1 {
            initial = id;
        }
        if (id - initial) + 1 == n as PgId {
            // INVARIANT(indexing): the drain span covers the `n` ids ending at
            // the current position; `enumerate` keeps `i < ids.len()`.
            ids.drain(i + 1 - n..=i);
            return initial;
        }
        previd = id;
    }
    0
}

fn allocate_hashmap(
    free_pages_count: &mut u64,
    freemaps: &mut HashMap<u64, HashSet<PgId>>,
    forward: &mut HashMap<PgId, u64>,
    backward: &mut HashMap<PgId, u64>,
    n: usize,
) -> PgId {
    let n = n as u64;
    // exact-size match
    if let Some(set) = freemaps.get(&n) {
        if let Some(&pid) = set.iter().next() {
            del_span(free_pages_count, freemaps, forward, backward, pid, n);
            return pid;
        }
    }
    // larger span: split
    let candidate = freemaps
        .iter()
        .filter(|(size, _)| **size >= n)
        .flat_map(|(size, set)| set.iter().next().map(|&pid| (pid, *size)))
        .next();
    if let Some((pid, size)) = candidate {
        del_span(free_pages_count, freemaps, forward, backward, pid, size);
        add_span(
            free_pages_count,
            freemaps,
            forward,
            backward,
            pid + n,
            size - n,
        );
        return pid;
    }
    0
}

impl Freelist {
    pub fn new(kind: FreelistType) -> Self {
        match kind {
            FreelistType::Array => Self::new_array(),
            FreelistType::HashMap => Self::new_hashmap(),
        }
    }

    pub fn new_array() -> Self {
        Self {
            backend: Backend::Array { ids: Vec::new() },
            pending: HashMap::new(),
            allocs: HashMap::new(),
            cache: HashSet::new(),
            readonly_txids: Vec::new(),
        }
    }

    pub fn new_hashmap() -> Self {
        Self {
            backend: Backend::HashMap {
                free_pages_count: 0,
                freemaps: HashMap::new(),
                forward: HashMap::new(),
                backward: HashMap::new(),
            },
            pending: HashMap::new(),
            allocs: HashMap::new(),
            cache: HashSet::new(),
            readonly_txids: Vec::new(),
        }
    }

    /// Initialize with a sorted list of free page ids.
    pub fn init(&mut self, mut ids: Vec<PgId>) {
        ids.sort_unstable();
        match &mut self.backend {
            Backend::Array { ids: store } => *store = ids,
            Backend::HashMap {
                free_pages_count,
                freemaps,
                forward,
                backward,
            } => {
                *free_pages_count = 0;
                freemaps.clear();
                forward.clear();
                backward.clear();
                let mut ids = ids.iter().copied();
                if let Some(mut start) = ids.next() {
                    let mut size: u64 = 1;
                    let mut previous = start;
                    for id in ids {
                        if id == previous + 1 {
                            size += 1;
                        } else {
                            add_span(free_pages_count, freemaps, forward, backward, start, size);
                            size = 1;
                            start = id;
                        }
                        previous = id;
                    }
                    add_span(free_pages_count, freemaps, forward, backward, start, size);
                }
            }
        }
        self.reindex();
    }

    #[cfg(test)]
    /// Validate and initialize a sorted free-page release set. The Go hashmap
    /// backend panics on unsorted input; this port returns `Error::Invalid`
    /// (bounded deviation, FR-015).
    pub fn init_checked(&mut self, ids: Vec<PgId>) -> Result<()> {
        if matches!(self.backend, Backend::HashMap { .. })
            // INVARIANT(indexing): `windows(2)` yields exactly two-element
            // slices, so `pair[0]` is always present.
            && ids.windows(2).any(|pair| pair[0] > pair[1])
        {
            return Err(Error::Invalid);
        }
        self.init(ids);
        Ok(())
    }

    pub fn free_count(&self) -> usize {
        match &self.backend {
            Backend::Array { ids } => ids.len(),
            Backend::HashMap {
                free_pages_count, ..
            } => *free_pages_count as usize,
        }
    }

    pub fn pending_count(&self) -> usize {
        self.pending.values().map(|p| p.ids.len()).sum()
    }

    pub fn count(&self) -> usize {
        self.free_count() + self.pending_count()
    }

    #[allow(dead_code)] // exercised by freelist pinning/restore tests
    pub fn freed(&self, pgid: PgId) -> bool {
        self.cache.contains(&pgid)
    }

    /// Free a page and its overflow pages for `txid` (moves them to pending).
    pub fn free(&mut self, txid: TxId, pgid: PgId, overflow: u32) -> Result<()> {
        if pgid < FIRST_DATA_PGID {
            return Err(Error::Invalid);
        }
        let end = pgid.checked_add(overflow as PgId).ok_or(Error::Invalid)?;
        for id in pgid..=end {
            if self.cache.contains(&id) {
                return Err(Error::Invalid);
            }
        }
        let alloc_txid = self.allocs.remove(&pgid).unwrap_or(0);
        let txp = self.pending.entry(txid).or_default();
        for id in pgid..=end {
            txp.ids.push(id);
            txp.alloctx.push(alloc_txid);
            self.cache.insert(id);
        }
        Ok(())
    }

    /// Discard a transaction's pending frees, restoring prior alloc ownership.
    pub fn rollback(&mut self, txid: TxId) {
        let Some(txp) = self.pending.remove(&txid) else {
            return;
        };
        for (i, pgid) in txp.ids.iter().enumerate() {
            self.cache.remove(pgid);
            // INVARIANT(indexing): `enumerate` over `txp.ids` indexes the
            // parallel `alloctx` array, which always has the same length
            // (`TxPending` construction pairs them).
            #[allow(clippy::indexing_slicing)]
            let tx = txp.alloctx[i];
            if tx == 0 {
                continue;
            }
            // INVARIANT: a transaction cannot free a page it allocated itself (PANIC-ALLOW).
            assert!(
                tx != txid,
                "rollback: freed page ({pgid}) allocated by same tx ({txid})"
            );
            self.allocs.insert(*pgid, tx);
        }
        self.allocs.retain(|_, tid| *tid != txid);
    }

    /// Move pending pages for transactions <= txid onto the free list.
    pub fn release(&mut self, txid: TxId) {
        let mut m = Vec::new();
        self.pending.retain(|tid, txp| {
            if *tid <= txid {
                m.extend_from_slice(&txp.ids);
                false
            } else {
                true
            }
        });
        self.merge_spans(m);
    }

    /// Move pending pages allocated within [begin, end] onto the free list.
    pub fn release_range(&mut self, begin: TxId, end: TxId) {
        if begin > end {
            return;
        }
        let mut m = Vec::new();
        let mut empty = Vec::new();
        for (tid, txp) in self.pending.iter_mut() {
            if *tid < begin || *tid > end || txp.last_release_begin == begin {
                continue;
            }
            let mut i = 0;
            // Each step visits one original page. A swap brings the unvisited
            // tail to i, while a pinned page advances i past it.
            for _ in 0..txp.ids.len() {
                // INVARIANT(indexing): `ids` and `alloctx` are parallel arrays
                // with equal length; both `swap_remove` calls below keep them
                // aligned.
                #[allow(clippy::indexing_slicing)]
                let (atx, id) = (txp.alloctx[i], txp.ids[i]);
                if atx < begin || atx > end {
                    i += 1;
                    continue;
                }
                m.push(id);
                txp.ids.swap_remove(i);
                txp.alloctx.swap_remove(i);
            }
            txp.last_release_begin = begin;
            if txp.ids.is_empty() {
                empty.push(*tid);
            }
        }
        for tid in empty {
            self.pending.remove(&tid);
        }
        self.merge_spans(m);
    }

    /// Register an open read transaction's id (pins its snapshot's pages).
    pub fn add_readonly_txid(&mut self, tid: TxId) {
        self.readonly_txids.push(tid);
    }

    /// Remove a closed read transaction's id.
    pub fn remove_readonly_txid(&mut self, tid: TxId) {
        if let Some(i) = self.readonly_txids.iter().position(|t| *t == tid) {
            self.readonly_txids.swap_remove(i);
        }
    }

    fn sorted_readers(&self) -> Vec<TxId> {
        let mut ids = self.readonly_txids.clone();
        ids.sort_unstable();
        ids
    }

    /// Release pending pages no open reader can still reference (bbolt
    /// `shared.ReleasePendingPages`): everything older than the earliest open
    /// reader, plus allocation extents between/after reader ids.
    pub fn release_pending_pages(&mut self) {
        let ids = self.sorted_readers();
        let Some((&first, rest)) = ids.split_first() else {
            self.release(TxId::MAX);
            return;
        };
        if let Some(end) = first.checked_sub(1) {
            self.release(end);
        }
        let mut prev = first;
        for &next in rest {
            if let Some((begin, end)) = reader_gap(prev, Some(next)) {
                self.release_range(begin, end);
            }
            prev = next;
        }
        if let Some((begin, end)) = reader_gap(prev, None) {
            self.release_range(begin, end);
        }
    }

    /// Capture the full reusable state (free ids, pending frees, alloc
    /// ownership) before a commit attempt. Reader pins are not included.
    pub fn snapshot(&self) -> FreelistSnapshot {
        FreelistSnapshot {
            free_ids: self.free_page_ids(),
            pending: self.pending.clone(),
            allocs: self.allocs.clone(),
        }
    }

    /// Restore a pre-commit snapshot after a failed commit (bbolt physical
    /// rollback: Rollback + Reload). Reader pins are preserved.
    pub fn restore(&mut self, snap: FreelistSnapshot) {
        self.pending = snap.pending;
        self.allocs = snap.allocs;
        self.init(snap.free_ids);
    }

    /// Allocate a contiguous run of `n` free pages; returns 0 if unavailable.
    pub fn allocate(&mut self, txid: TxId, n: usize) -> PgId {
        if n == 0 {
            return 0;
        }
        let pid = match &mut self.backend {
            Backend::Array { ids } => allocate_array(ids, n),
            Backend::HashMap {
                free_pages_count,
                freemaps,
                forward,
                backward,
            } => allocate_hashmap(free_pages_count, freemaps, forward, backward, n),
        };
        if pid != 0 {
            self.allocs.insert(pid, txid);
            for i in 0..n as PgId {
                self.cache.remove(&(pid + i));
            }
        }
        pid
    }

    /// All free page ids (sorted).
    pub fn free_page_ids(&self) -> Vec<PgId> {
        match &self.backend {
            Backend::Array { ids } => ids.clone(),
            Backend::HashMap {
                free_pages_count: 0,
                ..
            } => Vec::new(),
            Backend::HashMap { forward, .. } => {
                let mut starts: Vec<PgId> = forward.keys().copied().collect();
                starts.sort_unstable();
                let mut out = Vec::new();
                for s in starts {
                    // INVARIANT(indexing): `s` originates from `forward.keys()`,
                    // so the lookup below cannot miss; the fallible API keeps
                    // the path panic-free (FR-015).
                    let Some(size) = forward.get(&s).copied() else {
                        continue;
                    };
                    for id in s..s + size {
                        out.push(id);
                    }
                }
                out
            }
        }
    }

    fn merge_spans(&mut self, ids: Vec<PgId>) {
        if ids.is_empty() {
            return;
        }
        match &mut self.backend {
            Backend::Array { ids: store } => {
                merge_page_ids(store, ids);
                store.dedup();
            }
            Backend::HashMap { .. } => {
                let mut all = self.free_page_ids();
                merge_page_ids(&mut all, ids);
                all.dedup();
                self.init(all);
            }
        }
    }

    /// All free + pending ids in one sorted list.
    pub fn copy_all(&self) -> Vec<PgId> {
        let mut out = self.free_page_ids();
        for txp in self.pending.values() {
            out.extend_from_slice(&txp.ids);
        }
        out.sort_unstable();
        out
    }

    fn reindex(&mut self) {
        self.cache.clear();
        for id in self.free_page_ids() {
            self.cache.insert(id);
        }
        for txp in self.pending.values() {
            for id in &txp.ids {
                self.cache.insert(*id);
            }
        }
    }

    /// Install free ids decoded by the checked page codec.
    pub(crate) fn read_ids(&mut self, mut ids: Vec<PgId>) {
        // Like bbolt NoSyncReload, exclude pages that are still reader-pinned.
        // A newly opened database has no pending entries.
        if !self.pending.is_empty() {
            let pending: HashSet<_> = self
                .pending
                .values()
                .flat_map(|entry| entry.ids.iter().copied())
                .collect();
            ids.retain(|id| !pending.contains(id));
        }
        self.init(ids);
    }

    /// Estimated serialized size (never underestimates).
    pub fn estimated_write_page_size(&self) -> usize {
        let mut n = self.count();
        if n >= PAGE_COUNT_SENTINEL as usize {
            n += 1;
        }
        PAGE_HEADER_SIZE + PGID_SIZE * n
    }

    /// Write free + pending ids into a complete page image without pointer casts.
    pub fn write_to_buffer(
        &self,
        buffer: &mut [u8],
        page_id: PgId,
        page_size: usize,
    ) -> Result<()> {
        let pages = buffer.len().checked_div(page_size).unwrap_or(0);
        let overflow = pages.saturating_sub(1) as u32;
        let all = self.copy_all();
        encode_freelist_page(buffer, page_id, overflow, &all)
    }
}

#[cfg(test)]
#[path = "../tests/reference/freelist.rs"]
mod observations;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hashmap_zero_count_skips_seeded_spans() {
        let mut f = Freelist::new_hashmap();
        // bbolt Benchmark_freelist_hashmapGetFreePageIDs seeds only forwardMap.
        let Backend::HashMap { forward, .. } = &mut f.backend else {
            unreachable!()
        };
        forward.insert(2, 3);
        assert_eq!(f.free_count(), 0);
        assert!(f.free_page_ids().is_empty());
    }

    #[test]
    fn reload_excludes_pending_pages_until_the_last_reader_leaves() {
        for mut f in [Freelist::new_array(), Freelist::new_hashmap()] {
            f.add_readonly_txid(4);
            f.free(5, 5, 4).unwrap();
            f.read_ids(vec![5, 6, 8, 11]);
            assert_eq!(f.free_page_ids(), [11]);
            assert!(f.freed(5));
            assert_eq!(f.allocate(6, 1), 11);
            f.release_pending_pages();
            assert_eq!(f.allocate(6, 1), 0);
            f.remove_readonly_txid(4);
            f.release_pending_pages();
            assert_eq!(f.free_page_ids(), [5, 6, 7, 8, 9]);
        }
    }

    #[test]
    fn bounded_freelist_matches_reload_and_release_model() {
        // BoltFreelist pages 1 and 2 correspond to data pages 5 and 6.
        for new in [Freelist::new_array, Freelist::new_hashmap] {
            for allocated in 0..=3 {
                for retired in allocated..=3 {
                    for readers in 0u8..16 {
                        for disk in 0u8..4 {
                            let mut f = new();
                            f.init(vec![5, 6]);
                            assert_eq!(f.allocate(allocated, 1), 5);
                            f.free(retired, 5, 0).unwrap();
                            for id in 0..=3 {
                                if readers & (1 << id) != 0 {
                                    f.add_readonly_txid(id);
                                }
                            }
                            let mut ids = Vec::new();
                            if disk & 1 != 0 {
                                ids.push(5);
                            }
                            if disk & 2 != 0 {
                                ids.push(6);
                            }
                            f.read_ids(ids);
                            let mut expected = if disk & 2 != 0 { vec![6] } else { vec![] };
                            assert_eq!(f.free_page_ids(), expected);
                            assert!(f.freed(5));
                            assert_eq!(f.freed(6), disk & 2 != 0);
                            f.release_pending_pages();
                            let pinned = (allocated..=retired).any(|id| readers & (1 << id) != 0);
                            if !pinned {
                                expected.insert(0, 5);
                            }
                            assert_eq!(f.pending_count(), usize::from(pinned));
                            assert_eq!(f.free_page_ids(), expected);
                            assert!(f.freed(5));
                            assert_eq!(f.freed(6), disk & 2 != 0);
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn maximum_reader_id_has_no_successor() {
        for mut f in [Freelist::new_array(), Freelist::new_hashmap()] {
            f.free(TxId::MAX, 7, 1).unwrap();
            f.add_readonly_txid(TxId::MAX);
            f.release_pending_pages();
            assert_eq!(f.pending_count(), 2);
            f.remove_readonly_txid(TxId::MAX);
            f.release_pending_pages();
            assert_eq!(f.free_page_ids(), [7, 8]);
        }
    }

    #[test]
    fn array_allocate_contiguous() {
        let mut f = Freelist::new_array();
        f.init(vec![5, 6, 7, 10, 11, 20]);
        assert_eq!(f.free_count(), 6);
        assert_eq!(f.allocate(1, 3), 5); // takes 5,6,7
        assert_eq!(f.free_count(), 3);
        assert_eq!(f.allocate(1, 2), 10); // takes 10,11
        assert_eq!(f.allocate(1, 1), 20);
        assert_eq!(f.allocate(1, 1), 0); // exhausted
    }

    #[test]
    fn array_allocate_no_contiguous() {
        let mut f = Freelist::new_array();
        f.init(vec![5, 7, 9]);
        assert_eq!(f.allocate(1, 2), 0); // no adjacent pair
        assert_eq!(f.allocate(1, 1), 5);
    }

    #[test]
    fn hashmap_allocate_exact_and_split() {
        let mut f = Freelist::new_hashmap();
        f.init(vec![5, 6, 7, 10, 11]);
        assert_eq!(f.free_count(), 5);
        assert_eq!(f.allocate(1, 2), 10); // exact span 10,11
        assert_eq!(f.free_count(), 3);
        let p = f.allocate(1, 2); // split span 5,6,7 -> take 5,6 remain 7
        assert_eq!(p, 5);
        assert_eq!(f.free_count(), 1);
        assert_eq!(f.free_page_ids(), vec![7]);
    }

    #[test]
    fn free_release_roundtrip() {
        let mut f = Freelist::new_array();
        f.init(vec![10]);
        f.free(2, 20, 1).unwrap(); // frees 20,21
        assert_eq!(f.pending_count(), 2);
        assert_eq!(f.free_count(), 1);
        assert!(f.freed(20) && f.freed(21));
        f.release(2);
        assert_eq!(f.pending_count(), 0);
        assert_eq!(f.free_page_ids(), vec![10, 20, 21]);
    }

    #[test]
    fn rollback_restores() {
        let mut f = Freelist::new_array();
        f.init(vec![10]);
        f.allocate(3, 1); // alloc 10 by tx3
        f.free(4, 10, 0).unwrap(); // tx4 frees page 10 (allocated by tx3)
        assert!(f.freed(10));
        f.rollback(4);
        assert!(!f.freed(10));
        assert_eq!(f.pending_count(), 0);
    }

    #[test]
    fn free_meta_page_errors() {
        let mut f = Freelist::new_array();
        assert!(matches!(f.free(1, 1, 0), Err(Error::Invalid)));
    }

    #[test]
    fn free_double_free_errors() {
        let mut f = Freelist::new_array();
        f.free(1, 10, 0).unwrap();
        assert!(matches!(f.free(2, 10, 0), Err(Error::Invalid)));
    }

    #[test]
    #[should_panic(expected = "allocated by same tx")]
    fn rollback_panics_when_page_allocated_by_same_tx() {
        let mut f = Freelist::new_array();
        f.init(vec![10]);
        assert_eq!(f.allocate(7, 1), 10);
        f.free(7, 10, 0).unwrap();
        f.rollback(7);
    }

    #[test]
    fn merge_spans_sorts_dedups_and_coalesces() {
        for kind in [FreelistType::Array, FreelistType::HashMap] {
            let mut f = Freelist::new(kind);
            f.init(vec![10]);
            f.merge_spans(vec![20, 21, 3, 3, 10]);
            assert_eq!(f.free_page_ids(), vec![3, 10, 20, 21]);
            assert_eq!(f.free_count(), 4);
            assert_eq!(f.allocate(2, 2), 20);
            assert_eq!(f.free_page_ids(), vec![3, 10]);
        }
    }

    #[test]
    fn merge_spans_quick_matches_sorted_dedup() {
        let mut seed = 0x9e37_79b9_7f4a_7c15_u64;
        for kind in [FreelistType::Array, FreelistType::HashMap] {
            let mut f = Freelist::new(kind);
            for _ in 0..200 {
                let mut incoming = Vec::new();
                for _ in 0..8 {
                    seed = seed
                        .wrapping_mul(6364136223846793005)
                        .wrapping_add(1442695040888963407);
                    incoming.push(2 + (seed % 80));
                }
                let mut expected = f.free_page_ids();
                expected.extend_from_slice(&incoming);
                expected.sort_unstable();
                expected.dedup();
                f.merge_spans(incoming);
                assert_eq!(f.free_page_ids(), expected);
            }
        }
    }

    #[test]
    fn reader_pin_blocks_release() {
        let mut f = Freelist::new_array();
        f.init(vec![10, 11]);
        // commit txid 5 frees page 20; a reader pinned at txid 4 keeps it pending.
        f.free(5, 20, 0).unwrap();
        f.add_readonly_txid(4);
        f.release_pending_pages();
        assert_eq!(f.pending_count(), 1);
        assert_eq!(f.free_count(), 2);
        // reader closes -> next release reclaims it.
        f.remove_readonly_txid(4);
        f.release_pending_pages();
        assert_eq!(f.pending_count(), 0);
        assert_eq!(f.free_count(), 3);
        assert!(f.freed(20));
    }

    #[test]
    fn release_pending_pages_extent_between_readers() {
        let mut f = Freelist::new_array();
        // page 30 allocated by tx 3, freed by tx 6; readers at 2 and 8.
        f.allocate(3, 1); // no free ids -> 0; seed alloc ownership directly
        f.init(vec![30]);
        f.allocate(3, 1); // takes 30, allocs[30]=3
        f.free(6, 30, 0).unwrap();
        f.add_readonly_txid(2);
        f.add_readonly_txid(8);
        f.release_pending_pages();
        // extent [3,7] between readers 2 and 8 covers alloctx 3 -> released.
        assert_eq!(f.pending_count(), 0);
        assert_eq!(f.free_count(), 1);
    }

    #[test]
    fn restore_recovers_pre_commit_state() {
        let mut f = Freelist::new_array();
        f.init(vec![10, 11, 12]);
        assert_eq!(f.allocate(3, 1), 10); // page 10 now owned by tx 3
        f.free(4, 10, 0).unwrap();
        let snapshot = f.snapshot();
        // failed commit tx 5: allocates and frees more pages
        let pid = f.allocate(5, 1);
        assert_ne!(pid, 0);
        f.free(5, 40, 1).unwrap();
        f.restore(snapshot);
        assert_eq!(f.free_count(), 2);
        assert_eq!(f.pending_count(), 1);
        assert!(f.freed(10));
        assert!(!f.freed(40));
        assert!(!f.freed(41));
    }

    #[test]
    fn page_write_read_roundtrip_normal() {
        let mut f = Freelist::new_array();
        f.init(vec![10, 20, 30]);
        let size = f.estimated_write_page_size();
        let mut buf = vec![0u8; size.max(4096)];
        f.write_to_buffer(&mut buf, 9, 4096).unwrap();
        let page_id = 9;
        let ids = crate::common::page::decode_freelist_page(&buf, page_id).unwrap();
        let mut g = Freelist::new_array();
        g.read_ids(ids);
        assert_eq!(g.free_page_ids(), vec![10, 20, 30]);
    }

    #[test]
    fn page_write_read_roundtrip_overflow() {
        let mut f = Freelist::new_array();
        let ids: Vec<PgId> = (2..2 + 0xFFFF + 5).collect(); // > 0xFFFF ids
        f.init(ids.clone());
        let pages = f.estimated_write_page_size().div_ceil(4096);
        let mut buf = vec![0u8; pages * 4096];
        f.write_to_buffer(&mut buf, 11, 4096).unwrap();
        let page_id = 11;
        let header = crate::common::page::PageHeader::from_bytes(&buf).unwrap();
        assert_eq!(header.count(), 0xFFFF);
        assert_eq!(header.overflow(), (pages - 1) as u32);
        let decoded = crate::common::page::decode_freelist_page(&buf, page_id).unwrap();
        let mut g = Freelist::new_array();
        g.read_ids(decoded);
        assert_eq!(g.free_page_ids(), ids);
    }

    #[test]
    fn hashmap_init_rejects_invalid_release() {
        let mut f = Freelist::new_hashmap();
        assert!(matches!(f.init_checked(vec![25, 5]), Err(Error::Invalid)));
        assert_eq!(f.free_count(), 0);
        assert!(f.init_checked(vec![5, 25]).is_ok());
        assert_eq!(f.free_count(), 2);
    }
    #[test]
    fn span_helpers_track_exact_bounds_and_erase_them() {
        let mut count = 0u64;
        let mut freemaps: HashMap<u64, HashSet<PgId>> = HashMap::new();
        let mut forward = HashMap::new();
        let mut backward = HashMap::new();
        add_span(
            &mut count,
            &mut freemaps,
            &mut forward,
            &mut backward,
            10,
            4,
        );
        assert_eq!(count, 4);
        assert_eq!(forward.get(&10), Some(&4));
        assert_eq!(backward.get(&13), Some(&4));
        assert!(freemaps.get(&4).is_some_and(|set| set.contains(&10)));
        del_span(
            &mut count,
            &mut freemaps,
            &mut forward,
            &mut backward,
            10,
            4,
        );
        assert_eq!(count, 0);
        assert!(forward.is_empty());
        assert!(backward.is_empty());
        assert!(freemaps.is_empty());
    }

    #[test]
    fn estimated_write_page_size_counts_the_sentinel_extra_id() {
        let mut small = Freelist::new_array();
        small.init(vec![10]);
        assert_eq!(
            small.estimated_write_page_size(),
            PAGE_HEADER_SIZE + PGID_SIZE
        );
        let mut large = Freelist::new_array();
        let ids: Vec<PgId> =
            (FIRST_DATA_PGID..FIRST_DATA_PGID + PAGE_COUNT_SENTINEL as u64).collect();
        large.init(ids);
        assert_eq!(large.count(), PAGE_COUNT_SENTINEL as usize);
        assert_eq!(
            large.estimated_write_page_size(),
            PAGE_HEADER_SIZE + PGID_SIZE * (PAGE_COUNT_SENTINEL as usize + 1)
        );
    }

    #[test]
    fn rollback_restores_alloc_ownership_and_skips_unowned_pages() {
        let mut f = Freelist::new_array();
        f.init(vec![10, 30]);
        assert_eq!(f.allocate(7, 1), 10);
        assert_eq!(f.allocate(0, 1), 30);
        f.free(8, 10, 0).unwrap();
        f.free(8, 30, 0).unwrap();
        f.rollback(8);
        assert_eq!(f.allocs.get(&10), Some(&7));
        assert!(!f.allocs.contains_key(&30));
        assert!(!f.freed(10));
        assert!(!f.freed(30));
        assert_eq!(f.pending_count(), 0);
    }
}
