//!bucket construct boltdb base construction,for organization data unit
//!
//!

use crate::common::page::read_u64;
use crate::common::types::{PGID_SIZE, PgId};

pub(crate) use super::types::BUCKET_HEADER_SIZE;

pub(crate) const BUCKET_ROOT_OFFSET: usize = 0;
pub(crate) const BUCKET_SEQ_OFFSET: usize = PGID_SIZE;

const _: () = ::core::assert!(std::mem::size_of::<InBucket>() == BUCKET_HEADER_SIZE);
const _: () = ::core::assert!(BUCKET_ROOT_OFFSET + PGID_SIZE == BUCKET_SEQ_OFFSET);
const _: () = ::core::assert!(BUCKET_SEQ_OFFSET + PGID_SIZE == BUCKET_HEADER_SIZE);

/// On-disk bucket header stored as a nested bucket's leaf value and inside the
/// metadata root bucket, mirroring bbolt v1.4.0 `common.InBucket`
/// (`internal/common/bucket.go`). Small buckets store their root page inline in
/// the value after this header, in which case `root` is zero.
#[derive(Debug, Default, Clone, Copy)]
#[repr(C)]
pub(crate) struct InBucket {
    /// Page id of the bucket's root page, or zero when the bucket is inlined
    /// in its parent leaf value.
    root: PgId,
    /// Monotonically increasing bucket sequence value used by
    /// `next_sequence`; stored as a raw `u64` counter.
    sequence: u64,
}

// 实现 InBucket 方法
impl InBucket {
    /// 实现 InBucket 的构造函数
    pub(crate) fn new(root: PgId, sequence: u64) -> Self {
        Self { root, sequence }
    }

    ///root_page return root Page Pgid
    pub(crate) fn root_page(&self) -> PgId {
        self.root
    }

    /// in_sequence returns the sequence. The reason why not naming it `Sequence`
    /// is to avoid duplicated name as `(*Bucket) Sequence()`
    pub(crate) fn in_sequence(&self) -> u64 {
        self.sequence
    }

    /// Serialize the 16-byte bucket header (root pgid + sequence, little-endian)
    /// without allocating. Hot checksum/page-write paths use this form.
    pub(crate) fn to_array(self) -> [u8; BUCKET_HEADER_SIZE] {
        // INVARIANT(indexing): fixed-size array with compile-time spans pinned
        // by the module const asserts.
        let mut bytes = [0_u8; BUCKET_HEADER_SIZE];
        bytes[BUCKET_ROOT_OFFSET..BUCKET_SEQ_OFFSET].copy_from_slice(&self.root.to_le_bytes());
        bytes[BUCKET_SEQ_OFFSET..BUCKET_HEADER_SIZE].copy_from_slice(&self.sequence.to_le_bytes());
        bytes
    }

    /// Serialize the 16-byte bucket header (root pgid + sequence, little-endian).
    #[allow(clippy::wrong_self_convention)]
    pub(crate) fn to_value(&self) -> Vec<u8> {
        self.to_array().to_vec()
    }

    /// Parse a 16-byte bucket header value.
    pub(crate) fn from_value(v: &[u8]) -> crate::Result<Self> {
        if v.len() < BUCKET_HEADER_SIZE {
            return Err(crate::Error::Invalid);
        }
        let root = read_u64(v, BUCKET_ROOT_OFFSET)?;
        let sequence = read_u64(v, BUCKET_SEQ_OFFSET)?;
        Ok(Self { root, sequence })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn bucket_header_is_16_bytes() {
        assert_eq!(std::mem::size_of::<InBucket>(), 16);
        assert_eq!(BUCKET_HEADER_SIZE, 16);
    }
}
