//! Bucket layer: a named namespace handle within a transaction. Records are
//! ordered key/value pairs; nested buckets are independent sub-namespaces.

use std::marker::PhantomData;
use std::sync::Arc;

use crate::cursor::Cursor;
use crate::tx::RawTx;

pub use crate::common::types::{MAX_KEY_SIZE, MAX_VALUE_SIZE};

/// A handle to a collection of key/value pairs inside the database, identified
/// by its path from the root. Nested buckets are independent sub-namespaces;
/// the handle is obtained from a transaction and valid for its lifetime. This
/// contract corresponds to bbolt v1.4.0 `Bucket` (`bucket.go`).
#[derive(Clone)]
pub struct Bucket<'tx> {
    /// Shared transaction state holding the owning transaction's arena, tree
    /// cache, mapping snapshot, and writer lock for `'tx`.
    state: Arc<RawTx<'tx>>,
    /// Ordered bucket name components from the root bucket to this bucket.
    path: Vec<Vec<u8>>,
    /// Binds this handle to the transaction arena and prevents outliving `'tx`.
    _lt: PhantomData<&'tx ()>,
}

impl<'tx> Bucket<'tx> {
    pub(crate) fn new(state: Arc<RawTx<'tx>>, path: Vec<Vec<u8>>) -> Self {
        Self {
            state,
            path,
            _lt: PhantomData,
        }
    }

    pub(crate) fn path(&self) -> &[Vec<u8>] {
        &self.path
    }

    pub(crate) fn state(&self) -> &Arc<RawTx<'tx>> {
        &self.state
    }

    /// The bucket name (last path component).
    pub fn name(&self) -> &[u8] {
        self.path.last().map(|v| v.as_slice()).unwrap_or(&[])
    }

    /// Insert or replace `key` with `value`. Rejects empty/oversized keys and
    /// oversized values; requires a writable transaction.
    ///
    /// ```
    /// use boltdb::{DB, Options};
    /// let dir = tempfile::tempdir().unwrap();
    /// let db = DB::open_with(dir.path().join("x.db"), Options::default()).unwrap();
    /// db.update(|tx| {
    ///     let b = tx.create_bucket(b"b")?;
    ///     b.put(b"k", b"v")?;
    ///     assert_eq!(b.get(b"k"), Some(b"v".as_slice()));
    ///     Ok(())
    /// }).unwrap();
    /// ```
    pub fn put(&self, key: &[u8], value: &[u8]) -> crate::Result<()> {
        self.state.put(&self.path, key, value)
    }
    /// Look up `key` and return a transaction-lifetime value view. Returns
    /// `None` for a missing key or a nested-bucket entry. Committed reads
    /// return a zero-copy view into the transaction's mapping snapshot.
    pub fn get(&self, key: &[u8]) -> Option<&'tx [u8]> {
        self.state.get(&self.path, key)
    }
    /// Delete `key`. Deleting an absent record is a no-op; deleting a nested
    /// bucket key returns [`crate::Error::IncompatibleValue`].
    pub fn delete(&self, key: &[u8]) -> crate::Result<()> {
        self.state.delete(&self.path, key)
    }

    /// A cursor over this bucket's ordered entries.
    pub fn cursor(&self) -> Cursor<'tx> {
        Cursor::new(self.state.clone(), self.path.clone())
    }

    /// Iterate records and child buckets in key order; `value` is `None` for a
    /// nested bucket.
    pub fn for_each<F>(&self, mut f: F) -> crate::Result<()>
    where
        F: FnMut(&[u8], Option<&[u8]>) -> crate::Result<()>,
    {
        self.state.check_open()?;
        if !self.state.is_writable() {
            let cursor = self.cursor();
            let mut entry = cursor.first();
            while let Some(item) = entry {
                f(item.key(), item.value())?;
                entry = cursor.next();
            }
            return Ok(());
        }
        self.state.for_each_entry(&self.path, f)
    }

    /// Iterate only child buckets in key order.
    pub fn for_each_bucket<F>(&self, mut f: F) -> crate::Result<()>
    where
        F: FnMut(&[u8], &Bucket<'tx>) -> crate::Result<()>,
    {
        self.state.check_open()?;
        if self.state.is_writable() {
            for name in self.state.child_names(&self.path) {
                let mut path = self.path.clone();
                path.push(name.clone());
                let b = Bucket::new(self.state.clone(), path);
                f(&name, &b)?;
            }
            return Ok(());
        }
        let cursor = self.cursor();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            if item.value().is_none() {
                let mut path = self.path.clone();
                path.push(item.key().to_vec());
                let b = Bucket::new(self.state.clone(), path);
                f(item.key(), &b)?;
            }
            entry = cursor.next();
        }
        Ok(())
    }

    /// Create a nested bucket.
    pub fn create_bucket(&self, name: &[u8]) -> crate::Result<Bucket<'tx>> {
        let mut path = self.path.clone();
        path.push(name.to_vec());
        self.state.create_bucket(&path)?;
        Ok(Bucket::new(self.state.clone(), path))
    }
    /// Create a nested bucket, returning the existing handle if present.
    /// Requires a writable transaction even when the bucket already exists.
    pub fn create_bucket_if_not_exists(&self, name: &[u8]) -> crate::Result<Bucket<'tx>> {
        self.state.check_open()?;
        if !self.state.is_writable() {
            return Err(crate::errors::Error::TxNotWritable);
        }
        let mut path = self.path.clone();
        path.push(name.to_vec());
        if self.state.bucket_exists(&path) {
            return Ok(Bucket::new(self.state.clone(), path));
        }
        self.state.create_bucket(&path)?;
        Ok(Bucket::new(self.state.clone(), path))
    }
    /// Look up a nested bucket.
    pub fn bucket(&self, name: &[u8]) -> Option<Bucket<'tx>> {
        let mut path = self.path.clone();
        path.push(name.to_vec());
        if self.state.bucket_exists(&path) {
            Some(Bucket::new(self.state.clone(), path))
        } else {
            None
        }
    }
    /// Delete a nested bucket and its entire subtree.
    pub fn delete_bucket(&self, name: &[u8]) -> crate::Result<()> {
        let mut path = self.path.clone();
        path.push(name.to_vec());
        self.state.delete_bucket(&path)
    }

    /// Return this bucket's root page id, or zero for an inline or staged
    /// bucket that has no durable root page yet.
    pub fn root(&self) -> u64 {
        self.state.root_page(&self.path)
    }

    /// Move a child bucket from this bucket into `dst`, following the reference
    /// error precedence: [`crate::Error::TxClosed`] when either transaction is
    /// closed, [`crate::Error::TxNotWritable`] when either is read-only,
    /// [`crate::Error::DifferentDB`] when the transactions differ, then the
    /// move rules (`SameBuckets`, `BucketNotFound`, `BucketExists`,
    /// `IncompatibleValue`). No state changes when an error is returned.
    pub fn move_bucket(&self, key: &[u8], dst: &Bucket<'tx>) -> crate::Result<()> {
        RawTx::move_bucket_checked(&self.state, key, &self.path, &dst.state, &dst.path)
    }

    /// The transaction this bucket belongs to.
    pub fn tx(&self) -> crate::tx::Tx<'tx> {
        crate::tx::Tx::from_state(self.state.clone())
    }

    /// Whether the owning transaction is writable.
    pub fn is_writable(&self) -> bool {
        self.state.is_writable()
    }

    /// Statistics for this bucket subtree (snapshot).
    pub fn stats(&self) -> BucketStats {
        self.state.bucket_stats(&self.path).unwrap_or_default()
    }

    /// Return this bucket path's transaction-local split/rebalance fill
    /// percentage. New and reopened bucket handles return `0.5`; values are
    /// clamped to `[0.1, 1.0]` when split and rebalance thresholds are applied.
    pub fn fill_percent(&self) -> f64 {
        self.state.fill_percent(&self.path)
    }

    /// Set this bucket path's transaction-local fill percentage used for split
    /// and rebalance thresholds (clamped to `[0.1, 1.0]` at use). The value is
    /// not persisted and handles for the same bucket path in one transaction
    /// share it, unlike Go's per-handle `FillPercent` field (CT-6).
    pub fn set_fill_percent(&self, value: f64) {
        self.state.set_fill_percent(&self.path, value);
    }

    /// Return this bucket's persisted sequence value.
    pub fn sequence(&self) -> crate::Result<u64> {
        self.state.sequence(&self.path)
    }
    /// Return a recursive structural snapshot of this bucket, naming this
    /// bucket `"root"` and nested buckets by key in key order; `key_n` counts
    /// only non-bucket entries.
    pub fn inspect(&self) -> BucketStructure {
        self.inspect_named(b"root")
    }

    fn inspect_named(&self, name: &[u8]) -> BucketStructure {
        let mut structure = BucketStructure {
            name: String::from_utf8_lossy(name).into_owned(),
            key_n: 0,
            children: Vec::new(),
        };
        let cursor = self.cursor();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            if let Some(child_bucket) = self.bucket(item.key()) {
                structure
                    .children
                    .push(child_bucket.inspect_named(item.key()));
            } else {
                structure.key_n += 1;
            }
            entry = cursor.next();
        }
        structure
    }

    /// Set the sequence value.
    pub fn set_sequence(&self, v: u64) -> crate::Result<()> {
        self.state.set_sequence(&self.path, v)
    }
    /// Increment and return the next sequence value.
    pub fn next_sequence(&self) -> crate::Result<u64> {
        self.state.next_sequence(&self.path)
    }
}

/// Recursive snapshot of a bucket's structure returned by [`crate::Tx::inspect`] and
/// [`Bucket::inspect`]: bucket name (the root is named `"root"`), number of
/// non-bucket records, and child bucket structures in key order.
#[derive(Debug, Clone, Default, Eq, PartialEq)]
pub struct BucketStructure {
    /// Bucket name; the inspected root is `"root"` and nested buckets use
    /// their key decoded as a UTF-8 lossy string.
    pub name: String,
    /// Number of non-bucket records directly in this bucket; nested bucket
    /// entries are not counted.
    pub key_n: i64,
    /// Child bucket structures in key order.
    pub children: Vec<BucketStructure>,
}

/// Records statistics about the resources used by a bucket: page counts,
/// B+tree depth and key count, bytes allocated/in use, and nested/inline bucket
/// totals (api-contract §7). Values are signed and copied at observation time,
/// corresponding to bbolt v1.4.0 `BucketStats` (`bucket.go`).
#[derive(Debug, Default, Clone, Copy, Eq, PartialEq)]
pub struct BucketStats {
    // Page count statistics.
    // #[serde(rename = "branchPageN")]
    /// Number of logical branch pages.
    pub branch_page_n: i64, // number of logical branch pages
    // #[serde(rename = "branchOverflowN")]
    /// Number of physical branch overflow pages.
    pub branch_overflow_n: i64, // number of physical branch overflow pages
    // #[serde(rename = "leafPageN")]
    /// Number of logical leaf pages.
    pub leaf_page_n: i64, // number of logical leaf pages
    // #[serde(rename = "leafOverflowN")]
    /// Number of physical leaf overflow pages.
    pub leaf_overflow_n: i64, // number of physical leaf overflow pages

    // Tree statistics.
    // #[serde(rename = "keyN")]
    /// Number of key/value pairs.
    pub key_n: i64, // number of keys/value pairs
    /// Number of levels in the B+tree.
    pub depth: i64, // number of levels in B+tree

    // Page size utilization.
    // #[serde(rename = "branchAlloc")]
    /// Bytes allocated for physical branch pages.
    pub branch_alloc: i64, // bytes allocated for physical branch pages
    // #[serde(rename = "branchInuse")]
    /// Bytes actually used for branch data.
    pub branch_inuse: i64, // bytes actually used for branch data
    // #[serde(rename = "leafAlloc")]
    /// Bytes allocated for physical leaf pages.
    pub leaf_alloc: i64, // bytes allocated for physical leaf pages
    // #[serde(rename = "leafInuse")]
    /// Bytes actually used for leaf data.
    pub leaf_inuse: i64, // bytes actually used for leaf data

    // BucketStub statistics
    // #[serde(rename = "bucketN")]
    /// Total number of buckets including the top bucket.
    pub bucket_n: i64, // total number of buckets including the top bucket
    // #[serde(rename = "inlineBucketN")]
    /// Number of inlined buckets.
    pub inline_bucket_n: i64, // total number on inlined buckets
    // #[serde(rename = "inlineBucketInuse")]
    /// Bytes used by inlined buckets (also counted in leaf in-use).
    pub inline_bucket_inuse: i64, // bytes used for inlined buckets (also accounted for in LeafInuse)
}

impl BucketStats {
    /// add adds the statistics from another BucketStats to this BucketStats.
    pub fn add(&mut self, other: BucketStats) {
        self.branch_page_n += other.branch_page_n;
        self.branch_overflow_n += other.branch_overflow_n;
        self.leaf_page_n += other.leaf_page_n;
        self.leaf_overflow_n += other.leaf_overflow_n;
        self.key_n += other.key_n;
        if self.depth < other.depth {
            self.depth = other.depth;
        }
        self.branch_alloc += other.branch_alloc;
        self.branch_inuse += other.branch_inuse;
        self.leaf_alloc += other.leaf_alloc;
        self.leaf_inuse += other.leaf_inuse;

        self.bucket_n += other.bucket_n;
        self.inline_bucket_n += other.inline_bucket_n;
        self.inline_bucket_inuse += other.inline_bucket_inuse;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn limits_match_reference() {
        assert_eq!(MAX_KEY_SIZE, 32768);
        assert_eq!(MAX_VALUE_SIZE, (1usize << 31) - 2);
    }
}
