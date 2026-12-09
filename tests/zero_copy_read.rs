//! Default snapshot-read and writer-remap independence boundaries (T135-T137).

use std::sync::Arc;
use std::time::Duration;

use boltdb::{DB, Error, Options};

#[test]
fn read_tx_pins_mapping_for_zero_copy_lifetime() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("zero-copy.db");
    let db = Arc::new(DB::open_with(&path, Options::default().page_size(4096)).unwrap());
    db.update(|tx| {
        let b = tx.create_bucket(b"pinned")?;
        b.put(b"stable", b"value")?;
        Ok(())
    })
    .unwrap();

    let reader = db.begin().unwrap();
    let bucket = reader.bucket(b"pinned").unwrap();
    let stable = bucket.get(b"stable").map(|value| value.to_vec());
    let cursor = bucket.cursor();
    let first = cursor.first().map(|entry| {
        (
            entry.key().to_vec(),
            entry.value().map(|value| value.to_vec()),
        )
    });
    drop(cursor);
    drop(bucket);

    let writer_db = db.clone();
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        writer_db
            .update(|tx| {
                tx.bucket(b"pinned")
                    .unwrap()
                    .put(b"growth", vec![b'x'; 2 * 1024 * 1024].as_slice())?;
                Ok(())
            })
            .unwrap();
        done_tx.send(()).unwrap();
    });
    let writer_finished = done_rx.recv_timeout(Duration::from_secs(5)).is_ok();
    writer.join().unwrap();
    assert!(
        writer_finished,
        "old reader must not block writer remap (FR-043)"
    );

    let bucket = reader.bucket(b"pinned").unwrap();
    assert_eq!(stable.as_deref(), Some(b"value".as_slice()));
    let replay = bucket.get(b"stable").map(|value| value.to_vec());
    assert_eq!(replay.as_deref(), Some(b"value".as_slice()));
    assert!(bucket.get(b"growth").is_none());
    let cursor = bucket.cursor();
    let replay_first = cursor.first().map(|entry| {
        (
            entry.key().to_vec(),
            entry.value().map(|value| value.to_vec()),
        )
    });
    assert_eq!(first, replay_first);
    assert!(cursor.next().is_none());
}

#[test]
fn failed_commit_preserves_last_committed_reader_snapshot() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("failed-commit.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"committed", b"old")?;
        Ok(())
    })
    .unwrap();

    let committed_txid = db.begin().unwrap().id();
    let free_pages = db.stats().free_page_n;
    let old_reader = db.begin().unwrap();
    let mut old_export = Vec::new();
    old_reader.write_to(&mut old_export).unwrap();

    let result = db.update(|tx| {
        tx.bucket(b"b")
            .unwrap()
            .put(b"growth", vec![b'x'; 2 * 1024 * 1024].as_slice())?;
        Err(Error::Invalid)
    });
    assert!(matches!(result, Err(Error::Invalid)));

    assert_eq!(db.begin().unwrap().id(), committed_txid);
    assert_eq!(db.stats().free_page_n, free_pages);
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert_eq!(b.get(b"committed"), Some(b"old".as_slice()));
        assert_eq!(b.get(b"growth"), None);
        Ok(())
    })
    .unwrap();

    let mut current_export = Vec::new();
    db.begin().unwrap().write_to(&mut current_export).unwrap();
    assert_eq!(current_export, old_export);
    let mut reader_export = Vec::new();
    old_reader.write_to(&mut reader_export).unwrap();
    assert_eq!(reader_export, old_export);
    old_reader.rollback().unwrap();
}

#[test]
fn old_read_snapshot_survives_multiple_remaps_and_exports_itself() {
    let dir = tempfile::tempdir().unwrap();
    let db = Arc::new(
        DB::open_with(
            dir.path().join("multi.db"),
            Options::default().page_size(4096),
        )
        .unwrap(),
    );
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"old", b"zero")?;
        Ok(())
    })
    .unwrap();

    let reader = db.begin().unwrap();
    let expected = reader.bucket(b"b").unwrap().get(b"old").unwrap().to_vec();

    for round in 0..3u32 {
        let writer_db = db.clone();
        let (done, recv) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            writer_db
                .update(|tx| {
                    tx.bucket(b"b").unwrap().put(
                        format!("new-{round}").as_bytes(),
                        vec![round as u8; 128 * 1024].as_slice(),
                    )?;
                    Ok(())
                })
                .unwrap();
            done.send(()).unwrap();
        })
        .join()
        .unwrap();
        recv.recv_timeout(Duration::from_secs(5))
            .expect("writer blocked by old reader");
    }

    assert_eq!(
        reader.bucket(b"b").unwrap().get(b"old"),
        Some(expected.as_slice())
    );
    for round in 0..3u32 {
        assert!(
            reader
                .bucket(b"b")
                .unwrap()
                .get(format!("new-{round}").as_bytes())
                .is_none()
        );
    }

    let mut exported = Vec::new();
    reader.write_to(&mut exported).unwrap();
    std::fs::write(dir.path().join("exported.db"), &exported).unwrap();
    reader.rollback().unwrap();
    let reopened = DB::open_with(dir.path().join("exported.db"), Options::default()).unwrap();
    reopened
        .view(|tx| {
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"old"),
                Some(b"zero".as_slice())
            );
            Ok(())
        })
        .unwrap();
}

#[test]
fn mapped_cursor_makes_no_per_record_allocation_after_setup() {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("allocation.db"),
        Options::default().page_size(1024),
    )
    .unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..100u32 {
            b.put(
                format!("key-{index:03}").as_bytes(),
                vec![9_u8; 32].as_slice(),
            )?;
        }
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let cursor = tx.bucket(b"b").unwrap().cursor();

        // Point-lookup setup includes mapping stack construction and binary
        // search. Only subsequent record visits are counted.
        let point = cursor.seek(b"key-005").unwrap();
        assert_eq!(point.key(), b"key-005");
        assert_eq!(point.value(), Some(&[9_u8; 32][..]));
        let mut visited = 0usize;
        let allocation_info = allocation_counter::measure(|| {
            while cursor.next().is_some() {
                visited += 1;
            }
        });
        assert_eq!(visited, 94);
        assert_eq!(
            allocation_info.count_total, 0,
            "mapped next must not allocate or copy a record"
        );

        // Reverse traversal exercises a different branch path after setup.
        assert_eq!(cursor.last().unwrap().key(), b"key-099");
        let mut visited = 0usize;
        let allocation_info = allocation_counter::measure(|| {
            while cursor.prev().is_some() {
                visited += 1;
            }
        });
        assert_eq!(visited, 99);
        assert_eq!(
            allocation_info.count_total, 0,
            "mapped prev must not allocate or copy a record"
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn mapped_point_get_makes_no_per_record_allocation_after_warmup() {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("point-get-allocation.db"),
        Options::default().page_size(1024),
    )
    .unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for index in 0..128u32 {
            b.put(
                format!("key-{index:03}").as_bytes(),
                vec![index as u8; 48].as_slice(),
            )?;
        }
        b.create_bucket(b"nested")?
            .put(b"nested-key", b"nested-value")?;
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let nested = b.bucket(b"nested").unwrap();
        // Warm any one-time mapping/metadata setup.
        assert_eq!(b.get(b"key-005"), Some(&[5_u8; 48][..]));
        assert_eq!(nested.get(b"nested-key"), Some(b"nested-value".as_slice()));

        let keys: Vec<String> = (0..128u32).map(|index| format!("key-{index:03}")).collect();
        let allocation_info = allocation_counter::measure(|| {
            for (index, key) in keys.iter().enumerate() {
                assert_eq!(
                    b.get(key.as_bytes()),
                    Some(&[index as u8; 48][..]),
                    "point lookup changed value"
                );
            }
            assert_eq!(nested.get(b"nested-key"), Some(b"nested-value".as_slice()));
        });
        assert_eq!(
            allocation_info.count_total, 0,
            "mapped point get must not clone/copy record bytes"
        );
        Ok(())
    })
    .unwrap();
}
