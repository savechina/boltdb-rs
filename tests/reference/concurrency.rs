use crate::{DB, FreelistType, Options, Tx};
use std::{
    collections::BTreeMap,
    env, fs,
    sync::{
        Barrier,
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};

fn options() -> Options {
    Options::default().page_size(4096)
}

fn mixed(n: usize) -> Vec<Vec<usize>> {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("mixed"),
        options().initial_mmap_size(32 << 20),
    )
    .unwrap();
    db.update(|tx| {
        for i in 0..5 {
            tx.create_bucket(&[i])?;
        }
        Ok(())
    })
    .unwrap();
    let barrier = Barrier::new(n);
    let result = thread::scope(|scope| {
        let mut handles = vec![];
        for i in 0..n {
            let db = &db;
            let barrier = &barrier;
            handles.push(scope.spawn(move || {
                let name = [(i % 5) as u8];
                let key = format!("key_{}", i * 47 % 10000);
                let mut last = 0;
                let mut expected = None;
                let mut lengths = vec![];
                barrier.wait();
                for round in 0..5 {
                    for step in 0..5 {
                        let tx = if matches!(step, 0 | 3) {
                            db.begin_writable()
                        } else {
                            db.begin()
                        }
                        .unwrap();
                        assert!(tx.id() >= last);
                        last = tx.id();
                        let b = tx.bucket(&name).unwrap();
                        match step {
                            0 => {
                                if (i + round) % 5 != 0 {
                                    let v =
                                        vec![round as u8 + 1; 200 + (i * 97 + round * 53) % 15800];
                                    b.put(key.as_bytes(), &v).unwrap();
                                    expected = Some(v);
                                }
                                tx.commit().unwrap();
                            }
                            3 => {
                                b.delete(key.as_bytes()).unwrap();
                                expected = None;
                                tx.commit().unwrap();
                            }
                            _ => {
                                let before = b.get(key.as_bytes()).map(<[u8]>::to_vec);
                                thread::sleep(Duration::from_millis(50 + i as u64 % 50));
                                let after = b.get(key.as_bytes());
                                assert_eq!(before.as_deref(), after);
                                assert_eq!(after, expected.as_deref());
                                lengths.push(after.map_or(0, <[u8]>::len));
                                tx.rollback().unwrap();
                            }
                        }
                    }
                }
                lengths
            }));
        }
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });
    db.close().unwrap();
    result
}

fn repeat(kind: FreelistType, skip: bool) -> Vec<String> {
    let dir = tempfile::tempdir().unwrap();
    let open = || {
        DB::open_with(
            dir.path().join("readers"),
            options().freelist_type(kind).no_freelist_sync(skip),
        )
        .unwrap()
    };
    let db = open();
    db.update(|tx| {
        let b = tx.create_bucket(b"data")?;
        for i in 0..1000 {
            b.put(format!("key_{i}").as_bytes(), &[0; 1024])?;
        }
        Ok(())
    })
    .unwrap();
    db.update(|tx| {
        let b = tx.bucket(b"data").unwrap();
        for i in 0..1000 {
            b.delete(format!("key_{i}").as_bytes())?;
        }
        b.put(b"mykey", b"randomValue")
    })
    .unwrap();
    db.close().unwrap();
    let db = open();
    let stop = AtomicBool::new(false);
    let values = thread::scope(|scope| {
        let mut readers = vec![];
        for i in 0..100 {
            if i < 50 && i % 5 == 0 {
                let db = &db;
                let stop = &stop;
                let (send, recv) = mpsc::sync_channel(0);
                readers.push(scope.spawn(move || {
                    let tx = db.begin().unwrap();
                    let b = tx.bucket(b"data").unwrap();
                    let first = b.get(b"mykey").unwrap().to_vec();
                    send.send(()).unwrap();
                    loop {
                        thread::sleep(Duration::from_millis(5));
                        let value = b.get(b"mykey").unwrap();
                        assert_eq!(value, first);
                        if stop.load(Ordering::Acquire) {
                            return String::from_utf8(value.to_vec()).unwrap();
                        }
                    }
                }));
                recv.recv().unwrap();
            }
            let result = db.update(|tx| {
                tx.bucket(b"data")
                    .unwrap()
                    .put(b"mykey", format!("value_{i:06}").as_bytes())
            });
            if result.is_err() {
                stop.store(true, Ordering::Release);
            }
            result.unwrap();
        }
        stop.store(true, Ordering::Release);
        readers.into_iter().map(|h| h.join().unwrap()).collect()
    });
    db.close().unwrap();
    values
}

type Records = BTreeMap<String, String>;

fn visible(tx: &Tx<'_>) -> Records {
    let mut records = Records::new();
    tx.bucket(b"data")
        .unwrap()
        .for_each(|k, v| {
            records.insert(
                String::from_utf8(k.to_vec()).unwrap(),
                String::from_utf8(v.unwrap().to_vec()).unwrap(),
            );
            Ok(())
        })
        .unwrap();
    records
}

fn copies() -> Vec<Vec<Records>> {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("source"),
        options().initial_mmap_size(4 << 20),
    )
    .unwrap();
    db.update(|tx| {
        tx.create_bucket(b"data")?;
        Ok(())
    })
    .unwrap();
    let results = thread::scope(|scope| {
        let mut rounds = vec![];
        for i in 0..50 {
            let w = db.begin_writable().unwrap();
            let mut workers = vec![];
            for j in 0..5 {
                let path = dir.path().join(format!("{i}-{j}"));
                let (send, recv) = mpsc::sync_channel(0);
                let db = &db;
                workers.push(scope.spawn(move || {
                    let tx = db.begin().unwrap();
                    send.send(()).unwrap();
                    thread::sleep(Duration::from_millis(10 + (i * 31 + j * 73) % 200));
                    tx.copy_file(&path).unwrap();
                    let records = visible(&tx);
                    tx.rollback().unwrap();
                    let snap = DB::open(&path).unwrap();
                    let reopened = snap.begin().unwrap();
                    assert!(reopened.check(Default::default()).is_empty());
                    let actual = visible(&reopened);
                    assert_eq!(actual, records);
                    reopened.rollback().unwrap();
                    snap.close().unwrap();
                    actual
                }));
                recv.recv().unwrap();
                for k in 0..10 {
                    let x = i * 50 + j * 10 + k;
                    w.bucket(b"data")
                        .unwrap()
                        .put(
                            format!("key_{}", (x * x + 3 * x + i) % 10).as_bytes(),
                            format!("value_{}", (x * 71 + 3) % 100).as_bytes(),
                        )
                        .unwrap();
                }
            }
            w.commit().unwrap();
            rounds.push(workers);
        }
        rounds
            .into_iter()
            .map(|workers| workers.into_iter().map(|h| h.join().unwrap()).collect())
            .collect()
    });
    db.close().unwrap();
    results
}

#[test]
fn paired() {
    let Ok(path) = env::var("BOLTDB_CONCURRENCY_OUTPUT") else {
        return;
    };
    let mixed = [1, 10, 50, 100, 200].map(mixed);
    let mut pinned = vec![];
    for kind in [FreelistType::Array, FreelistType::HashMap] {
        for skip in [false, true] {
            pinned.push(repeat(kind, skip));
        }
    }
    let out = serde_json::json!({"TestConcurrentGenericReadAndWrite":mixed,"TestConcurrentRepeatableRead":pinned,"TestDB_Concurrent_WriteTo_and_ConsistentRead":copies()});
    fs::write(path, serde_json::to_vec(&out).unwrap()).unwrap();
}
