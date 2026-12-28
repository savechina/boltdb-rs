//! Pinned db_test and db_whitebox_test cases, including private mapping state.
use super::{DB, Options};
use serde_json::{Value, json};
use std::{
    sync::{atomic::Ordering, mpsc},
    thread,
    time::Duration,
};

fn concurrent_open() -> Vec<usize> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    (0..30)
        .map(|_| {
            thread::scope(|s| {
                let workers: Vec<_> = (0..30)
                    .map(|_| s.spawn(|| DB::open_with(&path, Options::default()).unwrap().close()))
                    .collect();
                workers
                    .into_iter()
                    .map(|h| h.join().unwrap().unwrap())
                    .count()
            })
        })
        .collect()
}

fn pinned() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(
        dir.path().join("db"),
        Options::default().initial_mmap_size(1 << 30),
    )
    .unwrap();
    let reader = db.begin().unwrap();
    let (ready, started) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let writer = db.clone();
    let worker = thread::spawn(move || {
        let tx = writer.begin_writable().unwrap();
        tx.create_bucket(b"test")
            .unwrap()
            .put(b"foo", &vec![0; 1 << 27])
            .unwrap();
        ready.send(()).unwrap();
        done.send(tx.commit()).unwrap();
    });
    started.recv_timeout(Duration::from_secs(30)).unwrap();
    let result = finished.recv_timeout(Duration::from_secs(5));
    let isolated = reader.bucket(b"test").is_none();
    reader.rollback().unwrap();
    worker.join().unwrap();
    result.unwrap().unwrap();
    let mut size = 0;
    db.view(|tx| {
        size = tx.bucket(b"test").unwrap().get(b"foo").unwrap().len();
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    json!({"isolated":isolated,"size":size})
}

fn pending(write: bool) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(dir.path().join("db"), Options::default()).unwrap();
    let tx = if write {
        db.begin_writable()
    } else {
        db.begin()
    }
    .unwrap();
    let closer = db.clone();
    let (start, started) = mpsc::channel();
    let (done, finished) = mpsc::channel();
    let worker = thread::spawn(move || {
        start.send(()).unwrap();
        done.send(closer.close()).unwrap();
    });
    started.recv().unwrap();
    let early = finished.recv_timeout(Duration::from_millis(100));
    if write { tx.commit() } else { tx.rollback() }.unwrap();
    let premature = early.is_ok();
    early
        .or_else(|_| finished.recv_timeout(Duration::from_secs(5)))
        .unwrap()
        .unwrap();
    worker.join().unwrap();
    json!({"early":premature,"closed":!db.is_open()})
}

fn unmap() -> Value {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(dir.path().join("db"), Options::default()).unwrap();
    db.clone().close().unwrap();
    json!({"released":db.0.current_mapping.read().is_none(),"size":db.0.datasz.load(Ordering::Acquire)})
}

fn modes(query: bool) -> Vec<Value> {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    DB::open_with(&path, Options::default())
        .unwrap()
        .close()
        .unwrap();
    [(false, false), (true, true), (true, false)]
        .into_iter()
        .map(|(ro, preload)| {
            let db = DB::open_with(
                &path,
                Options::default().read_only(ro).pre_load_freelist(preload),
            )
            .unwrap();
            let observed = if query {
                let tx = if ro { db.begin() } else { db.begin_writable() }.unwrap();
                let status = match tx.page(0) {
                    Ok(Some(_)) => "ok",
                    Err(crate::Error::FreePagesNotLoaded) => "unloaded",
                    other => panic!("unexpected page result {other:?}"),
                };
                if ro { tx.rollback() } else { tx.commit() }.unwrap();
                json!(status)
            } else {
                json!(db.0.freelist.get().is_some())
            };
            db.close().unwrap();
            observed
        })
        .collect()
}

#[test]
fn paired() {
    let Some(path) = std::env::var_os("BOLTDB_LIFECYCLE_OUTPUT") else {
        assert_eq!(modes(true), [json!("ok"), json!("ok"), json!("unloaded")]);
        return;
    };
    let output = json!({
        "TestOpen_MultipleGoroutines":concurrent_open(),
        "TestDB_Open_InitialMmapSize":pinned(),
        "TestDB_Close_PendingTx_RW":pending(true),
        "TestDB_Close_PendingTx_RO":pending(false),
        "TestDBUnmap":unmap(),
        "TestOpenWithPreLoadFreelist":modes(false),
        "TestMethodPage":modes(true)
    });
    std::fs::write(path, serde_json::to_vec(&output).unwrap()).unwrap();
}
