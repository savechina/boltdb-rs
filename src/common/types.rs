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

/// Maximum key length in bytes (bbolt `MaxKeySize`), re-exported publicly via
/// the bucket module and the crate root.
pub const MAX_KEY_SIZE: usize = 32768;

/// Maximum value length in bytes (bbolt `MaxValueSize`), re-exported publicly.
pub const MAX_VALUE_SIZE: usize = (1 << 31) - 2;

/// bbolt keeps at least two entries on each non-root page after a split.
pub(crate) const MIN_KEYS_PER_PAGE: usize = 2;

/// Default split fill percentage (bbolt `DefaultFillPercent`).
pub(crate) const DEFAULT_FILL_PERCENT: f64 = 0.5;

/// Lower clamp for an explicit fill percentage.
pub(crate) const MIN_FILL_PERCENT: f64 = 0.1;

/// Upper clamp for an explicit fill percentage.
pub(crate) const MAX_FILL_PERCENT: f64 = 1.0;

/// Rebalance triggers below `page_size * fill_percent / divisor`.
pub(crate) const REBALANCE_THRESHOLD_DIVISOR: f64 = 2.0;

/// Page header size: `pgid(u64) | flags(u16) | count(u16) | overflow(u32)`.
pub(crate) const PAGE_HEADER_SIZE: usize = 16;

/// `pos(u32) | ksize(u32) | pgid(u64)`.
pub(crate) const BRANCH_PAGE_ELEMENT_SIZE: usize = 16;

/// `flags(u32) | pos(u32) | ksize(u32) | vsize(u32)`.
pub(crate) const LEAF_PAGE_ELEMENT_SIZE: usize = 16;

/// Freelist page count sentinel; the real count is stored in the first slot.
pub(crate) const PAGE_COUNT_SENTINEL: u16 = u16::MAX;

/// Bucket header flag used inside a leaf-page element.
pub(crate) const BUCKET_LEAF_FLAG: u32 = 0x01;

/// Page kind flag bit for branch pages (bbolt `branchPageFlag`).
pub(crate) const BRANCH_PAGE_FLAG: u16 = 0x01;

/// Page kind flag bit for leaf pages (bbolt `leafPageFlag`).
pub(crate) const LEAF_PAGE_FLAG: u16 = 0x02;

/// Page kind flag bit for the two metadata pages (bbolt `metaPageFlag`).
pub(crate) const META_PAGE_FLAG: u16 = 0x04;

/// Page kind flag bit for freelist pages (bbolt `freelistPageFlag`).
pub(crate) const FREELIST_PAGE_FLAG: u16 = 0x10;

/// Lower rung of the mmap size ladder (bbolt `mmapSize` grows from 32 KiB).
pub(crate) const MMAP_SIZE_FLOOR: usize = 1 << 15;

/// Page-size candidates probed when an existing file's layout is unknown
/// (bbolt `pageSizeCandidates`); `requested` and the OS default join first.
pub(crate) const PAGE_SIZE_CANDIDATES: [usize; 8] =
    [512, 1024, 2048, 4096, 8192, 16384, 32768, 65536];

/// PgId width in bytes.
pub(crate) const PGID_SIZE: usize = std::mem::size_of::<PgId>();

/// On-disk bucket header size: `root(u64) | sequence(u64)`.
pub(crate) const BUCKET_HEADER_SIZE: usize = 2 * PGID_SIZE;

/// Reserved metadata page size (bbolt `Meta` body).
pub(crate) const META_PAGE_SIZE: usize = 64;

/// Number of reserved metadata slots (pages 0 and 1).
pub(crate) const META_SLOT_COUNT: usize = 2;

/// Initial freelist page id.
pub(crate) const INITIAL_FREELIST_PGID: PgId = 2;

/// Initial root bucket page id.
pub(crate) const INITIAL_ROOT_PGID: PgId = 3;

/// Initial high-water mark page id.
pub(crate) const INITIAL_HWM_PGID: PgId = 4;

/// Initial page count written by `DB.init`: two meta slots, freelist, root.
pub(crate) const INITIAL_PAGE_COUNT: usize = 4;

// 表示没有空闲列表的页面组 ID
pub(crate) const PGID_NO_FREELIST: PgId = 0xFFFFFFFFFFFFFFFF;

/// First data page id; pages 0 and 1 are reserved for the two meta slots.
pub(crate) const FIRST_DATA_PGID: PgId = INITIAL_FREELIST_PGID;

/// Inline buckets may use at most one quarter of a page.
pub(crate) const INLINE_BUCKET_THRESHOLD_DIVISOR: usize = 4;

// 默认值
// Default values if not set in a DB instance.
pub(crate) const DEFAULT_MAX_BATCH_SIZE: usize = 1000;

pub(crate) const DEFAULT_MAX_BATCH_DELAY: Duration = Duration::from_millis(10);

pub(crate) const DEFAULT_ALLOC_SIZE: usize = 16 * 1024 * 1024;

/// Delay between file-lock acquisition retries.
pub(crate) const FLOCK_RETRY_INTERVAL: Duration = Duration::from_millis(5);

/// Linux `MAP_POPULATE` flag exposed through `Options::mmap_flags`.
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub(crate) const LINUX_MAP_POPULATE: i32 = 0x8000;

/// Zero-initialized writable page storage backed by `bytes::BytesMut`.
pub(crate) type PageBuf = bytes::BytesMut;

/// Immutable shared page/value bytes backed by `bytes::Bytes` (zero-copy clone).
pub(crate) type SharedBytes = bytes::Bytes;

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

// INVARIANT(indexing): `index` only advances past spans validated by
// `from_utf8` (`valid_up_to`) or by single-byte reads bounded by the loop
// condition, so every span stays inside `bytes`.
#[allow(clippy::indexing_slicing)]
pub(crate) fn go_quote_bytes(bytes: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::with_capacity(bytes.len() + 2);
    out.push('"');
    let mut index = 0;
    while index < bytes.len() {
        match std::str::from_utf8(&bytes[index..]) {
            Ok(rest) => {
                for character in rest.chars() {
                    append_go_escaped_char(&mut out, character);
                }
                break;
            }
            Err(error) => {
                let valid = error.valid_up_to();
                if valid > 0 {
                    if let Ok(prefix) = std::str::from_utf8(&bytes[index..index + valid]) {
                        for character in prefix.chars() {
                            append_go_escaped_char(&mut out, character);
                        }
                    }
                    index += valid;
                } else {
                    let _ = write!(out, "\\x{:02x}", bytes[index]);
                    index += 1;
                }
            }
        }
    }
    out.push('"');
    out
}

fn append_go_escaped_char(out: &mut String, character: char) {
    use std::fmt::Write as _;
    match character {
        '"' => out.push_str("\\\""),
        '\\' => out.push_str("\\\\"),
        '\u{0007}' => out.push_str("\\a"),
        '\u{0008}' => out.push_str("\\b"),
        '\u{000c}' => out.push_str("\\f"),
        '\n' => out.push_str("\\n"),
        '\r' => out.push_str("\\r"),
        '\t' => out.push_str("\\t"),
        '\u{000b}' => out.push_str("\\v"),
        c if (c as u32) < 0x20 || c as u32 == 0x7f => {
            let _ = write!(out, "\\x{:02x}", c as u32);
        }
        c if c == ' ' || (!c.is_control() && !c.is_whitespace()) => out.push(c),
        c => {
            let code = c as u32;
            if code <= 0xffff {
                let _ = write!(out, "\\u{code:04x}");
            } else {
                let _ = write!(out, "\\U{code:08x}");
            }
        }
    }
}

/// Decode `bytes` into a `String` the way Go renders a `string` converted
/// from `[]byte` through `encoding/json`: every invalid byte becomes exactly
/// one U+FFFD, because `utf8.DecodeRune` reports width 1 for any invalid
/// sequence. `String::from_utf8_lossy` would instead collapse a truncated
/// multibyte prefix such as `0xE2 0x82` into a single replacement character
/// and change the reference-visible rendering (`BucketStructure::name`).
// INVARIANT(indexing): `valid_up_to` is the length of the valid UTF-8 prefix
// `from_utf8` just reported, `error_len` is `Some(n)` only for a complete
// invalid sequence inside `rest` and `None` for the whole tail, so both spans
// stay inside `rest`.
#[allow(clippy::indexing_slicing)]
pub(crate) fn go_lossy_utf8(bytes: &[u8]) -> String {
    let mut output = String::with_capacity(bytes.len());
    let mut rest = bytes;
    loop {
        match std::str::from_utf8(rest) {
            Ok(valid) => {
                output.push_str(valid);
                return output;
            }
            Err(error) => {
                let valid_up_to = error.valid_up_to();
                let invalid_len = error.error_len().unwrap_or(rest.len() - valid_up_to);
                let valid = &rest[..valid_up_to];
                // The prefix is valid UTF-8 by construction, so the lossy
                // conversion is exact and needs no fallible unwrap.
                output.push_str(&String::from_utf8_lossy(valid));
                for _ in 0..invalid_len {
                    output.push('\u{FFFD}');
                }
                rest = &rest[valid_up_to + invalid_len..];
            }
        }
    }
}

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
    fn go_lossy_utf8_replaces_every_invalid_byte() {
        // Valid UTF-8 passes through unchanged.
        assert_eq!(go_lossy_utf8(b"root"), "root");
        assert_eq!(go_lossy_utf8("€".as_bytes()), "€");
        // Each invalid byte becomes exactly one U+FFFD, matching Go's
        // `utf8.DecodeRune` width-1 rule for invalid sequences.
        assert_eq!(go_lossy_utf8(b"\xe2\x82"), "\u{FFFD}\u{FFFD}");
        assert_eq!(go_lossy_utf8(b"a\xf0\x9f\x92"), "a\u{FFFD}\u{FFFD}\u{FFFD}");
        assert_eq!(go_lossy_utf8(b"\xed\xa0\x80"), "\u{FFFD}\u{FFFD}\u{FFFD}");
        assert_eq!(
            go_lossy_utf8(b"\xe2\x82\x41\xffz"),
            "\u{FFFD}\u{FFFD}A\u{FFFD}z"
        );
        assert_eq!(go_lossy_utf8(b""), "");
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
