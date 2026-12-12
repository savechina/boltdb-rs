//!
//!  Bolt default type declare
//!

use std::sync::OnceLock;
use std::time::Duration;

// 最大 mmap 步长为 1GB
// MaxMmapStep is the largest step that can be taken when remapping the mmap.
pub(crate) const MAX_MMAP_STEP: usize = 1 << 30; // 1GB

// 数据文件格式版本
// Version represents the data file format version.
pub(crate) const VERSION: u32 = 2;

// Bolt DB 文件标识符
// Magic represents a marker value to indicate that a file is a Bolt DB.
pub(crate) const MAGIC: u32 = 0xED0CDAED;

// 表示没有空闲列表的页面组 ID
pub(crate) const PGID_NO_FREELIST: PgId = 0xFFFFFFFFFFFFFFFF;

/// First data page id; pages 0 and 1 are reserved for the two meta slots.
pub(crate) const FIRST_DATA_PGID: PgId = 2;

/// Inline buckets may use at most one quarter of a page.
pub(crate) const INLINE_BUCKET_THRESHOLD_DIVISOR: usize = 4;

// 默认值
// Default values if not set in a DB instance.
pub(crate) const DEFAULT_MAX_BATCH_SIZE: usize = 1000;

pub(crate) const DEFAULT_MAX_BATCH_DELAY: Duration = Duration::from_millis(10);

pub(crate) const DEFAULT_ALLOC_SIZE: usize = 16 * 1024 * 1024;

// 默认页面大小
// DefaultPageSize is the default page size for db which is set to the OS page size.
pub(crate) fn default_page_size() -> usize {
    static CELL: OnceLock<usize> = OnceLock::new();
    *CELL.get_or_init(page_size::get)
}

//Page Id
pub(crate) type PgId = u64;

// 内部事务标识符
// Txid represents the internal transaction identifier.
pub(crate) type TxId = u64;

/// One staged record byte.
pub(crate) type Byte = u8;

/// Owned staged key bytes; public reads return borrowed `&[u8]`.
pub(crate) type Key = Vec<Byte>;

/// Owned staged value bytes; public reads return borrowed `&[u8]`.
pub(crate) type Value = Vec<Byte>;

///
/// 单元测试
/// #[cfg(test)]
///
#[cfg(test)]
mod tests {
    // 注意这个惯用法：在 tests 模块中，从外部作用域导入所有名字。
    use super::*;

    #[test]
    fn test_page_size() {
        let page_size = default_page_size();

        println!("system page size:{}", page_size);
        assert!(
            page_size >= 4096 && page_size.is_power_of_two(),
            "host page size must be a power of two >= 4096, got {page_size}"
        );
    }

    #[test]
    fn test_page_id() {
        let page_id: PgId = 64;
        println!("page id:{}", page_id);

        let page_next_id: PgId = page_id + 1;
        println!("page next id:{}", page_next_id);
        assert_eq!(65, page_next_id);
    }

    #[test]
    fn test_tx_id() {
        let tx_id: TxId = 64;
        println!("tx id:{}", tx_id);

        let tx_next_id: TxId = tx_id + 1;
        println!("tx next id:{}", tx_next_id);
        assert_eq!(65, tx_next_id);
    }
}
