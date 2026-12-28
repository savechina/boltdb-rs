//! Opt-in raw-page repair, xray, and metadata surgery (FR-068b).
//!
//! This module is compiled only with the `surgery` Cargo feature. Raw page
//! reads and writes are confined here; callers operate on a database file
//! opened for exclusive use and must run the consistency check afterwards.

use std::fs::{File, OpenOptions};
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::common::bucket::InBucket;
use crate::common::meta::{
    META_CHECKSUM_OFFSET, META_FLAGS_OFFSET, META_FREELIST_OFFSET, META_MAGIC_OFFSET,
    META_PAGE_SIZE_OFFSET, META_PGID_OFFSET, META_ROOT_OFFSET, META_VERSION_OFFSET, Meta,
};
use crate::common::page::{PageHeader, put_u32, put_u64, read_u32, read_u64};
use crate::common::types::{
    BUCKET_HEADER_SIZE, MAGIC, META_PAGE_FLAG, PGID_NO_FREELIST, PgId, VERSION,
};
use crate::errors::{Error, Result};
use crate::node::NodeData;

const META_READ_SIZE: usize = 1024;
/// Bootstrap slot read used before the file's page size is known; the meta
/// payload sits at the fixed page-body offset, so a small read suffices.
const BOOTSTRAP_READ_SIZE: usize = 4096;

fn read_meta_buffer(path: &Path, page_id: u64, page_size: usize) -> Result<Vec<u8>> {
    let offset = page_id
        .checked_mul(page_size as u64)
        .ok_or(Error::Invalid)?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; META_READ_SIZE];
    file.read_exact(&mut buffer)?;
    Ok(buffer)
}

fn write_at(path: &Path, offset: u64, bytes: &[u8]) -> Result<()> {
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(bytes)?;
    Ok(())
}

fn page_context(path: &Path) -> Result<(usize, PgId)> {
    let mut file = File::open(path)?;
    let mut buffer = vec![0u8; BOOTSTRAP_READ_SIZE];
    file.read_exact(&mut buffer)?;
    let meta = Meta::from_page_body(&buffer)?;
    if meta.magic() != MAGIC {
        return Err(Error::Invalid);
    }
    let page_size = meta.page_size() as usize;
    if page_size == 0 {
        return Err(Error::Invalid);
    }
    Ok((page_size, meta.pgid()))
}

fn read_page(path: &Path, page_id: u64) -> Result<(PageHeader, Vec<u8>)> {
    let (page_size, hwm) = page_context(path)?;
    let offset = page_id
        .checked_mul(page_size as u64)
        .ok_or(Error::Invalid)?;
    let mut file = File::open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    let mut buffer = vec![0u8; page_size];
    file.read_exact(&mut buffer)?;
    let header = PageHeader::from_bytes(&buffer)?;
    if header.id() != page_id {
        return Err(Error::Invalid);
    }
    let overflow = header.overflow() as u64;
    if overflow >= hwm.saturating_sub(3) {
        return Err(Error::Invalid);
    }
    if overflow == 0 {
        return Ok((header, buffer));
    }
    let length = usize::try_from(
        overflow
            .checked_add(1)
            .and_then(|count| count.checked_mul(page_size as u64))
            .ok_or(Error::Invalid)?,
    )
    .map_err(|_| Error::Invalid)?;
    let mut full = vec![0u8; length];
    file.seek(SeekFrom::Start(offset))?;
    file.read_exact(&mut full)?;
    let header = PageHeader::from_bytes(&full)?;
    if header.id() != page_id {
        return Err(Error::Invalid);
    }
    Ok((header, full))
}

fn write_page(path: &Path, data: &[u8]) -> Result<()> {
    let header = PageHeader::from_bytes(data)?;
    let (page_size, _) = page_context(path)?;
    let expected = (header.overflow() as usize)
        .checked_add(1)
        .and_then(|count| count.checked_mul(page_size))
        .ok_or(Error::Invalid)?;
    if expected != data.len() {
        return Err(Error::Invalid);
    }
    let offset = header
        .id()
        .checked_mul(page_size as u64)
        .ok_or(Error::Invalid)?;
    let mut file = OpenOptions::new().write(true).open(path)?;
    file.seek(SeekFrom::Start(offset))?;
    file.write_all(data)?;
    Ok(())
}

/// Copy one page (including its overflow span) to another page slot, patching
/// the copied page id to the destination id.
pub fn copy_page(path: &Path, source_page: u64, destination_page: u64) -> Result<()> {
    let (_, mut data) = read_page(path, source_page)?;
    data.get_mut(..8)
        .ok_or(Error::Invalid)?
        .copy_from_slice(&destination_page.to_le_bytes());
    write_page(path, &data)
}

/// Revert the database to its previous metadata generation by copying the
/// older meta page over the newer one.
pub fn revert_meta_page(path: &Path) -> Result<()> {
    let (_, data0) = read_page(path, 0)?;
    let (_, data1) = read_page(path, 1)?;
    let meta0 = Meta::from_page_body(&data0)?;
    let meta1 = Meta::from_page_body(&data1)?;
    if meta0.txid() < meta1.txid() {
        copy_page(path, 0, 1)
    } else {
        copy_page(path, 1, 0)
    }
}

fn validate_range(start: i64, end: i64, count: usize) -> Result<()> {
    if count == 0 {
        return Ok(());
    }
    if start < 0 || start as usize >= count {
        return Err(Error::Invalid);
    }
    if (end < 0 || end as usize > count) && end != -1 {
        return Err(Error::Invalid);
    }
    if start > end && end != -1 {
        return Err(Error::Invalid);
    }
    if start == end {
        return Err(Error::Invalid);
    }
    Ok(())
}

fn clear_page_range(
    path: &Path,
    page_id: u64,
    start: i64,
    end: i64,
    abandon_freelist: bool,
) -> Result<bool> {
    let (header, data) = read_page(path, page_id)?;
    if !header.is_leaf_page() && !header.is_branch_page() {
        return Err(Error::Invalid);
    }
    let count = header.count() as usize;
    if count == 0 {
        return Ok(false);
    }
    validate_range(start, end, count)?;
    let mut node = NodeData::from_page_bytes(&data, Some(page_id))?;
    let start_index = start as usize;
    if end == -1 || end as usize == count {
        node.inodes.truncate(start_index);
    } else {
        let end_index = end as usize;
        node.inodes.drain(start_index..end_index);
    }
    let (page_size, _) = page_context(path)?;
    let data_written = node.serialized_size();
    let overflow = if data_written % page_size == 0 {
        data_written / page_size - 1
    } else {
        data_written / page_size
    };
    let overflow = u32::try_from(overflow).map_err(|_| Error::Invalid)?;
    let length = (overflow as usize + 1)
        .checked_mul(page_size)
        .ok_or(Error::Invalid)?;
    let mut page_buffer = vec![0u8; length];
    node.write_to_buffer(&mut page_buffer, page_id, overflow)?;
    write_page(path, &page_buffer)?;
    let needs_abandon = header.overflow() != overflow || !node.is_leaf;
    if needs_abandon {
        if abandon_freelist {
            freelist_abandon(path)?;
            return Ok(false);
        }
        return Ok(true);
    }
    Ok(false)
}

/// Clear all elements from a leaf or branch page, returning whether the caller
/// must also abandon the freelist. When `abandon_freelist` is true the freelist
/// is cleared in both meta pages automatically.
pub fn clear_page(path: &Path, page_id: u64, abandon_freelist: bool) -> Result<bool> {
    clear_page_range(path, page_id, 0, -1, abandon_freelist)
}

/// Clear elements `[start, end)` from a leaf or branch page. `end == -1` clears
/// through the final element. Returns whether the freelist needs abandoning.
pub fn clear_page_elements(
    path: &Path,
    page_id: u64,
    start: i64,
    end: i64,
    abandon_freelist: bool,
) -> Result<bool> {
    clear_page_range(path, page_id, start, end, abandon_freelist)
}

/// Mark the freelist abandoned in both meta pages so the next writable open
/// reconstructs it by scanning.
pub fn freelist_abandon(path: &Path) -> Result<()> {
    let (page_size, _) = page_context(path)?;
    for page_id in 0..2u64 {
        let offset = if page_id == 0 { 0 } else { page_size as u64 };
        let mut buffer = read_meta_buffer(path, page_id, offset as usize)?;
        let mut meta = Meta::from_page_body(&buffer)?;
        meta.set_freelist(PGID_NO_FREELIST);
        let checksum = meta.sum64();
        let base = crate::common::page::PAGE_HEADER_SIZE;
        put_u64(&mut buffer, base + META_FREELIST_OFFSET, PGID_NO_FREELIST)?;
        put_u64(&mut buffer, base + META_CHECKSUM_OFFSET, checksum)?;
        let write_offset = page_id
            .checked_mul(page_size as u64)
            .ok_or(Error::Invalid)?;
        write_at(path, write_offset, &buffer)?;
    }
    Ok(())
}

/// Rebuild a persisted freelist by opening the database writable. Returns an
/// error when the active meta already persists a freelist.
pub fn freelist_rebuild(path: &Path) -> Result<()> {
    let (_, data0) = read_page(path, 0)?;
    let (_, data1) = read_page(path, 1)?;
    let meta0 = Meta::from_page_body(&data0)?;
    let meta1 = Meta::from_page_body(&data1)?;
    let active = if meta0.txid() < meta1.txid() {
        meta1
    } else {
        meta0
    };
    if active.freelist() != PGID_NO_FREELIST {
        return Err(Error::Invalid);
    }
    let db = crate::DB::open_with(path, crate::Options::default())?;
    db.close()
}

/// Validate both meta pages with reference magic, version, and checksum rules.
pub fn meta_validate(path: &Path) -> Result<[bool; 2]> {
    let buffer0 = read_meta_buffer(path, 0, 0)?;
    let meta0 = Meta::from_page_body(&buffer0)?;
    let page_size = meta0.page_size() as usize;
    let buffer1 = read_meta_buffer(path, 1, page_size)?;
    let meta1 = Meta::from_page_body(&buffer1)?;
    let valid = |meta: &Meta, buffer: &[u8]| -> Result<bool> {
        let checksum = read_u64(
            buffer,
            crate::common::page::PAGE_HEADER_SIZE + META_CHECKSUM_OFFSET,
        )?;
        Ok(meta.magic() == MAGIC && meta.version() == VERSION && checksum == meta.sum64())
    };
    Ok([valid(&meta0, &buffer0)?, valid(&meta1, &buffer1)?])
}

/// Return per-meta validation failure descriptions for meta pages 0 and 1.
///
/// Each entry is `None` when the meta page passes the reference magic, version,
/// and checksum checks, and otherwise the reference error text.
pub fn meta_validate_reasons(path: &Path) -> Result<[Option<&'static str>; 2]> {
    let buffer0 = read_meta_buffer(path, 0, 0)?;
    let meta0 = Meta::from_page_body(&buffer0)?;
    let page_size = meta0.page_size() as usize;
    let buffer1 = read_meta_buffer(path, 1, page_size)?;
    let meta1 = Meta::from_page_body(&buffer1)?;
    let reason = |meta: &Meta, buffer: &[u8]| -> Result<Option<&'static str>> {
        if meta.magic() != MAGIC {
            return Ok(Some("invalid database"));
        }
        if meta.version() != VERSION {
            return Ok(Some("version mismatch"));
        }
        let checksum = read_u64(
            buffer,
            crate::common::page::PAGE_HEADER_SIZE + META_CHECKSUM_OFFSET,
        )?;
        if checksum != meta.sum64() {
            return Ok(Some("checksum error"));
        }
        Ok(None)
    };
    Ok([reason(&meta0, &buffer0)?, reason(&meta1, &buffer1)?])
}

/// Update named meta fields on meta page 0 or 1. Supported field names are
/// `pageSize`, `root`, `freelist`, and `pgid`.
pub fn meta_update(path: &Path, meta_page: u32, updates: &[(&str, u64)]) -> Result<bool> {
    if meta_page > 1 {
        return Err(Error::Invalid);
    }
    let (page_size, _) = page_context(path)?;
    let offset = meta_page as u64 * page_size as u64;
    let mut buffer = read_meta_buffer(path, meta_page as u64, page_size)?;
    let original = buffer.clone();
    let base = crate::common::page::PAGE_HEADER_SIZE;
    let mut changed = !updates.is_empty();
    for (field, value) in updates {
        match *field {
            "pageSize" => {
                let value = u32::try_from(*value).map_err(|_| Error::Invalid)?;
                put_u32(&mut buffer, base + META_PAGE_SIZE_OFFSET, value)?;
            }
            "root" => {
                put_u64(&mut buffer, base + META_ROOT_OFFSET, *value)?;
                put_u64(&mut buffer, base + META_ROOT_OFFSET + 8, 0)?;
            }
            "freelist" => put_u64(&mut buffer, base + META_FREELIST_OFFSET, *value)?,
            "pgid" => put_u64(&mut buffer, base + META_PGID_OFFSET, *value)?,
            _ => return Err(Error::Invalid),
        }
    }
    if read_u32(&buffer, base + META_MAGIC_OFFSET)? != MAGIC {
        put_u32(&mut buffer, base + META_MAGIC_OFFSET, MAGIC)?;
        changed = true;
    }
    if read_u32(&buffer, base + META_VERSION_OFFSET)? != VERSION {
        put_u32(&mut buffer, base + META_VERSION_OFFSET, VERSION)?;
        changed = true;
    }
    let meta_flag = u32::from(META_PAGE_FLAG);
    if read_u32(&buffer, base + META_FLAGS_OFFSET)? != meta_flag {
        put_u32(&mut buffer, base + META_FLAGS_OFFSET, meta_flag)?;
        changed = true;
    }
    let meta = Meta::from_page_body(&buffer)?;
    let checksum = meta.sum64();
    if read_u64(&buffer, base + META_CHECKSUM_OFFSET)? != checksum {
        put_u64(&mut buffer, base + META_CHECKSUM_OFFSET, checksum)?;
        changed = true;
    }
    if buffer != original {
        changed = true;
    }
    if changed {
        write_at(path, offset, &buffer)?;
    }
    Ok(changed)
}

/// Xray navigation helpers over raw database pages (FR-068b).
pub mod xray {
    use super::*;

    fn active_root_page(path: &Path) -> Result<PgId> {
        let (_, data0) = read_page(path, 0)?;
        let (_, data1) = read_page(path, 1)?;
        let meta0 = Meta::from_page_body(&data0)?;
        let meta1 = Meta::from_page_body(&data1)?;
        let meta = if meta0.txid() < meta1.txid() {
            meta1
        } else {
            meta0
        };
        Ok(meta.root_bucket().root_page())
    }

    fn visit_page(
        path: &Path,
        data: &[u8],
        stack: &mut Vec<PgId>,
        bucket_path: &mut Vec<Vec<u8>>,
        filter: Option<&[u8]>,
        target_key: &[u8],
        found: &mut Vec<Vec<PgId>>,
    ) -> Result<()> {
        let header = PageHeader::from_bytes(data)?;
        if header.is_leaf_page() {
            let count = header.count() as usize;
            for index in 0..count {
                let element = crate::common::page::MappedLeafElement::from_page_bytes(data, index)?;
                let key = element.key()?;
                let bucket_matches = filter
                    .is_none_or(|filter| bucket_path.last().is_some_and(|name| name == filter));
                if key == target_key && bucket_matches {
                    found.push(stack.clone());
                }
                if element.is_bucket() {
                    let value = element.value()?;
                    let inline = InBucket::from_value(value)?;
                    bucket_path.push(key.to_vec());
                    if inline.root_page() > 0 {
                        stack.push(inline.root_page());
                        let (_, child) = read_page(path, inline.root_page())?;
                        visit_page(path, &child, stack, bucket_path, filter, target_key, found)?;
                        stack.pop();
                    } else if value.len() > BUCKET_HEADER_SIZE {
                        let Some(inline) = value.get(BUCKET_HEADER_SIZE..) else {
                            return Ok(());
                        };
                        visit_page(path, inline, stack, bucket_path, filter, target_key, found)?;
                    }
                    bucket_path.pop();
                }
            }
        } else if header.is_branch_page() {
            let count = header.count() as usize;
            for index in 0..count {
                let element =
                    crate::common::page::MappedBranchElement::from_page_bytes(data, index)?;
                stack.push(element.pgid());
                let (_, child) = read_page(path, element.pgid())?;
                visit_page(path, &child, stack, bucket_path, filter, target_key, found)?;
                stack.pop();
            }
        }
        Ok(())
    }

    /// Find every page path from the active root to a leaf entry whose key
    /// matches `key`. A non-empty `bucket_path` restricts matches to entries
    /// whose immediately containing bucket name equals that byte string;
    /// pass an empty slice to search the whole database.
    pub fn find_paths_to_key(
        path: &Path,
        bucket_path: &[u8],
        key: &[u8],
    ) -> Result<Vec<Vec<PgId>>> {
        let root = active_root_page(path)?;
        let (_, data) = read_page(path, root)?;
        let mut stack = vec![root];
        let mut context = Vec::new();
        let mut found = Vec::new();
        let filter = (!bucket_path.is_empty()).then_some(bucket_path);
        visit_page(
            path,
            &data,
            &mut stack,
            &mut context,
            filter,
            key,
            &mut found,
        )?;
        Ok(found)
    }

    /// Find page paths to the leaf entry for the bucket named `bucket_path`.
    pub fn find_paths_to_key_bucket(path: &Path, bucket_path: &[u8]) -> Result<Vec<Vec<PgId>>> {
        find_paths_to_key(path, &[], bucket_path)
    }

    /// Render the first 16 bytes of page `id` as lowercase hexadecimal, matching
    /// the reference `Page.hexdump(16)` output.
    pub fn dump_page(image: &[u8], page_size: usize, id: u64) -> String {
        if page_size == 0 {
            return String::new();
        }
        let Some(offset) = usize::try_from(id)
            .ok()
            .and_then(|page| page.checked_mul(page_size))
        else {
            return String::new();
        };
        let Some(page) = image.get(offset..) else {
            return String::new();
        };
        let length = page.len().min(16);
        let mut output = String::with_capacity(length * 2);
        use std::fmt::Write as _;
        for byte in page.iter().take(length) {
            let _ = write!(output, "{byte:02x}");
        }
        output
    }
}

#[cfg(test)]
#[path = "../tests/reference/pages.rs"]
mod page_observations;
