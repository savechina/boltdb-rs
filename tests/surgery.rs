#![cfg(feature = "surgery")]
mod common;

use std::fs::File;
use std::io::{Read, Seek, SeekFrom};
use std::path::Path;

use boltdb::surgery as s;
use boltdb::surgery::xray as x;
use boltdb::{DB, Options};

const PAGE_SIZE: usize = 4096;
const NO_FREELIST: u64 = u64::MAX;

fn opts() -> Options {
    Options::default().page_size(PAGE_SIZE)
}

fn read_at(path: &Path, offset: u64, len: usize) -> Vec<u8> {
    let mut file = File::open(path).unwrap();
    file.seek(SeekFrom::Start(offset)).unwrap();
    let mut buffer = vec![0u8; len];
    file.read_exact(&mut buffer).unwrap();
    buffer
}

fn u16_at(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(bytes[offset..offset + 2].try_into().unwrap())
}

fn u32_at(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(bytes[offset..offset + 4].try_into().unwrap())
}

fn u64_at(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(bytes[offset..offset + 8].try_into().unwrap())
}

fn page_bytes(path: &Path, page_id: u64) -> Vec<u8> {
    read_at(path, page_id * PAGE_SIZE as u64, PAGE_SIZE)
}

#[derive(Debug)]
struct LeafElement {
    flags: u32,
    key: Vec<u8>,
    value: Vec<u8>,
}

fn leaf_elements(page: &[u8]) -> Vec<LeafElement> {
    let count = u16_at(page, 10) as usize;
    (0..count)
        .map(|index| {
            let base = 16 + index * 16;
            let flags = u32_at(page, base);
            let pos = u32_at(page, base + 4) as usize;
            let ksize = u32_at(page, base + 8) as usize;
            let vsize = u32_at(page, base + 12) as usize;
            let start = base + pos;
            LeafElement {
                flags,
                key: page[start..start + ksize].to_vec(),
                value: page[start + ksize..start + ksize + vsize].to_vec(),
            }
        })
        .collect()
}

fn page_file_size(path: &Path) -> usize {
    let len = std::fs::metadata(path).unwrap().len() as usize;
    len.div_ceil(PAGE_SIZE)
}

fn find_page(path: &Path, predicate: impl Fn(&[u8]) -> bool) -> u64 {
    for page_id in 2..page_file_size(path) as u64 {
        let page = page_bytes(path, page_id);
        if u64_at(&page, 0) == page_id && predicate(&page) {
            return page_id;
        }
    }
    panic!("no matching page found");
}

fn fill(db: &DB, bucket: &[u8], count: u32, value_size: usize) {
    db.update(|tx| {
        let b = tx.create_bucket(bucket)?;
        for index in 0..count {
            b.put(
                format!("{index:04}").as_bytes(),
                &vec![index as u8; value_size],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn fill_count(db: &DB, count: u32, value_size: usize) {
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for index in 0..count {
            b.put(
                format!("{:04}", index + 1).as_bytes(),
                &vec![0u8; value_size],
            )?;
        }
        Ok(())
    })
    .unwrap();
}

fn meta_u64(path: &Path, page_id: u64, offset: usize) -> u64 {
    let page = read_at(path, page_id * PAGE_SIZE as u64, 1024);
    u64_at(&page, 16 + offset)
}

fn active_meta_u64(path: &Path, offset: usize) -> u64 {
    let txid0 = meta_u64(path, 0, 48);
    let txid1 = meta_u64(path, 1, 48);
    if txid0 < txid1 {
        meta_u64(path, 1, offset)
    } else {
        meta_u64(path, 0, offset)
    }
}

#[test]
fn revert_meta_page() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill_count(&db, 500, 100);
        db.update(|tx| {
            let b = tx.bucket(b"data").unwrap();
            b.put(b"0123", b"new Value for 123")?;
            b.put(b"1234b", b"additional object")?;
            b.delete(b"0246")?;
            Ok(())
        })
        .unwrap();
    }
    s::revert_meta_page(&path).unwrap();
    common::go_check(&path);
    let db = DB::open_with(&path, opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"data").unwrap();
        assert_eq!(b.get(b"0123"), Some(vec![0u8; 100].as_slice()));
        assert_eq!(b.get(b"1234b"), None);
        assert_eq!(b.get(b"0246"), Some(vec![0u8; 100].as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn copy_page() {
    let t = common::TempDb::new();
    let path = t.path();
    let source = t.dir().join("copy.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 20, 10);
    }
    std::fs::copy(&path, &source).unwrap();
    let src_page = 3;
    let dst_page = 2;
    let before_src = page_bytes(&source, src_page);
    s::copy_page(&source, src_page, dst_page).unwrap();
    let after_src = page_bytes(&source, src_page);
    let dst = page_bytes(&source, dst_page);
    assert_eq!(before_src, after_src);
    assert_eq!(&before_src[8..], &dst[8..]);
    assert_eq!(u64_at(&dst, 0), dst_page);
}

#[test]
fn clear_page() {
    let t = common::TempDb::new();
    let path = t.path();
    let output = t.dir().join("clear.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 200, 10);
    }
    std::fs::copy(&path, &output).unwrap();
    let page_id = find_page(&output, |page| {
        u16_at(page, 8) & 0x02 != 0 && u16_at(page, 10) > 0
    });
    let needs_abandon = s::clear_page(&output, page_id, false).unwrap();
    let page = page_bytes(&output, page_id);
    assert_eq!(u16_at(&page, 10), 0);
    assert_eq!(u32_at(&page, 12), 0);
    if needs_abandon {
        assert!(u16_at(&page, 8) & 0x01 != 0);
    }
}

#[test]
fn clear_page_elements_without_overflow() {
    let t = common::TempDb::new();
    let path = t.path();
    let output = t.dir().join("clear-elements.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 200, 10);
    }
    std::fs::copy(&path, &output).unwrap();
    let page_id = find_page(&output, |page| {
        u16_at(page, 8) & 0x02 != 0 && u16_at(page, 10) > 10 && u32_at(page, 12) == 0
    });
    let before_page = page_bytes(&output, page_id);
    let before = leaf_elements(&before_page);
    let start = 4;
    let end = 8;
    s::clear_page_elements(&output, page_id, start, end, false).unwrap();
    let after_page = page_bytes(&output, page_id);
    assert_eq!(
        u16_at(&after_page, 10) as usize,
        before.len() - (end - start) as usize
    );
    let after = leaf_elements(&after_page);
    let expected: Vec<&LeafElement> = before
        .iter()
        .enumerate()
        .filter(|(index, _)| *index < start as usize || *index >= end as usize)
        .map(|(_, element)| element)
        .collect();
    assert_eq!(after.len(), expected.len());
    for (left, right) in after.iter().zip(expected) {
        assert_eq!(left.flags, right.flags);
        assert_eq!(left.key, right.key);
        assert_eq!(left.value, right.value);
    }
    assert!(s::clear_page_elements(&output, page_id, 3, 3, false).is_err());
    assert!(s::clear_page_elements(&output, page_id, -1, 4, false).is_err());
}

#[test]
fn clear_page_elements_with_overflow() {
    let t = common::TempDb::new();
    let path = t.path();
    let output = t.dir().join("clear-overflow.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"data")?;
            for (index, size) in [500usize, 500, 500, 2600].into_iter().enumerate() {
                b.put(format!("{index:04}").as_bytes(), &vec![index as u8; size])?;
            }
            Ok(())
        })
        .unwrap();
    }
    std::fs::copy(&path, &output).unwrap();
    let page_id = find_page(&output, |page| {
        u16_at(page, 8) & 0x02 != 0 && u16_at(page, 10) == 4 && u32_at(page, 12) > 0
    });
    s::clear_page_elements(&output, page_id, 3, 4, false).unwrap();
    let page = page_bytes(&output, page_id);
    assert_eq!(u16_at(&page, 10), 3);
    assert_eq!(u32_at(&page, 12), 0);
}

#[test]
fn freelist_abandon() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 20, 10);
    }
    s::freelist_abandon(&path).unwrap();
    assert_eq!(meta_u64(&path, 0, 32), NO_FREELIST);
    assert_eq!(meta_u64(&path, 1, 32), NO_FREELIST);
}

#[test]
fn freelist_rebuild() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts().no_freelist_sync(true)).unwrap();
        fill(&db, b"data", 20, 10);
    }
    assert_eq!(meta_u64(&path, 0, 32), NO_FREELIST);
    s::freelist_rebuild(&path).unwrap();
    let rebuilt = active_meta_u64(&path, 32);
    let pgid = active_meta_u64(&path, 40);
    assert!(rebuilt > 1 && rebuilt < pgid, "{rebuilt} / {pgid}");
    common::go_check(&path);
}

#[test]
fn freelist_rebuild_rejects_existing_freelist() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 20, 10);
    }
    assert!(s::freelist_rebuild(&path).is_err());
}

#[test]
fn meta_validate() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 20, 10);
    }
    assert_eq!(s::meta_validate(&path).unwrap(), [true, true]);
}

#[test]
fn meta_update() {
    let t = common::TempDb::new();
    let cases: &[&[(&str, u64)]] = &[
        &[("root", 50)],
        &[("freelist", 40)],
        &[("pgid", 600)],
        &[("root", 45), ("freelist", 46)],
        &[("pgid", 256), ("freelist", 47)],
        &[("root", 43), ("freelist", 62), ("pgid", 256)],
    ];
    for (case_index, updates) in cases.iter().enumerate() {
        for meta_page in 0..=1u32 {
            let copy = t.dir().join(format!("meta-{case_index}-{meta_page}.db"));
            {
                let db = DB::open_with(&copy, opts()).unwrap();
                fill(&db, b"data", 20, 10);
            }
            s::meta_update(&copy, meta_page, updates).unwrap();
            let page = read_at(&copy, meta_page as u64 * PAGE_SIZE as u64, 1024);
            let base = 16;
            assert_eq!(u32_at(&page, base), 0xED0C_DAED);
            assert_eq!(u32_at(&page, base + 4), 2);
            for (field, value) in *updates {
                match *field {
                    "root" => assert_eq!(u64_at(&page, base + 16), *value),
                    "freelist" => assert_eq!(u64_at(&page, base + 32), *value),
                    "pgid" => assert_eq!(u64_at(&page, base + 40), *value),
                    _ => unreachable!(),
                }
            }
        }
    }
}

#[test]
fn find_paths_to_key() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 500, 100);
    }
    let paths = x::find_paths_to_key(&path, &[], b"0451").unwrap();
    assert!(!paths.is_empty());
    let page_id = *paths[0].last().unwrap();
    let page = page_bytes(&path, page_id);
    let elements = leaf_elements(&page);
    assert!(elements.iter().any(|element| element.key == b"0451"));
}

#[test]
fn find_paths_to_key_bucket() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        fill(&db, b"data", 500, 100);
        db.update(|tx| {
            let parent = tx.bucket(b"data").unwrap();
            let child = parent.create_bucket(b"0451A")?;
            child.put(b"foo", b"bar")?;
            Ok(())
        })
        .unwrap();
    }
    let paths = x::find_paths_to_key_bucket(&path, b"0451A").unwrap();
    assert!(!paths.is_empty());
    let page_id = *paths[0].last().unwrap();
    let page = page_bytes(&path, page_id);
    let elements = leaf_elements(&page);
    assert!(
        elements
            .iter()
            .any(|element| element.key == b"0451A" && element.flags & 1 != 0)
    );
}

#[test]
fn dump_page_matches_reference_table() {
    let page_size = PAGE_SIZE;
    let id = 256u64;
    let mut image = vec![0u8; (id as usize + 1) * page_size];
    image[id as usize * page_size..id as usize * page_size + 8].copy_from_slice(&id.to_le_bytes());
    assert_eq!(
        x::dump_page(&image, page_size, id),
        "00010000000000000000000000000000"
    );
}
