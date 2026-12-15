use crate::common::types::PgId;

use super::types::{Key, Value};

/// Internal node entry representing a leaf record, nested bucket, or branch
/// child before it is written to a page, mirroring bbolt v1.4.0 `common.Inode`
/// (`internal/common/inode.go`). Inodes hold owned key/value bytes so staged
/// mutations stay valid until the tree is spilled.
#[derive(Debug, Default, Clone, Eq, PartialEq)]
pub(crate) struct Inode {
    /// Entry flags copied from a leaf element; bit 0
    /// (`BUCKET_LEAF_FLAG`) marks a nested-bucket entry and is zero for
    /// ordinary records and branch entries.
    flags: u32,
    /// Page id associated with this entry: child page for branch entries,
    /// root page for nested buckets, or zero when no page is assigned.
    pgid: PgId,
    /// Ordered key bytes owned by this inode.
    key: Key,
    /// Leaf value bytes owned by this inode; empty for branch entries and
    /// bucket headers/inline pages for nested buckets.
    value: Value,
}

impl Inode {
    pub(crate) fn new(flags: u32, pgid: PgId, key: Key, value: Value) -> Self {
        Self {
            flags,
            pgid,
            key,
            value,
        }
    }

    pub(crate) fn flags(&self) -> u32 {
        self.flags
    }
    pub(crate) fn set_flags(&mut self, flags: u32) {
        self.flags = flags;
    }

    pub(crate) fn key(&self) -> &Key {
        &self.key
    }

    pub(crate) fn set_key(&mut self, key: Key) {
        self.key = key;
    }

    pub(crate) fn value(&self) -> &Value {
        &self.value
    }

    pub(crate) fn set_value(&mut self, value: Value) {
        self.value = value;
    }

    pub(crate) fn pgid(&self) -> PgId {
        self.pgid
    }

    pub(crate) fn set_pgid(&mut self, pgid: PgId) {
        self.pgid = pgid;
    }
}
