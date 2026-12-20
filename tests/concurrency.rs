//! US4: concurrent readers + serialized writer; snapshot consistency.
mod common;

use boltdb::{DB, Error, Options};
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn concurrent_readers_and_serialized_writer() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"0")?;
        Ok(())
    })
    .unwrap();
    let db = Arc::new(db);
    let mut handles = Vec::new();
    for _ in 0..32 {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..40 {
                db.view(|tx| {
                    let b = tx.bucket(b"b").unwrap();
                    // every snapshot has a valid value for k
                    assert!(b.get(b"k").is_some());
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            for i in 0..40u32 {
                db.update(|tx| {
                    tx.bucket(b"b")
                        .unwrap()
                        .put(b"k", format!("{i}").as_bytes())?;
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    db.view(|tx| {
        assert!(tx.bucket(b"b").unwrap().get(b"k").is_some());
        Ok(())
    })
    .unwrap();
}

#[test]
fn writers_serialize() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"ctr")?.put(b"n", b"0")?;
        Ok(())
    })
    .unwrap();
    let mut handles = Vec::new();
    for _ in 0..8 {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..20 {
                db.update(|tx| {
                    let b = tx.bucket(b"ctr").unwrap();
                    let n: u64 = std::str::from_utf8(b.get(b"n").unwrap())
                        .unwrap()
                        .parse()
                        .unwrap();
                    b.put(b"n", format!("{}", n + 1).as_bytes())?;
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
    // 8 threads * 20 increments = 160 (no lost updates => writers serialized)
    db.view(|tx| {
        let n: u64 = std::str::from_utf8(tx.bucket(b"ctr").unwrap().get(b"n").unwrap())
            .unwrap()
            .parse()
            .unwrap();
        assert_eq!(n, 160);
        Ok(())
    })
    .unwrap();
}

#[test]
fn cross_process_lock_timeout() {
    let t = common::TempDb::new();
    let _db = DB::open_with(t.path(), opts()).unwrap(); // holds exclusive lock
    // a second open with a short timeout must fail with Timeout
    let r = DB::open_with(
        t.path(),
        opts().timeout(std::time::Duration::from_millis(50)),
    );
    assert!(matches!(r, Err(boltdb::Error::Timeout)));
}

#[test]
fn cross_process_lock_child() {
    let Ok(path) = std::env::var("BOLTDB_LOCK_CHILD_DB") else {
        return;
    };
    let db = DB::open_with(&path, opts().timeout(Duration::from_secs(2))).unwrap();
    let mut stdout = std::io::stdout();
    // Start on a fresh line even when libtest has already printed a partial
    // `test cross_process_lock_child ...` progress prefix.
    stdout.write_all(b"\nready\n").unwrap();
    stdout.flush().unwrap();
    let mut line = String::new();
    std::io::stdin().read_line(&mut line).unwrap();
    drop(db);
}

#[test]
fn cross_process_lock_is_real() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"locked")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }

    let mut child = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "cross_process_lock_child", "--nocapture"])
        .env("BOLTDB_LOCK_CHILD_DB", t.path())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut output = BufReader::new(child.stdout.take().unwrap());
    loop {
        let mut line = String::new();
        let read = output.read_line(&mut line).unwrap();
        assert!(read != 0, "child exited before acquiring the lock");
        if line.trim() == "ready" {
            break;
        }
    }

    let timed_out = DB::open_with(t.path(), opts().timeout(Duration::from_millis(100)));
    assert!(matches!(timed_out, Err(Error::Timeout)));

    child.stdin.take().unwrap().write_all(b"release\n").unwrap();
    assert!(child.wait().unwrap().success());

    let reopened = DB::open_with(t.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            let bucket = tx.bucket(b"locked").ok_or(Error::BucketNotFound)?;
            assert_eq!(bucket.get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[test]
fn close_does_not_deadlock_with_waiting_writer() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let holder = db.begin_writable().unwrap();

    let waiter_db = db.clone();
    let (waiting_tx, waiting_rx) = mpsc::channel();
    let (waiter_result_tx, waiter_result_rx) = mpsc::channel();
    let waiter = thread::spawn(move || {
        waiting_tx.send(()).unwrap();
        let result = waiter_db.begin_writable().map(|tx| tx.rollback());
        waiter_result_tx.send(result).unwrap();
    });
    waiting_rx.recv().unwrap();

    let closer = db.clone();
    let close_handle = thread::spawn(move || closer.close());
    while db.is_open() {
        thread::yield_now();
    }

    holder.rollback().unwrap();
    let waiter_result = waiter_result_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("waiting writer did not observe close");
    assert!(matches!(waiter_result, Err(Error::DatabaseNotOpen)));

    close_handle
        .join()
        .unwrap()
        .expect("close deadlocked or failed with a waiting writer");
    waiter.join().unwrap();
}

#[test]
fn close_releases_file_lock_while_clone_is_alive() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let clone = db.clone();
    db.close().unwrap();
    assert!(!clone.is_open());

    let reopened = DB::open_with(
        t.path(),
        opts().timeout(std::time::Duration::from_millis(250)),
    )
    .unwrap();
    reopened
        .update(|tx| {
            tx.create_bucket(b"post-reopen")?;
            Ok(())
        })
        .unwrap();
    clone.close().unwrap(); // Closing a stale clone remains idempotent.
}

#[test]
fn readers_during_multipage_growth_and_remap() {
    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts().initial_mmap_size(4 * 4096)).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"stable", b"v")?;
        Ok(())
    })
    .unwrap();
    let mut handles = Vec::new();
    for _ in 0..8 {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            for _ in 0..60 {
                db.view(|tx| {
                    assert_eq!(
                        tx.bucket(b"b").unwrap().get(b"stable"),
                        Some(b"v".as_slice())
                    );
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    {
        let db = db.clone();
        handles.push(thread::spawn(move || {
            let big = vec![5u8; 8 * 1024];
            for round in 0..20u32 {
                db.update(|tx| {
                    let b = tx.bucket(b"b").unwrap();
                    for i in 0..5u32 {
                        let k = format!("r{round}-k{i}");
                        b.put(k.as_bytes(), &big)?;
                    }
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    for h in handles {
        h.join().unwrap();
    }
}

#[test]
fn long_lived_reader_pins_snapshot_during_churn() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let orig = vec![1u8; 8 * 1024];
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", &orig)?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    // Ten churn commits grow and rewrite the file while the reader stays open.
    for round in 0..10u32 {
        db.update(|tx2| {
            let b = tx2.bucket(b"b").unwrap();
            let mut v = vec![round as u8; 8 * 1024];
            v[0] = round as u8;
            b.put(b"k", &v)?;
            b.put(format!("x{round}").as_bytes(), &v)?;
            Ok(())
        })
        .unwrap();
    }
    // The pinned read tx still exports its own generation byte-for-byte.
    assert_eq!(tx.bucket(b"b").unwrap().get(b"k").unwrap(), orig.as_slice());
    let mut buf = Vec::new();
    tx.write_to(&mut buf).unwrap();
    tx.rollback().unwrap();
    let t2 = common::TempDb::new();
    std::fs::write(t2.path(), &buf).unwrap();
    let db2 = DB::open_with(t2.path(), opts()).unwrap();
    db2.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k").unwrap(), orig.as_slice());
        assert!(tx.bucket(b"b").unwrap().get(b"x0").is_none());
        Ok(())
    })
    .unwrap();
    // Once the reader closed, its pinned pages become reusable again.
    db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"k", b"small")?;
        Ok(())
    })
    .unwrap();
    assert!(db.stats().free_page_n + db.stats().pending_page_n > 0);
}

#[test]
fn mixed_bucket_lifecycle_and_record_writes_do_not_deadlock() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"data")?;
        let parent = tx.create_bucket(b"parent")?;
        tx.create_bucket(b"move-target")?;
        for i in 0..40 {
            parent.create_bucket(format!("existing-{i}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    std::thread::scope(|scope| -> Result<(), boltdb::Error> {
        let tx = db.begin_writable().unwrap();
        let tx = Arc::new(tx);
        let mut handles = Vec::new();
        for thread_id in 0..4 {
            let tx = tx.clone();
            handles.push(scope.spawn(move || -> Result<(), boltdb::Error> {
                for i in 0..80u32 {
                    let key = format!("t{thread_id}-k{i}");
                    tx.bucket(b"data")
                        .unwrap()
                        .put(key.as_bytes(), key.as_bytes())?;
                    tx.bucket(b"data").unwrap().delete(key.as_bytes())?;
                }
                Ok(())
            }));
        }
        for round in 0..40u32 {
            let name = format!("child-{round}");
            let child = format!("existing-{round}");
            tx.create_bucket(name.as_bytes())
                .unwrap_or_else(|e| panic!("create {name}: {e}"));
            tx.delete_bucket(name.as_bytes())
                .unwrap_or_else(|e| panic!("delete {name}: {e}"));
            let parent = tx.bucket(b"parent").unwrap();
            let target = tx.bucket(b"move-target").unwrap();
            assert!(tx.bucket(b"parent").is_some());
            assert!(tx.bucket(b"move-target").is_some());
            tx.move_bucket(child.as_bytes(), Some(&parent), Some(&target))
                .unwrap_or_else(|e| panic!("move {child} to target: {e}"));
        }
        for handle in handles {
            let _ = handle.join().expect("record-writer thread panicked");
        }
        drop(tx); // Dropping the last active writable handle rolls it back.
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        assert!(tx.bucket(b"data").unwrap().get(b"seed").is_none());
        assert!(
            tx.bucket(b"parent")
                .unwrap()
                .bucket(b"existing-0")
                .is_some()
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn shared_read_handles_allocate_without_race() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"values")?;
        for i in 0..128u32 {
            let key = format!("key-{i:03}");
            b.put(key.as_bytes(), format!("value-{i}").as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    std::thread::scope(|scope| {
        let tx = db.begin().unwrap();
        let tx = Arc::new(tx);
        let mut handles = Vec::new();
        for thread_id in 0..8 {
            let tx = tx.clone();
            handles.push(scope.spawn(move || {
                let bucket = tx.bucket(b"values").unwrap();
                for round in 0..25u32 {
                    let key = format!("key-{:03}", (thread_id + round) % 128);
                    assert!(bucket.get(key.as_bytes()).is_some());
                    bucket.for_each(|k, _| {
                        assert!(!k.is_empty());
                        Ok(())
                    })?;
                }
                Ok::<(), boltdb::Error>(())
            }));
        }
        for handle in handles {
            let _ = handle.join().expect("shared reader panicked");
        }
        drop(tx); // Dropping the last read handle releases its snapshot pin.
    });
}

#[test]
fn thirty_two_old_readers_do_not_block_remap_churn() {
    use std::sync::Arc;
    use std::time::Duration;

    let t = common::TempDb::new();
    let db = Arc::new(DB::open_with(t.path(), opts()).unwrap());
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"root", b"stable")?;
        Ok(())
    })
    .unwrap();

    let readers: Vec<_> = (0..32).map(|_| db.begin().unwrap()).collect();
    let (done, recv) = std::sync::mpsc::channel();
    let writer_db = db.clone();
    let writer = std::thread::spawn(move || {
        for round in 0..4u32 {
            writer_db
                .update(|tx| {
                    let value = vec![round as u8 + 1; 96 * 1024];
                    tx.bucket(b"b")
                        .unwrap()
                        .put(format!("growth-{round}").as_bytes(), value.as_slice())?;
                    Ok(())
                })
                .unwrap();
        }
        done.send(()).unwrap();
    });

    let completed = recv.recv_timeout(Duration::from_secs(10)).is_ok();
    writer.join().unwrap();
    assert!(completed, "32 old readers blocked remap churn");

    for (reader_id, reader) in readers.iter().enumerate() {
        let bucket = reader.bucket(b"b").unwrap();
        assert_eq!(bucket.get(b"root"), Some(b"stable".as_slice()));
        for round in 0..4u32 {
            assert!(
                bucket.get(format!("growth-{round}").as_bytes()).is_none(),
                "reader {reader_id} saw new generation"
            );
        }
    }
    drop(readers);
}

#[test]
fn writer_open_rejected_while_shared_read_locks_held() {
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"shared")?.put(b"seed", b"value")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }

    let p1 = path.clone();
    let first = thread::spawn(move || DB::open_with(p1, opts().read_only(true)));
    let p2 = path.clone();
    let second = thread::spawn(move || DB::open_with(p2, opts().read_only(true)));
    let ro1 = first.join().unwrap().expect("first read-only open");
    let ro2 = second.join().unwrap().expect("second read-only open");
    assert!(ro1.is_read_only());
    assert!(ro2.is_read_only());
    for reader in [&ro1, &ro2] {
        reader
            .view(|tx| {
                let bucket = tx.bucket(b"shared").ok_or(Error::BucketNotFound)?;
                assert_eq!(bucket.get(b"seed"), Some(b"value".as_slice()));
                Ok(())
            })
            .unwrap();
    }

    match DB::open_with(&path, opts().timeout(Duration::from_millis(50))) {
        Err(Error::Timeout) => {}
        Err(other) => panic!("expected Timeout while shared read locks are held, got {other}"),
        Ok(_) => panic!("writer open unexpectedly succeeded while shared read locks were held"),
    }

    drop(ro1);
    drop(ro2);

    let writer = DB::open_with(&path, opts().timeout(Duration::from_millis(250))).unwrap();
    writer
        .update(|tx| {
            tx.bucket(b"shared").unwrap().put(b"post", b"ok")?;
            Ok(())
        })
        .unwrap();
    writer.close().unwrap();

    let reopened = DB::open_with(&path, opts()).unwrap();
    reopened
        .view(|tx| {
            let bucket = tx.bucket(b"shared").unwrap();
            assert_eq!(bucket.get(b"seed"), Some(b"value".as_slice()));
            assert_eq!(bucket.get(b"post"), Some(b"ok".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[test]
fn concurrent_cursors_iterate_consistent_snapshots() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_no_sync(true);
    db.update(|tx| {
        let bucket = tx.create_bucket(b"records")?;
        for i in 0..256u32 {
            let key = format!("record-{i:03}");
            let value = format!("seed-{i}");
            bucket.put(key.as_bytes(), value.as_bytes())?;
        }
        Ok(())
    })
    .unwrap();

    let db = Arc::new(db);
    let barrier = Arc::new(std::sync::Barrier::new(17));
    let mut handles = Vec::new();
    for _ in 0..16 {
        let db = db.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            for _ in 0..4 {
                db.view(|tx| {
                    let bucket = tx.bucket(b"records").unwrap();
                    let cursor = bucket.cursor();
                    let mut forward = Vec::new();
                    let mut entry = cursor.first();
                    while let Some(current) = entry {
                        forward.push((
                            current.key().to_vec(),
                            current.value().expect("record value").to_vec(),
                        ));
                        entry = cursor.next();
                    }
                    assert!(
                        (256..=320).contains(&forward.len()),
                        "snapshot has unexpected size {}",
                        forward.len()
                    );
                    for (index, (key, value)) in forward.iter().enumerate().take(256) {
                        assert_eq!(key.as_slice(), format!("record-{index:03}").as_bytes());
                        assert_eq!(value.as_slice(), format!("seed-{index}").as_bytes());
                    }
                    for (index, (key, value)) in forward.iter().enumerate().skip(256) {
                        assert_eq!(key.as_slice(), format!("record-{index:03}").as_bytes());
                        assert_eq!(value.as_slice(), format!("new-{index}").as_bytes());
                    }

                    let last_key = forward.last().expect("non-empty snapshot").0.clone();
                    let reverse_cursor = bucket.cursor();
                    let mut reverse = Vec::new();
                    let mut entry = reverse_cursor.seek(&last_key);
                    while let Some(current) = entry {
                        reverse.push((
                            current.key().to_vec(),
                            current.value().expect("record value").to_vec(),
                        ));
                        entry = reverse_cursor.prev();
                    }
                    reverse.reverse();
                    assert_eq!(reverse, forward, "forward and reverse sweeps disagree");
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    let writer = {
        let db = db.clone();
        let barrier = barrier.clone();
        thread::spawn(move || {
            barrier.wait();
            for i in 256..320u32 {
                let key = format!("record-{i:03}");
                let value = format!("new-{i}");
                db.update(|tx| {
                    tx.bucket(b"records")
                        .unwrap()
                        .put(key.as_bytes(), value.as_bytes())?;
                    Ok(())
                })
                .unwrap();
            }
        })
    };
    for handle in handles {
        handle.join().unwrap();
    }
    writer.join().unwrap();

    db.view(|tx| {
        let bucket = tx.bucket(b"records").unwrap();
        assert_eq!(bucket.stats().key_n, 320);
        Ok(())
    })
    .unwrap();
}

#[test]
fn close_racing_in_flight_view_and_update() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();

    let reader = db.begin().unwrap();
    let writer = db.begin_writable().unwrap();
    writer
        .bucket(b"b")
        .unwrap()
        .put(b"uncommitted", b"x")
        .unwrap();
    assert_eq!(
        reader.bucket(b"b").unwrap().get(b"k"),
        Some(b"v".as_slice())
    );

    let closer = db.clone();
    let (done_tx, done_rx) = mpsc::channel();
    let close_handle = thread::spawn(move || {
        done_tx.send(closer.close()).unwrap();
    });
    while db.is_open() {
        thread::yield_now();
    }
    assert!(matches!(db.view(|_| Ok(())), Err(Error::DatabaseNotOpen)));
    assert!(matches!(db.update(|_| Ok(())), Err(Error::DatabaseNotOpen)));
    assert!(
        done_rx.recv_timeout(Duration::from_millis(100)).is_err(),
        "close completed before active transactions finished"
    );

    writer.rollback().unwrap();
    reader.rollback().unwrap();
    done_rx
        .recv_timeout(Duration::from_secs(2))
        .expect("close did not wake after active transactions ended")
        .unwrap();
    close_handle.join().unwrap();
    assert!(!db.is_open());

    let reopened = DB::open_with(t.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            assert_eq!(bucket.get(b"k"), Some(b"v".as_slice()));
            assert!(bucket.get(b"uncommitted").is_none());
            Ok(())
        })
        .unwrap();
}

#[test]
fn concurrent_close_from_multiple_clones() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();

    let barrier = Arc::new(std::sync::Barrier::new(2));
    let c1 = db.clone();
    let b1 = barrier.clone();
    let first = thread::spawn(move || {
        b1.wait();
        c1.close()
    });
    let c2 = db.clone();
    let b2 = barrier;
    let second = thread::spawn(move || {
        b2.wait();
        c2.close()
    });
    assert!(first.join().unwrap().is_ok());
    assert!(second.join().unwrap().is_ok());
    assert!(!db.is_open());
    assert!(matches!(db.view(|_| Ok(())), Err(Error::DatabaseNotOpen)));

    let reopened = DB::open_with(t.path(), opts().timeout(Duration::from_millis(250))).unwrap();
    reopened
        .view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[test]
fn failed_writer_racing_readers_preserves_last_committed_state() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_no_sync(true);
    db.update(|tx| {
        let bucket = tx.create_bucket(b"b")?;
        for i in 0..8u32 {
            bucket.put(format!("seed-{i}").as_bytes(), b"stable")?;
        }
        Ok(())
    })
    .unwrap();

    let db = Arc::new(db);
    let barrier = Arc::new(std::sync::Barrier::new(9));
    let mut handles = Vec::new();
    for _ in 0..8 {
        let db = db.clone();
        let barrier = barrier.clone();
        handles.push(thread::spawn(move || {
            barrier.wait();
            for _ in 0..40 {
                db.view(|tx| {
                    let bucket = tx.bucket(b"b").unwrap();
                    for i in 0..8u32 {
                        assert_eq!(
                            bucket.get(format!("seed-{i}").as_bytes()),
                            Some(b"stable".as_slice())
                        );
                    }
                    assert!(
                        bucket.get(b"leak").is_none(),
                        "failed writer leaked uncommitted state"
                    );
                    Ok(())
                })
                .unwrap();
            }
        }));
    }
    let writer = {
        let db = db.clone();
        let barrier = barrier.clone();
        thread::spawn(move || {
            barrier.wait();
            for _ in 0..40 {
                let result = db.update(|tx| {
                    tx.bucket(b"b").unwrap().put(b"leak", b"bad")?;
                    Err::<(), Error>(Error::Invalid)
                });
                assert!(matches!(result, Err(Error::Invalid)));
            }
        })
    };
    for handle in handles {
        handle.join().unwrap();
    }
    writer.join().unwrap();

    let db = Arc::try_unwrap(db).expect("all reader threads joined");
    db.close().unwrap();

    let reopened = DB::open_with(t.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            let bucket = tx.bucket(b"b").unwrap();
            for i in 0..8u32 {
                assert_eq!(
                    bucket.get(format!("seed-{i}").as_bytes()),
                    Some(b"stable".as_slice())
                );
            }
            assert!(bucket.get(b"leak").is_none());
            Ok(())
        })
        .unwrap();
}

#[test]
fn close_races_in_flight_view_update_batch() {
    for iteration in 0..8 {
        let t = common::TempDb::new();
        let db = DB::open_with(t.path(), opts().timeout(Duration::from_millis(50))).unwrap();
        db.set_no_sync(true);
        db.set_max_batch_size(8).unwrap();
        db.set_max_batch_delay(Duration::from_millis(1)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();

        let barrier = Arc::new(std::sync::Barrier::new(7));
        let (done_tx, done_rx) = mpsc::channel();
        let mut workers = Vec::new();
        for kind in ["view", "update", "batch"] {
            for _ in 0..2 {
                let db = db.clone();
                let barrier = barrier.clone();
                let done_tx = done_tx.clone();
                workers.push(thread::spawn(move || {
                    barrier.wait();
                    let mut completed = 0usize;
                    loop {
                        let result = match kind {
                            "view" => db.view(|tx| {
                                let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
                                assert!(bucket.get(b"k").is_some());
                                Ok(())
                            }),
                            "update" => db.update(|tx| {
                                let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
                                bucket.put(b"k", b"updated")?;
                                Ok(())
                            }),
                            _ => db.batch(|tx| {
                                let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
                                bucket.put(b"batched", b"1")?;
                                Ok(())
                            }),
                        };
                        match result {
                            Ok(()) => {
                                completed += 1;
                                assert!(completed < 1_000_000, "{kind} never observed close");
                            }
                            Err(Error::DatabaseNotOpen) => break,
                            Err(other) => panic!("{kind} returned {other:?} during close race"),
                        }
                    }
                    done_tx.send(kind).expect("report worker completion");
                }));
            }
        }
        drop(done_tx);

        barrier.wait();
        thread::sleep(Duration::from_millis(2));
        db.clone().close().expect("close during in-flight helpers");
        for _ in 0..6 {
            done_rx
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| {
                    panic!("worker did not finish after close (iteration {iteration})")
                });
        }
        for worker in workers {
            worker.join().expect("worker thread panicked");
        }

        assert!(!db.is_open(), "iteration {iteration}");
        assert!(matches!(db.view(|_| Ok(())), Err(Error::DatabaseNotOpen)));
        assert!(matches!(db.update(|_| Ok(())), Err(Error::DatabaseNotOpen)));
        assert!(matches!(db.batch(|_| Ok(())), Err(Error::DatabaseNotOpen)));

        let reopened = DB::open_with(t.path(), opts()).unwrap();
        reopened
            .view(|tx| {
                let bucket = tx.bucket(b"b").unwrap();
                let value = bucket.get(b"k").expect("seed key survives");
                assert!(
                    value == b"v" || value == b"updated",
                    "unexpected value: {value:?}"
                );
                if let Some(batched) = bucket.get(b"batched") {
                    assert_eq!(batched, b"1");
                }
                Ok(())
            })
            .unwrap();
    }
}
