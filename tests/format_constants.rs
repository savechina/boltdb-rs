//! Compiled value/layout assertions for the durable file format.
//!
//! These tests exercise the production codecs through the public API and then
//! inspect the emitted bytes. Unlike source-text checks they fail if a constant
//! value or wire offset changes, without depending on code formatting.

use boltdb::{DB, MAX_KEY_SIZE, MAX_VALUE_SIZE, Options};

const PAGE_SIZE: usize = 4096;

fn open_with_page(path: &std::path::Path) -> DB {
    DB::open_with(path, Options::default().page_size(PAGE_SIZE)).expect("create database")
}

fn read_db_bytes(db: DB) -> Vec<u8> {
    let path = db.path().to_path_buf();
    drop(db);
    std::fs::read(path).expect("read database bytes")
}
fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().expect("u16 span"))
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().expect("u32 span"))
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().expect("u64 span"))
}

#[test]
fn public_limits_match_the_reference_values() {
    assert_eq!(MAX_KEY_SIZE, 32768);
    assert_eq!(MAX_VALUE_SIZE, (1usize << 31) - 2);
}

#[test]
fn initial_file_layout_is_compiled_from_the_pinned_constants() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = open_with_page(&dir.path().join("layout.db"));
    let bytes = read_db_bytes(db);

    assert_eq!(bytes.len(), PAGE_SIZE * 4);

    let meta0 = &bytes[..PAGE_SIZE];
    assert_eq!(u64_at(meta0, 0), 0, "meta slot 0 page id");
    assert_eq!(u16_at(meta0, 8), 0x04, "meta page flag");
    assert_eq!(u16_at(meta0, 10), 0, "meta page element count");
    assert_eq!(u32_at(meta0, 12), 0, "meta page overflow");

    assert_eq!(u32_at(meta0, 16), 0xED0C_DAED, "magic");
    assert_eq!(u32_at(meta0, 20), 2, "version");
    assert_eq!(u32_at(meta0, 24), PAGE_SIZE as u32, "page size");
    assert_eq!(u32_at(meta0, 28), 0, "flags");
    assert_eq!(u64_at(meta0, 32), 3, "root bucket page id");
    assert_eq!(u64_at(meta0, 40), 0, "root bucket sequence");
    assert_eq!(u64_at(meta0, 48), 2, "freelist page id");
    assert_eq!(u64_at(meta0, 56), 4, "high-water page id");
    assert_eq!(u64_at(meta0, 64), 0, "transaction id");

    assert_eq!(u64_at(&bytes[PAGE_SIZE..], 0), 1, "meta slot 1 page id");
    assert_eq!(
        u64_at(&bytes[PAGE_SIZE..], 16 + 48),
        1,
        "meta slot 1 transaction id"
    );

    let freelist = &bytes[PAGE_SIZE * 2..PAGE_SIZE * 3];
    assert_eq!(u64_at(freelist, 0), 2, "freelist page id");
    assert_eq!(u16_at(freelist, 8), 0x10, "freelist page flag");

    let root = &bytes[PAGE_SIZE * 3..PAGE_SIZE * 4];
    assert_eq!(u64_at(root, 0), 3, "root page id");
    assert_eq!(u16_at(root, 8), 0x02, "root leaf flag");
}

#[test]
fn inline_bucket_header_layout_is_compiled() {
    let dir = tempfile::tempdir().expect("temp dir");
    let db = open_with_page(&dir.path().join("inline.db"));
    db.update(|tx| {
        let outer = tx.create_bucket(b"a")?;
        let inner = outer.create_bucket(b"b")?;
        inner.set_sequence(7)?;
        inner.put(b"k", b"v")?;
        Ok(())
    })
    .expect("write nested inline bucket");
    let bytes = read_db_bytes(db);

    let root_pgid = latest_meta_root(&bytes);
    let (_, outer_value) =
        find_leaf_entry(root_page_bytes(&bytes, root_pgid), b"a").expect("outer bucket header");
    let outer_root = u64_at(outer_value, 0);
    assert_ne!(outer_root, 0, "top-level buckets own a durable root page");

    let (flags, inner_value) =
        find_leaf_entry(root_page_bytes(&bytes, outer_root), b"b").expect("inner bucket header");
    assert_eq!(flags & 0x01, 0x01, "bucket leaf flag");
    assert!(
        inner_value.len() >= 16,
        "bucket header is at least 16 bytes"
    );
    assert_eq!(u64_at(inner_value, 0), 0, "inline bucket root");
    assert_eq!(u64_at(inner_value, 8), 7, "inline bucket sequence");

    let inline = &inner_value[16..];
    assert_eq!(u16_at(inline, 8), 0x02, "inline leaf flag");
    assert_eq!(u16_at(inline, 10), 1, "inline leaf element count");
    let (_, value) = find_leaf_entry(inline, b"k").expect("inline leaf entry");
    assert_eq!(value, b"v");
}

fn find_leaf_entry<'a>(page: &'a [u8], key: &[u8]) -> Option<(u32, &'a [u8])> {
    let flags = u16_at(page, 8);
    assert_eq!(flags & 0x02, 0x02, "expected a leaf page");
    let count = u16_at(page, 10) as usize;
    (0..count).find_map(|index| {
        let element = 16 + index * 16;
        let element_flags = u32_at(page, element);
        let pos = u32_at(page, element + 4) as usize;
        let key_size = u32_at(page, element + 8) as usize;
        let value_size = u32_at(page, element + 12) as usize;
        let key_start = element + pos;
        if &page[key_start..key_start + key_size] != key {
            return None;
        }
        let value_start = key_start + key_size;
        Some((element_flags, &page[value_start..value_start + value_size]))
    })
}

fn latest_meta_root(bytes: &[u8]) -> u64 {
    let lower_txid = u64_at(bytes, 16 + 48);
    let upper_txid = u64_at(&bytes[PAGE_SIZE..], 16 + 48);
    let slot = if upper_txid > lower_txid { 1 } else { 0 };
    let meta = &bytes[slot * PAGE_SIZE..(slot + 1) * PAGE_SIZE];
    u64_at(meta, 32)
}

fn root_page_bytes(bytes: &[u8], root_pgid: u64) -> &[u8] {
    let start = root_pgid as usize * PAGE_SIZE;
    &bytes[start..start + PAGE_SIZE]
}
