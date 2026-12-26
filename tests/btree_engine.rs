//! Live B+tree engine behavior (Phase 12). Detailed split/rebalance mechanics
//! are exercised by `src/node.rs`; these tests pin the public observable tree
//! invariants across a durable multi-level tree.
mod common;

use boltdb::{DB, Error, Options};

fn opts() -> Options {
    Options::default().page_size(512)
}

fn insert_keys(db: &DB, bucket: &[u8], range: std::ops::Range<u32>) {
    db.update(|tx| {
        let bucket = tx.create_bucket(bucket)?;
        for key in range {
            bucket.put(
                format!("{key:08}").as_bytes(),
                format!("value-{key}").as_bytes(),
            )?;
        }
        Ok(())
    })
    .expect("insert engine keys");
}

#[test]
fn multi_level_tree_preserves_sorted_traversal_after_reopen() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        insert_keys(&db, b"engine", 0..2_000);
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"engine").ok_or(Error::BucketNotFound)?;
        let cursor = bucket.cursor();
        let mut expected = 0_u32;
        while let Some(entry) = cursor.next() {
            let key = format!("{expected:08}");
            assert_eq!(entry.key(), key.as_bytes());
            assert_eq!(entry.value(), Some(format!("value-{expected}").as_bytes()));
            expected += 1;
        }
        assert_eq!(expected, 2_000);

        let cursor = bucket.cursor();
        let last = cursor.last().expect("non-empty tree");
        assert_eq!(last.key(), b"00001999");
        let mut backwards = 1_999_u32;
        while let Some(entry) = cursor.prev() {
            backwards -= 1;
            assert_eq!(entry.key(), format!("{backwards:08}").as_bytes());
            if backwards == 0 {
                break;
            }
        }
        assert_eq!(backwards, 0);
        Ok(())
    })
    .unwrap();
}

#[test]
fn engine_delete_rebalances_and_keeps_boundaries() {
    let temp = common::TempDb::new();
    let db = DB::open_with(temp.path(), opts()).unwrap();
    insert_keys(&db, b"engine", 0..500);

    db.update(|tx| {
        let bucket = tx.bucket(b"engine").expect("engine bucket");
        for key in (0..500_u32).step_by(2) {
            bucket.delete(format!("{key:08}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let bucket = tx.bucket(b"engine").expect("engine bucket");
        let mut keys = Vec::new();
        bucket.for_each(|key, value| {
            assert!(value.is_some(), "odd keys retain values");
            keys.push(key.to_vec());
            Ok(())
        })?;
        let expected: Vec<_> = (1..500_u32)
            .step_by(2)
            .map(|key| format!("{key:08}").into_bytes())
            .collect();
        assert_eq!(keys, expected);
        Ok(())
    })
    .unwrap();
}

#[test]
fn deep_tree_spills_more_than_two_levels_and_round_trips() {
    let temp = common::TempDb::new();
    let count = 1_000_u32;
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"deep")?;
            for key in 0..count {
                bucket.put(format!("{key:08}").as_bytes(), vec![b'v'; 96].as_slice())?;
            }
            Ok(())
        })
        .unwrap();
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"deep").ok_or(Error::BucketNotFound)?;
        assert!(
            bucket.stats().depth >= 3,
            "expected a durable depth-3 tree, got {:?}",
            bucket.stats()
        );
        for key in 0..count {
            let expected = format!("{key:08}");
            assert_eq!(
                bucket.get(expected.as_bytes()),
                Some(&[b'v'; 96][..]),
                "missing {expected}"
            );
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn lazy_read_materializes_only_the_touched_path() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        insert_keys(&db, b"lazy", 0..2_000);
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    let before = db.stats().tx_stats.node_count;
    db.view(|tx| {
        let bucket = tx.bucket(b"lazy").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"00000042"), Some(b"value-42".as_slice()));
        let _ = tx;
        Ok(())
    })
    .unwrap();
    let loaded = db.stats().tx_stats.node_count - before;
    assert!(
        loaded <= 4,
        "one point read materialized {loaded} nodes; lazy path expected <= 4"
    );
}

#[test]
fn small_nested_bucket_is_written_inline() {
    let temp = common::TempDb::new();
    {
        let db = DB::open_with(temp.path(), opts()).unwrap();
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            root.put(b"root-record", b"root-value")?;
            let child = root.create_bucket(b"inline")?;
            child.put(b"a", b"one")?;
            child.put(b"b", b"two")?;
            Ok(())
        })
        .unwrap();
    }

    let db = DB::open_with(temp.path(), opts()).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").ok_or(Error::BucketNotFound)?;
        let child = root.bucket(b"inline").ok_or(Error::BucketNotFound)?;
        let stats = child.stats();
        assert_eq!(
            stats.inline_bucket_n, 1,
            "small nested bucket was not inline: {stats:?}"
        );
        assert!(stats.inline_bucket_inuse > 0);
        assert_eq!(child.get(b"a"), Some(b"one".as_slice()));
        assert_eq!(child.get(b"b"), Some(b"two".as_slice()));
        Ok(())
    })
    .unwrap();
}

fn read_u16_le(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes(
        bytes
            .get(offset..offset + 2)
            .expect("u16 span")
            .try_into()
            .expect("u16 width"),
    )
}

fn read_u32_le(bytes: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes(
        bytes
            .get(offset..offset + 4)
            .expect("u32 span")
            .try_into()
            .expect("u32 width"),
    )
}

fn read_u64_le(bytes: &[u8], offset: usize) -> u64 {
    u64::from_le_bytes(
        bytes
            .get(offset..offset + 8)
            .expect("u64 span")
            .try_into()
            .expect("u64 width"),
    )
}

fn find_bucket_root(image: &[u8], page_size: usize, page_id: u64, name: &[u8]) -> Option<u64> {
    let start = usize::try_from(page_id).ok()?.checked_mul(page_size)?;
    let page = image.get(start..start + page_size)?;
    let flags = read_u16_le(page, 8);
    let count = read_u16_le(page, 10) as usize;
    if flags & 0x01 != 0 {
        for index in 0..count {
            let child = read_u64_le(page, 16 + index * 16 + 8);
            if let Some(root) = find_bucket_root(image, page_size, child, name) {
                return Some(root);
            }
        }
        return None;
    }
    if flags & 0x02 != 0 {
        for index in 0..count {
            let element = 16 + index * 16;
            let leaf_flags = read_u32_le(page, element);
            let pos = read_u32_le(page, element + 4) as usize;
            let ksize = read_u32_le(page, element + 8) as usize;
            let vsize = read_u32_le(page, element + 12) as usize;
            let key_start = element.checked_add(pos)?;
            let key = page.get(key_start..key_start + ksize)?;
            if leaf_flags & 0x01 != 0 && key == name {
                let value_start = key_start.checked_add(ksize)?;
                let value = page.get(value_start..value_start + vsize)?;
                return Some(read_u64_le(value, 0));
            }
        }
    }
    None
}

#[derive(Default)]
struct BranchShape {
    branch_pages: usize,
    max_elements: usize,
    min_elements: usize,
}

fn inspect_branch_shape(
    image: &[u8],
    page_size: usize,
    page_id: u64,
    shape: &mut BranchShape,
) -> usize {
    let start = usize::try_from(page_id)
        .expect("page id")
        .checked_mul(page_size)
        .expect("page offset");
    let page = image.get(start..start + page_size).expect("page in image");
    assert_eq!(read_u64_le(page, 0), page_id, "page header id");
    let flags = read_u16_le(page, 8);
    let count = read_u16_le(page, 10) as usize;
    if flags & 0x02 != 0 {
        return 1;
    }
    assert_eq!(flags & 0x01, 0x01, "expected branch or leaf page");
    assert_eq!(read_u32_le(page, 12), 0, "branch page should not overflow");
    shape.branch_pages += 1;
    shape.max_elements = shape.max_elements.max(count);
    if shape.min_elements == 0 {
        shape.min_elements = count;
    } else {
        shape.min_elements = shape.min_elements.min(count);
    }
    let mut child_height = 1usize;
    for index in 0..count {
        let element = 16 + index * 16;
        let child_page = read_u64_le(page, element + 8);
        child_height = child_height.max(inspect_branch_shape(image, page_size, child_page, shape));
    }
    1 + child_height
}

#[test]
fn deep_tree_branch_elements_stay_within_branch_capacity() {
    let temp = common::TempDb::new();
    let page_size = 512usize;
    let count = 10_000u32;
    {
        let db = DB::open_with(temp.path(), Options::default().page_size(page_size)).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"deep-shape")?;
            for key in 0..count {
                bucket.put(
                    format!("{key:08}").as_bytes(),
                    format!("v{key:08}").as_bytes(),
                )?;
            }
            Ok(())
        })
        .unwrap();
    }

    let db = DB::open_with(temp.path(), Options::default().page_size(page_size)).unwrap();
    let mut depth = 0i64;
    db.view(|tx| {
        let bucket = tx.bucket(b"deep-shape").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.stats().key_n, i64::from(count));
        depth = bucket.stats().depth;
        Ok(())
    })
    .unwrap();
    assert!(depth > 2, "expected depth > 2, got {depth}");
    db.close().unwrap();

    let image = std::fs::read(temp.path()).unwrap();
    let mut selected: Option<(u64, u64)> = None; // (txid, root page id)
    for slot in 0..2usize {
        let base = slot * page_size;
        let meta = &image[base + 16..base + 16 + 64];
        if read_u32_le(meta, 0) == 0xED0C_DAED && read_u32_le(meta, 4) == 2 {
            let meta_page_size = read_u32_le(meta, 8) as usize;
            assert_eq!(meta_page_size, page_size);
            let txid = read_u64_le(meta, 48);
            let root = read_u64_le(meta, 16);
            if selected.is_none_or(|(best, _)| txid > best) {
                selected = Some((txid, root));
            }
        }
    }
    let (_, root_namespace) = selected.expect("one checksum-valid meta page");
    let root = find_bucket_root(&image, page_size, root_namespace, b"deep-shape")
        .expect("deep-shape bucket root page");
    let mut shape = BranchShape::default();
    let measured_height = inspect_branch_shape(&image, page_size, root, &mut shape);
    assert_eq!(
        measured_height as i64, depth,
        "raw page shape must match reported depth"
    );
    assert!(measured_height > 2, "branch inspection must show depth > 2");
    assert!(shape.branch_pages > 0, "expected branch pages");
    // A branch page is split only once its serialized size exceeds the full
    // page, then split near the fill threshold. Its bound is therefore the
    // page-sized branch capacity for 8-byte keys (16-byte element header plus
    // key bytes), matching the configured page size and element size (FR-026).
    let branch_capacity = (page_size - 16) / (16 + 8);
    assert_eq!(branch_capacity, 20);
    assert!(
        shape.max_elements <= branch_capacity,
        "branch page has {} elements, exceeding page-sized branch capacity {branch_capacity}",
        shape.max_elements
    );
    assert!(
        shape.branch_pages > 1,
        "expected a multi-level branch population"
    );
    assert!(
        shape.min_elements >= 2,
        "branch fanout unexpectedly collapsed"
    );
}
