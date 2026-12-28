use crate::{DB, FreelistType, Options, Tx};
use std::{env, fs, path::Path};

fn open(path: &Path, locked: bool) -> DB {
    DB::open_with(
        path,
        Options::default()
            .page_size(4096)
            .no_sync(true)
            .mlock(locked)
            .freelist_type(FreelistType::Array),
    )
    .unwrap()
}

fn allocation(path: &Path, kind: FreelistType) -> i64 {
    let db = DB::open_with(path, Options::default().page_size(4096).freelist_type(kind)).unwrap();
    // Populate and retire two real pages before measuring reuse.
    db.update(|tx| {
        tx.create_bucket(b"widgets")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin_writable().unwrap();
    let count = tx.state.db.freelist.get().unwrap().lock().free_count();
    assert_eq!(count, 2);
    let before = tx.stats().page_count;
    let mut meta = *tx.state.meta.lock();
    tx.state.alloc(&mut meta, count).unwrap();
    let delta = tx.stats().page_count - before;
    tx.rollback().unwrap();
    db.close().unwrap();
    delta
}

fn readers(path: &Path) -> Vec<String> {
    let db = DB::open_with(
        path,
        Options::default().page_size(4096).initial_mmap_size(409600),
    )
    .unwrap();
    let write = |i: i32| {
        db.update(|tx| {
            let b = tx.create_bucket_if_not_exists(b"bucket")?;
            let k = format!("k{}", i.abs());
            if i < 0 {
                b.delete(k.as_bytes())
            } else {
                b.put(k.as_bytes(), format!("v{i}").as_bytes())
            }
        })
        .unwrap()
    };
    let mut held = vec![];
    for i in [1, 2, 3, -3, -1, -2, 4] {
        write(i);
        held.push(Some(db.begin().unwrap()));
    }
    for i in [1, 2, 4, 5, 6] {
        held[i].take().unwrap().rollback().unwrap();
    }
    write(4);
    let get = |tx: &Tx<'_>, key: &[u8]| {
        let b = tx.bucket(b"bucket").unwrap();
        String::from_utf8(b.get(key).unwrap_or(b"absent").to_vec()).unwrap()
    };
    let mut out = vec![
        get(held[0].as_ref().unwrap(), b"k1"),
        get(held[3].as_ref().unwrap(), b"k2"),
    ];
    for tx in held.into_iter().flatten() {
        tx.rollback().unwrap();
    }
    db.view(|tx| {
        for k in [b"k1", b"k2", b"k3", b"k4"] {
            out.push(get(tx, k));
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    out
}

fn layout(path: &Path, mode: &str, keys: &[u32]) -> [i64; 13] {
    let db = open(path, false);
    let name = if mode == "large" {
        b"widgets"
    } else {
        b"woojits"
    };
    let count = match mode {
        "large" => 100,
        "random" => 1000,
        _ => 501,
    };
    for i in 0..count {
        db.update(|tx| {
            let b = tx.create_bucket_if_not_exists(name)?;
            match mode {
                "large" => {
                    for j in 0..1000 {
                        let k = (i * 1000 + j).to_string();
                        b.put(k.as_bytes(), k.as_bytes())?;
                    }
                }
                "random" => {
                    b.set_fill_percent(0.9);
                    for k in &keys[i * 100..(i + 1) * 100] {
                        b.put(format!("{k}000000000000000").as_bytes(), b"0000000000")?;
                    }
                }
                _ if i == 500 => b.put(b"really-big-value", &vec![b'*'; 10 * 4096 + 17])?,
                _ => b.put(format!("{i:03}").as_bytes(), i.to_string().as_bytes())?,
            }
            Ok(())
        })
        .unwrap();
    }
    let tx = db.begin().unwrap();
    assert!(tx.check(Default::default()).is_empty());
    let s = tx.bucket(name).unwrap().stats();
    tx.rollback().unwrap();
    db.close().unwrap();
    [
        s.branch_page_n,
        s.branch_overflow_n,
        s.leaf_page_n,
        s.leaf_overflow_n,
        s.key_n,
        s.depth,
        s.branch_alloc,
        s.branch_inuse,
        s.leaf_alloc,
        s.leaf_inuse,
        s.bucket_n,
        s.inline_bucket_n,
        s.inline_bucket_inuse,
    ]
}

fn locked_growth(path: &Path) -> bool {
    let db = open(path, true);
    let mut midpoint = 0;
    for i in 0..128 {
        db.update(|tx| {
            let b = tx.create_bucket_if_not_exists(b"bucket")?;
            for j in 0..1024 {
                b.put(format!("key-{i}-{j}").as_bytes(), b"value")?;
            }
            Ok(())
        })
        .unwrap();
        if i == 63 {
            midpoint = fs::metadata(path).unwrap().len();
        }
    }
    let grew = fs::metadata(path).unwrap().len() > midpoint;
    db.close().unwrap();
    grew
}

#[test]
fn paired() {
    let dir = tempfile::tempdir().unwrap();
    let path = |name: &str| dir.path().join(name);
    let deltas = [
        allocation(&path("array"), FreelistType::Array),
        allocation(&path("hash"), FreelistType::HashMap),
    ];
    assert_eq!(deltas, [2, 2]);
    let pinned = readers(&path("readers"));
    assert_eq!(pinned, ["v1", "v2", "absent", "absent", "absent", "v4"]);
    let db = open(&path("widgets"), false);
    db.update(|tx| {
        tx.create_bucket(b"widgets")?;
        Ok(())
    })
    .unwrap();
    let s = db.stats();
    let gauges = [s.tx_stats.page_count, s.free_page_n, s.pending_page_n];
    for _ in 0..10 {
        db.update(|tx| tx.bucket(b"widgets").unwrap().put(b"foo", b"bar"))
            .unwrap();
    }
    let mut types = vec![];
    db.update(|tx| {
        for id in 0..=6 {
            types.push(
                tx.page(id)?
                    .map_or_else(|| "absent".to_string(), |p| p.r#type),
            );
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let Ok(output) = env::var("BOLTDB_STORAGE_OUTPUT") else {
        return;
    };
    let keys: Vec<u32> =
        serde_json::from_slice(&fs::read(env::var("BOLTDB_STORAGE_KEYS").unwrap()).unwrap())
            .unwrap();
    assert_eq!(keys.len(), 100000);
    let db = open(&path("small"), true);
    let size = db.info().page_size;
    db.update(|tx| tx.create_bucket(b"bucket")?.put(b"key", b"value"))
        .unwrap();
    let tx = db.begin().unwrap();
    let val =
        String::from_utf8(tx.bucket(b"bucket").unwrap().get(b"key").unwrap().to_vec()).unwrap();
    tx.rollback().unwrap();
    db.close().unwrap();
    let (error, counts, growth) = limits(dir.path());
    let out = serde_json::json!({
    "TestBucket_Put_ValueTooLarge":[error],"TestDB_Put_VeryLarge":counts,"TestTx_TruncateBeforeWrite":growth,
       "TestTx_allocatePageStats":deltas,"TestDB_Stats":gauges,"TestDB_Consistency":types,
       "TestTx_releaseRange":pinned,"TestMlock_DbOpen":[size],"TestMlock_DbCanGrow_Small":[val],
       "TestMlock_DbCanGrow_Big":[locked_growth(&path("big"))],
       "TestBucket_Stats":layout(&path("overflow"),"overflow",&[]),
       "TestBucket_Stats_Large":layout(&path("large"),"large",&[]),
       "TestBucket_Stats_RandomFill":layout(&path("random"),"random",&keys)
       });
    fs::write(output, serde_json::to_vec(&out).unwrap()).unwrap();
}

fn limits(dir: &Path) -> (String, Vec<i64>, Vec<bool>) {
    let db = open(&dir.join("limit"), false);
    // Anonymous pages stay demand-zero. The length guard runs before any copy.
    let huge = memmap2::MmapMut::map_anon(crate::MAX_VALUE_SIZE + 1).unwrap();
    let mut error = String::new();
    db.update(|tx| {
        let err = tx
            .create_bucket(b"widgets")?
            .put(b"foo", &huge)
            .unwrap_err();
        assert!(matches!(err, crate::Error::ValueTooLarge));
        error = err.to_string();
        Ok(())
    })
    .unwrap();
    drop(huge);
    db.close().unwrap();
    let db = open(&dir.join("volume"), false);
    let mut counts = vec![];
    for i in 0..2u32 {
        db.update(|tx| {
            let b = tx.create_bucket_if_not_exists(b"widgets")?;
            for j in 0..200000 {
                let mut key = [0; 8];
                key[..4].copy_from_slice(&(i * 200000 + j).to_be_bytes());
                b.put(&key, &[0; 500])?;
            }
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            counts.push(tx.bucket(b"widgets").unwrap().stats().key_n);
            Ok(())
        })
        .unwrap();
    }
    db.close().unwrap();
    let mut growth = vec![];
    for skip in [false, true] {
        let path = dir.join(format!("growth-{skip}"));
        let db = DB::open_with(
            &path,
            Options::default()
                .page_size(4096)
                .no_sync(true)
                .no_freelist_sync(skip),
        )
        .unwrap();
        let unit = db.alloc_size();
        let value = vec![0; (unit / 100) as usize];
        for i in 1..=255u8 {
            db.update(|tx| tx.create_bucket_if_not_exists(b"bucket")?.put(&[i], &value))
                .unwrap();
            let size = fs::metadata(&path).unwrap().len();
            if size > unit {
                growth.push(size >= 2 * unit);
                break;
            }
        }
        db.close().unwrap();
    }
    (error, counts, growth)
}

fn persisted_ids(db: &DB) -> Vec<u64> {
    let meta = db.0.meta().unwrap();
    let id = meta.freelist();
    let size = meta.page_size() as usize;
    let bytes = db.0.read_file_range(id * size as u64, size).unwrap();
    crate::common::page::decode_freelist_page(&bytes, id).unwrap()
}

fn rollback_ids(path: &Path) -> [Vec<u64>; 2] {
    let db = open(path, false);
    let key = |i| format!("t1_k{i:02}");
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for i in 0..=10 {
            b.put(key(i).as_bytes(), &[i; 1500])?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"data").unwrap();
        for i in 0..6 {
            b.delete(key(i).as_bytes())?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let db = open(path, false);
    let before = persisted_ids(&db);
    db.0.set_io_failure_for_test("meta_write");
    let failed = db.update(|tx| {
        let b = tx.bucket(b"data").unwrap();
        for i in 6..=10 {
            b.put(key(i).as_bytes(), &[42; 1500])?;
        }
        Ok(())
    });
    db.0.set_io_failure_for_test("");
    assert!(matches!(failed, Err(crate::Error::Io(_))));
    let after = persisted_ids(&db);
    db.close().unwrap();
    [before, after]
}

fn issue72(path: &Path) -> Vec<(String, usize)> {
    let db = open(path, false);
    db.update(|tx| {
        tx.create_bucket(b"data")?;
        Ok(())
    })
    .unwrap();
    let put = |ids: &[u32], size| {
        db.update(|tx| {
            let b = tx.bucket(b"data").unwrap();
            for i in ids {
                b.put(format!("{i:010}").as_bytes(), &vec![0; size])?;
            }
            Ok(())
        })
        .unwrap()
    };
    put(&[1, 2, 3, 4, 10, 11, 12], 1000);
    db.update(|tx| {
        let mut original = *b"0000000013";
        let b = tx.bucket(b"data").unwrap();
        b.put(&original, &[0; 100])?;
        original.copy_from_slice(b"0000000001");
        assert_eq!(b.get(&original).unwrap().len(), 1000);
        Ok(())
    })
    .unwrap();
    put(&[100], 100);
    put(&[101, 102, 103, 104, 105], 1000);
    let mut records = vec![];
    db.view(|tx| {
        assert!(tx.check(Default::default()).is_empty());
        tx.bucket(b"data").unwrap().for_each(|k, v| {
            records.push((String::from_utf8(k.to_vec()).unwrap(), v.unwrap().len()));
            Ok(())
        })
    })
    .unwrap();
    db.close().unwrap();
    records
}

#[test]
fn ownership() {
    let temp = tempfile::tempdir().unwrap();
    let ids = rollback_ids(&temp.path().join("rollback"));
    assert!(!ids[0].is_empty());
    assert_eq!(ids[0], ids[1]);
    let records = issue72(&temp.path().join("issue72"));
    assert_eq!(records.len(), 14);
    let path = temp.path().join("close-unmap");
    let db = open(&path, false);
    db.0.set_io_failure_for_test("unmap");
    assert!(matches!(db.close(), Err(crate::Error::Io(_))));
    let retry = || {
        Options::default()
            .page_size(4096)
            .timeout(std::time::Duration::from_secs(1))
    };
    DB::open_with(&path, retry()).unwrap().close().unwrap();

    let path = temp.path().join("open-unmap");
    let error = DB::open_with(&path, retry().test_initial_unmap_failure()).unwrap_err();
    assert!(matches!(error, crate::Error::Io(ref e) if e.to_string().contains("unmap")));
    assert_eq!(fs::metadata(&path).unwrap().len(), 4 * 4096);
    let db = DB::open_with(
        &path,
        Options::default().timeout(std::time::Duration::from_secs(1)),
    )
    .unwrap();
    let size = db.info().page_size;
    db.close().unwrap();
    if let Some(dir) = env::var_os("BOLTDB_FAULT_DIR") {
        let result = serde_json::json!({"TestTx_Rollback_Freelist":ids,"TestIssue72":records,"TestFailpoint_UnmapFail_DbClose":["open",size]});
        fs::write(
            Path::new(&dir).join("ownership.rust.json"),
            serde_json::to_vec(&result).unwrap(),
        )
        .unwrap();
    }
}
