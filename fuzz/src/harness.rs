//! Shared harness state for the fuzz targets: sessions that pair BoltDB with
//! an independent `BTreeMap` model, full structural invariant checks, the
//! recovery probe used by the malformed-input targets, and structure-aware
//! mutators for on-disk structures (page headers, inodes, bucket headers,
//! freelist slots).

use arbitrary::Arbitrary;
use boltdb::{CheckOptions, DB, Options};
use std::collections::BTreeMap;
use std::path::Path;

/// Ordered `(key, value)` model. `std::collections::BTreeMap` is the ordering
/// oracle required by FR-052.
pub type Model = BTreeMap<Vec<u8>, Vec<u8>>;

fn mark_instrumentation(kind: &str, once: &'static std::sync::OnceLock<()>) {
    let Ok(dir) = std::env::var("BOLTDB_FUZZ_MARKER_DIR") else {
        return;
    };
    once.get_or_init(|| {
        let _ = std::fs::write(Path::new(&dir).join(kind), b"1");
    });
}

/// Record that the running target actually executed the invariant sweep.
pub(crate) fn mark_invariants_checked() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    mark_instrumentation("invariants_checked", &ONCE);
}

/// Record that the running target actually compared against an independent model.
pub(crate) fn mark_model_compared() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    mark_instrumentation("model_compared", &ONCE);
}

/// Record that the running target actually executed its oracle assertion.
pub(crate) fn mark_oracle_checked() {
    static ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
    mark_instrumentation("oracle_checked", &ONCE);
}

/// Fuzz sessions always pre-load the freelist so `Tx::page` classification
/// works during invariant walks.
pub fn fuzz_options() -> Options {
    Options::default().pre_load_freelist(true)
}

/// Session options used by the small-page regime target.
pub fn regime_options(page_size: usize) -> Options {
    fuzz_options().page_size(page_size).no_sync(true)
}

/// One structural invariant sweep: `Tx::check` page-graph/freelist/meta
/// findings must be empty, every page below the high-water mark must stay
/// classifiable, and freelist statistics must stay non-negative.
///
/// `Tx::check` walks every page reachable from the metas and the freelist and
/// reports `page N: unreachable unfreed`, invalid headers, and double
/// references, so an empty result is the full page-graph invariant.
pub fn assert_structural_invariants(db: &DB) {
    check_structure(db, None);
}

/// `retained` names the meta slot a recovery commit leaves byte-identical.
/// bbolt validates the meta body and never the inactive page header, so that
/// slot may carry any readable type (a misflagged header) or fail the page-id
/// check (Go's `FastCheck` panics; this port reports `Error::Invalid`). Every
/// other meta slot was written by this library and must classify as meta.
pub(crate) fn check_structure(db: &DB, retained: Option<u64>) {
    mark_invariants_checked();
    mark_oracle_checked();
    db.view(|tx| {
        let findings = tx.check(CheckOptions::default());
        assert!(
            findings.is_empty(),
            "Tx::check reported structural findings: {findings:?}"
        );
        for id in 0..2_u64 {
            if retained == Some(id) {
                match tx.page(id) {
                    Ok(Some(_)) | Err(boltdb::Error::Invalid) => {}
                    Err(error) => {
                        panic!("retained meta page {id} must classify or be invalid: {error}")
                    }
                    Ok(None) => panic!("missing retained meta page {id}"),
                }
                continue;
            }
            match tx.page(id) {
                Ok(Some(info)) => assert_eq!(info.r#type, "meta", "meta page {id}"),
                Err(error) => panic!("meta page {id} must classify: {error}"),
                Ok(None) => panic!("missing meta page {id}"),
            }
        }
        let stats = db.stats();
        assert!(
            stats.free_page_n >= 0 && stats.pending_page_n >= 0,
            "negative freelist statistics: free={} pending={}",
            stats.free_page_n,
            stats.pending_page_n
        );
        Ok(())
    })
    .expect("structural invariant view");
}

/// Asserts the ordered cursor view of the `kv` bucket equals the model.
pub fn assert_model(db: &DB, model: &Model) {
    mark_model_compared();
    mark_oracle_checked();
    db.view(|tx| {
        let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
        let actual: Vec<_> = std::iter::successors(cursor.first(), |_| cursor.next())
            .map(|entry| {
                (
                    entry.key().to_vec(),
                    entry.value().expect("record value").to_vec(),
                )
            })
            .collect();
        let expected: Vec<_> = model
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        assert_eq!(actual, expected, "BoltDB diverged from BTreeMap model");
        Ok(())
    })
    .expect("model view succeeds");
}

#[derive(Debug, Arbitrary, Clone, Copy)]
pub enum KvOp {
    Put([u8; 2], [u8; 3]),
    Delete([u8; 2]),
    Get([u8; 2]),
    Range(u8, u8),
    NextSequence,
    SetSequence(u64),
    Reopen,
}

/// A database session paired with its independent model and sequence model.
/// Every applied operation is followed by the full model comparison plus the
/// structural invariant sweep (FR-052).
pub struct KvSession {
    dir: tempfile::TempDir,
    pub db: DB,
    pub model: Model,
    pub sequence: u64,
}

impl KvSession {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("create fuzz database directory");
        let db = DB::open_with(dir.path().join("fuzz.db"), fuzz_options())
            .expect("create fuzz database");
        db.update(|tx| {
            tx.create_bucket(b"kv")?;
            Ok(())
        })
        .expect("create fuzz bucket");

        Self {
            dir,
            db,
            model: Model::new(),
            sequence: 0,
        }
    }

    pub fn reopen(&mut self) {
        let path = self.dir.path().join("fuzz.db");
        self.db.clone().close().expect("close fuzz database");
        self.db = DB::open_with(path, fuzz_options()).expect("reopen fuzz database");
        let persisted = std::cell::Cell::new(0_u64);
        self.db
            .view(|tx| {
                persisted.set(tx.bucket(b"kv").expect("kv bucket").sequence()?);
                Ok(())
            })
            .expect("sequence view after reopen");
        assert_eq!(
            persisted.get(),
            self.sequence,
            "bucket sequence did not persist across reopen"
        );
    }

    pub fn apply(&mut self, op: KvOp) {
        match op {
            KvOp::Put([a, b], [c, d, e]) => {
                let key = vec![a, b];
                let value = vec![c, d, e];
                self.db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").put(&key, &value)?;
                        Ok(())
                    })
                    .expect("put succeeds");
                self.model.insert(key, value);
            }
            KvOp::Delete([a, b]) => {
                let key = vec![a, b];
                self.db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").delete(&key)?;
                        Ok(())
                    })
                    .expect("delete succeeds");
                self.model.remove(&key);
            }
            KvOp::Get([a, b]) => {
                let key = vec![a, b];
                let expected = self.model.get(&key).map(Vec::as_slice);
                self.db
                    .view(|tx| {
                        assert_eq!(tx.bucket(b"kv").expect("kv bucket").get(&key), expected);
                        Ok(())
                    })
                    .expect("view succeeds");
            }
            KvOp::Range(low, high) => {
                let start = vec![low.min(high), 0];
                let end = vec![low.max(high), u8::MAX];
                let expected: Vec<_> = self
                    .model
                    .range(start.clone()..=end.clone())
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                self.db
                    .view(|tx| {
                        let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
                        let mut actual = Vec::new();
                        let mut entry = cursor.seek(&start);
                        while let Some(item) = entry {
                            if item.key() > end.as_slice() {
                                break;
                            }
                            actual.push((
                                item.key().to_vec(),
                                item.value().expect("record").to_vec(),
                            ));
                            entry = cursor.next();
                        }
                        assert_eq!(actual, expected);
                        Ok(())
                    })
                    .expect("range view succeeds");
            }
            KvOp::NextSequence => {
                let observed = std::cell::Cell::new(0_u64);
                self.db
                    .update(|tx| {
                        observed.set(tx.bucket(b"kv").expect("kv bucket").next_sequence()?);
                        Ok(())
                    })
                    .expect("next sequence update succeeds");
                self.sequence = self.sequence.wrapping_add(1);
                assert_eq!(
                    observed.get(),
                    self.sequence,
                    "next_sequence diverged from model"
                );
            }
            KvOp::SetSequence(value) => {
                self.db
                    .update(|tx| {
                        tx.bucket(b"kv")
                            .expect("kv bucket")
                            .set_sequence(value)?;
                        Ok(())
                    })
                    .expect("set sequence update succeeds");
                self.sequence = value;
            }
            KvOp::Reopen => self.reopen(),
        }
        assert_model(&self.db, &self.model);
        assert_structural_invariants(&self.db);
    }
}

impl Default for KvSession {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Arbitrary)]
pub enum RegimeOp {
    Put([u8; 3], [u8; 24]),
    Delete([u8; 3]),
    NextSequence,
    SetSequence(u64),
    Reopen,
}

pub fn regime_key(index: u32) -> Vec<u8> {
    index.to_be_bytes()[1..].to_vec()
}

pub fn regime_value(seed: u8, index: u32, size: usize) -> Vec<u8> {
    let mut value = vec![0u8; size];
    let mut state = (seed as u32).wrapping_mul(2_654_435_761).wrapping_add(index);
    for byte in &mut value {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    value
}

/// The small-page regime target: prefill one of three merge/split regimes and
/// then replay fuzz operations with the model and full structural invariants
/// checked after every operation (FR-052).
pub fn run_regime_fuzz(regime: u8, seed: u8, operations: Vec<RegimeOp>) {
    let dir = tempfile::tempdir().expect("create regime fuzz directory");
    let path = dir.path().join("regime.db");
    let options = regime_options(1024);
    let mut db = DB::open_with(&path, options.clone()).expect("open regime database");
    db.update(|tx| {
        tx.create_bucket(b"regime")?;
        Ok(())
    })
    .expect("create prefill bucket");
    let mut model = Model::new();
    let mut sequence = 0_u64;

    let prefill = |db: &DB, model: &mut Model, key: Vec<u8>, value: Vec<u8>| {
        db.update(|tx| {
            tx.bucket(b"regime")
                .expect("prefill bucket")
                .put(&key, &value)?;
            Ok(())
        })
        .expect("prefill put");
        model.insert(key, value);
    };
    match regime % 3 {
        0 => {
            for index in 0..80u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 47),
                );
            }
            let mut removed = Vec::new();
            for index in 20..40u32 {
                let key = regime_key(index);
                db.update(|tx| {
                    tx.bucket(b"regime").expect("bucket").delete(&key)?;
                    Ok(())
                })
                .expect("merge delete");
                model.remove(&key);
                removed.push(index);
            }
            for index in removed.into_iter().step_by(2) {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index + 80, 47),
                );
            }
        }
        1 => {
            for index in 0..120u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 200),
                );
            }
        }
        _ => {
            for index in 500..700u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 70),
                );
            }
            for index in 0..100u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 16),
                );
            }
        }
    }
    assert_regime_model(&db, &model, sequence);
    assert_structural_invariants(&db);

    for operation in operations.into_iter().take(256) {
        match operation {
            RegimeOp::Put(key, value) => {
                let key = key.to_vec();
                let value = value.to_vec();
                db.update(|tx| {
                    tx.bucket(b"regime")
                        .expect("regime bucket")
                        .put(&key, &value)?;
                    Ok(())
                })
                .expect("regime put");
                model.insert(key, value);
            }
            RegimeOp::Delete(key) => {
                let key = key.to_vec();
                db.update(|tx| {
                    tx.bucket(b"regime")
                        .expect("regime bucket")
                        .delete(&key)?;
                    Ok(())
                })
                .expect("regime delete");
                model.remove(&key);
            }
            RegimeOp::NextSequence => {
                let observed = std::cell::Cell::new(0_u64);
                db.update(|tx| {
                    observed.set(
                        tx.bucket(b"regime")
                            .expect("regime bucket")
                            .next_sequence()?,
                    );
                    Ok(())
                })
                .expect("regime next sequence update");
                sequence = sequence.wrapping_add(1);
                assert_eq!(
                    observed.get(),
                    sequence,
                    "regime sequence diverged from model"
                );
            }
            RegimeOp::SetSequence(value) => {
                db.update(|tx| {
                    tx.bucket(b"regime")
                        .expect("regime bucket")
                        .set_sequence(value)?;
                    Ok(())
                })
                .expect("regime set sequence");
                sequence = value;
            }
            RegimeOp::Reopen => {
                db.clone().close().expect("close regime db");
                db = DB::open_with(&path, options.clone()).expect("reopen regime db");
                let persisted = std::cell::Cell::new(0_u64);
                db.view(|tx| {
                    persisted.set(
                        tx.bucket(b"regime")
                            .expect("regime bucket")
                            .sequence()?,
                    );
                    Ok(())
                })
                .expect("regime sequence view after reopen");
                assert_eq!(
                    persisted.get(),
                    sequence,
                    "regime sequence did not persist"
                );
            }
        }
        assert_regime_model(&db, &model, sequence);
        assert_structural_invariants(&db);
    }
    db.clone().close().expect("final close");
}

pub fn assert_regime_model(db: &DB, model: &Model, sequence: u64) {
    mark_model_compared();
    mark_oracle_checked();
    db.view(|tx| {
        let bucket = tx.bucket(b"regime").expect("regime bucket");
        let cursor = bucket.cursor();
        let mut actual = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            actual.push((
                item.key().to_vec(),
                item.value().expect("record value").to_vec(),
            ));
            entry = cursor.next();
        }
        let expected: Vec<_> = model
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        assert_eq!(actual, expected, "regime fuzz model diverged");
        assert_eq!(
            bucket.sequence().expect("regime sequence"),
            sequence,
            "regime sequence diverged from model"
        );
        Ok(())
    })
    .expect("regime model view");
}

// ---------------------------------------------------------------------------
// Structure-aware mutation (FR-052): mutators for page headers, leaf/branch
// inodes, bucket headers, and freelist slots over a real database image.
//
// The layout facts below are the pinned FR-002/ED10 page format: a 16-byte
// page header (pgid u64, flags u16, count u16, overflow u32) followed by
// 16-byte branch/leaf elements, bucket values carrying a 16-byte bucket
// header (root pgid u64, sequence u64), and freelist pages holding one u64
// page id per slot after the header.
// ---------------------------------------------------------------------------

pub const MUTATOR_PAGE_SIZE: usize = 4096;
pub const MUTATOR_PAGE_HEADER_SIZE: usize = 16;
pub const MUTATOR_ELEMENT_SIZE: usize = 16;
pub const MUTATOR_BUCKET_HEADER_SIZE: usize = 16;
pub const MUTATOR_PAGE_FLAG_BRANCH: u16 = 0x01;
pub const MUTATOR_PAGE_FLAG_LEAF: u16 = 0x02;
pub const MUTATOR_PAGE_FLAG_META: u16 = 0x04;
pub const MUTATOR_PAGE_FLAG_FREELIST: u16 = 0x10;
pub const MUTATOR_BUCKET_LEAF_FLAG: u32 = 0x01;

#[derive(Debug, Arbitrary, Clone, Copy)]
pub enum PageField {
    Id,
    Flags,
    Count,
    Overflow,
}

#[derive(Debug, Arbitrary, Clone, Copy)]
pub enum InodeField {
    Pos,
    Flags,
    KeySize,
    ValueSize,
}

#[derive(Debug, Arbitrary, Clone, Copy)]
pub enum BucketField {
    RootPgid,
    Sequence,
}

/// One structure-aware mutation applied to a concrete on-disk structure.
/// Out-of-bounds targets are skipped: a mutator may only edit fields that the
/// pinned layout actually names.
#[derive(Debug, Arbitrary)]
pub enum StructuredMutation {
    PageHeader {
        page: u16,
        field: PageField,
        value: u64,
    },
    LeafInode {
        page: u16,
        element: u8,
        field: InodeField,
        value: u64,
    },
    BranchChild {
        page: u16,
        element: u8,
        value: u64,
    },
    BucketHeader {
        page: u16,
        element: u8,
        field: BucketField,
        value: u64,
    },
    FreelistSlot {
        page: u16,
        slot: u8,
        value: u64,
    },
    TruncatePages {
        pages: u16,
    },
    ZeroPage {
        page: u16,
    },
}

fn put_u16(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 2].copy_from_slice(&(value as u16).to_le_bytes());
}

fn put_u32(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 4].copy_from_slice(&(value as u32).to_le_bytes());
}

fn put_u64(buf: &mut [u8], offset: usize, value: u64) {
    buf[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn page_flags(buf: &[u8], page_base: usize) -> u16 {
    u16::from_le_bytes([buf[page_base + 8], buf[page_base + 9]])
}

fn page_count(buf: &[u8], page_base: usize) -> usize {
    u16::from_le_bytes([buf[page_base + 10], buf[page_base + 11]]) as usize
}

fn page_end(buf: &[u8], base: usize) -> Option<usize> {
    let overflow = u32::from_le_bytes(buf.get(base + 12..base + 16)?.try_into().ok()?);
    let pages = (overflow as usize).checked_add(1)?;
    let end = base.checked_add(pages.checked_mul(MUTATOR_PAGE_SIZE)?)?;
    (end <= buf.len()).then_some(end)
}

fn table_slot(buf: &[u8], base: usize, flag: u16, index: u8) -> Option<usize> {
    let end = page_end(buf, base)?;
    if page_flags(buf, base) != flag {
        return None;
    }
    let mut table = base + MUTATOR_PAGE_HEADER_SIZE;
    let mut count = page_count(buf, base);
    let width = if flag == MUTATOR_PAGE_FLAG_FREELIST {
        if count == usize::from(u16::MAX) {
            let extended = u64::from_le_bytes(buf[table..table + 8].try_into().ok()?);
            count = usize::try_from(extended).ok()?;
            if count < usize::from(u16::MAX) {
                return None;
            }
            table += 8;
        }
        8
    } else {
        MUTATOR_ELEMENT_SIZE
    };
    let slot = usize::from(index);
    (slot < count && count <= (end - table) / width).then_some(table + slot * width)
}

// Bucket indices count bucket records only. The position is relative to
// the current leaf element, even when several records share one page.
fn bucket_value_start(buf: &[u8], base: usize, mut bucket: usize) -> Option<usize> {
    let word = |at: usize| u32::from_le_bytes(buf[at..at + 4].try_into().unwrap()) as usize;
    let end = page_end(buf, base)?;
    let count = page_count(buf, base);
    let table = base + MUTATOR_PAGE_HEADER_SIZE;
    let data = table + count * MUTATOR_ELEMENT_SIZE;
    if data > end {
        return None;
    }
    for slot in (table..data).step_by(MUTATOR_ELEMENT_SIZE) {
        if word(slot) != MUTATOR_BUCKET_LEAF_FLAG as usize {
            continue;
        }
        if bucket != 0 {
            bucket -= 1;
            continue;
        }
        let key = slot.checked_add(word(slot + 4))?;
        let value = key.checked_add(word(slot + 8))?;
        let size = word(slot + 12);
        return (key >= data && size >= MUTATOR_BUCKET_HEADER_SIZE && value.checked_add(size)? <= end)
            .then_some(value);
    }
    None
}

/// Apply every in-bounds mutation to a database image. Each mutation decides
/// applicability from the actual page flags and element counts, so edits only
/// ever land inside the structure they name.
pub fn apply_structured_mutations(buf: &mut Vec<u8>, mutations: &[StructuredMutation]) {
    let ps = MUTATOR_PAGE_SIZE;
    for mutation in mutations {
        match mutation {
            StructuredMutation::PageHeader {
                page,
                field,
                value,
            } => {
                let base = usize::from(*page) * ps;
                if base + MUTATOR_PAGE_HEADER_SIZE <= buf.len() {
                    let offset = base + match field {
                        PageField::Id => 0,
                        PageField::Flags => 8,
                        PageField::Count => 10,
                        PageField::Overflow => 12,
                    };
                    match field {
                        PageField::Id => put_u64(buf, offset, *value),
                        PageField::Flags => put_u16(buf, offset, *value),
                        PageField::Count => put_u16(buf, offset, *value),
                        PageField::Overflow => put_u32(buf, offset, *value),
                    }
                }
            }
            StructuredMutation::LeafInode {
                page,
                element,
                field,
                value,
            } => {
                let base = usize::from(*page) * ps;
                if let Some(start) = table_slot(buf, base, MUTATOR_PAGE_FLAG_LEAF, *element) {
                    let offset = match field {
                        InodeField::Flags => 0,
                        InodeField::Pos => 4,
                        InodeField::KeySize => 8,
                        InodeField::ValueSize => 12,
                    };
                    put_u32(buf, start + offset, *value);
                }
            }
            StructuredMutation::BranchChild {
                page,
                element,
                value,
            } => {
                let base = usize::from(*page) * ps;
                if let Some(start) = table_slot(buf, base, MUTATOR_PAGE_FLAG_BRANCH, *element) {
                    put_u64(buf, start + 8, *value);
                }
            }
            StructuredMutation::BucketHeader {
                page,
                element,
                field,
                value,
            } => {
                // Walk the leaf elements of `page` and mutate the bucket
                // header carried by the `element`th bucket-flagged value.
                let base = usize::from(*page) * ps;
                if base + ps > buf.len() || page_flags(buf, base) != MUTATOR_PAGE_FLAG_LEAF {
                    continue;
                }
                if let Some(start) = bucket_value_start(buf, base, usize::from(*element)) {
                    let offset = match field {
                        BucketField::RootPgid => 0,
                        BucketField::Sequence => 8,
                    };
                    put_u64(buf, start + offset, *value);
                }
            }
            StructuredMutation::FreelistSlot { page, slot, value } => {
                let base = usize::from(*page) * ps;
                if let Some(start) = table_slot(buf, base, MUTATOR_PAGE_FLAG_FREELIST, *slot) {
                    put_u64(buf, start, *value);
                }
            }
            StructuredMutation::TruncatePages { pages } => {
                let page_count = buf.len() / ps;
                let keep = page_count.saturating_sub(usize::from(*pages)).max(2);
                buf.truncate(keep * ps);
            }
            StructuredMutation::ZeroPage { page } => {
                let base = usize::from(*page) * ps;
                if base + ps <= buf.len() {
                    buf[base..base + ps].fill(0);
                }
            }
        }
    }
}

/// Build a reference database image for structured mutation: workload selects
/// among a flat key/value database, a nested-bucket database with a sequence,
/// and a churn database with a non-empty freelist.
pub fn build_reference_image(workload: u8) -> Vec<u8> {
    let dir = tempfile::tempdir().expect("mutation reference directory");
    let path = dir.path().join("reference.db");
    {
        let db = DB::open_with(&path, fuzz_options().page_size(MUTATOR_PAGE_SIZE))
            .expect("open mutation reference database");
        match workload % 3 {
            0 => {
                db.update(|tx| {
                    let bucket = tx.create_bucket(b"kv")?;
                    for index in 0..6_u8 {
                        bucket.put(&[b'k', index], &[index; 12])?;
                    }
                    Ok(())
                })
                .expect("seed flat reference");
            }
            1 => {
                db.update(|tx| {
                    let root = tx.create_bucket(b"root")?;
                    let child = root.create_bucket(b"child")?;
                    child.put(b"inside", b"nested")?;
                    root.set_sequence(9)?;
                    Ok(())
                })
                .expect("seed nested reference");
            }
            _ => {
                db.update(|tx| {
                    let bucket = tx.create_bucket(b"churn")?;
                    for index in 0..16_u8 {
                        bucket.put(&[b'c', index], &[index; 600])?;
                    }
                    Ok(())
                })
                .expect("seed churn reference fill");
                db.update(|tx| {
                    let bucket = tx.bucket(b"churn").expect("churn bucket");
                    for index in (0..16_u8).step_by(2) {
                        bucket.delete(&[b'c', index])?;
                    }
                    Ok(())
                })
                .expect("seed churn reference delete");
            }
        }
        db.clone().close().expect("close mutation reference database");
    }
    std::fs::read(&path).expect("read mutation reference image")
}

// ---------------------------------------------------------------------------
// Recovery probe: the bounded, deterministic behavior contract shared by the
// malformed-file and meta-semantic targets. Opening either rejects the file
// or exposes only bounded valid state; replaying the same bytes must produce
// the identical outcome (deterministic recovery, FR-052).
// ---------------------------------------------------------------------------

/// Bounded observable state of one probe open of a candidate database file.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct RecoveryProbe {
    /// Whether `DB::open_with` accepted the file.
    pub opened: bool,
    pub open_error: Option<std::mem::Discriminant<boltdb::Error>>,
    pub view_error: Option<std::mem::Discriminant<boltdb::Error>>,
    pub txid: Option<u64>,
    /// `Tx::check` findings from the first view, or `None` if the check never ran.
    pub findings: Option<Vec<boltdb::CheckError>>,
    /// Root-level `(key, value)` records, capped at 16 entries.
    pub visible: Option<Vec<(Vec<u8>, Vec<u8>)>>,
    /// Page classification for the first 32 pages (`None` when unclassifiable).
    pub page_classes: Vec<Option<String>>,
    /// Invalid header in the physical slot retained by the next commit.
    pub retained_invalid: Option<u64>,
}

/// Probe one candidate file once: open, observe a bounded view, close.
pub fn probe_database(path: &Path) -> RecoveryProbe {
    let mut probe = RecoveryProbe::default();
    let db = match DB::open_with(path, fuzz_options()) {
        Ok(db) => db,
        Err(error) => {
            probe.open_error = Some(std::mem::discriminant(&error));
            return probe;
        }
    };
    probe.opened = true;
    let mut findings_out = None;
    let mut visible_out = None;
    let mut classes_out = Vec::new();
    let view_result = db.view(|tx| {
        probe.txid = Some(tx.id());
        findings_out = Some(tx.check(CheckOptions::default()));
        tx.for_each(|_, bucket| {
            bucket.for_each(|key, value| {
                if let Some(value) = value {
                    let visible = visible_out.get_or_insert_with(Vec::new);
                    if visible.len() < 16 {
                        visible.push((key.to_vec(), value.to_vec()));
                    }
                }
                Ok(())
            })?;
            Ok(())
        })?;
        let page_size = db.info().page_size;
        let page_count = tx.size() / page_size as u64;
        for id in 0..page_count.min(32) {
            classes_out.push(match tx.page(id) {
                Ok(Some(info)) => Some(info.r#type),
                Err(boltdb::Error::Invalid) if id == tx.id() % 2 => {
                    probe.retained_invalid = Some(id);
                    None
                }
                _ => None,
            });
        }
        Ok(())
    });
    probe.findings = findings_out;
    if let Err(error) = view_result {
        probe.view_error = Some(std::mem::discriminant(&error));
    } else {
        probe.visible = visible_out;
        probe.page_classes = classes_out;
    }
    db.close().expect("close recovery probe");
    probe
}

/// Replaying identical bytes must produce identical bounded behavior.
pub fn assert_probe_deterministic(first: &RecoveryProbe, second: &RecoveryProbe) {
    mark_oracle_checked();
    assert_eq!(
        first, second,
        "identical bytes produced divergent recovery behavior"
    );
}
