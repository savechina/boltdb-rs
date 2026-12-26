use crate::common::bucket::{BUCKET_HEADER_SIZE, InBucket};
use crate::common::types::PgId;
use crate::common::types::{MAGIC, TxId, VERSION};
use crate::errors::Error;
use crate::errors::Result;
use std::fmt;
use std::hash::Hasher;

use super::page::{
    PAGE_COUNT_OFFSET, PAGE_FLAGS_OFFSET, PAGE_HEADER_SIZE, PAGE_ID_OFFSET, PAGE_OVERFLOW_OFFSET,
    PageFlags, PageHeader, U16_SIZE, U32_SIZE, U64_SIZE, read_u32, read_u64,
};
use super::types::PGID_NO_FREELIST;

pub(crate) use super::types::{
    INITIAL_FREELIST_PGID, INITIAL_HWM_PGID, INITIAL_PAGE_COUNT, INITIAL_ROOT_PGID, META_PAGE_SIZE,
    META_SLOT_COUNT,
};

pub(crate) const META_MAGIC_OFFSET: usize = 0;
pub(crate) const META_VERSION_OFFSET: usize = 4;
pub(crate) const META_PAGE_SIZE_OFFSET: usize = 8;
pub(crate) const META_FLAGS_OFFSET: usize = 12;
pub(crate) const META_ROOT_OFFSET: usize = 16;
pub(crate) const META_FREELIST_OFFSET: usize = 32;
pub(crate) const META_PGID_OFFSET: usize = 40;
pub(crate) const META_TXID_OFFSET: usize = 48;
pub(crate) const META_CHECKSUM_OFFSET: usize = 56;
pub(crate) const META_CHECKSUM_PAYLOAD_SIZE: usize = META_CHECKSUM_OFFSET;

const _: () = ::core::assert!(META_PAGE_SIZE == 64);
const _: () = ::core::assert!(META_MAGIC_OFFSET + U32_SIZE == META_VERSION_OFFSET);
const _: () = ::core::assert!(META_VERSION_OFFSET + U32_SIZE == META_PAGE_SIZE_OFFSET);
const _: () = ::core::assert!(META_PAGE_SIZE_OFFSET + U32_SIZE == META_FLAGS_OFFSET);
const _: () = ::core::assert!(META_FLAGS_OFFSET + U32_SIZE == META_ROOT_OFFSET);
const _: () = ::core::assert!(META_ROOT_OFFSET + BUCKET_HEADER_SIZE == META_FREELIST_OFFSET);
const _: () = ::core::assert!(META_FREELIST_OFFSET + U64_SIZE == META_PGID_OFFSET);
const _: () = ::core::assert!(META_PGID_OFFSET + U64_SIZE == META_TXID_OFFSET);
const _: () = ::core::assert!(META_TXID_OFFSET + U64_SIZE == META_CHECKSUM_OFFSET);
const _: () = ::core::assert!(META_CHECKSUM_OFFSET + U64_SIZE == META_PAGE_SIZE);
const _: () = ::core::assert!(META_CHECKSUM_PAYLOAD_SIZE == META_CHECKSUM_OFFSET);

pub(crate) fn meta_page_id(txid: TxId) -> PgId {
    txid % META_SLOT_COUNT as u64
}

/// On-disk Bolt metadata page body, mirroring bbolt v1.4.0 `common.Meta`
/// (`internal/common/meta.go`): format magic/version, page size, flags, root
/// bucket header, freelist id, high-water page id, transaction id, and FNV-1a
/// checksum. Two meta slots exist; recovery selects the highest valid
/// transaction id.
#[derive(Debug, Default, Clone, Copy)]
#[repr(C)]
pub(crate) struct Meta {
    /// database mime header
    magic: u32,
    /// database version
    version: u32,
    /// defined page size.
    /// u32 to be platform independent
    page_size: u32,
    /// haven't seen it's usage
    flags: u32,
    /// bucket that has root property changed
    /// during commits and transactions
    root: InBucket,
    /// free list page id
    freelist: PgId,
    /// pg_id high watermark
    pgid: PgId,
    /// transaction id
    txid: TxId,
    /// meta check_sum
    checksum: u64,
}

pub(crate) fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hasher = fnv::FnvHasher::default();
    hasher.write(bytes);
    hasher.finish()
}

/// Preference order used when both metadata copies are rejected:
/// version mismatch (2) > checksum (1) > generic invalid (0).
pub(crate) fn meta_error_rank(error: &Error) -> u8 {
    match error {
        Error::VersionMismatch => 2,
        Error::Checksum => 1,
        _ => 0,
    }
}

impl Meta {
    // Validate checks the marker bytes and version of the meta page to ensure it matches this binary.
    pub(crate) fn validate(&self) -> Result<()> {
        if self.magic != MAGIC {
            return Err(Error::Invalid);
        } else if self.version != VERSION {
            return Err(Error::VersionMismatch);
        } else if self.checksum != self.sum64() {
            return Err(Error::Checksum);
        }
        self.validate_page_ids()
    }

    /// Reject page ids that cannot belong to this file generation. bbolt only
    /// checks identity/version/checksum here; the Rust foundation additionally
    /// treats root/freelist ids above the high-water mark (or in the reserved
    /// meta region) as corrupt metadata instead of letting a later update panic.
    fn validate_page_ids(&self) -> Result<()> {
        if self.pgid < INITIAL_HWM_PGID {
            return Err(Error::Invalid);
        }
        let root = self.root.root_page();
        if root < INITIAL_FREELIST_PGID || root >= self.pgid {
            return Err(Error::Invalid);
        }
        if self.freelist == PGID_NO_FREELIST {
            return Ok(());
        }
        if self.freelist < INITIAL_FREELIST_PGID
            || self.freelist >= self.pgid
            || self.freelist == root
        {
            return Err(Error::Invalid);
        }
        Ok(())
    }

    /// Write the meta onto a complete page image without typed-pointer casts.
    ///
    /// `freelist_sync` is true for databases that persist a freelist page.
    /// Those databases must never publish the no-freelist sentinel; only a
    /// `no_freelist_sync` commit may do so.
    // INVARIANT(indexing): see the comment on the span writes below — every
    // offset is a compile-time constant pinned by the module const asserts.
    #[allow(clippy::indexing_slicing)]
    pub(crate) fn write_to_buffer(&mut self, buffer: &mut [u8], freelist_sync: bool) -> Result<()> {
        if freelist_sync && self.freelist == PGID_NO_FREELIST {
            return Err(Error::Invalid);
        }
        self.validate_page_ids()?;

        // Page id is either going to be 0 or 1 which we can determine by the transaction ID.
        let page_id = meta_page_id(self.txid);
        let bytes = buffer
            .get_mut(..META_PAGE_SIZE + PAGE_HEADER_SIZE)
            .ok_or(Error::Invalid)?;
        // INVARIANT(indexing): every span below lies inside the
        // `META_PAGE_SIZE + PAGE_HEADER_SIZE` prefix checked above; the
        // offsets are compile-time constants pinned by the const asserts at
        // the top of this module.
        bytes[PAGE_ID_OFFSET..PAGE_ID_OFFSET + U64_SIZE].copy_from_slice(&page_id.to_le_bytes());
        bytes[PAGE_FLAGS_OFFSET..PAGE_FLAGS_OFFSET + U16_SIZE]
            .copy_from_slice(&PageFlags::META_PAGE.bits().to_le_bytes());
        bytes[PAGE_COUNT_OFFSET..PAGE_COUNT_OFFSET + U16_SIZE].copy_from_slice(&0u16.to_le_bytes());
        bytes[PAGE_OVERFLOW_OFFSET..PAGE_OVERFLOW_OFFSET + U32_SIZE]
            .copy_from_slice(&0u32.to_le_bytes());

        // Calculate the checksum.
        self.checksum = self.sum64();

        let base = PAGE_HEADER_SIZE;
        bytes[base + META_MAGIC_OFFSET..base + META_VERSION_OFFSET]
            .copy_from_slice(&self.magic.to_le_bytes());
        bytes[base + META_VERSION_OFFSET..base + META_PAGE_SIZE_OFFSET]
            .copy_from_slice(&self.version.to_le_bytes());
        bytes[base + META_PAGE_SIZE_OFFSET..base + META_FLAGS_OFFSET]
            .copy_from_slice(&self.page_size.to_le_bytes());
        bytes[base + META_FLAGS_OFFSET..base + META_ROOT_OFFSET]
            .copy_from_slice(&self.flags.to_le_bytes());
        bytes[base + META_ROOT_OFFSET..base + META_FREELIST_OFFSET]
            .copy_from_slice(&self.root.to_array());
        bytes[base + META_FREELIST_OFFSET..base + META_PGID_OFFSET]
            .copy_from_slice(&self.freelist.to_le_bytes());
        bytes[base + META_PGID_OFFSET..base + META_TXID_OFFSET]
            .copy_from_slice(&self.pgid.to_le_bytes());
        bytes[base + META_TXID_OFFSET..base + META_CHECKSUM_OFFSET]
            .copy_from_slice(&self.txid.to_le_bytes());
        bytes[base + META_CHECKSUM_OFFSET..base + META_PAGE_SIZE]
            .copy_from_slice(&self.checksum.to_le_bytes());

        Ok(())
    }

    // Sum64 generates the checksum for the meta with bbolt's FNV-1a 64-bit
    // hash. Keeping the loop local (instead of a hasher object) makes the
    // checksum total and bounded for Kani and avoids a hash-state abstraction.
    // INVARIANT(indexing): every offset below is a compile-time constant
    // against the fixed `[u8; META_CHECKSUM_PAYLOAD_SIZE]` payload, pinned by
    // the module const asserts.
    #[allow(clippy::indexing_slicing)]
    pub fn sum64(&self) -> u64 {
        let mut payload = [0_u8; META_CHECKSUM_PAYLOAD_SIZE];
        payload[META_MAGIC_OFFSET..META_VERSION_OFFSET].copy_from_slice(&self.magic.to_le_bytes());
        payload[META_VERSION_OFFSET..META_PAGE_SIZE_OFFSET]
            .copy_from_slice(&self.version.to_le_bytes());
        payload[META_PAGE_SIZE_OFFSET..META_FLAGS_OFFSET]
            .copy_from_slice(&self.page_size.to_le_bytes());
        payload[META_FLAGS_OFFSET..META_ROOT_OFFSET].copy_from_slice(&self.flags.to_le_bytes());
        payload[META_ROOT_OFFSET..META_FREELIST_OFFSET].copy_from_slice(&self.root.to_array());
        payload[META_FREELIST_OFFSET..META_PGID_OFFSET]
            .copy_from_slice(&self.freelist.to_le_bytes());
        payload[META_PGID_OFFSET..META_TXID_OFFSET].copy_from_slice(&self.pgid.to_le_bytes());
        payload[META_TXID_OFFSET..META_CHECKSUM_OFFSET].copy_from_slice(&self.txid.to_le_bytes());
        fnv1a64(&payload)
    }

    ///
    ///Meta size
    ///
    #[allow(dead_code)] // via as_slice reference tests
    pub(crate) fn byte_size(&self) -> usize {
        META_PAGE_SIZE
    }

    // Getter 方法 (exercised by meta reference tests)
    #[allow(dead_code)]
    pub(crate) fn magic(&self) -> u32 {
        self.magic
    }

    #[allow(dead_code)]
    pub(crate) fn version(&self) -> u32 {
        self.version
    }

    #[allow(dead_code)]
    pub(crate) fn page_size(&self) -> u32 {
        self.page_size
    }

    pub(crate) fn root_bucket(&self) -> &InBucket {
        &self.root
    }

    pub(crate) fn freelist(&self) -> PgId {
        self.freelist
    }

    pub(crate) fn pgid(&self) -> PgId {
        self.pgid
    }

    pub(crate) fn txid(&self) -> TxId {
        self.txid
    }

    #[cfg(any(kani, test))]
    pub(crate) fn set_checksum(&mut self, checksum: u64) {
        self.checksum = checksum;
    }

    // Setter 方法

    pub(crate) fn set_root_bucket(&mut self, b: InBucket) {
        self.root = b;
    }

    pub(crate) fn set_freelist(&mut self, v: PgId) {
        self.freelist = v;
    }

    pub(crate) fn set_pgid(&mut self, id: PgId) {
        self.pgid = id;
    }

    pub(crate) fn set_txid(&mut self, id: TxId) {
        self.txid = id;
    }

    pub(crate) fn inc_txid(&mut self) {
        self.txid += 1;
    }

    /// Decode the meta payload at the fixed page-body offset. bbolt validates
    /// this payload independently of the page header so one corrupt meta slot
    /// cannot prevent recovery from the other.
    pub(crate) fn from_page_body(buffer: &[u8]) -> Result<Meta> {
        let body = buffer
            .get(PAGE_HEADER_SIZE..PAGE_HEADER_SIZE + META_PAGE_SIZE)
            .ok_or(Error::Invalid)?;
        Ok(Meta {
            magic: read_u32(body, META_MAGIC_OFFSET)?,
            version: read_u32(body, META_VERSION_OFFSET)?,
            page_size: read_u32(body, META_PAGE_SIZE_OFFSET)?,
            flags: read_u32(body, META_FLAGS_OFFSET)?,
            root: InBucket::from_value(
                body.get(META_ROOT_OFFSET..META_FREELIST_OFFSET)
                    .ok_or(Error::Invalid)?,
            )?,
            freelist: read_u64(body, META_FREELIST_OFFSET)?,
            pgid: read_u64(body, META_PGID_OFFSET)?,
            txid: read_u64(body, META_TXID_OFFSET)?,
            checksum: read_u64(body, META_CHECKSUM_OFFSET)?,
        })
    }

    /// Decode a complete meta page without casting untrusted bytes to `&Meta`.
    /// Retained as a header-aware codec reference helper until T138 removes
    /// the legacy typed-page surface.
    #[cfg(test)]
    pub(crate) fn from_page_bytes(buffer: &[u8]) -> Result<Meta> {
        let header = super::page::PageHeader::from_bytes(buffer)?;
        if !header.is_meta_page() {
            return Err(Error::Invalid);
        }
        Self::from_page_body(buffer)
    }

    // Copy copies one meta object to another. Kept as the direct bbolt analog;
    // current safe codec call sites assign through write_to_buffer instead.
    #[allow(dead_code)]
    pub(crate) fn copy(&self, dest: &mut Meta) {
        //clone 可能有性能影响
        *dest = *self;
    }
}

/// 实现 Meta 的格式化输出
impl fmt::Display for Meta {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "Meta {{   
                Version:  \t{}\n   
                Page Size:\t{} bytes\n   
                Flags:  \t\t0x{:08x}\n    
                Root:     \t<pgid={}>\n    
                Freelist: \t<pgid={}>\n    
                HWM:      \t<pgid={}>\n    
                Txn ID:  \t{}\n    
                Checksum: \t0x{:016x}\n
            }}",
            self.version,
            self.page_size,
            self.flags,
            self.root.root_page(),
            self.freelist,
            self.pgid,
            self.txid,
            self.checksum
        )
    }
}

#[cfg(test)]
mod tests {
    use crate::common::types::default_page_size;

    use super::*;

    #[test]
    fn test_meta() {
        let mut buf = vec![0u8; 1024];
        let mut meta = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: default_page_size() as u32,
            flags: 0,
            root: InBucket::new(3, 0),
            freelist: 5,
            pgid: 10,
            txid: 2,
            checksum: 23,
        };

        let _ = meta.write_to_buffer(&mut buf, true);

        assert!(meta.validate().is_ok());
        assert_eq!(10, meta.pgid);
        let decoded = Meta::from_page_bytes(&buf).unwrap();
        assert_eq!(decoded.magic(), MAGIC);
        assert!(decoded.pgid() == 10);
    }
}

#[cfg(test)]
mod freelist_sentinel_tests {
    use super::*;
    use crate::common::types::default_page_size;

    #[test]
    fn no_freelist_sentinel_requires_no_freelist_sync() {
        let mut meta = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: default_page_size() as u32,
            flags: 0,
            root: InBucket::new(3, 0),
            freelist: PGID_NO_FREELIST,
            pgid: 10,
            txid: 2,
            checksum: 0,
        };
        let mut buf = vec![0u8; 1024];
        assert!(matches!(
            meta.write_to_buffer(&mut buf, true),
            Err(Error::Invalid)
        ));
        meta.write_to_buffer(&mut buf, false)
            .expect("no-freelist-sync commit may publish the sentinel");
    }

    #[test]
    fn write_rejects_root_above_high_water() {
        let mut meta = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: default_page_size() as u32,
            flags: 0,
            root: InBucket::new(10, 0),
            freelist: 5,
            pgid: 10,
            txid: 2,
            checksum: 0,
        };
        let mut buf = vec![0u8; 1024];
        assert!(matches!(
            meta.write_to_buffer(&mut buf, true),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn write_rejects_freelist_above_high_water() {
        let mut meta = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: default_page_size() as u32,
            flags: 0,
            root: InBucket::new(3, 0),
            freelist: 10,
            pgid: 10,
            txid: 2,
            checksum: 0,
        };
        let mut buf = vec![0u8; 1024];
        assert!(matches!(
            meta.write_to_buffer(&mut buf, true),
            Err(Error::Invalid)
        ));
    }
}

impl Meta {
    /// Initial meta for a new database (bbolt `DB.init`): freelist page 2,
    /// root bucket page 3, high-water 4.
    pub(crate) fn new_init(page_size: usize, txid: TxId) -> Meta {
        let mut m = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: page_size as u32,
            flags: 0,
            root: InBucket::new(INITIAL_ROOT_PGID, 0),
            freelist: INITIAL_FREELIST_PGID,
            pgid: INITIAL_HWM_PGID,
            txid,
            checksum: 0,
        };
        m.checksum = m.sum64();
        m
    }
}

/// Build the initial 4-page file image: meta0, meta1, empty freelist (page 2),
/// empty root leaf (page 3). Matches bbolt `DB.init`.
pub(crate) fn init_buffer(page_size: usize) -> Result<Vec<u8>> {
    let mut buf = vec![0u8; page_size * INITIAL_PAGE_COUNT];
    let meta_slot = |buf: &mut [u8], i: usize| -> Result<()> {
        let mut m = Meta::new_init(page_size, i as TxId);
        let span = buf
            .get_mut(i * page_size..(i + 1) * page_size)
            .ok_or(Error::Invalid)?;
        m.write_to_buffer(span, true)
    };
    for i in 0..META_SLOT_COUNT {
        meta_slot(&mut buf, i)?;
    }
    {
        PageHeader::write_to_buffer(
            buf.get_mut(
                INITIAL_FREELIST_PGID as usize * page_size
                    ..(INITIAL_FREELIST_PGID as usize + 1) * page_size,
            )
            .ok_or(Error::Invalid)?,
            INITIAL_FREELIST_PGID,
            PageFlags::FREELIST_PAGE,
            0,
            0,
        )?;
    }
    {
        PageHeader::write_to_buffer(
            buf.get_mut(
                INITIAL_ROOT_PGID as usize * page_size
                    ..(INITIAL_ROOT_PGID as usize + 1) * page_size,
            )
            .ok_or(Error::Invalid)?,
            INITIAL_ROOT_PGID,
            PageFlags::LEAF_PAGE,
            0,
            0,
        )?;
    }
    Ok(buf)
}

/// Select the highest-txid valid meta from a file image (bbolt `DB.meta`),
/// checking page identity, magic, version, and checksum. Returns `Err(Invalid)`
/// when both copies are invalid (no panic).
pub(crate) fn select_meta(buf: &[u8], page_size: usize) -> Result<Meta> {
    let total = page_size
        .checked_mul(META_SLOT_COUNT)
        .ok_or(Error::Invalid)?;
    if buf.len() < total {
        return Err(Error::Invalid);
    }
    // Decode each fixed slot independently. A malformed slot must not
    // short-circuit recovery from the other (FR-003).
    let mut invalid_reason = Error::Invalid;
    let lower = match decode_meta_slot(buf.get(..page_size).ok_or(Error::Invalid)?, page_size) {
        Ok(meta) => Some(meta),
        Err(error) => {
            invalid_reason = retain_specific_meta_error(invalid_reason, error);
            None
        }
    };
    let upper = match decode_meta_slot(buf.get(page_size..total).ok_or(Error::Invalid)?, page_size)
    {
        Ok(meta) => Some(meta),
        Err(error) => {
            invalid_reason = retain_specific_meta_error(invalid_reason, error);
            None
        }
    };
    select_highest_valid_slot(lower, upper, invalid_reason)
}

/// Decode both fixed meta slots independently so recovery can cache every
/// valid on-disk copy even when a transaction id does not match its physical
/// slot (ERF-020).
pub(crate) fn decode_meta_slots(buf: &[u8], page_size: usize) -> (Option<Meta>, Option<Meta>) {
    let total = match page_size.checked_mul(META_SLOT_COUNT) {
        Some(total) => total,
        None => return (None, None),
    };
    let lower = buf
        .get(..page_size)
        .and_then(|slot| decode_meta_slot(slot, page_size).ok());
    let upper = buf
        .get(page_size..total)
        .and_then(|slot| decode_meta_slot(slot, page_size).ok());
    (lower, upper)
}

pub(crate) fn decode_meta_slot(buffer: &[u8], page_size: usize) -> Result<Meta> {
    let meta = Meta::from_page_body(buffer)?;
    if meta.page_size() != page_size as u32 {
        return Err(Error::Invalid);
    }
    meta.validate()?;
    Ok(meta)
}

/// Format the per-slot validation errors for the dual-invalid diagnostic
/// (`db.go:524`); both slots are invalid when `select_meta` failed.
pub(crate) fn meta_slot_validation_errors(buf: &[u8], page_size: usize) -> (String, String) {
    let total = page_size.checked_mul(META_SLOT_COUNT).unwrap_or(0);
    let lower = buf
        .get(..page_size)
        .map(|slot| decode_meta_slot(slot, page_size))
        .unwrap_or(Err(Error::Invalid));
    let upper = buf
        .get(page_size..total)
        .map(|slot| decode_meta_slot(slot, page_size))
        .unwrap_or(Err(Error::Invalid));
    let describe = |result: Result<Meta>| match result {
        Ok(_) => String::new(),
        Err(error) => error.to_string(),
    };
    (describe(lower), describe(upper))
}

/// Pure dual-slot selection step. Keeping this separate from decoding makes the
/// recovery choice provable without symbolically hashing both metadata bodies.
pub(crate) fn select_highest_valid_slot(
    lower: Option<Meta>,
    upper: Option<Meta>,
    invalid_reason: Error,
) -> Result<Meta> {
    match (lower, upper) {
        (Some(lower), Some(upper)) => {
            if upper.txid() > lower.txid() {
                Ok(upper)
            } else {
                Ok(lower)
            }
        }
        (Some(lower), None) => Ok(lower),
        (None, Some(upper)) => Ok(upper),
        (None, None) => Err(invalid_reason),
    }
}

/// Keep the most reference-specific validation failure when both metadata
/// generations are rejected. Identity/decode failures remain `Invalid`.
fn retain_specific_meta_error(current: Error, next: Error) -> Error {
    if meta_error_rank(&next) > meta_error_rank(&current) {
        next
    } else {
        current
    }
}

#[cfg(test)]
mod init_tests {
    use super::*;

    #[test]
    fn init_buffer_selects_higher_txid() {
        let ps = 4096;
        let buf = init_buffer(ps).expect("fixed init page codec");
        let m = select_meta(&buf, ps).unwrap();
        assert_eq!(m.txid(), 1);
        assert_eq!(m.page_size(), ps as u32);
        assert_eq!(m.root_bucket().root_page(), 3);
        assert_eq!(m.freelist(), 2);
        assert_eq!(m.pgid(), 4);
        assert_eq!(m.magic(), MAGIC);
        assert_eq!(m.version(), VERSION);
    }

    #[test]
    fn select_meta_and_checksum_do_not_allocate() {
        let ps = 4096;
        let buf = init_buffer(ps).expect("fixed init page codec");
        let info = allocation_counter::measure(|| {
            let meta = select_meta(&buf, ps).expect("valid metadata selects");
            assert_eq!(meta.txid(), 1);
        });
        assert_eq!(
            info.count_total, 0,
            "meta selection must not allocate on the open path"
        );

        let meta = Meta::new_init(ps, 1);
        let info = allocation_counter::measure(|| {
            let _ = meta.sum64();
        });
        assert_eq!(
            info.count_total, 0,
            "checksum must encode the bucket header without a temporary Vec"
        );
    }

    #[test]
    fn select_meta_recovers_from_one_corrupt_copy() {
        let ps = 4096;
        let mut buf = init_buffer(ps).expect("fixed init page codec");
        // corrupt meta1 checksum (page 1, meta offset 16 + checksum offset 56)
        buf[ps + 16 + 56] ^= 0xFF;
        let m = select_meta(&buf, ps).unwrap();
        assert_eq!(m.txid(), 0); // falls back to valid meta0
    }

    #[test]
    fn select_meta_both_invalid_errors_no_panic() {
        let ps = 4096;
        let mut buf = init_buffer(ps).expect("fixed init page codec");
        buf[16 + 56] ^= 0xFF; // corrupt meta0 checksum
        buf[ps + 16 + 56] ^= 0xFF; // corrupt meta1 checksum
        assert!(matches!(select_meta(&buf, ps), Err(Error::Checksum)));
    }

    #[test]
    fn select_meta_does_not_require_physical_slot_parity() {
        let ps = 4096;
        let mut buf = init_buffer(ps).expect("fixed init page codec");
        let mut lower = Meta::from_page_body(&buf[..ps]).expect("valid meta0");
        let mut higher = lower;
        higher.set_txid(1);
        higher
            .write_to_buffer(&mut buf[..ps], true)
            .expect("odd meta in slot 0");
        lower
            .write_to_buffer(&mut buf[ps..ps * 2], true)
            .expect("even meta in slot 1");
        let selected = select_meta(&buf, ps).expect("highest valid meta wins");
        assert_eq!(selected.txid(), 1);
    }

    #[test]
    fn select_meta_rejects_truncated() {
        assert!(matches!(select_meta(&[0u8; 10], 4096), Err(Error::Invalid)));
    }

    #[test]
    fn zero_checksum_is_invalid_unless_sum_is_zero() {
        let meta = Meta {
            magic: MAGIC,
            version: VERSION,
            page_size: 4096,
            flags: 0,
            root: Default::default(),
            freelist: 5,
            pgid: 10,
            txid: 2,
            checksum: 0,
        };
        assert!(matches!(meta.validate(), Err(Error::Checksum)));
    }

    #[test]
    fn select_meta_recovers_when_the_other_page_header_is_corrupt() {
        let ps = 4096;
        let mut buf = init_buffer(ps).expect("fixed init page codec");
        // Corrupt both meta1's header and payload. Slot decoding is
        // independent, so meta0 remains a valid recovery source.
        buf[ps + 8..ps + 10].copy_from_slice(&0xffffu16.to_le_bytes());
        buf[ps + 16 + 56] ^= 0xff;
        let meta = select_meta(&buf, ps).unwrap();
        assert_eq!(meta.txid(), 0);
    }
}
