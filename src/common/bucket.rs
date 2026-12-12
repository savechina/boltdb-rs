//!bucket construct boltdb base construction,for organization data unit
//!
//!

use crate::common::types::PgId;

// 使用 std::mem::size_of 函数获取 InBucket 结构体的字节大小
pub(crate) const BUCKET_HEADER_SIZE: usize = std::mem::size_of::<InBucket>();

const _: () = assert!(BUCKET_HEADER_SIZE == 16);
const _: () = assert!(std::mem::size_of::<InBucket>() == BUCKET_HEADER_SIZE);

// InBucket represents the on-file representation of a bucket.
// This is stored as the "value" of a bucket key. If the bucket is small enough,
// then its root page can be stored inline in the "value", after the bucket
// header. In the case of inline buckets, the "root" will be 0.
#[derive(Debug, Default, Clone, Copy)]
#[repr(C)] // 确保 C 兼容的内存布局
pub(crate) struct InBucket {
    root: PgId,    // page id of the bucket's root-level page
    sequence: u64, // monotonically incrementing, used by NextSequence()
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
    pub(crate) fn to_array(&self) -> [u8; BUCKET_HEADER_SIZE] {
        let mut bytes = [0_u8; BUCKET_HEADER_SIZE];
        bytes[0..8].copy_from_slice(&self.root.to_le_bytes());
        bytes[8..16].copy_from_slice(&self.sequence.to_le_bytes());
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
        let root = crate::common::page::read_u64(v, 0)?;
        let sequence = crate::common::page::read_u64(v, 8)?;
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
