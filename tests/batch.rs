//! FR-037: batch coalescing, per-caller results, retry-failing-alone.
mod common;

use boltdb::{DB, Options};
use std::sync::{Arc, Barrier, mpsc};
use std::thread;
use std::time::Duration;

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn batch_concurrent_callers_all_persist() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    let mut handles = Vec::new();
    for i in 0..16u32 {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            db.batch(move |tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(format!("k{i}").as_bytes(), b"v")?;
                Ok(())
            })
            .unwrap();
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..16 {
            assert!(b.get(format!("k{i}").as_bytes()).is_some(), "missing k{i}");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_failing_callback_retried_alone() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    // a good caller and a bad caller in the same batch window
    let db_good = db.clone();
    let good = thread::spawn(move || {
        db_good.batch(move |tx| {
            tx.bucket(b"b").unwrap().put(b"good", b"1")?;
            Ok(())
        })
    });
    let db_bad = db.clone();
    let bad = thread::spawn(move || db_bad.batch(move |_tx| Err(boltdb::Error::Invalid)));
    let good_r = good.join().unwrap();
    let bad_r = bad.join().unwrap();
    assert!(good_r.is_ok(), "good caller should commit");
    assert!(bad_r.is_err(), "bad caller should get its error");
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"good"), Some(b"1".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_respects_max_batch_size() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(2).unwrap();
    db.set_max_batch_delay(std::time::Duration::from_millis(20))
        .unwrap();
    let ids = Arc::new(std::sync::Mutex::new(Vec::new()));
    let mut handles = Vec::new();
    for i in 0..8u32 {
        let db = db.clone();
        let ids = ids.clone();
        handles.push(thread::spawn(move || {
            db.batch(move |tx| {
                ids.lock().unwrap().push(tx.id());
                tx.bucket(b"b")
                    .unwrap()
                    .put(format!("k{i}").as_bytes(), b"v")?;
                Ok(())
            })
            .unwrap();
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    // 8 callers with a cap of 2 must produce at least 4 committed groups.
    let ids = ids.lock().unwrap();
    let distinct: std::collections::HashSet<_> = ids.iter().collect();
    assert!(distinct.len() >= 4, "groups: {distinct:?}");
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..8 {
            assert!(b.get(format!("k{i}").as_bytes()).is_some(), "missing k{i}");
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_full_triggers_before_max_delay() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(3).unwrap();
    db.set_max_batch_delay(Duration::from_secs(5)).unwrap();

    let barrier = Arc::new(Barrier::new(3));
    let (done_tx, done_rx) = mpsc::channel();
    let mut handles = Vec::new();
    for i in 0..3u32 {
        let db = db.clone();
        let barrier = barrier.clone();
        let done_tx = done_tx.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            let result = db.batch(move |tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(format!("k{i}").as_bytes(), b"v")?;
                Ok(())
            });
            done_tx.send(result).unwrap();
        }));
    }
    drop(done_tx);

    for _ in 0..3 {
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("full batch must trigger without waiting for MaxBatchDelay")
            .unwrap();
    }
    for handle in handles {
        handle.join().unwrap();
    }
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..3u32 {
            assert!(b.get(format!("k{i}").as_bytes()).is_some());
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_waits_for_delay_or_full_size() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(3).unwrap();
    db.set_max_batch_delay(Duration::from_secs(3_600)).unwrap();

    let barrier = Arc::new(Barrier::new(2));
    let (done_tx, done_rx) = mpsc::channel();
    let mut handles = Vec::new();
    for i in 0..2u32 {
        let db = db.clone();
        let barrier = barrier.clone();
        let done_tx = done_tx.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            let result = db.batch(move |tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(format!("k{i}").as_bytes(), b"v")?;
                Ok(())
            });
            done_tx.send(result).unwrap();
        }));
    }
    drop(done_tx);

    std::thread::sleep(Duration::from_millis(100));
    assert!(
        done_rx.try_recv().is_err(),
        "batch must not trigger before MaxBatchSize or MaxBatchDelay"
    );

    let db_three = db.clone();
    let (three_tx, three_rx) = mpsc::channel();
    handles.push(thread::spawn(move || {
        let result = db_three.batch(move |tx| {
            tx.bucket(b"b").unwrap().put(b"k2", b"v")?;
            Ok(())
        });
        three_tx.send(result).unwrap();
    }));

    three_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("filling the batch must trigger it")
        .unwrap();
    for _ in 0..2 {
        done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("coalesced callers must receive the group result")
            .unwrap();
    }
    for handle in handles {
        handle.join().unwrap();
    }
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..3u32 {
            assert!(b.get(format!("k{i}").as_bytes()).is_some());
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_delay_triggers_without_full_size() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(1_000).unwrap();
    db.set_max_batch_delay(Duration::from_millis(50)).unwrap();

    db.batch(|tx| {
        tx.bucket(b"b").unwrap().put(b"k", b"v")?;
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
fn batch_panic_unwinds_to_submitting_thread() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();

    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        let _ = db.batch(|_tx| panic!("batch callback panic"));
    }));
    assert!(result.is_err(), "batch callback panic must unwind");

    db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"after-panic", b"ok")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"after-panic"),
            Some(b"ok".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_returns_each_callers_own_result() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(4).unwrap();
    db.set_max_batch_delay(Duration::from_secs(5)).unwrap();

    let barrier = Arc::new(Barrier::new(4));
    let (done_tx, done_rx) = mpsc::channel();
    let mut handles = Vec::new();
    for i in 0..4u32 {
        let db = db.clone();
        let barrier = barrier.clone();
        let done_tx = done_tx.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            let result = db.batch(move |tx| match i {
                0 => {
                    tx.bucket(b"b").unwrap().put(b"ok0", b"v")?;
                    Ok(())
                }
                1 => {
                    tx.bucket(b"b").unwrap().put(b"ok1", b"v")?;
                    Ok(())
                }
                2 => Err(boltdb::Error::Invalid),
                _ => Err(boltdb::Error::KeyRequired),
            });
            done_tx.send((i, result)).unwrap();
        }));
    }
    drop(done_tx);

    let mut results = std::collections::HashMap::new();
    for _ in 0..4 {
        let (i, result) = done_rx
            .recv_timeout(Duration::from_secs(2))
            .expect("every caller must receive its own batch result");
        results.insert(i, result);
    }
    for handle in handles {
        handle.join().unwrap();
    }

    assert!(results[&0].is_ok());
    assert!(results[&1].is_ok());
    assert!(matches!(results[&2], Err(boltdb::Error::Invalid)));
    assert!(matches!(results[&3], Err(boltdb::Error::KeyRequired)));
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert_eq!(b.get(b"ok0"), Some(b"v".as_slice()));
        assert_eq!(b.get(b"ok1"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_failed_callback_does_not_publish_partial_effects() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?;
        Ok(())
    })
    .unwrap();
    db.set_max_batch_size(1).unwrap();

    let result = db.batch(|tx| {
        tx.bucket(b"b").unwrap().put(b"partial", b"v")?;
        Err(boltdb::Error::Invalid)
    });

    assert!(matches!(result, Err(boltdb::Error::Invalid)));
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"partial"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_mixes_with_concurrent_update_and_view() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"seed", b"stable")?;
        Ok(())
    })
    .unwrap();

    let barrier = Arc::new(Barrier::new(12));
    let mut handles = Vec::new();
    for i in 0..4u32 {
        let db = db.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || -> Result<(), boltdb::Error> {
            barrier.wait();
            db.batch(move |tx| {
                let bucket = tx.bucket(b"b").unwrap();
                bucket.put(format!("batch-{i}-a").as_bytes(), b"v")?;
                bucket.put(format!("batch-{i}-b").as_bytes(), b"v")?;
                Ok(())
            })
        }));
    }
    for i in 0..4u32 {
        let db = db.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || -> Result<(), boltdb::Error> {
            barrier.wait();
            db.update(|tx| {
                let bucket = tx.bucket(b"b").unwrap();
                bucket.put(format!("update-{i}-a").as_bytes(), b"v")?;
                bucket.put(format!("update-{i}-b").as_bytes(), b"v")?;
                Ok(())
            })
        }));
    }
    for _ in 0..4 {
        let db = db.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || -> Result<(), boltdb::Error> {
            barrier.wait();
            for _ in 0..25 {
                db.view(|tx| {
                    let bucket = tx.bucket(b"b").unwrap();
                    assert_eq!(bucket.get(b"seed"), Some(b"stable".as_slice()));
                    for i in 0..4u32 {
                        for prefix in ["batch", "update"] {
                            let a = bucket
                                .get(format!("{prefix}-{i}-a").as_bytes())
                                .map(|value| value == b"v");
                            let b = bucket
                                .get(format!("{prefix}-{i}-b").as_bytes())
                                .map(|value| value == b"v");
                            assert_eq!(a, b, "partial snapshot while observing {prefix}-{i}");
                            assert!(
                                a.is_none_or(|present| present),
                                "unexpected value for {prefix}-{i}"
                            );
                        }
                    }
                    Ok(())
                })?;
            }
            Ok(())
        }));
    }

    for (caller, handle) in handles.into_iter().enumerate() {
        let result = handle.join().expect("caller thread panicked");
        assert!(result.is_ok(), "caller {caller} failed");
    }

    db.view(|tx| {
        let bucket = tx.bucket(b"b").unwrap();
        assert_eq!(bucket.get(b"seed"), Some(b"stable".as_slice()));
        for i in 0..4u32 {
            for prefix in ["batch", "update"] {
                assert_eq!(
                    bucket.get(format!("{prefix}-{i}-a").as_bytes()),
                    Some(b"v".as_slice())
                );
                assert_eq!(
                    bucket.get(format!("{prefix}-{i}-b").as_bytes()),
                    Some(b"v".as_slice())
                );
            }
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn batch_returns_the_solo_error_and_preserves_callback_state() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let mut first = true;
    let result = db.batch(move |_| {
        if std::mem::take(&mut first) {
            Err(boltdb::Error::Invalid)
        } else {
            Err(boltdb::Error::BucketNotFound)
        }
    });
    assert!(matches!(result, Err(boltdb::Error::BucketNotFound)));
}

#[test]
fn batch_panic_retries_on_submitter_without_losing_peer() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.set_max_batch_size(2).unwrap();
    db.set_max_batch_delay(Duration::from_secs(1)).unwrap();
    let start = Arc::new(Barrier::new(2));
    let peer = {
        let db = db.clone();
        let start = start.clone();
        thread::spawn(move || {
            start.wait();
            db.batch(|tx| tx.create_bucket(b"peer").map(|_| ()))
        })
    };
    let owner = thread::current().id();
    let mut first = true;
    start.wait();
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        db.batch(move |tx| {
            if std::mem::take(&mut first) {
                tx.create_bucket(b"discard")?;
                panic!("group attempt");
            }
            assert_eq!(thread::current().id(), owner);
            assert!(tx.bucket(b"discard").is_none());
            panic!("solo attempt");
        })
    }));
    peer.join().unwrap().unwrap();
    assert_eq!(
        result.unwrap_err().downcast_ref::<&str>(),
        Some(&"solo attempt")
    );
    db.view(|tx| {
        assert!(tx.bucket(b"peer").is_some());
        assert!(tx.bucket(b"discard").is_none());
        Ok(())
    })
    .unwrap();
}
