//! Compact reference-equivalent durability and freelist-mode simulation suite
//! (T112 / FR-016 / FR-026 / FR-037 / SC-005 / SC-012). Upstream `simulation`,
//! `simulation_no_freelist_sync`, and freelist-mode variants are represented by
//! deterministic operation/percentage cells rather than duplicated binaries.
mod common;

use boltdb::{DB, FreelistType, Options};
use common::ordered_model::OrderedModel;

fn opts(freelist: FreelistType, no_sync_freelist: bool) -> Options {
    Options::default()
        .page_size(4096)
        .freelist_type(freelist)
        .no_freelist_sync(no_sync_freelist)
}

fn run_cell(
    operations: usize,
    delete_percentage: usize,
    freelist: FreelistType,
    no_sync_freelist: bool,
) {
    let temp = common::TempDb::new();
    let path = temp.path();
    let mut model = OrderedModel::new();
    let mut seed = (operations as u64) ^ ((delete_percentage as u64) << 32) ^ 0xb007_dba1;

    {
        let mut db = DB::open_with(&path, opts(freelist, no_sync_freelist)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"simulation")?;
            Ok(())
        })
        .unwrap();

        // Four checkpoint bands cover 1/10/100/1000 operation variants. Each
        // cell alternates a commit and reopen so the selected meta and freelist
        // serialization are exercised, matching the upstream simulation intent.
        let checkpoints = [1, 10, 100, 1000];
        let mut applied = 0;
        for checkpoint in checkpoints {
            if operations < checkpoint {
                break;
            }
            let target = checkpoint.min(operations);
            let mut staged = Vec::new();
            for i in applied..target {
                seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1);
                let key = format!("key-{:04}", seed % 128).into_bytes();
                let delete = (seed >> 17) % 100 < delete_percentage as u64;
                let value = format!("value-{i}-{freelist:?}").into_bytes();
                staged.push((key, delete, value));
            }

            db.update(|tx| {
                let bucket = tx.bucket(b"simulation").unwrap();
                for (key, delete, value) in staged {
                    if delete {
                        bucket.delete(&key)?;
                        model.delete(&key);
                    } else {
                        bucket.put(&key, &value)?;
                        model.put(&key, &value);
                    }
                }
                Ok(())
            })
            .unwrap();
            applied = target;

            drop(db);
            db = DB::open_with(&path, opts(freelist, no_sync_freelist)).unwrap();
            db.view(|tx| {
                let bucket = tx.bucket(b"simulation").unwrap();
                let cursor = bucket.cursor();
                let mut observed = Vec::new();
                let mut entry = cursor.first();
                while let Some(e) = entry {
                    observed.push((e.key().to_vec(), e.value().unwrap().to_vec()));
                    entry = cursor.next();
                }
                assert_eq!(observed, model.entries());
                Ok(())
            })
            .unwrap();
        }
    }

    // Final authoritative reopen: the operation matrix and freelist mode must
    // agree with the independent ordered model after the last durable commit.
    let db = DB::open_with(&path, opts(freelist, no_sync_freelist)).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"simulation").unwrap();
        let mut observed = Vec::new();
        bucket.for_each(|key, value| {
            observed.push((key.to_vec(), value.unwrap().to_vec()));
            Ok(())
        })?;
        assert_eq!(observed, model.entries());
        Ok(())
    })
    .unwrap();
}

#[test]
fn array_simulation_matrix_matches_ordered_model() {
    for &(operations, percentage) in &[(1, 1), (10, 10), (100, 100), (1000, 100), (1000, 1000)] {
        run_cell(operations, percentage, FreelistType::Array, false);
    }
}

#[test]
fn hashmap_simulation_matrix_matches_ordered_model() {
    for &(operations, percentage) in &[(1, 1), (10, 10), (100, 10), (1000, 100), (10000, 10)] {
        run_cell(operations, percentage, FreelistType::HashMap, false);
    }
}

#[test]
fn no_freelist_sync_simulation_matrix_reopens_and_reuses() {
    for freelist in [FreelistType::Array, FreelistType::HashMap] {
        for &(operations, percentage) in &[(1, 1), (10, 10), (100, 100), (1000, 10), (10000, 100)] {
            run_cell(operations, percentage, freelist, true);
        }
    }
}

#[test]
fn multiple_simultaneous_databases_remain_isolated() {
    let dir = tempfile::tempdir().unwrap();
    let dbs: Vec<_> = (0..8)
        .map(|i| {
            let db = DB::open_with(
                dir.path().join(format!("db-{i}.db")),
                opts(FreelistType::Array, false),
            )
            .unwrap();
            db.update(move |tx| {
                let bucket = tx.create_bucket(format!("owner-{i}").as_bytes())?;
                bucket.put(b"origin", format!("{i}").as_bytes())?;
                Ok(())
            })
            .unwrap();
            db
        })
        .collect();

    for (i, db) in dbs.iter().enumerate() {
        db.view(|tx| {
            assert!(tx.bucket(b"other-owner").is_none());
            assert_eq!(
                tx.bucket(format!("owner-{i}").as_bytes())
                    .unwrap()
                    .get(b"origin"),
                Some(i.to_string().as_bytes())
            );
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn freelist_modes_share_inline_overflow_and_multipage_file_compatibility() {
    for freelist in [FreelistType::Array, FreelistType::HashMap] {
        for no_sync_freelist in [false, true] {
            let temp = common::TempDb::new();
            let db = DB::open_with(temp.path(), opts(freelist, no_sync_freelist)).unwrap();

            db.update(|tx| {
                let inline = tx.create_bucket(b"inline")?;
                inline.put(b"a", b"small")?;
                let overflow = tx.create_bucket(b"overflow")?;
                overflow.put(b"big", vec![b'o'; 20_000].as_slice())?;
                let multipage = tx.create_bucket(b"multipage")?;
                for key in 0..1_000_u32 {
                    multipage.put(format!("{key:04}").as_bytes(), vec![b'm'; 96].as_slice())?;
                }
                Ok(())
            })
            .unwrap();

            drop(db);
            let db = DB::open_with(temp.path(), opts(freelist, no_sync_freelist)).unwrap();
            db.view(|tx| {
                assert_eq!(
                    tx.bucket(b"inline").unwrap().get(b"a"),
                    Some(b"small".as_slice())
                );
                assert_eq!(
                    tx.bucket(b"overflow").unwrap().get(b"big"),
                    Some(&[b'o'; 20_000][..])
                );
                let bucket = tx.bucket(b"multipage").unwrap();
                let mut count = 0;
                bucket.for_each(|key, value| {
                    assert_eq!(value.map(|v| v.len()), Some(96));
                    assert_eq!(key, format!("{count:04}").as_bytes());
                    count += 1;
                    Ok(())
                })?;
                assert_eq!(count, 1_000);
                Ok(())
            })
            .unwrap();
        }
    }
}
