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
