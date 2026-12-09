//! Performance baseline (T065). Run with `cargo bench`. Established only after
//! correctness/recovery/compatibility gates pass (FR-025/SC-011).
use boltdb::{DB, Options};
use criterion::{BenchmarkId, Criterion, criterion_group, criterion_main};

fn seeded_db(count: u32) -> (tempfile::TempDir, DB) {
    let dir = tempfile::tempdir().unwrap();
    let db = DB::open_with(dir.path().join("bench.db"), Options::default()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b").unwrap();
        for key in 0..count {
            tx.bucket(b"b")
                .unwrap()
                .put(format!("{key:08}").as_bytes(), vec![7_u8; 96].as_slice())
                .unwrap();
        }
        Ok(())
    })
    .unwrap();
    (dir, db)
}

fn bench_engine(c: &mut Criterion) {
    let (_dir, db) = seeded_db(1_000);
    let mut i = 0u64;
    c.bench_function("view_get", |b| {
        b.iter(|| {
            db.view(|tx| {
                let _ = tx.bucket(b"b").unwrap().get(b"k1");
                Ok(())
            })
            .unwrap();
        })
    });
    c.bench_function("point_get", |b| {
        b.iter(|| {
            db.view(|tx| {
                let _ = tx.bucket(b"b").unwrap().get(b"00000042");
                Ok(())
            })
            .unwrap();
        })
    });
    c.bench_function("ordered_range_scan", |b| {
        b.iter(|| {
            db.view(|tx| {
                let cursor = tx.bucket(b"b").unwrap().cursor();
                let mut count = 0_u32;
                let mut entry = cursor.first();
                while entry.is_some() {
                    count += 1;
                    entry = cursor.next();
                }
                criterion::black_box(count);
                Ok(())
            })
            .unwrap();
        })
    });
    let mut commit = c.benchmark_group("update_commit");
    commit.sample_size(10);
    commit.bench_with_input(BenchmarkId::from_parameter(8_u32), &8_u32, |b, &updates| {
        b.iter(|| {
            db.update(|tx| {
                let bucket = tx.bucket(b"b").unwrap();
                for offset in 0..updates {
                    let key = format!("{offset:08}");
                    bucket.put(key.as_bytes(), criterion::black_box(b"updated"))?;
                }
                Ok(())
            })
            .unwrap();
        })
    });
    commit.finish();

    let mut remap = c.benchmark_group("remap_churn");
    remap.sample_size(10);
    remap.bench_function("growth_remap", |b| {
        b.iter(|| {
            i += 1;
            let key = format!("growth-{i:08}");
            db.update(|tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(key.as_bytes(), vec![b'r'; 64 * 1024].as_slice())?;
                Ok(())
            })
            .unwrap();
        })
    });
    remap.finish();

    let mut churn = c.benchmark_group("reader_writer_churn");
    churn.sample_size(10);
    churn.bench_function("32_readers_one_writer", |b| {
        b.iter(|| {
            let db = db.clone();
            let mut readers = Vec::with_capacity(32);
            let (ready_tx, ready_rx) = std::sync::mpsc::channel();
            for _ in 0..32 {
                let db = db.clone();
                let ready_tx = ready_tx.clone();
                readers.push(std::thread::spawn(move || {
                    let tx = db.begin().unwrap();
                    let value = tx.bucket(b"b").unwrap().get(b"00000042").map(|v| v.len());
                    ready_tx.send(()).unwrap();
                    criterion::black_box(value);
                    tx.rollback().unwrap();
                }));
            }
            for _ in 0..32 {
                ready_rx.recv().unwrap();
            }
            db.update(|tx| {
                tx.bucket(b"b")
                    .unwrap()
                    .put(b"churn", criterion::black_box(b"value"))?;
                Ok(())
            })
            .unwrap();
            for reader in readers {
                reader.join().unwrap();
            }
        })
    });
    churn.finish();

    let mut group = c.benchmark_group("commit_write_amplification");
    for updates in [1_u32, 8, 32] {
        group.bench_with_input(
            BenchmarkId::from_parameter(updates),
            &updates,
            |b, &updates| {
                b.iter(|| {
                    db.update(|tx| {
                        let bucket = tx.bucket(b"b").unwrap();
                        for offset in 0..updates {
                            let key = format!("{offset:08}");
                            bucket.put(key.as_bytes(), criterion::black_box(b"updated"))?;
                        }
                        Ok(())
                    })
                    .unwrap();
                })
            },
        );
    }
    group.finish();
}

criterion_group!(benches, bench_engine);
criterion_main!(benches);
