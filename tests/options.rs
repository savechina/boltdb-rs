//! Phase 10 (T076–T078): reference option behaviors — batch defaults,
//! no_freelist_sync + scan reconstruction, pre_load_freelist, mlock, mmap_flags.
mod common;

use boltdb::{DB, Options};

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn batch_reference_defaults() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(db.max_batch_size(), 1000);
    assert_eq!(db.max_batch_delay(), std::time::Duration::from_millis(10));
    assert_eq!(db.alloc_size(), 16 << 20);
}

#[test]
fn no_freelist_sync_roundtrip_and_reuse() {
    let t = common::TempDb::new();
    let big = vec![4u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            for i in 0..20u32 {
                b.put(&i.to_be_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        let size_first = std::fs::metadata(t.path()).unwrap().len();
        // In-memory freelist still reuses pages while no-sync is active.
        for round in 0..8u32 {
            db.update(|tx| {
                let b = tx.bucket(b"b").unwrap();
                for i in 0..20u32 {
                    let mut v = big.clone();
                    v[0] = round as u8;
                    b.put(&i.to_be_bytes(), &v)?;
                }
                Ok(())
            })
            .unwrap();
        }
        let size_churn = std::fs::metadata(t.path()).unwrap().len();
        // The durable high-water mark remains bounded; mmap growth is
        // power-of-two granular and may land exactly on 2x at this size.
        assert!(size_churn <= size_first * 2, "no-sync churn grew the file");
    }
    // Reopen with default options: scan reconstructs the free set, then the
    // transition flush syncs a freelist page (bbolt Open semantics).
    let db2 = DB::open_with(t.path(), opts()).unwrap();
    assert!(db2.stats().free_page_n + db2.stats().pending_page_n > 0);
    db2.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..20u32 {
            let v = b.get(&i.to_be_bytes()).unwrap();
            assert_eq!(v.len(), big.len());
            assert_eq!(v[0], 7);
        }
        Ok(())
    })
    .unwrap();
    // The synced freelist keeps working after the transition.
    db2.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"extra", b"v")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn no_freelist_sync_reopen_reconstructs_free_pages() {
    let t = common::TempDb::new();
    let big = vec![3u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        db.update(|tx| {
            for i in 0..100u32 {
                let name = i.to_string();
                let bucket = tx.create_bucket(name.as_bytes())?;
                bucket.put(name.as_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            for i in 0..50u32 {
                tx.delete_bucket(i.to_string().as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
    }

    let no_sync_free = {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        let free = db.stats().free_page_n;
        assert!(free > 0, "no free pages on NoFreelistSync reopen");
        free
    };

    // bbolt reconstructs the free set when the synced options reopen the file
    // and spends at most one page syncing that freelist on open.
    let db = DB::open_with(t.path(), opts()).unwrap();
    let stats = db.stats();
    assert!(
        stats.free_page_n + stats.pending_page_n >= no_sync_free - 1,
        "closed with {no_sync_free} free pages, reopened with {} free + {} pending",
        stats.free_page_n,
        stats.pending_page_n
    );
    db.view(|tx| {
        let bucket = tx.bucket(b"99").unwrap();
        assert_eq!(bucket.get(b"99").unwrap().len(), big.len());
        Ok(())
    })
    .unwrap();
}

#[test]
fn pre_load_freelist_gauges() {
    let t = common::TempDb::new();
    let big = vec![2u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            for i in 0..10u32 {
                b.put(&i.to_be_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let b = tx.bucket(b"b").unwrap();
            for i in 0..10u32 {
                b.put(&i.to_be_bytes(), b"small")?;
            }
            Ok(())
        })
        .unwrap();
    }
    // Read-only without preload: freelist stays unloaded (bbolt semantics).
    let ro = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    assert_eq!(ro.stats().free_page_n, 0);
    ro.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(&0u32.to_be_bytes()),
            Some(b"small".as_slice())
        );
        Ok(())
    })
    .unwrap();
    // With preload the gauges report the free set.
    let ro2 = DB::open_with(t.path(), opts().read_only(true).pre_load_freelist(true)).unwrap();
    assert!(ro2.stats().free_page_n > 0);
}

#[cfg(unix)]
#[test]
fn mlock_open_and_write() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().mlock(true)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn mmap_flags_populate_accepted() {
    let t = common::TempDb::new();
    // MAP_POPULATE (0x8000) is applied on Linux via memmap2 populate();
    // other platforms accept the raw flag best-effort.
    let db = DB::open_with(t.path(), opts().mmap_flags(0x8000)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn alloc_size_drives_remap_growth() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_alloc_size(128 * 1024).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"growth")?;
        Ok(())
    })
    .unwrap();

    let value = vec![7u8; 4096];
    for round in 0..64u32 {
        db.update(|tx| {
            let b = tx.bucket(b"growth").unwrap();
            for i in 0..4u32 {
                let key = format!("r{round}-k{i}");
                b.put(key.as_bytes(), &value)?;
            }
            Ok(())
        })
        .unwrap();
        let mut logical_size = 0u64;
        db.view(|tx| {
            logical_size = tx.size();
            Ok(())
        })
        .unwrap();
        if logical_size > 128 * 1024 {
            let file_len = std::fs::metadata(t.path()).unwrap().len() as usize;
            // A minimum mmap for this data size is <=256 KiB. Crossing the
            // configured allocation threshold must reserve the alloc chunk.
            assert!(
                file_len > 256 * 1024,
                "alloc_size did not drive growth: logical={} file={file_len}",
                logical_size
            );
            return;
        }
    }
    panic!("test data did not cross the allocation threshold");
}
