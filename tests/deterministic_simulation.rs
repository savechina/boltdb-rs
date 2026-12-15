//! Deterministic simulation testing (DST) for transaction scheduling.
//!
//! Shuttle explores alternate interleavings of the explicit reader/writer
//! synchronization points. The database's own parking-lot critical sections
//! remain indivisible, as intended by the transaction lock-order contract.
//!
//! Every committed value is tagged with its generation and key, and a reader
//! holds its snapshot across a writer's publication. A reader must observe
//! exactly the generation it pinned, with the right key and payload: a torn
//! read, a reused page, or a snapshot unmmapped under the reader fails the tag
//! check. This is the DST analogue of bbtree's drop-flag values.
//!
//! After every scenario runs, [`Coverage`] fails the gate unless at least one
//! schedule reached each targeted transition (a file growing under a pinned
//! reader, multi-commit churn, distinct live snapshots, export, removal). A DST
//! run that only executes trivial schedules fails instead of passing silently.

use boltdb::{DB, Options};
use shuttle::sync::mpsc::channel;
use shuttle::thread;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

const BUCKET: &[u8] = b"b";
const KEY: &[u8] = b"k";
const ADDED_KEY: &[u8] = b"after";

/// The seed value stays small; writers size their value from the live file
/// length, so the commit always grows the mapping it targets.
const SEED_LEN: usize = 64;
const GROW_MARGIN: usize = 64 * 1024;
const SEED_BYTE: u8 = 7;
const NEW_BYTE: u8 = 9;
const CHURN_BYTE: u8 = 11;

fn options() -> Options {
    // DST targets publication ordering, not media flush latency.
    Options::default().no_sync(true)
}

/// A value that names its generation and key before its payload, so a read of
/// the wrong generation or of a different key's bytes is caught, not compared
/// as an opaque blob.
fn tag(generation: u64, key: &[u8], payload: &[u8]) -> Vec<u8> {
    let mut value = Vec::with_capacity(16 + key.len() + payload.len());
    value.extend_from_slice(&generation.to_le_bytes());
    value.extend_from_slice(&(key.len() as u64).to_le_bytes());
    value.extend_from_slice(key);
    value.extend_from_slice(payload);
    value
}

fn decode(value: &[u8]) -> Option<(u64, &[u8], &[u8])> {
    if value.len() < 16 {
        return None;
    }
    let generation = u64::from_le_bytes(value[0..8].try_into().ok()?);
    let key_len = u64::from_le_bytes(value[8..16].try_into().ok()?) as usize;
    let rest = value.get(16..)?;
    if rest.len() < key_len {
        return None;
    }
    Some((generation, &rest[..key_len], &rest[key_len..]))
}

/// A value larger than the file it is written to. The commit cannot fit it in
/// the current mapping, so it must grow and remap the file.
fn growing_payload(path: &Path, byte: u8) -> Vec<u8> {
    vec![byte; file_len(path) as usize + GROW_MARGIN]
}

/// Asserts the value is generation `generation` of `key`, byte for byte. A
/// failed tag is a stale snapshot, a reused page, or a torn read, not a
/// benign mismatch.
fn assert_tagged(value: &[u8], generation: u64, key: &[u8], payload: &[u8]) {
    let (actual_generation, actual_key, actual_payload) = decode(value).unwrap_or_else(|| {
        panic!(
            "value of {} bytes is not tagged (torn or reused read)",
            value.len()
        )
    });
    assert_eq!(
        actual_generation, generation,
        "reader observed generation {actual_generation}, expected {generation}: a pinned snapshot was not preserved across publication"
    );
    assert_eq!(actual_key, key, "value belongs to another key (torn read)");
    assert_eq!(
        actual_payload, payload,
        "value payload does not match its generation"
    );
}

/// Asserts the tag's generation and key when the payload belongs to a writer
/// that has not returned it yet.
fn assert_tagged_gen(value: &[u8], generation: u64, key: &[u8]) {
    let (actual_generation, actual_key, _) = decode(value).unwrap_or_else(|| {
        panic!(
            "value of {} bytes is not tagged (torn or reused read)",
            value.len()
        )
    });
    assert_eq!(
        actual_generation, generation,
        "reader observed generation {actual_generation}, expected {generation}: a pinned snapshot was not preserved across publication"
    );
    assert_eq!(actual_key, key, "value belongs to another key (torn read)");
}

fn file_len(path: &Path) -> u64 {
    std::fs::metadata(path)
        .map(|metadata| metadata.len())
        .unwrap_or(0)
}

fn open(dir: &tempfile::TempDir, name: &str) -> (PathBuf, Arc<DB>) {
    let path = dir.path().join(name);
    let db = DB::open_with(&path, options()).expect("open DST database");
    (path, Arc::new(db))
}

fn seed(db: &DB, payload: &[u8]) {
    db.update(|tx| {
        tx.create_bucket(BUCKET)?.put(KEY, &tag(0, KEY, payload))?;
        Ok(())
    })
    .expect("seed DST database");
}

fn read_tagged(db: &DB, generation: u64, key: &[u8], payload: &[u8]) {
    db.view(|tx| {
        let value = tx
            .bucket(BUCKET)
            .expect("view bucket")
            .get(key)
            .expect("committed value");
        assert_tagged(value, generation, key, payload);
        Ok(())
    })
    .expect("view DST database");
}

/// Counts the schedules that reached each targeted transition across all
/// scenario runs; `assert_all_reached` fails the gate if one never did.
#[derive(Default)]
struct Coverage {
    file_grew_under_pinned_reader: AtomicUsize,
    held_slice_across_remap: AtomicUsize,
    pinned_snapshot_after_remap: AtomicUsize,
    reader_after_publication: AtomicUsize,
    churn_preserved_snapshot: AtomicUsize,
    distinct_live_snapshots: AtomicUsize,
    exported_snapshot_consistent: AtomicUsize,
    removal_preserved_snapshot: AtomicUsize,
}

impl Coverage {
    fn hit(counter: &AtomicUsize) {
        counter.fetch_add(1, Ordering::Relaxed);
    }

    fn assert_all_reached(&self) {
        let targets: [(&str, &AtomicUsize); 8] = [
            (
                "a writer grew and remapped the file while a reader was pinned",
                &self.file_grew_under_pinned_reader,
            ),
            (
                "a held slice stayed valid across a remap",
                &self.held_slice_across_remap,
            ),
            (
                "a pinned snapshot survived publication",
                &self.pinned_snapshot_after_remap,
            ),
            (
                "a reader begun after publication saw the new generation",
                &self.reader_after_publication,
            ),
            (
                "a pinned snapshot survived multi-commit churn",
                &self.churn_preserved_snapshot,
            ),
            (
                "two readers held distinct live generations",
                &self.distinct_live_snapshots,
            ),
            (
                "an exported snapshot matched its pinned generation",
                &self.exported_snapshot_consistent,
            ),
            (
                "a pinned reader kept a key removed after its snapshot",
                &self.removal_preserved_snapshot,
            ),
        ];
        for (transition, counter) in targets {
            assert!(
                counter.load(Ordering::Relaxed) > 0,
                "DST coverage: no schedule reached: {transition}"
            );
        }
    }
}

/// A reader pins generation 0, then a writer commits a value larger than the
/// file so the commit must remap it. The pinned slice and the snapshot must
/// still read generation 0 after the remap.
fn scenario_pinned_reader_survives_remap(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (path, db) = open(&dir, "pinned.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);
    let len_before = file_len(&path);

    let (ready_tx, ready_rx) = channel::<()>();
    let (done_tx, done_rx) = channel::<()>();

    let reader_db = Arc::clone(&db);
    let reader_coverage = Arc::clone(&coverage);
    let reader_seed = seed_value.clone();
    let reader = thread::spawn(move || {
        let tx = reader_db.begin().expect("begin pinned reader");
        // `Bucket::get` returns a slice tied to the transaction, so it stays
        // valid only while the pinned mapping outlives the writer's commit.
        let held = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("seed value");
        assert_tagged(held, 0, KEY, &reader_seed);
        ready_tx.send(()).expect("signal pinned reader");
        done_rx.recv().expect("wait for publication");
        assert_tagged(held, 0, KEY, &reader_seed);
        Coverage::hit(&reader_coverage.held_slice_across_remap);
        let again = tx
            .bucket(BUCKET)
            .expect("pinned bucket")
            .get(KEY)
            .expect("pinned value");
        assert_tagged(again, 0, KEY, &reader_seed);
        Coverage::hit(&reader_coverage.pinned_snapshot_after_remap);
        tx.rollback().expect("rollback pinned reader");
    });

    let writer_db = Arc::clone(&db);
    let writer_coverage = Arc::clone(&coverage);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        ready_rx.recv().expect("wait for pinned reader");
        let payload = growing_payload(&writer_path, NEW_BYTE);
        writer_db
            .update(|tx| {
                let bucket = tx.bucket(BUCKET).expect("writer bucket");
                bucket.put(KEY, &tag(1, KEY, &payload))?;
                bucket.put(ADDED_KEY, b"commit")?;
                Ok(())
            })
            .expect("commit while reader is pinned");
        let after = file_len(&writer_path);
        assert!(
            after > len_before,
            "a value larger than the file did not grow it: {len_before} -> {after}"
        );
        Coverage::hit(&writer_coverage.file_grew_under_pinned_reader);
        done_tx.send(()).expect("signal publication");
        payload
    });

    reader.join().expect("reader DST schedule");
    let payload = writer.join().expect("writer DST schedule");

    read_tagged(&db, 1, KEY, &payload);
    (*db).clone().close().expect("close DST database");
}

/// A reader begins only after the writer published generation 1, so it must
/// observe the published generation and the key the writer added.
fn scenario_reader_after_publication(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (path, db) = open(&dir, "after.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);

    let (done_tx, done_rx) = channel::<()>();

    let writer_db = Arc::clone(&db);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        let payload = growing_payload(&writer_path, NEW_BYTE);
        writer_db
            .update(|tx| {
                let bucket = tx.bucket(BUCKET).expect("writer bucket");
                bucket.put(KEY, &tag(1, KEY, &payload))?;
                bucket.put(ADDED_KEY, b"commit")?;
                Ok(())
            })
            .expect("publish generation 1");
        done_tx.send(()).expect("signal publication");
        payload
    });

    let reader_db = Arc::clone(&db);
    let reader_coverage = Arc::clone(&coverage);
    let reader = thread::spawn(move || {
        done_rx.recv().expect("wait for publication");
        let tx = reader_db.begin().expect("begin reader after publication");
        let bucket = tx.bucket(BUCKET).expect("reader bucket");
        assert_tagged_gen(bucket.get(KEY).expect("published value"), 1, KEY);
        assert_eq!(bucket.get(ADDED_KEY), Some(b"commit".as_slice()));
        Coverage::hit(&reader_coverage.reader_after_publication);
        tx.rollback().expect("rollback reader");
    });

    reader.join().expect("reader DST schedule");
    let payload = writer.join().expect("writer DST schedule");

    read_tagged(&db, 1, KEY, &payload);
    (*db).clone().close().expect("close DST database");
}

/// A reader pins generation 0 while the writer commits twice, each value larger
/// than the file so both commits remap it. The pinned snapshot must stay at
/// generation 0 through both remaps.
fn scenario_churn_preserves_pinned_snapshot(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (path, db) = open(&dir, "churn.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);
    let len_before = file_len(&path);

    let (ready_tx, ready_rx) = channel::<()>();
    let (done_tx, done_rx) = channel::<()>();

    let reader_db = Arc::clone(&db);
    let reader_coverage = Arc::clone(&coverage);
    let reader_seed = seed_value.clone();
    let reader = thread::spawn(move || {
        let tx = reader_db.begin().expect("begin pinned reader");
        let held = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("seed value");
        assert_tagged(held, 0, KEY, &reader_seed);
        ready_tx.send(()).expect("signal pinned reader");
        done_rx.recv().expect("wait for churn");
        assert_tagged(held, 0, KEY, &reader_seed);
        let again = tx
            .bucket(BUCKET)
            .expect("pinned bucket")
            .get(KEY)
            .expect("pinned value");
        assert_tagged(again, 0, KEY, &reader_seed);
        Coverage::hit(&reader_coverage.churn_preserved_snapshot);
        tx.rollback().expect("rollback pinned reader");
    });

    let writer_db = Arc::clone(&db);
    let writer_coverage = Arc::clone(&coverage);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        ready_rx.recv().expect("wait for pinned reader");
        let first = growing_payload(&writer_path, NEW_BYTE);
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("writer bucket")
                    .put(KEY, &tag(1, KEY, &first))?;
                Ok(())
            })
            .expect("first churn commit");
        let second = growing_payload(&writer_path, CHURN_BYTE);
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("writer bucket")
                    .put(KEY, &tag(2, KEY, &second))?;
                Ok(())
            })
            .expect("second churn commit");
        assert!(
            file_len(&writer_path) > len_before,
            "churn did not grow the file: {len_before} -> {}",
            file_len(&writer_path)
        );
        Coverage::hit(&writer_coverage.file_grew_under_pinned_reader);
        done_tx.send(()).expect("signal churn complete");
        second
    });

    reader.join().expect("reader DST schedule");
    let payload = writer.join().expect("writer DST schedule");

    read_tagged(&db, 2, KEY, &payload);
    (*db).clone().close().expect("close DST database");
}

/// Two readers pin different live generations while the writer keeps
/// committing: the first must stay at generation 0 and the second at
/// generation 1.
fn scenario_distinct_live_snapshots(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (path, db) = open(&dir, "distinct.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);

    let (first_ready_tx, first_ready_rx) = channel::<()>();
    let (second_go_tx, second_go_rx) = channel::<()>();
    let (second_ready_tx, second_ready_rx) = channel::<()>();
    let (first_done_tx, first_done_rx) = channel::<()>();
    let (second_done_tx, second_done_rx) = channel::<()>();

    let first_db = Arc::clone(&db);
    let first_seed = seed_value.clone();
    let first = thread::spawn(move || {
        let tx = first_db.begin().expect("first reader begin");
        let held = tx
            .bucket(BUCKET)
            .expect("first bucket")
            .get(KEY)
            .expect("seed value");
        assert_tagged(held, 0, KEY, &first_seed);
        first_ready_tx.send(()).expect("first reader ready");
        first_done_rx.recv().expect("wait for second commit");
        assert_tagged(held, 0, KEY, &first_seed);
        assert_tagged(
            tx.bucket(BUCKET)
                .expect("first bucket")
                .get(KEY)
                .expect("pinned value"),
            0,
            KEY,
            &first_seed,
        );
        tx.rollback().expect("first rollback");
    });

    let second_db = Arc::clone(&db);
    let second = thread::spawn(move || {
        second_go_rx.recv().expect("wait for first commit");
        let tx = second_db.begin().expect("second reader begin");
        assert_tagged_gen(
            tx.bucket(BUCKET)
                .expect("second bucket")
                .get(KEY)
                .expect("first committed value"),
            1,
            KEY,
        );
        second_ready_tx.send(()).expect("second reader ready");
        second_done_rx.recv().expect("wait for second commit");
        assert_tagged_gen(
            tx.bucket(BUCKET)
                .expect("second bucket")
                .get(KEY)
                .expect("pinned value"),
            1,
            KEY,
        );
        tx.rollback().expect("second rollback");
    });

    let writer_db = Arc::clone(&db);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        first_ready_rx.recv().expect("wait for first reader");
        let first = growing_payload(&writer_path, NEW_BYTE);
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("writer bucket")
                    .put(KEY, &tag(1, KEY, &first))?;
                Ok(())
            })
            .expect("publish generation 1");
        second_go_tx.send(()).expect("signal generation 1");
        second_ready_rx.recv().expect("wait for second reader");
        let second = growing_payload(&writer_path, CHURN_BYTE);
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("writer bucket")
                    .put(KEY, &tag(2, KEY, &second))?;
                Ok(())
            })
            .expect("publish generation 2");
        first_done_tx.send(()).expect("signal generation 2");
        second_done_tx.send(()).expect("signal generation 2");
        second
    });

    first.join().expect("first reader DST schedule");
    second.join().expect("second reader DST schedule");
    let payload = writer.join().expect("writer DST schedule");

    Coverage::hit(&coverage.distinct_live_snapshots);
    read_tagged(&db, 2, KEY, &payload);
    (*db).clone().close().expect("close DST database");
}

/// A pinned reader exports its snapshot with `copy_file` after the writer
/// remapped the file; the export must be the pinned generation, without the
/// key the writer added.
fn scenario_snapshot_export_under_remap(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (path, db) = open(&dir, "export.db");
    let export_path = dir.path().join("exported.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);

    let (ready_tx, ready_rx) = channel::<()>();
    let (done_tx, done_rx) = channel::<()>();

    let reader_db = Arc::clone(&db);
    let reader_export = export_path.clone();
    let reader = thread::spawn(move || {
        let tx = reader_db.begin().expect("begin pinned reader");
        ready_tx.send(()).expect("signal pinned reader");
        done_rx.recv().expect("wait for publication");
        tx.copy_file(&reader_export)
            .expect("export pinned snapshot");
        tx.rollback().expect("rollback pinned reader");
    });

    let writer_db = Arc::clone(&db);
    let writer_path = path.clone();
    let writer = thread::spawn(move || {
        ready_rx.recv().expect("wait for pinned reader");
        let payload = growing_payload(&writer_path, NEW_BYTE);
        writer_db
            .update(|tx| {
                let bucket = tx.bucket(BUCKET).expect("writer bucket");
                bucket.put(KEY, &tag(1, KEY, &payload))?;
                bucket.put(ADDED_KEY, b"commit")?;
                Ok(())
            })
            .expect("commit while reader is pinned");
        done_tx.send(()).expect("signal publication");
        payload
    });

    reader.join().expect("reader DST schedule");
    let payload = writer.join().expect("writer DST schedule");

    let exported = DB::open_with(&export_path, Options::default()).expect("open exported snapshot");
    exported
        .view(|tx| {
            let bucket = tx.bucket(BUCKET).expect("exported bucket");
            assert_tagged(
                bucket.get(KEY).expect("exported value"),
                0,
                KEY,
                &seed_value,
            );
            assert_eq!(
                bucket.get(ADDED_KEY),
                None,
                "exported snapshot contains a key committed after the pin"
            );
            Ok(())
        })
        .expect("view exported snapshot");
    Coverage::hit(&coverage.exported_snapshot_consistent);
    exported.close().expect("close exported snapshot");

    read_tagged(&db, 1, KEY, &payload);
    (*db).clone().close().expect("close DST database");
}

/// A reader pins generation 0, then the writer removes the key. The pinned
/// reader must keep generation 0; a reader begun after the commit sees no key.
fn scenario_removal_preserves_pinned_snapshot(coverage: Arc<Coverage>) {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (_path, db) = open(&dir, "removal.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);

    let (ready_tx, ready_rx) = channel::<()>();
    let (done_tx, done_rx) = channel::<()>();

    let reader_db = Arc::clone(&db);
    let reader_coverage = Arc::clone(&coverage);
    let reader_seed = seed_value.clone();
    let reader = thread::spawn(move || {
        let tx = reader_db.begin().expect("begin pinned reader");
        let held = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("seed value");
        assert_tagged(held, 0, KEY, &reader_seed);
        ready_tx.send(()).expect("signal pinned reader");
        done_rx.recv().expect("wait for removal");
        assert_tagged(held, 0, KEY, &reader_seed);
        let again = tx
            .bucket(BUCKET)
            .expect("pinned bucket")
            .get(KEY)
            .expect("pinned value");
        assert_tagged(again, 0, KEY, &reader_seed);
        Coverage::hit(&reader_coverage.removal_preserved_snapshot);
        tx.rollback().expect("rollback pinned reader");
    });

    let writer_db = Arc::clone(&db);
    let writer = thread::spawn(move || {
        ready_rx.recv().expect("wait for pinned reader");
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET).expect("writer bucket").delete(KEY)?;
                Ok(())
            })
            .expect("remove while reader is pinned");
        done_tx.send(()).expect("signal removal");
    });

    reader.join().expect("reader DST schedule");
    writer.join().expect("writer DST schedule");

    db.view(|tx| {
        assert_eq!(
            tx.bucket(BUCKET).expect("view bucket").get(KEY),
            None,
            "a reader begun after the commit must not see the removed key"
        );
        Ok(())
    })
    .expect("view after removal");
    (*db).clone().close().expect("close DST database");
}

fn scenario_reader_pin_is_atomic_with_snapshot_under_writer_release() {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (_, db) = open(&dir, "reader_pin.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);

    let (reader_ready_tx, reader_ready_rx) = channel::<()>();
    let (writer_done_tx, writer_done_rx) = channel::<()>();
    let (second_writer_tx, second_writer_rx) = channel::<()>();

    let reader_db = Arc::clone(&db);
    let reader_value = seed_value.clone();
    let reader = thread::spawn(move || {
        let tx = reader_db.begin().expect("begin reader");
        let value = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("seed value")
            .to_vec();
        assert_tagged(&value, 0, KEY, &reader_value);
        reader_ready_tx.send(()).expect("signal reader pin");
        second_writer_rx.recv().expect("wait for second writer");
        let again = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("pinned value");
        assert_tagged(again, 0, KEY, &reader_value);
        tx.rollback().expect("rollback reader");
    });

    let writer_db = Arc::clone(&db);
    let writer = thread::spawn(move || {
        reader_ready_rx.recv().expect("wait for reader pin");
        writer_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("writer bucket")
                    .put(KEY, &tag(1, KEY, &[NEW_BYTE; SEED_LEN]))?;
                Ok(())
            })
            .expect("first writer commit");
        let second = writer_db.begin_writable().expect("second writer begin");
        second
            .rollback()
            .expect("second writer releases pending pages");
        writer_done_tx.send(()).expect("signal first writer done");
    });

    writer_done_rx.recv().expect("wait for writer");
    let second_db = Arc::clone(&db);
    let second = thread::spawn(move || {
        second_db
            .update(|tx| {
                tx.bucket(BUCKET)
                    .expect("second writer bucket")
                    .put(KEY, &tag(2, KEY, &[CHURN_BYTE; SEED_LEN]))?;
                Ok(())
            })
            .expect("second writer commit");
    });
    second_writer_tx.send(()).expect("release reader");
    reader.join().expect("reader schedule");
    writer.join().expect("writer schedule");
    second.join().expect("second writer schedule");
    db.view(|tx| {
        assert_tagged(
            tx.bucket(BUCKET)
                .expect("final bucket")
                .get(KEY)
                .expect("final value"),
            2,
            KEY,
            &[CHURN_BYTE; SEED_LEN],
        );
        Ok(())
    })
    .expect("final view");
    (*db).clone().close().expect("close DST database");
}

/// Two committed generations plus a concurrent reader-begin and writer
/// pending-page release: the reader must still observe a consistent tagged
/// record while the writer releases and reuses pages.
fn scenario_pending_release_cannot_pass_an_unpinned_snapshot() {
    let dir = tempfile::tempdir().expect("create DST directory");
    let (_, db) = open(&dir, "pending_release_pin.db");
    let seed_value = vec![SEED_BYTE; SEED_LEN];
    seed(&db, &seed_value);
    db.update(|tx| {
        tx.bucket(BUCKET)
            .expect("writer bucket")
            .put(KEY, &tag(1, KEY, &[NEW_BYTE; SEED_LEN]))?;
        Ok(())
    })
    .expect("second committed generation");

    let (start_reader_tx, start_reader_rx) = channel::<()>();
    let (start_writer_tx, start_writer_rx) = channel::<()>();
    let reader_db = Arc::clone(&db);
    let reader = thread::spawn(move || {
        start_reader_rx.recv().expect("start reader");
        let tx = reader_db.begin().expect("reader begin");
        let value = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("reader value");
        let (generation, key, payload) = decode(value).expect("reader value is tagged");
        assert_eq!(key, KEY, "reader observed another key");
        assert_eq!(payload.len(), SEED_LEN, "reader observed a torn payload");
        assert!(
            generation == 0 || generation == 1,
            "unexpected generation {generation}"
        );
        tx.rollback().expect("rollback reader");
    });
    let writer_db = Arc::clone(&db);
    let writer = thread::spawn(move || {
        start_writer_rx.recv().expect("start writer");
        let tx = writer_db
            .begin_writable()
            .expect("writer begin releases pending");
        tx.rollback().expect("rollback writable");
        let tx = writer_db.begin_writable().expect("second writer begin");
        tx.bucket(BUCKET)
            .expect("writer bucket")
            .put(ADDED_KEY, b"reallocated")
            .expect("write after release");
        tx.commit().expect("writer commit");
    });
    start_reader_tx.send(()).expect("start reader");
    start_writer_tx.send(()).expect("start writer");
    reader.join().expect("reader schedule");
    writer.join().expect("writer schedule");
    db.view(|tx| {
        assert_tagged(
            tx.bucket(BUCKET)
                .expect("final bucket")
                .get(KEY)
                .expect("final key"),
            1,
            KEY,
            &[NEW_BYTE; SEED_LEN],
        );
        Ok(())
    })
    .expect("final view");
    (*db).clone().close().expect("close DST database");
}

#[test]
fn reader_pin_is_atomic_with_snapshot_under_writer_release() {
    shuttle::check_random(
        scenario_reader_pin_is_atomic_with_snapshot_under_writer_release,
        128,
    );
    shuttle::check_random(
        scenario_pending_release_cannot_pass_an_unpinned_snapshot,
        128,
    );
}

#[test]
fn pending_release_waits_for_an_in_flight_reader_begin() {
    let dir = tempfile::tempdir().expect("create park directory");
    let db_path = dir.path().join("park.db");
    {
        let db = DB::open_with(&db_path, Options::default().page_size(1024)).expect("seed open");
        seed(&db, &[SEED_BYTE; SEED_LEN]);
    }
    let release = dir.path().join("release");
    let status = std::process::Command::new(std::env::current_exe().expect("test executable"))
        .args(["--exact", "pending_release_waits_child", "--nocapture"])
        .env("BOLTDB_PARK_DB", &db_path)
        .env("BOLTDB_TEST_PARK_BEGIN_READ", "before_pin")
        .env("BOLTDB_TEST_PARK_BEGIN_READ_RELEASE", &release)
        .status()
        .expect("spawn park child");
    assert!(
        status.success(),
        "pending release child failed with status {status}"
    );
}

#[test]
fn pending_release_waits_child() {
    let Ok(db_path) = std::env::var("BOLTDB_PARK_DB") else {
        return;
    };
    let release = std::env::var("BOLTDB_TEST_PARK_BEGIN_READ_RELEASE")
        .expect("child requires release file path");
    let db = Arc::new(
        DB::open_with(&db_path, Options::default().page_size(1024)).expect("child open db"),
    );
    let reader_db = Arc::clone(&db);
    let reader = std::thread::spawn(move || {
        let tx = reader_db.begin().expect("reader begin while parked");
        let value = tx
            .bucket(BUCKET)
            .expect("reader bucket")
            .get(KEY)
            .expect("reader value")
            .to_vec();
        assert_eq!(value.len(), 16 + KEY.len() + SEED_LEN);
        tx.rollback().expect("reader rollback");
    });
    // Let the reader reach the deterministic park point before starting the
    // writer begin that would otherwise release its snapshot pages.
    std::thread::sleep(std::time::Duration::from_millis(150));
    let writer_db = Arc::clone(&db);
    let (done_tx, done_rx) = std::sync::mpsc::channel();
    let writer = std::thread::spawn(move || {
        let result = writer_db.begin_writable();
        let ok = result.is_ok();
        if let Ok(tx) = result {
            tx.rollback().expect("writer rollback");
        }
        done_tx.send(ok).expect("send writer begin result");
    });
    match done_rx.recv_timeout(std::time::Duration::from_secs(2)) {
        Ok(_) => panic!("writer begin completed while the reader was unpinned"),
        Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {}
        Err(error) => panic!("writer watchdog channel failed: {error}"),
    }
    std::fs::write(&release, b"release").expect("create release file");
    reader.join().expect("reader thread");
    let ok = done_rx
        .recv_timeout(std::time::Duration::from_secs(2))
        .expect("writer begin completes after release");
    assert!(ok, "writer begin must succeed after the reader pins");
    writer.join().expect("writer thread");
}

#[test]
fn dst_reader_snapshot_survives_random_writer_schedules() {
    // A compact inline gate gives every cargo-test invocation broad coverage;
    // the release DST command expands this to thousands of schedules. The
    // budget is split across scenarios and the random and PCT schedulers, so the
    // total schedule count stays what `DST_ITERATIONS` names.
    let total_iterations = std::env::var("DST_ITERATIONS")
        .ok()
        .and_then(|value| value.parse::<usize>().ok())
        .unwrap_or(512);

    let scenarios: [fn(Arc<Coverage>); 6] = [
        scenario_pinned_reader_survives_remap,
        scenario_reader_after_publication,
        scenario_churn_preserves_pinned_snapshot,
        scenario_distinct_live_snapshots,
        scenario_snapshot_export_under_remap,
        scenario_removal_preserves_pinned_snapshot,
    ];
    let per_scheduler = (total_iterations / (scenarios.len() * 2)).max(8);

    let coverage = Arc::new(Coverage::default());
    for scenario in scenarios {
        let random_coverage = Arc::clone(&coverage);
        shuttle::check_random(
            move || scenario(Arc::clone(&random_coverage)),
            per_scheduler,
        );
        let pct_coverage = Arc::clone(&coverage);
        shuttle::check_pct(
            move || scenario(Arc::clone(&pct_coverage)),
            per_scheduler,
            3,
        );
    }
    coverage.assert_all_reached();
}
