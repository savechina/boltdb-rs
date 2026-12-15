//! Shared structured inputs for the public-API fuzz harnesses.
//!
//! Targets always compare BoltDB against an independent `BTreeMap` model and
//! panic on divergent ordered state. This keeps the harness on the supported
//! public `boltdb` boundary instead of coupling to private page formats.

use arbitrary::Arbitrary;
use boltdb::{DB, Options};
use std::collections::BTreeMap;
use tempfile::TempDir;

pub type Model = BTreeMap<Vec<u8>, Vec<u8>>;

#[derive(Debug, Arbitrary)]
pub enum KvOp {
    Put([u8; 2], [u8; 3]),
    Delete([u8; 2]),
    Get([u8; 2]),
    Range(u8, u8),
    Reopen,
}

pub struct KvSession {
    dir: TempDir,
    pub db: DB,
    pub model: Model,
}

impl KvSession {
    pub fn new() -> Self {
        let dir = tempfile::tempdir().expect("create fuzz database directory");
        let db = DB::open_with(dir.path().join("fuzz.db"), Options::default())
            .expect("create fuzz database");
        db.update(|tx| {
            tx.create_bucket(b"kv")?;
            Ok(())
        })
        .expect("create fuzz bucket");

        Self {
            dir,
            db,
            model: Model::new(),
        }
    }

    pub fn reopen(&mut self) {
        let path = self.dir.path().join("fuzz.db");
        self.db.clone().close().expect("close fuzz database");
        self.db = DB::open_with(path, Options::default()).expect("reopen fuzz database");
    }

    pub fn apply(&mut self, op: KvOp) {
        match op {
            KvOp::Put([a, b], [c, d, e]) => {
                let key = vec![a, b];
                let value = vec![c, d, e];
                self.db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").put(&key, &value)?;
                        Ok(())
                    })
                    .expect("put succeeds");
                self.model.insert(key, value);
            }
            KvOp::Delete([a, b]) => {
                let key = vec![a, b];
                self.db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").delete(&key)?;
                        Ok(())
                    })
                    .expect("delete succeeds");
                self.model.remove(&key);
            }
            KvOp::Get([a, b]) => {
                let key = vec![a, b];
                let expected = self.model.get(&key).map(Vec::as_slice);
                self.db
                    .view(|tx| {
                        assert_eq!(tx.bucket(b"kv").expect("kv bucket").get(&key), expected);
                        Ok(())
                    })
                    .expect("view succeeds");
            }
            KvOp::Range(low, high) => {
                let start = vec![low.min(high), 0];
                let end = vec![low.max(high), u8::MAX];
                let expected: Vec<_> = self
                    .model
                    .range(start.clone()..=end.clone())
                    .map(|(key, value)| (key.clone(), value.clone()))
                    .collect();
                self.db
                    .view(|tx| {
                        let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
                        let mut actual = Vec::new();
                        let mut entry = cursor.seek(&start);
                        while let Some(item) = entry {
                            if item.key() > end.as_slice() {
                                break;
                            }
                            actual.push((
                                item.key().to_vec(),
                                item.value().expect("record").to_vec(),
                            ));
                            entry = cursor.next();
                        }
                        assert_eq!(actual, expected);
                        Ok(())
                    })
                    .expect("range view succeeds");
            }
            KvOp::Reopen => self.reopen(),
        }
        assert_model(&self.db, &self.model);
    }
}

impl Default for KvSession {
    fn default() -> Self {
        Self::new()
    }
}

#[derive(Debug, Arbitrary)]
pub enum RegimeOp {
    Put([u8; 3], [u8; 24]),
    Delete([u8; 3]),
    Reopen,
}

fn regime_key(index: u32) -> Vec<u8> {
    index.to_be_bytes()[1..].to_vec()
}

fn regime_value(seed: u8, index: u32, size: usize) -> Vec<u8> {
    let mut value = vec![0u8; size];
    let mut state = (seed as u32).wrapping_mul(2_654_435_761).wrapping_add(index);
    for byte in &mut value {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *byte = (state >> 24) as u8;
    }
    value
}

pub fn run_regime_fuzz(regime: u8, seed: u8, operations: Vec<RegimeOp>) {
    let dir = tempfile::tempdir().expect("create regime fuzz directory");
    let path = dir.path().join("regime.db");
    let options = Options::default().page_size(1024).no_sync(true);
    let mut db = DB::open_with(&path, options.clone()).expect("open regime database");
    db.update(|tx| {
        tx.create_bucket(b"regime")?;
        Ok(())
    })
    .expect("create prefill bucket");
    let mut model = Model::new();

    let prefill = |db: &DB, model: &mut Model, key: Vec<u8>, value: Vec<u8>| {
        db.update(|tx| {
            tx.bucket(b"regime")
                .expect("prefill bucket")
                .put(&key, &value)?;
            Ok(())
        })
        .expect("prefill put");
        model.insert(key, value);
    };
    match regime % 3 {
        0 => {
            for index in 0..80u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 47),
                );
            }
            let mut removed = Vec::new();
            for index in 20..40u32 {
                let key = regime_key(index);
                db.update(|tx| {
                    tx.bucket(b"regime").expect("bucket").delete(&key)?;
                    Ok(())
                })
                .expect("merge delete");
                model.remove(&key);
                removed.push(index);
            }
            for index in removed.into_iter().step_by(2) {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index + 80, 47),
                );
            }
        }
        1 => {
            for index in 0..120u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 200),
                );
            }
        }
        _ => {
            for index in 500..700u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 70),
                );
            }
            for index in 0..100u32 {
                prefill(
                    &db,
                    &mut model,
                    regime_key(index),
                    regime_value(seed, index, 16),
                );
            }
        }
    }

    for operation in operations.into_iter().take(256) {
        match operation {
            RegimeOp::Put(key, value) => {
                let key = key.to_vec();
                let value = value.to_vec();
                db.update(|tx| {
                    tx.bucket(b"regime")
                        .expect("regime bucket")
                        .put(&key, &value)?;
                    Ok(())
                })
                .expect("regime put");
                model.insert(key, value);
            }
            RegimeOp::Delete(key) => {
                let key = key.to_vec();
                db.update(|tx| {
                    tx.bucket(b"regime")
                        .expect("regime bucket")
                        .delete(&key)?;
                    Ok(())
                })
                .expect("regime delete");
                model.remove(&key);
            }
            RegimeOp::Reopen => {
                db.clone().close().expect("close regime db");
                db = DB::open_with(&path, options.clone()).expect("reopen regime db");
            }
        }
        assert_regime_model(&db, &model);
    }
    db.clone().close().expect("final close");
}

fn assert_regime_model(db: &DB, model: &Model) {
    db.view(|tx| {
        let bucket = tx.bucket(b"regime").expect("regime bucket");
        let cursor = bucket.cursor();
        let mut actual = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            actual.push((
                item.key().to_vec(),
                item.value().expect("record value").to_vec(),
            ));
            entry = cursor.next();
        }
        let expected: Vec<_> = model
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        assert_eq!(actual, expected, "regime fuzz model diverged");
        Ok(())
    })
    .expect("regime model view");
}

pub fn assert_model(db: &DB, model: &Model) {
    db.view(|tx| {
        let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
        let actual: Vec<_> = std::iter::successors(cursor.first(), |_| cursor.next())
            .map(|entry| {
                (
                    entry.key().to_vec(),
                    entry.value().expect("record value").to_vec(),
                )
            })
            .collect();
        let expected: Vec<_> = model
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect();
        assert_eq!(actual, expected, "BoltDB diverged from BTreeMap model");
        Ok(())
    })
    .expect("model view succeeds");
}
