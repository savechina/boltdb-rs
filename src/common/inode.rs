use crate::common::types::PgId;

use super::types::{Key, Value};

/// Inode 结构体
/// Inode represents an internal node inside of a node.
/// It can be used to point to elements in a page or point
/// to an element which hasn't been added to a page yet.
#[derive(Debug, Default, Clone, Eq, PartialEq)]
#[repr(C)] // 确保 C 兼容的内存布局
pub(crate) struct Inode {
    flags: u32,
    pgid: PgId,
    key: Key,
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
