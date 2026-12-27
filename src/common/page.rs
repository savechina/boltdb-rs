//! Safe page header and element codecs.
//!
//! These types preserve bbolt's durable byte layout while treating every
//! caller-controlled page as an untrusted byte span. All field access is
//! bounds-checked and little-endian; no page bytes are cast to a Rust struct.

use super::types::{
    BRANCH_PAGE_FLAG, FIRST_DATA_PGID, FREELIST_PAGE_FLAG, LEAF_PAGE_FLAG, META_PAGE_FLAG, PgId,
};
use crate::errors::{Error, Result};

use std::fmt::{self, Display, Formatter};

pub(crate) use super::types::{
    BRANCH_PAGE_ELEMENT_SIZE, BUCKET_LEAF_FLAG, LEAF_PAGE_ELEMENT_SIZE, PAGE_COUNT_SENTINEL,
    PAGE_HEADER_SIZE, PGID_SIZE,
};

pub(crate) const PAGE_ID_OFFSET: usize = 0;
pub(crate) const PAGE_FLAGS_OFFSET: usize = 8;
pub(crate) const PAGE_COUNT_OFFSET: usize = 10;
pub(crate) const PAGE_OVERFLOW_OFFSET: usize = 12;
pub(crate) const U16_SIZE: usize = 2;
pub(crate) const U32_SIZE: usize = 4;
pub(crate) const U64_SIZE: usize = 8;

pub(crate) const BRANCH_ELEM_POS_OFFSET: usize = 0;
pub(crate) const BRANCH_ELEM_KSIZE_OFFSET: usize = 4;
pub(crate) const BRANCH_ELEM_PGID_OFFSET: usize = 8;

pub(crate) const LEAF_ELEM_FLAGS_OFFSET: usize = 0;
pub(crate) const LEAF_ELEM_POS_OFFSET: usize = 4;
pub(crate) const LEAF_ELEM_KSIZE_OFFSET: usize = 8;
pub(crate) const LEAF_ELEM_VSIZE_OFFSET: usize = 12;

const _: () = ::core::assert!(PAGE_HEADER_SIZE == U64_SIZE + U16_SIZE + U16_SIZE + U32_SIZE);
const _: () = ::core::assert!(PAGE_ID_OFFSET + U64_SIZE == PAGE_FLAGS_OFFSET);
const _: () = ::core::assert!(PAGE_FLAGS_OFFSET + U16_SIZE == PAGE_COUNT_OFFSET);
const _: () = ::core::assert!(PAGE_COUNT_OFFSET + U16_SIZE == PAGE_OVERFLOW_OFFSET);
const _: () = ::core::assert!(PAGE_OVERFLOW_OFFSET + U32_SIZE == PAGE_HEADER_SIZE);
const _: () = ::core::assert!(BRANCH_PAGE_ELEMENT_SIZE == U32_SIZE + U32_SIZE + U64_SIZE);
const _: () = ::core::assert!(LEAF_PAGE_ELEMENT_SIZE == U32_SIZE * 4);
const _: () = ::core::assert!(PGID_SIZE == U64_SIZE);
const _: () = ::core::assert!(BRANCH_ELEM_POS_OFFSET + U32_SIZE == BRANCH_ELEM_KSIZE_OFFSET);
const _: () = ::core::assert!(BRANCH_ELEM_KSIZE_OFFSET + U32_SIZE == BRANCH_ELEM_PGID_OFFSET);
const _: () = ::core::assert!(BRANCH_ELEM_PGID_OFFSET + U64_SIZE == BRANCH_PAGE_ELEMENT_SIZE);
const _: () = ::core::assert!(LEAF_ELEM_FLAGS_OFFSET + U32_SIZE == LEAF_ELEM_POS_OFFSET);
const _: () = ::core::assert!(LEAF_ELEM_POS_OFFSET + U32_SIZE == LEAF_ELEM_KSIZE_OFFSET);
const _: () = ::core::assert!(LEAF_ELEM_KSIZE_OFFSET + U32_SIZE == LEAF_ELEM_VSIZE_OFFSET);
const _: () = ::core::assert!(LEAF_ELEM_VSIZE_OFFSET + U32_SIZE == LEAF_PAGE_ELEMENT_SIZE);

bitflags::bitflags! {
    /// Page kind flags stored in the page header's `flags` field, mirroring
    /// bbolt v1.4.0 page flags (`internal/common/page.go`); exactly one of
    /// branch, leaf, meta, or freelist is valid for a live page.
    #[derive(Debug, PartialEq, Eq, Clone, Copy)]
    pub struct PageFlags :u16 {
        const BRANCH_PAGE = BRANCH_PAGE_FLAG;
        const LEAF_PAGE = LEAF_PAGE_FLAG;
        const META_PAGE  = META_PAGE_FLAG;
        const FREELIST_PAGE = FREELIST_PAGE_FLAG;
    }
}

impl Display for PageFlags {
    fn fmt(&self, f: &mut Formatter<'_>) -> fmt::Result {
        write!(f, "{:0x}", self)
    }
}

pub(crate) fn read_u16(buffer: &[u8], offset: usize) -> Result<u16> {
    let end = offset.checked_add(U16_SIZE).ok_or(Error::Invalid)?;
    let bytes = buffer.get(offset..end).ok_or(Error::Invalid)?;
    bytes
        .first_chunk::<2>()
        .map(|b| u16::from_le_bytes(*b))
        .ok_or(Error::Invalid)
}

// Keep construction and drop of the error enum off successful slot reads.
fn invalid_page() -> Error {
    Error::Invalid
}

pub(crate) fn read_u32(buffer: &[u8], offset: usize) -> Result<u32> {
    let end = offset.checked_add(U32_SIZE).ok_or_else(invalid_page)?;
    let bytes = buffer.get(offset..end).ok_or_else(invalid_page)?;
    bytes
        .first_chunk::<4>()
        .map(|b| u32::from_le_bytes(*b))
        .ok_or_else(invalid_page)
}

pub(crate) fn read_u64(buffer: &[u8], offset: usize) -> Result<u64> {
    let end = offset.checked_add(U64_SIZE).ok_or(Error::Invalid)?;
    let bytes = buffer.get(offset..end).ok_or(Error::Invalid)?;
    bytes
        .first_chunk::<8>()
        .map(|b| u64::from_le_bytes(*b))
        .ok_or(Error::Invalid)
}

pub(crate) fn put_u16(buffer: &mut [u8], offset: usize, value: u16) -> Result<()> {
    let end = offset.checked_add(U16_SIZE).ok_or(Error::Invalid)?;
    buffer
        .get_mut(offset..end)
        .ok_or(Error::Invalid)?
        .copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub(crate) fn put_u32(buffer: &mut [u8], offset: usize, value: u32) -> Result<()> {
    let end = offset.checked_add(U32_SIZE).ok_or(Error::Invalid)?;
    buffer
        .get_mut(offset..end)
        .ok_or(Error::Invalid)?
        .copy_from_slice(&value.to_le_bytes());
    Ok(())
}

pub(crate) fn put_u64(buffer: &mut [u8], offset: usize, value: u64) -> Result<()> {
    let end = offset.checked_add(U64_SIZE).ok_or(Error::Invalid)?;
    buffer
        .get_mut(offset..end)
        .ok_or(Error::Invalid)?
        .copy_from_slice(&value.to_le_bytes());
    Ok(())
}

/// Byte offset of `pgid` for a `page_size`-byte page, rejecting overflow.
pub(crate) fn checked_page_offset(pgid: PgId, page_size: usize) -> Result<u64> {
    pgid.checked_mul(page_size as u64).ok_or(Error::Invalid)
}

/// Alignment-safe decoded page header used by every untrusted read path,
/// mirroring bbolt v1.4.0 `common.Page` (`internal/common/page.go`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct PageHeader {
    /// Page id identifying this page within the database file.
    id: PgId,
    /// Validated page kind flags; exactly one known flag bit must be set.
    flags: PageFlags,
    /// Branch/leaf element count or freelist entry count, in elements; the
    /// freelist sentinel means the real count follows the header as a `u64`.
    count: u16,
    /// Number of additional contiguous overflow pages following this page.
    overflow: u32,
}

impl PageHeader {
    /// Encode a page header at offset zero.
    pub(crate) fn write_to_buffer(
        buffer: &mut [u8],
        id: PgId,
        flags: PageFlags,
        count: u16,
        overflow: u32,
    ) -> Result<()> {
        if buffer.len() < PAGE_HEADER_SIZE {
            return Err(Error::Invalid);
        }
        put_u64(buffer, PAGE_ID_OFFSET, id)?;
        put_u16(buffer, PAGE_FLAGS_OFFSET, flags.bits())?;
        put_u16(buffer, PAGE_COUNT_OFFSET, count)?;
        put_u32(buffer, PAGE_OVERFLOW_OFFSET, overflow)?;
        Ok(())
    }

    /// Decode a page header without casting a caller-controlled byte slice.
    pub(crate) fn from_bytes(buffer: &[u8]) -> Result<Self> {
        if buffer.len() < PAGE_HEADER_SIZE {
            return Err(Error::Invalid);
        }
        let id = read_u64(buffer, PAGE_ID_OFFSET)?;
        let flags_raw = read_u16(buffer, PAGE_FLAGS_OFFSET)?;
        let flags = PageFlags::from_bits_truncate(flags_raw);
        if flags.is_empty() || flags.bits() != flags_raw {
            return Err(Error::Invalid);
        }
        if ![
            PageFlags::BRANCH_PAGE,
            PageFlags::LEAF_PAGE,
            PageFlags::META_PAGE,
            PageFlags::FREELIST_PAGE,
        ]
        .contains(&flags)
        {
            return Err(Error::Invalid);
        }
        Ok(Self {
            id,
            flags,
            count: read_u16(buffer, PAGE_COUNT_OFFSET)?,
            overflow: read_u32(buffer, PAGE_OVERFLOW_OFFSET)?,
        })
    }

    pub(crate) fn id(&self) -> PgId {
        self.id
    }

    pub(crate) fn count(&self) -> u16 {
        self.count
    }

    pub(crate) fn overflow(&self) -> u32 {
        self.overflow
    }

    pub(crate) fn flags(&self) -> PageFlags {
        self.flags
    }

    pub(crate) fn is_branch_page(&self) -> bool {
        self.flags == PageFlags::BRANCH_PAGE
    }

    pub(crate) fn is_leaf_page(&self) -> bool {
        self.flags == PageFlags::LEAF_PAGE
    }

    #[cfg(test)]
    pub(crate) fn is_meta_page(&self) -> bool {
        self.flags == PageFlags::META_PAGE
    }

    pub(crate) fn is_freelist_page(&self) -> bool {
        self.flags == PageFlags::FREELIST_PAGE
    }

    /// Match bbolt's diagnostic spelling without admitting invalid pages.
    pub(crate) fn type_label(&self) -> String {
        match self.typ() {
            "unknown" => format!("unknown<{:02x}>", self.flags.bits()),
            name => name.to_owned(),
        }
    }

    pub(crate) fn typ(&self) -> &'static str {
        match self.flags {
            PageFlags::BRANCH_PAGE => "branch",
            PageFlags::LEAF_PAGE => "leaf",
            PageFlags::META_PAGE => "meta",
            PageFlags::FREELIST_PAGE => "freelist",
            _ => "unknown",
        }
    }
}

/// A checked view over one immutable page image (including overflow span).
#[derive(Debug, Clone, Copy)]
pub(crate) struct MappedPage<'page> {
    /// Complete page bytes borrowed from the mapping snapshot for `'page`,
    /// including any overflow pages.
    bytes: &'page [u8],
    /// Decoded and validated header for `bytes`.
    header: PageHeader,
}

impl<'page> MappedPage<'page> {
    /// Construct from a leaf or branch page after selecting the actual type.
    #[allow(dead_code)] // wired by the mapped cursor in T144
    pub(crate) fn from_node_bytes(bytes: &'page [u8], expected_id: PgId) -> Result<Self> {
        let header = PageHeader::from_bytes(bytes)?;
        if header.id != expected_id {
            return Err(Error::Invalid);
        }
        if header.is_leaf_page() {
            Self::from_bytes(bytes, Some(expected_id), PageFlags::LEAF_PAGE)
        } else if header.is_branch_page() {
            Self::from_bytes(bytes, Some(expected_id), PageFlags::BRANCH_PAGE)
        } else {
            Err(Error::Invalid)
        }
    }

    pub(crate) fn from_bytes(
        bytes: &'page [u8],
        expected_id: Option<PgId>,
        expected_flags: PageFlags,
    ) -> Result<Self> {
        let header = PageHeader::from_bytes(bytes)?;
        if header.flags != expected_flags {
            return Err(Error::Invalid);
        }
        if let Some(expected_id) = expected_id {
            if header.id != expected_id {
                return Err(Error::Invalid);
            }
        }
        Ok(Self { bytes, header })
    }

    pub(crate) fn header(&self) -> PageHeader {
        self.header
    }

    /// Decode one leaf element and validate relative offsets against the page.
    pub(crate) fn leaf_element(&self, index: usize) -> Result<MappedLeafElement<'page>> {
        if !self.header.is_leaf_page() {
            return Err(Error::Invalid);
        }
        MappedLeafElement::decode_slot(self.bytes, self.header.count(), index)
    }

    /// Decode one branch element and validate its relative key offset.
    pub(crate) fn branch_element(&self, index: usize) -> Result<MappedBranchElement<'page>> {
        if !self.header.is_branch_page() {
            return Err(Error::Invalid);
        }
        MappedBranchElement::from_page_bytes(self.bytes, index)
    }

    pub(crate) fn leaf_lower_bound(&self, key: &[u8]) -> Result<usize> {
        if !self.header.is_leaf_page() {
            return Err(Error::Invalid);
        }
        let count = self.header.count() as usize;
        let mut low = 0;
        let mut high = count;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.leaf_element(mid)?.key()? < key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        Ok(low)
    }

    pub(crate) fn branch_lower_bound(&self, key: &[u8]) -> Result<usize> {
        if !self.header.is_branch_page() {
            return Err(Error::Invalid);
        }
        let count = self.header.count() as usize;
        let mut low = 0;
        let mut high = count;
        while low < high {
            let mid = low + (high - low) / 2;
            if self.branch_element(mid)?.key()? < key {
                low = mid + 1;
            } else {
                high = mid;
            }
        }
        Ok(low)
    }
}

/// Safe field view of one leaf element, mirroring bbolt v1.4.0
/// `leafPageElement` (`internal/common/page.go`). `base` anchors its relative
/// `pos`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MappedLeafElement<'page> {
    /// Full page bytes borrowed from the mapping snapshot for `'page`.
    bytes: &'page [u8],
    /// Absolute byte offset of this element header within `bytes`.
    base: usize,
    /// Leaf entry flags; bit 0 (`BUCKET_LEAF_FLAG`) marks a nested bucket.
    flags: u32,
    /// Byte offset of the key relative to `base`.
    pub(crate) pos: u32,
    /// Key length in bytes.
    key_size: u32,
    /// Value length in bytes; includes the bucket header/inline page for
    /// nested-bucket entries.
    value_size: u32,
}

impl<'page> MappedLeafElement<'page> {
    pub(crate) fn from_page_bytes(bytes: &'page [u8], index: usize) -> Result<Self> {
        Self::decode_slot(bytes, PageHeader::from_bytes(bytes)?.count(), index)
    }

    // Raw callers decode the header above. MappedPage already validated it
    // against these immutable bytes when the page was acquired.
    #[inline]
    fn decode_slot(bytes: &'page [u8], count: u16, index: usize) -> Result<Self> {
        if index >= usize::from(count) {
            return Err(Error::Invalid);
        }
        let base = PAGE_HEADER_SIZE
            .checked_add(
                index
                    .checked_mul(LEAF_PAGE_ELEMENT_SIZE)
                    .ok_or_else(invalid_page)?,
            )
            .ok_or_else(invalid_page)?;
        let element_end = base
            .checked_add(LEAF_PAGE_ELEMENT_SIZE)
            .ok_or_else(invalid_page)?;
        if element_end > bytes.len() {
            return Err(Error::Invalid);
        }
        let flags = read_u32(bytes, base + LEAF_ELEM_FLAGS_OFFSET)?;
        let pos = read_u32(bytes, base + LEAF_ELEM_POS_OFFSET)?;
        let key_size = read_u32(bytes, base + LEAF_ELEM_KSIZE_OFFSET)?;
        let value_size = read_u32(bytes, base + LEAF_ELEM_VSIZE_OFFSET)?;
        if flags & !BUCKET_LEAF_FLAG != 0 {
            return Err(Error::Invalid);
        }
        Ok(Self {
            bytes,
            base,
            flags,
            pos,
            key_size,
            value_size,
        })
    }

    pub(crate) fn is_bucket(&self) -> bool {
        self.flags & BUCKET_LEAF_FLAG != 0
    }

    fn span(&self, start: u32, len: u32) -> Result<&'page [u8]> {
        let start = self
            .base
            .checked_add(start as usize)
            .ok_or_else(invalid_page)?;
        let end = start.checked_add(len as usize).ok_or_else(invalid_page)?;
        self.bytes.get(start..end).ok_or_else(invalid_page)
    }

    pub(crate) fn key(&self) -> Result<&'page [u8]> {
        self.span(self.pos, self.key_size)
    }

    pub(crate) fn value(&self) -> Result<&'page [u8]> {
        let start = self
            .pos
            .checked_add(self.key_size)
            .ok_or_else(invalid_page)?;
        self.span(start, self.value_size)
    }
}

/// Safe field view of one branch element, mirroring bbolt v1.4.0
/// `branchPageElement` (`internal/common/page.go`). `base` anchors its relative
/// `pos`.
#[derive(Debug, Clone, Copy)]
pub(crate) struct MappedBranchElement<'page> {
    /// Full page bytes borrowed from the mapping snapshot for `'page`.
    bytes: &'page [u8],
    /// Absolute byte offset of this element header within `bytes`.
    base: usize,
    /// Byte offset of the separator key relative to `base`.
    pos: u32,
    /// Separator key length in bytes.
    key_size: u32,
    /// Page id of the child page referenced by this branch entry.
    pgid: PgId,
}

impl<'page> MappedBranchElement<'page> {
    pub(crate) fn from_page_bytes(bytes: &'page [u8], index: usize) -> Result<Self> {
        let count = PageHeader::from_bytes(bytes)?.count() as usize;
        if index >= count {
            return Err(Error::Invalid);
        }
        let base = PAGE_HEADER_SIZE
            .checked_add(
                index
                    .checked_mul(BRANCH_PAGE_ELEMENT_SIZE)
                    .ok_or(Error::Invalid)?,
            )
            .ok_or(Error::Invalid)?;
        let element_end = base
            .checked_add(BRANCH_PAGE_ELEMENT_SIZE)
            .ok_or(Error::Invalid)?;
        if element_end > bytes.len() {
            return Err(Error::Invalid);
        }
        let pos = read_u32(bytes, base + BRANCH_ELEM_POS_OFFSET)?;
        let key_size = read_u32(bytes, base + BRANCH_ELEM_KSIZE_OFFSET)?;
        let pgid = read_u64(bytes, base + BRANCH_ELEM_PGID_OFFSET)?;
        Ok(Self {
            bytes,
            base,
            pos,
            key_size,
            pgid,
        })
    }

    pub(crate) fn pgid(&self) -> PgId {
        self.pgid
    }

    pub(crate) fn pos(&self) -> u32 {
        self.pos
    }

    pub(crate) fn key_size(&self) -> u32 {
        self.key_size
    }

    pub(crate) fn key(&self) -> Result<&'page [u8]> {
        let start = self
            .base
            .checked_add(self.pos as usize)
            .ok_or(Error::Invalid)?;
        let end = start
            .checked_add(self.key_size as usize)
            .ok_or(Error::Invalid)?;
        self.bytes.get(start..end).ok_or(Error::Invalid)
    }
}

/// Safe representation of a branch element used by byte-level codec tests,
/// mirroring bbolt v1.4.0 `branchPageElement` (`internal/common/page.go`).
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct BranchPageElement {
    /// Byte offset of the separator key relative to this element header.
    pub(crate) pos: u32,
    /// Separator key length in bytes.
    pub(crate) key_size: u32,
    /// Page id of the child page referenced by this branch entry.
    pub(crate) pgid: PgId,
}

impl BranchPageElement {
    #[cfg(test)]
    pub(crate) fn write_at(&self, buffer: &mut [u8], base: usize, pos: u32) -> Result<()> {
        let end = base
            .checked_add(BRANCH_PAGE_ELEMENT_SIZE)
            .ok_or(Error::Invalid)?;
        if end > buffer.len() {
            return Err(Error::Invalid);
        }
        put_u32(buffer, base + BRANCH_ELEM_POS_OFFSET, pos)?;
        put_u32(buffer, base + BRANCH_ELEM_KSIZE_OFFSET, self.key_size)?;
        put_u64(buffer, base + BRANCH_ELEM_PGID_OFFSET, self.pgid)?;
        Ok(())
    }
}

/// Safe representation of a leaf element used by byte-level codec tests,
/// mirroring bbolt v1.4.0 `leafPageElement` (`internal/common/page.go`).
#[allow(dead_code)]
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq)]
pub(crate) struct LeafPageElement {
    /// Leaf entry flags; bit 0 (`BUCKET_LEAF_FLAG`) marks a nested bucket.
    pub(crate) flags: u32,
    /// Byte offset of the key relative to this element header.
    pub(crate) pos: u32,
    /// Key length in bytes.
    pub(crate) key_size: u32,
    /// Value length in bytes; includes the bucket header/inline page for
    /// nested-bucket entries.
    pub(crate) value_size: u32,
}

impl LeafPageElement {
    #[cfg(test)]
    pub(crate) fn write_at(&self, buffer: &mut [u8], base: usize, pos: u32) -> Result<()> {
        let end = base
            .checked_add(LEAF_PAGE_ELEMENT_SIZE)
            .ok_or(Error::Invalid)?;
        if end > buffer.len() {
            return Err(Error::Invalid);
        }
        put_u32(buffer, base + LEAF_ELEM_FLAGS_OFFSET, self.flags)?;
        put_u32(buffer, base + LEAF_ELEM_POS_OFFSET, pos)?;
        put_u32(buffer, base + LEAF_ELEM_KSIZE_OFFSET, self.key_size)?;
        put_u32(buffer, base + LEAF_ELEM_VSIZE_OFFSET, self.value_size)?;
        Ok(())
    }
}

/// Header count for a freelist page: the sentinel `u16::MAX` means the real
/// count is stored in the first 8-byte slot after the page header.
pub(crate) fn freelist_header_count(id_count: usize) -> u16 {
    if id_count < PAGE_COUNT_SENTINEL as usize {
        id_count as u16
    } else {
        PAGE_COUNT_SENTINEL
    }
}

/// Byte offset where the page-id array begins for a freelist page.
pub(crate) fn freelist_ids_start(id_count: usize) -> usize {
    if id_count < PAGE_COUNT_SENTINEL as usize {
        PAGE_HEADER_SIZE
    } else {
        PAGE_HEADER_SIZE + PGID_SIZE
    }
}

pub(crate) fn encode_freelist_page(
    buffer: &mut [u8],
    page_id: PgId,
    overflow: u32,
    ids: &[PgId],
) -> Result<()> {
    if buffer.len() < PAGE_HEADER_SIZE {
        return Err(Error::Invalid);
    }
    put_u64(buffer, PAGE_ID_OFFSET, page_id)?;
    put_u16(buffer, PAGE_FLAGS_OFFSET, PageFlags::FREELIST_PAGE.bits())?;
    put_u32(buffer, PAGE_OVERFLOW_OFFSET, overflow)?;
    put_u16(buffer, PAGE_COUNT_OFFSET, freelist_header_count(ids.len()))?;
    if ids.len() >= PAGE_COUNT_SENTINEL as usize {
        put_u64(buffer, PAGE_HEADER_SIZE, ids.len() as u64)?;
    }
    let ids_start = freelist_ids_start(ids.len());
    for (index, id) in ids.iter().enumerate() {
        let offset = ids_start
            .checked_add(index.checked_mul(PGID_SIZE).ok_or(Error::Invalid)?)
            .ok_or(Error::Invalid)?;
        put_u64(buffer, offset, *id)?;
    }
    Ok(())
}

/// Decode a freelist page (including its overflow-count encoding).
pub(crate) fn decode_freelist_page(buffer: &[u8], expected_id: PgId) -> Result<Vec<PgId>> {
    let header = PageHeader::from_bytes(buffer)?;
    if !header.is_freelist_page() || header.id != expected_id {
        return Err(Error::Invalid);
    }
    let mut cursor = PAGE_HEADER_SIZE;
    let take_pgid = |cursor: &mut usize| -> Result<PgId> {
        let id = read_u64(buffer, *cursor)?;
        *cursor = (*cursor).checked_add(PGID_SIZE).ok_or(Error::Invalid)?;
        Ok(id)
    };

    if header.count == PAGE_COUNT_SENTINEL {
        let count = take_pgid(&mut cursor)? as usize;
        let mut ids = Vec::with_capacity(count.min(buffer.len() / PGID_SIZE));
        for _ in 0..count {
            let id = take_pgid(&mut cursor)?;
            if id < FIRST_DATA_PGID {
                return Err(Error::Invalid);
            }
            ids.push(id);
        }
        Ok(ids)
    } else {
        let count = header.count as usize;
        let mut ids = Vec::with_capacity(count);
        for _ in 0..count {
            let id = take_pgid(&mut cursor)?;
            if id < FIRST_DATA_PGID {
                return Err(Error::Invalid);
            }
            ids.push(id);
        }
        Ok(ids)
    }
}

/// Zero-initialized writable page image.
#[derive(Clone, Debug)]
pub(crate) struct OwnedPage {
    /// Mutable page-sized byte buffer owned by this page image.
    bytes: super::types::PageBuf,
}

impl OwnedPage {
    pub(crate) fn new(size: usize) -> Self {
        Self {
            bytes: super::types::PageBuf::zeroed(size),
        }
    }

    pub(crate) fn buf(&self) -> &[u8] {
        &self.bytes
    }

    pub(crate) fn buf_mut(&mut self) -> &mut [u8] {
        &mut self.bytes
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_leaf_fixture() -> Vec<u8> {
        let mut buf = vec![0_u8; 128];
        PageHeader::write_to_buffer(&mut buf, 9, PageFlags::LEAF_PAGE, 2, 7).unwrap();
        LeafPageElement {
            flags: BUCKET_LEAF_FLAG,
            key_size: 3,
            value_size: 4,
            pos: 0,
        }
        .write_at(&mut buf, PAGE_HEADER_SIZE, 32)
        .unwrap();
        buf[PAGE_HEADER_SIZE + 32..PAGE_HEADER_SIZE + 35].copy_from_slice(b"abc");
        buf[PAGE_HEADER_SIZE + 35..PAGE_HEADER_SIZE + 39].copy_from_slice(b"wxyz");

        LeafPageElement {
            flags: 0,
            key_size: 4,
            value_size: 2,
            pos: 0,
        }
        .write_at(&mut buf, PAGE_HEADER_SIZE + 16, 32)
        .unwrap();
        buf[PAGE_HEADER_SIZE + 16 + 32..PAGE_HEADER_SIZE + 16 + 36].copy_from_slice(b"key2");
        buf[PAGE_HEADER_SIZE + 16 + 36..PAGE_HEADER_SIZE + 16 + 38].copy_from_slice(b"v2");
        buf
    }

    #[test]
    fn page_header_round_trips_little_endian_fields() {
        let mut buf = vec![0_u8; PAGE_HEADER_SIZE];
        PageHeader::write_to_buffer(
            &mut buf,
            0x1020304050607080,
            PageFlags::LEAF_PAGE,
            0x1234,
            0x5678_9abc,
        )
        .unwrap();
        let header = PageHeader::from_bytes(&buf).unwrap();
        assert_eq!(header.id(), 0x1020304050607080);
        assert_eq!(header.count(), 0x1234);
        assert_eq!(header.overflow(), 0x5678_9abc);
        assert_eq!(header.flags(), PageFlags::LEAF_PAGE);
        assert_eq!(header.typ(), "leaf");
    }

    #[test]
    fn page_typ_names_each_known_flag() {
        for (flags, expected) in [
            (PageFlags::BRANCH_PAGE, "branch"),
            (PageFlags::LEAF_PAGE, "leaf"),
            (PageFlags::META_PAGE, "meta"),
            (PageFlags::FREELIST_PAGE, "freelist"),
        ] {
            let mut buf = vec![0_u8; PAGE_HEADER_SIZE];
            PageHeader::write_to_buffer(&mut buf, 1, flags, 0, 0).unwrap();
            assert_eq!(PageHeader::from_bytes(&buf).unwrap().typ(), expected);
        }

        let unknown = PageHeader {
            id: 1,
            flags: PageFlags::empty(),
            count: 0,
            overflow: 0,
        };
        assert_eq!(unknown.typ(), "unknown");
    }

    #[test]
    fn freelist_page_decode_rejects_non_freelist_flags() {
        let mut buf = vec![0_u8; PAGE_HEADER_SIZE + PGID_SIZE];
        PageHeader::write_to_buffer(&mut buf, 3, PageFlags::LEAF_PAGE, 1, 0).unwrap();
        put_u64(&mut buf, PAGE_HEADER_SIZE, 7).unwrap();
        assert!(matches!(decode_freelist_page(&buf, 3), Err(Error::Invalid)));
    }

    #[test]
    fn malformed_header_rejects_unknown_flags_and_truncation() {
        let mut buf = vec![0_u8; PAGE_HEADER_SIZE];
        PageHeader::write_to_buffer(&mut buf, 1, PageFlags::META_PAGE, 0, 0).unwrap();
        buf[8] = 0xff;
        assert!(matches!(PageHeader::from_bytes(&buf), Err(Error::Invalid)));
        assert!(matches!(
            PageHeader::from_bytes(&buf[..15]),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn mapped_leaf_decodes_relative_pos_and_key_value_spans() {
        let buf = write_leaf_fixture();
        let page = MappedPage::from_bytes(&buf, Some(9), PageFlags::LEAF_PAGE).unwrap();
        assert_eq!(page.header().overflow(), 7);
        let first = page.leaf_element(0).unwrap();
        assert!(first.is_bucket());
        assert_eq!(first.key().unwrap(), b"abc");
        assert_eq!(first.value().unwrap(), b"wxyz");
        let second = page.leaf_element(1).unwrap();
        assert_eq!(second.key().unwrap(), b"key2");
        assert_eq!(second.value().unwrap(), b"v2");
        assert!(matches!(page.leaf_element(2), Err(Error::Invalid)));
    }

    #[test]
    fn mapped_branch_decodes_relative_pos_and_pgid() {
        let mut buf = vec![0_u8; 128];
        PageHeader::write_to_buffer(&mut buf, 3, PageFlags::BRANCH_PAGE, 1, 0).unwrap();
        BranchPageElement {
            key_size: 4,
            pgid: 42,
            pos: 0,
        }
        .write_at(&mut buf, PAGE_HEADER_SIZE, 32)
        .unwrap();
        buf[PAGE_HEADER_SIZE + 32..PAGE_HEADER_SIZE + 36].copy_from_slice(b"key0");
        let elem = MappedPage::from_bytes(&buf, Some(3), PageFlags::BRANCH_PAGE)
            .unwrap()
            .branch_element(0)
            .unwrap();
        assert_eq!(elem.key().unwrap(), b"key0");
        assert_eq!(elem.pgid(), 42);
    }

    #[test]
    fn mapped_element_rejects_out_of_bounds_relative_spans() {
        let mut buf = write_leaf_fixture();
        let first_base = PAGE_HEADER_SIZE;
        put_u32(&mut buf, first_base + 8, u32::MAX).unwrap();
        let page = MappedPage::from_bytes(&buf, Some(9), PageFlags::LEAF_PAGE).unwrap();
        let elem = page.leaf_element(0).unwrap();
        assert_eq!(elem.pos, 32);
        assert!(matches!(elem.key(), Err(Error::Invalid)));
        assert!(matches!(elem.value(), Err(Error::Invalid)));
    }

    #[test]
    fn mapped_page_rejects_wrong_id_flags_or_index() {
        let buf = write_leaf_fixture();
        assert!(matches!(
            MappedPage::from_bytes(&buf, Some(10), PageFlags::LEAF_PAGE),
            Err(Error::Invalid)
        ));
        assert!(matches!(
            MappedPage::from_bytes(&buf, Some(9), PageFlags::BRANCH_PAGE),
            Err(Error::Invalid)
        ));
    }

    #[test]
    fn freelist_page_overflow_count_round_trips() {
        let ids: Vec<PgId> = (2..=(0xFFFF_u64 + 1)).collect();
        let mut buf = vec![0_u8; PAGE_HEADER_SIZE + PGID_SIZE + ids.len() * PGID_SIZE];
        encode_freelist_page(&mut buf, 3, 0, &ids).unwrap();

        let header = PageHeader::from_bytes(&buf).unwrap();
        assert_eq!(header.count(), u16::MAX);
        assert_eq!(
            u64::from_le_bytes(
                buf[PAGE_HEADER_SIZE..PAGE_HEADER_SIZE + PGID_SIZE]
                    .try_into()
                    .unwrap()
            ),
            ids.len() as u64
        );
        assert_eq!(decode_freelist_page(&buf, 3).unwrap(), ids);
    }

    #[test]
    fn freelist_page_decode_rejects_bad_count_spans_without_panic() {
        let mut buf = vec![0_u8; 64];
        PageHeader::write_to_buffer(&mut buf, 3, PageFlags::FREELIST_PAGE, u16::MAX, 0).unwrap();
        put_u64(&mut buf, PAGE_HEADER_SIZE, 3).unwrap();
        let result = decode_freelist_page(&buf, 3);
        assert!(matches!(result, Err(Error::Invalid)));
        put_u64(&mut buf, PAGE_HEADER_SIZE, u64::MAX).unwrap();
        assert!(matches!(decode_freelist_page(&buf, 3), Err(Error::Invalid)));
    }

    fn write_ordered_page(keys: &[&[u8]], branch: bool) -> Vec<u8> {
        let mut buf = vec![0_u8; 256];
        let flags = if branch {
            PageFlags::BRANCH_PAGE
        } else {
            PageFlags::LEAF_PAGE
        };
        PageHeader::write_to_buffer(&mut buf, 3, flags, keys.len() as u16, 0).unwrap();
        let data_start = PAGE_HEADER_SIZE + keys.len() * 16;
        let mut off = data_start;
        for (index, key) in keys.iter().enumerate() {
            let base = PAGE_HEADER_SIZE + index * 16;
            let pos = (off - base) as u32;
            if branch {
                BranchPageElement {
                    pos,
                    key_size: key.len() as u32,
                    pgid: 10 + index as u64,
                }
                .write_at(&mut buf, base, pos)
                .unwrap();
            } else {
                LeafPageElement {
                    flags: 0,
                    pos,
                    key_size: key.len() as u32,
                    value_size: 0,
                }
                .write_at(&mut buf, base, pos)
                .unwrap();
            }
            buf[off..off + key.len()].copy_from_slice(key);
            off += key.len();
        }
        buf
    }

    #[test]
    fn mapped_binary_search_matches_linear_scan() {
        let leaf = write_ordered_page(&[b"b", b"d", b"f"], false);
        let leaf_page = MappedPage::from_bytes(&leaf, Some(3), PageFlags::LEAF_PAGE).unwrap();
        for key in [b"a".as_slice(), b"b", b"c", b"d", b"e", b"f", b"g"] {
            let expected = (0..3)
                .find(|index| leaf_page.leaf_element(*index).unwrap().key().unwrap() >= key)
                .unwrap_or(3);
            assert_eq!(leaf_page.leaf_lower_bound(key).unwrap(), expected);
        }
        let empty = write_ordered_page(&[], false);
        let empty_page = MappedPage::from_bytes(&empty, Some(3), PageFlags::LEAF_PAGE).unwrap();
        assert_eq!(empty_page.leaf_lower_bound(b"a").unwrap(), 0);
        let single = write_ordered_page(&[b"m"], false);
        let single_page = MappedPage::from_bytes(&single, Some(3), PageFlags::LEAF_PAGE).unwrap();
        for (key, expected) in [(b"a".as_slice(), 0), (b"m", 0), (b"z", 1)] {
            assert_eq!(single_page.leaf_lower_bound(key).unwrap(), expected);
        }
        let branch = write_ordered_page(&[b"b", b"d", b"f"], true);
        let branch_page = MappedPage::from_bytes(&branch, Some(3), PageFlags::BRANCH_PAGE).unwrap();
        for key in [b"a".as_slice(), b"b", b"c", b"d", b"e", b"f", b"g"] {
            let expected = (0..3)
                .find(|index| branch_page.branch_element(*index).unwrap().key().unwrap() >= key)
                .unwrap_or(3);
            assert_eq!(branch_page.branch_lower_bound(key).unwrap(), expected);
        }
    }

    #[cfg(feature = "surgery")]
    #[test]
    fn page_dump_matches_reference_table() {
        let page_size = 4096usize;
        let id = 256u64;
        let mut image = vec![0u8; (id as usize + 1) * page_size];
        let offset = id as usize * page_size;
        image[offset..offset + 8].copy_from_slice(&id.to_le_bytes());
        assert_eq!(
            crate::surgery::xray::dump_page(&image, page_size, id),
            "00010000000000000000000000000000"
        );
    }
}

#[cfg(all(test, feature = "surgery"))]
#[path = "../../tests/reference/common_pages.rs"]
mod common_observations;
