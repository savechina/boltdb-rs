use boltdb::{DB, Options};
use std::collections::BTreeMap;
use std::time::Instant;

fn seed(path: &std::path::Path, buckets: usize) {
    let db = DB::open_with(path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        for bucket in 0..buckets {
            let b = tx.create_bucket(format!("b{bucket:02}").as_bytes())?;
            for record in 0..5000u32 {
                let key = format!("k{record:05}");
                b.put(key.as_bytes(), &[bucket as u8; 16][..])?;
            }
        }
        Ok(())
    })
    .unwrap();
}

fn edit_and_measure(path: &std::path::Path, buckets: usize) -> (i64, i64, u128) {
    let db = DB::open_with(path, Options::default().page_size(4096)).unwrap();
    let mut best = u128::MAX;
    let mut page_count = 0;
    let mut write = 0;
    for iteration in 0..21 {
        let before = db.stats().tx_stats;
        let value = format!("edited-value-{iteration:03}");
        let start = Instant::now();
        db.update(|tx| {
            tx.bucket(b"b00")
                .unwrap()
                .put(b"k00000", value.as_bytes())?;
            Ok(())
        })
        .unwrap();
        let elapsed = start.elapsed().as_nanos();
        let after = db.stats().tx_stats;
        let delta = after.difference(&before);
        if iteration >= 2 {
            best = best.min(elapsed);
            page_count = delta.page_count;
            write = delta.write;
        }
    }
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b00").unwrap().get(b"k00000"),
            Some(b"edited-value-020".as_slice())
        );
        for bucket in 1..buckets {
            let name = format!("b{bucket:02}");
            let b = tx.bucket(name.as_bytes()).expect("untouched bucket");
            assert_eq!(
                b.get(b"k00000"),
                Some(&[bucket as u8; 16][..]),
                "untouched bucket {name} changed"
            );
            assert_eq!(
                b.get(b"k04999"),
                Some(&[bucket as u8; 16][..]),
                "untouched bucket {name} changed"
            );
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    (page_count, write, best)
}

fn bucket_root_ids(path: &std::path::Path) -> BTreeMap<Vec<u8>, u64> {
    const PS: usize = 4096;
    let image = std::fs::read(path).unwrap();
    let slot = (0..2usize)
        .max_by_key(|slot| {
            let txid = slot * PS + 16 + 48;
            u64::from_le_bytes(image[txid..txid + 8].try_into().unwrap())
        })
        .unwrap();
    let root_offset = slot * PS + 32;
    let root_pgid =
        u64::from_le_bytes(image[root_offset..root_offset + 8].try_into().unwrap()) as usize;
    let page = root_pgid * PS;
    assert_eq!(
        u16::from_le_bytes(image[page + 8..page + 10].try_into().unwrap()) & 2,
        2,
        "top-level root must be a leaf for this fixture"
    );
    let count = u16::from_le_bytes(image[page + 10..page + 12].try_into().unwrap()) as usize;
    let mut roots = BTreeMap::new();
    for index in 0..count {
        let base = page + 16 + index * 16;
        let flags = u32::from_le_bytes(image[base..base + 4].try_into().unwrap());
        let pos = u32::from_le_bytes(image[base + 4..base + 8].try_into().unwrap()) as usize;
        let ksize = u32::from_le_bytes(image[base + 8..base + 12].try_into().unwrap()) as usize;
        let vsize = u32::from_le_bytes(image[base + 12..base + 16].try_into().unwrap()) as usize;
        if flags & 1 == 0 {
            continue;
        }
        let start = base + pos;
        let key = image[start..start + ksize].to_vec();
        let value = &image[start + ksize..start + ksize + vsize];
        let root = u64::from_le_bytes(value[0..8].try_into().unwrap());
        roots.insert(key, root);
    }
    roots
}

fn record_baseline_if_missing(five: (i64, i64, u128), twenty: (i64, i64, u128)) {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    let out = root.join("verify/evidence/perf-baseline/commit-touch.json");
    if out.exists() {
        return;
    }
    let baseline = serde_json::json!({
        "schema_version": "1",
        "workload": "single-record edit with N untouched top-level buckets of 5000 records",
        "page_size": 4096,
        "five_untouched_buckets": {
            "page_count": five.0,
            "write": five.1,
            "elapsed_ns": five.2
        },
        "twenty_untouched_buckets": {
            "page_count": twenty.0,
            "write": twenty.1,
            "elapsed_ns": twenty.2
        }
    });
    std::fs::create_dir_all(out.parent().unwrap()).unwrap();
    std::fs::write(out, serde_json::to_string_pretty(&baseline).unwrap() + "\n").unwrap();
}

#[test]
fn commit_touch_baseline_is_recorded_and_edit_is_correct() {
    let dir = tempfile::tempdir().unwrap();
    let five_path = dir.path().join("five.db");
    let twenty_path = dir.path().join("twenty.db");
    seed(&five_path, 5);
    seed(&twenty_path, 20);
    let roots_before = bucket_root_ids(&twenty_path);
    let five = edit_and_measure(&five_path, 5);
    let twenty = edit_and_measure(&twenty_path, 20);
    record_baseline_if_missing(five, twenty);
    let five_reopened = DB::open_with(&five_path, Options::default().page_size(4096)).unwrap();
    five_reopened
        .view(|tx| {
            assert_eq!(
                tx.bucket(b"b00").unwrap().get(b"k00000"),
                Some(b"edited-value-020".as_slice())
            );
            Ok(())
        })
        .unwrap();
    five_reopened.close().unwrap();

    assert_eq!(
        five.0, twenty.0,
        "commit page count must not depend on untouched buckets"
    );
    assert!(
        twenty.2 <= (five.2 * 12).div_ceil(10).max(2_000_000),
        "N=20 edit time must stay within 20% of N=5: five={}ns twenty={}ns",
        five.2,
        twenty.2
    );
    let roots_after = bucket_root_ids(&twenty_path);
    for (name, root) in roots_before {
        if name == b"b00" {
            continue;
        }
        assert_eq!(
            roots_after.get(&name),
            Some(&root),
            "untouched bucket {name:?} changed root page"
        );
    }
}

#[test]
fn nested_commit_allocations_grow_at_most_quadratically() {
    fn allocations(depth: usize) -> u64 {
        let dir = tempfile::tempdir().unwrap();
        let db =
            DB::open_with(dir.path().join("nested"), Options::default().no_sync(true)).unwrap();
        let tx = db.begin_writable().unwrap();
        let mut bucket = tx.create_bucket(b"root").unwrap();
        for _ in 1..depth {
            bucket = bucket.create_bucket(b"next").unwrap();
        }
        bucket.put(b"key", b"value").unwrap();
        allocation_counter::measure(|| tx.commit().unwrap()).count_total
    }
    let small = allocations(64);
    let large = allocations(128);
    // Doubling the number of full paths and their lengths costs at most
    // four times as much, with headroom for page and map growth.
    assert!(
        small > 0 && large <= small * 5,
        "64 levels: {small}, 128: {large}"
    );
}

#[test]
fn deep_bucket_reopen_and_sparse_mapping_are_bounded() {
    const CHILD: &str = "BOLTDB_NESTED_PROBE_PATH";
    if let Some(path) = std::env::var_os(CHILD) {
        let path = std::path::PathBuf::from(path);
        std::fs::File::create_new(&path).unwrap();
        let db = DB::open(&path).unwrap();
        const DEPTH: usize = 512;
        db.update(|tx| {
            let mut bucket = tx.create_bucket(b"root")?;
            for _ in 1..DEPTH {
                bucket = bucket.create_bucket(b"child")?;
            }
            bucket.put(b"key", b"value")
        })
        .unwrap();
        db.close().unwrap();
        // Extend only on platforms where the test filesystem supports holes.
        #[cfg(all(
            target_pointer_width = "64",
            any(target_os = "linux", target_os = "macos")
        ))]
        std::fs::OpenOptions::new()
            .write(true)
            .open(&path)
            .unwrap()
            .set_len((1_u64 << 32) + 65536)
            .unwrap();
        let size = std::fs::metadata(&path).unwrap().len();
        let db = DB::open_with(&path, Options::default().read_only(true)).unwrap();
        db.view(|tx| {
            let mut bucket = tx.bucket(b"root").unwrap();
            for _ in 1..DEPTH {
                bucket = bucket.bucket(b"child").unwrap();
            }
            assert_eq!(bucket.get(b"key"), Some(b"value".as_slice()));
            assert!(tx.check(Default::default()).is_empty());
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        assert_eq!(std::fs::metadata(&path).unwrap().len(), size);
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let mut child = std::process::Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "deep_bucket_reopen_and_sparse_mapping_are_bounded",
        ])
        .env(CHILD, dir.path().join("nested.db"))
        .spawn()
        .unwrap();
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().unwrap() {
            assert!(status.success(), "nested probe failed: {status}");
            assert!(dir.path().join("nested.db").exists());
            break;
        }
        if start.elapsed().as_secs() >= 30 {
            let _ = child.kill();
            child.wait().unwrap();
            panic!("nested probe exceeded 30 seconds");
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
}
