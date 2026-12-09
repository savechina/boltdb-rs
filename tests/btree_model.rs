//! US3 (T041/T042): deterministic B+tree edge cases + ≥10,000 randomized ops
//! compared against an independent ordered model, with reopen + invariant checks.
mod common;

use boltdb::{DB, Options};
use common::ordered_model::OrderedModel;

fn opts() -> Options {
    Options::default().page_size(4096)
}

fn verify_bucket(db: &DB, model: &OrderedModel) {
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        let mut got = Vec::new();
        let mut e = c.first();
        while let Some(entry) = e {
            got.push((entry.key().to_vec(), entry.value().unwrap().to_vec()));
            e = c.next();
        }
        assert_eq!(got, model.entries(), "forward cursor mismatch");

        let mut reverse = Vec::new();
        let mut e = c.last();
        while let Some(entry) = e {
            reverse.push((entry.key().to_vec(), entry.value().unwrap().to_vec()));
            e = c.prev();
        }
        reverse.reverse();
        assert_eq!(reverse, model.entries(), "reverse cursor mismatch");
        Ok(())
    })
    .unwrap();
}

#[test]
fn deterministic_boundaries_and_seek() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        for k in [b"m".as_slice(), b"a", b"z", b"b"] {
            b.put(k, k)?;
        }
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let c = b.cursor();
        assert_eq!(c.first().unwrap().key(), b"a");
        assert_eq!(c.last().unwrap().key(), b"z");
        assert_eq!(c.seek(b"b").unwrap().key(), b"b"); // exact
        assert_eq!(c.seek(b"c").unwrap().key(), b"m"); // nearest >=
        assert!(c.seek(b"zz").is_none()); // past end
        // prev from last
        c.last();
        assert_eq!(c.prev().unwrap().key(), b"m");
        Ok(())
    })
    .unwrap();
}

#[test]
fn random_10k_ops_match_model_and_reopen() {
    let t = common::TempDb::new();
    let path = t.path().to_path_buf();
    let mut model = OrderedModel::new();
    let mut seed: u64 = 0x1234_5678_9abc_def0;
    let mut next = || {
        seed = seed
            .wrapping_mul(6364136223846793005)
            .wrapping_add(1442695040888963407);
        seed >> 33
    };
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?;
            Ok(())
        })
        .unwrap();
        let mut batch: Vec<(u8, Vec<u8>, Vec<u8>)> = Vec::new();
        for i in 0..10_000u32 {
            let key = format!("k{:04}", next() % 400).into_bytes();
            let op = (next() % 3) as u8;
            let val = format!("v{i}").into_bytes();
            match op {
                0 => model.put(&key, &val),
                1 => model.delete(&key),
                _ => model.put(&key, &val),
            };
            batch.push((op, key, val));
            if batch.len() >= 500 {
                let b = std::mem::take(&mut batch);
                db.update(|tx| {
                    let bucket = tx.bucket(b"b").unwrap();
                    for (op, k, v) in &b {
                        if *op == 1 {
                            bucket.delete(k)?;
                        } else {
                            bucket.put(k, v)?;
                        }
                    }
                    Ok(())
                })
                .unwrap();
                verify_bucket(&db, &model);
            }
        }
        if !batch.is_empty() {
            db.update(|tx| {
                let bucket = tx.bucket(b"b").unwrap();
                for (op, k, v) in &batch {
                    if *op == 1 {
                        bucket.delete(k)?;
                    } else {
                        bucket.put(k, v)?;
                    }
                }
                Ok(())
            })
            .unwrap();
        }
        verify_bucket(&db, &model);
    }
    // reopen from durable state and re-verify
    let db = DB::open_with(&path, opts()).unwrap();
    verify_bucket(&db, &model);
    assert!(!model.is_empty());
}
