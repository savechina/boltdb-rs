use crate::{DB, FreelistType, Options};
use std::{env, fs, path::Path};

fn open(path: &Path) -> DB {
    DB::open_with(
        path,
        Options::default()
            .page_size(4096)
            .no_sync(true)
            .freelist_type(FreelistType::Array),
    )
    .unwrap()
}
fn fill(db: &DB, overflow: bool) {
    let rounds = if overflow { 8192 } else { 10000 };
    for i in 0..rounds {
        db.update(|tx| {
            let b = tx.create_bucket_if_not_exists(if overflow { b"0" } else { b"data" })?;
            for j in 0..1000u64 {
                if overflow {
                    let key = ((i as u128) << 64) | u128::from(j);
                    b.put(&key.to_be_bytes(), b"")?;
                } else {
                    b.put(&(i * 1000 + j).to_be_bytes(), &[0; 50])?;
                }
            }
            Ok(())
        })
        .unwrap();
        if i % 1000 == 999 {
            eprintln!("{} batches", i + 1);
        }
    }
}
fn sizes(path: &Path) -> [u64; 2] {
    let db = open(path);
    fill(&db, false);
    db.close().unwrap();
    let before = fs::metadata(path).unwrap().len();
    let db = open(path);
    db.update(|tx| tx.bucket(b"data").unwrap().put(&[0], &[0]))
        .unwrap();
    db.close().unwrap();
    let after = fs::metadata(path).unwrap().len();
    eprintln!("large database: {before} -> {after}");
    [before, after]
}
fn overflow(path: &Path) -> [i64; 3] {
    let db = open(path);
    fill(&db, true);
    let dump = || {
        db.view(|tx| {
            eprintln!(
                "overflow tx {} size {} stats {:?} free {} pending {}",
                tx.id(),
                tx.size(),
                tx.bucket(b"0").unwrap().stats(),
                db.stats().free_page_n,
                db.stats().pending_page_n
            );
            Ok(())
        })
        .unwrap()
    };
    dump();
    db.update(|tx| {
        let c = tx.bucket(b"0").unwrap().cursor();
        let mut item = c.first();
        while item.is_some() {
            c.delete()?;
            item = c.next();
        }
        Ok(())
    })
    .unwrap();
    dump();
    let s = db.stats();
    db.close().unwrap();
    let db = open(path);
    let re = db.stats();
    db.close().unwrap();
    [
        s.free_page_n + s.pending_page_n,
        re.free_page_n,
        re.pending_page_n,
    ]
}
fn buckets(path: &Path) -> [usize; 1] {
    let db = open(path);
    db.update(|tx| {
        for i in 0..1000000 {
            tx.create_bucket(format!("bucket_{i}").as_bytes())?;
            if i % 100000 == 99999 {
                eprintln!("{} buckets", i + 1);
            }
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        tx.create_bucket_if_not_exists(b"bucket_100")?;
        Ok(())
    })
    .unwrap();
    let mut count = 0;
    db.view(|tx| {
        let c = tx.cursor();
        let mut item = c.first();
        while item.is_some() {
            count += 1;
            item = c.next();
        }
        assert!(tx.bucket(b"bucket_100").is_some());
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    [count]
}
#[test]
fn paired() {
    let Ok(dir) = env::var("BOLTDB_VOLUME_DIR") else {
        return;
    };
    let temp = tempfile::tempdir().unwrap();
    for case in ["size", "overflow", "buckets"] {
        let path = temp.path().join(case);
        let trace = match case {
            "size" => serde_json::json!(sizes(&path)),
            "overflow" => serde_json::json!(overflow(&path)),
            _ => serde_json::json!(buckets(&path)),
        };
        fs::remove_file(path).unwrap();
        eprintln!("{case}: {trace}");
        fs::write(
            Path::new(&dir).join(format!("{case}.rust.json")),
            trace.to_string(),
        )
        .unwrap();
    }
}
