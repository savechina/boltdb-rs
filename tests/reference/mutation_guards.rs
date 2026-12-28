//! Fast, deterministic storage checks for focused Gamma campaigns.
use super::*;
use crate::common::page::{
    LEAF_ELEM_KSIZE_OFFSET, LEAF_ELEM_POS_OFFSET, LEAF_ELEM_VSIZE_OFFSET, PAGE_COUNT_OFFSET,
    PAGE_FLAGS_OFFSET, put_u16, put_u32, read_u32,
};
use crate::common::types::LEAF_PAGE_FLAG;
use crate::{DB, Options};

#[test]
fn mutation_guard_cursor_closed_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open(dir.path().join("closed")).unwrap();
    let tx = db.begin().unwrap();
    let cursor = tx.cursor();
    tx.rollback().unwrap();
    assert!(matches!(
        cursor.scan_mapped(|_, _| panic!("visited closed cursor")),
        Err(Error::TxClosed)
    ));
}

#[test]
fn mutation_guard_cursor_rejects_duplicate_and_descending_keys() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("records");
    let opts = || Options::default().page_size(4096);
    let db = DB::open_with(&path, opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for key in [b"b", b"d", b"f"] {
            b.put(key, &[1; 400])?;
        }
        Ok(())
    })
    .unwrap();
    let root = db.begin().unwrap().bucket(b"data").unwrap().root();
    assert_ne!(root, 0);
    db.close().unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    let slot = root as usize * 4096 + PAGE_HEADER_SIZE + LEAF_PAGE_ELEMENT_SIZE;
    let key = slot + read_u32(&bytes, slot + LEAF_ELEM_POS_OFFSET).unwrap() as usize;
    assert_eq!(bytes[key], b'd');
    for replacement in [b'd', b'b', b'a'] {
        bytes[key] = replacement;
        std::fs::write(&path, &bytes).unwrap();
        let db = DB::open_with(&path, opts().read_only(true)).unwrap();
        let tx = db.begin().unwrap();
        let mut keys = Vec::new();
        let result = tx.bucket(b"data").unwrap().for_each(|key, _| {
            keys.extend_from_slice(key);
            Ok(())
        });
        if replacement == b'd' {
            result.unwrap();
            assert_eq!(keys, b"bdf");
        } else {
            assert!(matches!(result, Err(Error::Invalid)));
            assert_eq!(keys, b"b");
        }
    }
}

#[test]
fn mutation_guard_db_rejects_invalid_sizes_before_io() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("never-created");
    let reject = |opts: Options| {
        let opts = opts.open_file(Arc::new(|_, _, _| panic!("opened invalid database")));
        assert!(matches!(DB::open_with(&path, opts), Err(Error::Invalid)));
    };
    for size in [64, 4095] {
        reject(Options::default().page_size(size));
    }
    #[cfg(target_pointer_width = "64")]
    reject(Options::default().page_size(1usize << 32));
    assert!(!path.exists());
    std::fs::write(&path, []).unwrap();
    reject(Options::default().page_size(4096).initial_mmap_size(4097));
    assert_eq!(std::fs::metadata(&path).unwrap().len(), 0);
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.close().unwrap();
    DB::open_with(
        &path,
        Options::default().page_size(8192).initial_mmap_size(4096),
    )
    .unwrap();
}

// First slot is an inline bucket, followed by a normal record. This separates
// the last-slot byte accounting from the nested bucket decoder.
fn stats_leaf() -> Vec<u8> {
    let first = PAGE_HEADER_SIZE;
    let last = first + LEAF_PAGE_ELEMENT_SIZE;
    let payload = last + LEAF_PAGE_ELEMENT_SIZE;
    let mut bytes = vec![0; payload];
    put_u16(&mut bytes, PAGE_FLAGS_OFFSET, LEAF_PAGE_FLAG).unwrap();
    put_u16(&mut bytes, PAGE_COUNT_OFFSET, 2).unwrap();
    put_u32(&mut bytes, first, BUCKET_LEAF_FLAG).unwrap();
    for (slot, data, size) in [
        (first, payload, BUCKET_HEADER_SIZE),
        (last, payload + 1 + BUCKET_HEADER_SIZE, 1),
    ] {
        put_u32(
            &mut bytes,
            slot + LEAF_ELEM_POS_OFFSET,
            (data - slot) as u32,
        )
        .unwrap();
        put_u32(&mut bytes, slot + LEAF_ELEM_KSIZE_OFFSET, 1).unwrap();
        put_u32(&mut bytes, slot + LEAF_ELEM_VSIZE_OFFSET, size as u32).unwrap();
    }
    bytes.push(b'a');
    bytes.extend_from_slice(&[0; BUCKET_HEADER_SIZE]);
    bytes.extend_from_slice(b"bv");
    bytes
}

fn mapped_stats(bytes: &[u8]) -> crate::Result<BucketStats> {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open(dir.path().join("stats"))?;
    let tx = db.begin()?;
    tx.state
        .mapped_stats_for_page(MappedPage::from_node_bytes(bytes, 0)?, false)
}

#[test]
fn mutation_guard_tx_inline_stats_count_empty_child() {
    let bytes = stats_leaf();
    let stats = mapped_stats(&bytes).unwrap();
    assert_eq!(
        (stats.bucket_n, stats.inline_bucket_n, stats.depth),
        (2, 1, 2)
    );
    assert_eq!((stats.key_n, stats.leaf_inuse), (2, bytes.len() as i64));
    assert_eq!(stats.inline_bucket_inuse, 0);
}

#[test]
fn mutation_guard_tx_malformed_stats_return_invalid() {
    let first = PAGE_HEADER_SIZE;
    let last = first + LEAF_PAGE_ELEMENT_SIZE;
    let bad = |bytes: &[u8]| assert!(matches!(mapped_stats(bytes), Err(Error::Invalid)));
    bad(&stats_leaf()[..last]);
    for (slot, field, size) in [
        (last, LEAF_ELEM_KSIZE_OFFSET, u32::MAX),
        (last, LEAF_ELEM_VSIZE_OFFSET, u32::MAX),
        (first, LEAF_ELEM_VSIZE_OFFSET, u32::MAX),
        (first, LEAF_ELEM_VSIZE_OFFSET, BUCKET_HEADER_SIZE as u32 - 1),
        (first, LEAF_ELEM_VSIZE_OFFSET, BUCKET_HEADER_SIZE as u32 + 1),
    ] {
        let mut bytes = stats_leaf();
        put_u32(&mut bytes, slot + field, size).unwrap();
        bad(&bytes);
    }
    let mut bytes = stats_leaf();
    put_u32(&mut bytes, first, u32::MAX).unwrap();
    bad(&bytes);
}

#[test]
fn mutation_guard_tx_nested_stats_propagate_bad_children() {
    let mut bytes = stats_leaf();
    let payload = PAGE_HEADER_SIZE + 2 * LEAF_PAGE_ELEMENT_SIZE + 1;
    put_u64(&mut bytes, payload, u64::MAX).unwrap();
    assert!(matches!(mapped_stats(&bytes), Err(Error::Invalid)));

    // A valid inline header, but a missing leaf slot in the child.
    let mut bytes = stats_leaf();
    let mut child = vec![0; PAGE_HEADER_SIZE];
    put_u16(&mut child, PAGE_FLAGS_OFFSET, LEAF_PAGE_FLAG).unwrap();
    put_u16(&mut child, PAGE_COUNT_OFFSET, 1).unwrap();
    bytes.splice(
        payload + BUCKET_HEADER_SIZE..payload + BUCKET_HEADER_SIZE,
        child,
    );
    put_u32(
        &mut bytes,
        PAGE_HEADER_SIZE + LEAF_ELEM_VSIZE_OFFSET,
        (BUCKET_HEADER_SIZE + PAGE_HEADER_SIZE) as u32,
    )
    .unwrap();
    put_u32(
        &mut bytes,
        PAGE_HEADER_SIZE + LEAF_PAGE_ELEMENT_SIZE + LEAF_ELEM_POS_OFFSET,
        (LEAF_PAGE_ELEMENT_SIZE + 1 + BUCKET_HEADER_SIZE + PAGE_HEADER_SIZE) as u32,
    )
    .unwrap();
    assert!(matches!(mapped_stats(&bytes), Err(Error::Invalid)));

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| tx.create_bucket(b"child")?.put(b"k", &[1; 1500]))
        .unwrap();
    let root = db.begin().unwrap().bucket(b"child").unwrap().root();
    assert_ne!(root, 0);
    db.close().unwrap();
    let mut bytes = std::fs::read(&path).unwrap();
    put_u32(
        &mut bytes,
        root as usize * 4096 + PAGE_HEADER_SIZE + LEAF_ELEM_VSIZE_OFFSET,
        u32::MAX,
    )
    .unwrap();
    std::fs::write(&path, bytes).unwrap();
    let db = DB::open_with(&path, Options::default().read_only(true)).unwrap();
    let tx = db.begin().unwrap();
    assert!(matches!(tx.state.bucket_stats(&[]), Err(Error::Invalid)));
}

#[test]
fn mutation_guard_tx_counts_branch_overflow_and_preserves_maximum_depth() {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("branch"),
        Options::default().page_size(4096),
    )
    .unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        // Large separators force the branch itself to span physical pages.
        for i in 0u8..5 {
            b.put(&[i; 2400], &[42; 64])?;
        }
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    let b = tx.bucket(b"data").unwrap();
    let page = tx.state.mapped_page(b.root()).unwrap();
    assert!(page.header().is_branch_page());
    let overflow = i64::from(page.header().overflow());
    assert!(overflow > 0);
    let stats = b.stats();
    assert_eq!(stats.branch_page_n, 1);
    assert_eq!(stats.branch_overflow_n, overflow);
    assert_eq!(stats.branch_alloc, 4096 * (1 + overflow));
    assert_eq!((stats.depth, stats.key_n), (2, 5));
    let mut aggregate = BucketStats {
        depth: 3,
        ..Default::default()
    };
    tx.state
        .walk_mapped_stats_page(page, false, 0, &mut aggregate, &mut BucketStats::default())
        .unwrap();
    assert_eq!(aggregate.depth, 3);
}
