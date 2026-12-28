//! Concurrent bbolt batch workloads. The large fan-out runs only during comparison.
use crate::{DB, Error, Options, Tx};
use serde_json::{Value, json};
use std::{
    panic::{AssertUnwindSafe, catch_unwind},
    sync::{Arc, Barrier},
    thread,
    time::Duration,
};

fn open(dir: &tempfile::TempDir, name: &str) -> Arc<DB> {
    let db = DB::open_with(
        dir.path().join("batch.db"),
        Options::default().page_size(4096),
    )
    .unwrap();
    db.update(|tx| tx.create_bucket(name.as_bytes()).map(|_| ()))
        .unwrap();
    Arc::new(db)
}

fn widgets(first: u64, count: u64) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir, "widgets");
    if count == 3 {
        db.set_max_batch_size(3).unwrap();
        db.set_max_batch_delay(Duration::from_secs(3600)).unwrap();
    } else if count == 1 {
        db.set_max_batch_size(1000).unwrap();
        db.set_max_batch_delay(Duration::ZERO).unwrap();
    }
    let mut handles: Vec<thread::JoinHandle<crate::Result<()>>> = vec![];
    let mut early = false;
    for id in first..first + count {
        if count == 3 && handles.len() == 2 {
            thread::sleep(Duration::from_millis(10));
            early = handles.iter().any(thread::JoinHandle::is_finished);
        }
        let db = db.clone();
        handles.push(thread::spawn(move || {
            db.batch(move |tx| tx.bucket(b"widgets").unwrap().put(&id.to_be_bytes(), b""))
        }));
    }
    for h in handles {
        h.join().unwrap().unwrap();
    }
    let mut found = vec![];
    db.view(|tx| {
        let b = tx.bucket(b"widgets").unwrap();
        for id in first..first + count {
            found.push(b.get(&id.to_be_bytes()) == Some(&[][..]));
        }
        Ok(())
    })
    .unwrap();
    json!({"early":early,"found":found})
}

fn sentinel() -> bool {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(dir.path().join("panic.db"), Options::default()).unwrap();
    let token = Arc::new(());
    let callback_token = token.clone();
    let result = catch_unwind(AssertUnwindSafe(|| {
        db.batch(move |_| std::panic::panic_any(callback_token.clone()))
    }));
    result
        .unwrap_err()
        .downcast_ref::<Arc<()>>()
        .is_some_and(|v| Arc::ptr_eq(v, &token))
}

// hash/fnv.New32a on the little-endian ID, Sum(nil) in network byte order.
fn key(id: u32) -> [u8; 4] {
    id.to_le_bytes()
        .iter()
        .fold(2166136261u32, |h, b| {
            (h ^ u32::from(*b)).wrapping_mul(16777619)
        })
        .to_be_bytes()
}

fn workload(automatic: bool, width: u32) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let db = open(&dir, "bench");
    let workers = 1000 / width;
    let start = Arc::new(Barrier::new(workers as usize));
    let mut handles = vec![];
    for major in 0..workers {
        let db = db.clone();
        let start = start.clone();
        handles.push(thread::spawn(move || {
            start.wait();
            let insert = move |tx: &Tx<'_>| {
                let b = tx.bucket(b"bench").unwrap();
                for minor in 0..width {
                    b.put(&key(major * width + minor), b"filler")?;
                }
                Ok(())
            };
            if automatic {
                db.batch(insert)
            } else {
                db.update(insert)
            }
        }));
    }
    for h in handles {
        h.join().unwrap().unwrap();
    }
    let mut rows = vec![];
    let mut empty = false;
    let result = db.update(|tx| {
        let b = tx.bucket(b"bench").unwrap();
        for id in 0..1000 {
            let k = key(id);
            let v = b.get(&k).unwrap();
            rows.push(json!([
                u32::from_be_bytes(k),
                std::str::from_utf8(v).unwrap()
            ]));
            b.delete(&k)?;
        }
        empty = b.cursor().first().is_none();
        Err(Error::Invalid)
    });
    assert!(matches!(result, Err(Error::Invalid)));
    let mut restored = 0;
    db.view(|tx| {
        let b = tx.bucket(b"bench").unwrap();
        restored = (0..1000)
            .filter(|i| b.get(&key(*i)) == Some(&b"filler"[..]))
            .count();
        Ok(())
    })
    .unwrap();
    json!({"rows":rows,"empty":empty,"restored":restored})
}

#[test]
fn paired() {
    let Some(path) = std::env::var_os("BOLTDB_BATCH_OUTPUT") else {
        assert!(sentinel());
        assert_eq!(
            widgets(1, 3),
            json!({"early":false,"found":[true,true,true]})
        );
        return;
    };
    let observed = json!({
        "TestDB_Batch":widgets(0,2),
        "TestDB_Batch_Panic":sentinel(),
        "TestDB_BatchFull":widgets(1,3),
        "TestDB_BatchTime":widgets(1,1),
        "BenchmarkDBBatchAutomatic":workload(true,1),
        "BenchmarkDBBatchSingle":workload(false,1),
        "BenchmarkDBBatchManual10x100":workload(false,100)
    });
    std::fs::write(path, serde_json::to_vec(&observed).unwrap()).unwrap();
}
