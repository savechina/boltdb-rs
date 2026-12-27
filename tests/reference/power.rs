//! FR-068d portable schedules. These exercise the DB write boundary, not a kernel target.
use super::{
    DB, Error, ErrorKind, assert_clean, common, drop_writes, error_writes, opts, with_faulty_file,
};
use serde_json::json;
use std::path::Path;

fn append(db: &DB, generation: u8) -> boltdb::Result<()> {
    db.update(|tx| {
        let b = tx.create_bucket_if_not_exists(b"data")?;
        for slot in 0..5 {
            b.put(&[generation, slot], &[generation; 512])?;
        }
        Ok(())
    })
}

fn commit(path: &Path, generation: u8) {
    let db = DB::open_with(path, opts()).unwrap();
    append(&db, generation).unwrap();
    db.close().unwrap();
}

fn inventory(path: &Path, generations: usize) -> usize {
    let db = DB::open_with(path, opts()).unwrap();
    let mut count = 0;
    db.view(|tx| {
        tx.bucket(b"data")
            .ok_or(Error::BucketNotFound)?
            .for_each(|key, value| {
                let generation = (count / 5) as u8;
                assert_eq!(key, &[generation, (count % 5) as u8]);
                assert_eq!(value.unwrap(), &[generation; 512]);
                count += 1;
                Ok(())
            })
    })
    .unwrap();
    assert_eq!(count, generations * 5);
    assert_clean(&db);
    db.close().unwrap();
    count
}

fn schedule(drop: bool, rounds: u8) -> Vec<[usize; 3]> {
    let t = common::TempDb::new();
    let path = t.path();
    commit(&path, 0);
    let mut trace = Vec::new();
    for generation in 1..=rounds {
        let after = if drop {
            usize::from(generation - 1) % 3
        } else {
            0
        };
        let fault = if drop {
            drop_writes(after)
        } else {
            error_writes()
        };
        let result = with_faulty_file(&path, fault, |db| append(db, generation));
        if drop {
            result.unwrap();
        } else {
            assert!(matches!(result, Err(Error::Io(e)) if e.kind() == ErrorKind::StorageFull));
        }
        let recovered = inventory(&path, generation.into());
        commit(&path, generation);
        trace.push([
            after,
            recovered,
            inventory(&path, usize::from(generation) + 1),
        ]);
    }
    trace
}

#[test]
fn paired() {
    let t = common::TempDb::new();
    commit(&t.path(), 0);
    let results = json!({
        "TestBasic": inventory(&t.path(), 1),
        "TestDropWritesExt4": schedule(true, 1),
        "TestErrorWritesExt4": schedule(false, 1),
        "TestRestartFromPowerFailureExt4": schedule(true, 6),
        "TestRestartFromPowerFailureXFS": schedule(false, 6)
    });
    if let Some(path) = std::env::var_os("BOLTDB_POWER_OUTPUT") {
        std::fs::write(path, results.to_string()).unwrap();
    }
}
