#![no_main]

use arbitrary::Arbitrary;
use boltdb::{DB, Options};
use libfuzzer_sys::fuzz_target;
use std::collections::BTreeMap;
use tempfile::TempDir;

#[derive(Debug, Arbitrary)]
enum Op {
    Create([u8; 2]),
    DeleteBucket([u8; 2]),
    Put([u8; 2], [u8; 1], [u8; 3]),
    Delete([u8; 2], [u8; 1]),
    Get([u8; 2], [u8; 1]),
    Reopen,
}

#[derive(Debug, Arbitrary)]
struct Input(Vec<Op>);

type Model = BTreeMap<Vec<u8>, BTreeMap<Vec<u8>, Vec<u8>>>;

fuzz_target!(|input: Input| {
    let dir = TempDir::new().expect("temporary directory");
    let mut db =
        DB::open_with(dir.path().join("fuzz.db"), Options::default()).expect("open database");
    db.update(|tx| {
        tx.create_bucket(b"root")?;
        Ok(())
    })
    .expect("create root");
    let mut model = Model::new();

    for op in input.0 {
        match op {
            Op::Create(name) => {
                if name == [0, 0] || model.contains_key(name.as_slice()) {
                    continue;
                }
                db.update(|tx| {
                    tx.bucket(b"root").expect("root").create_bucket(&name)?;
                    Ok(())
                })
                .expect("create nested bucket");
                model.insert(name.to_vec(), BTreeMap::new());
            }
            Op::DeleteBucket(name) => {
                if model.remove(name.as_slice()).is_none() {
                    continue;
                }
                db.update(|tx| {
                    tx.bucket(b"root").expect("root").delete_bucket(&name)?;
                    Ok(())
                })
                .expect("delete existing nested bucket");
            }
            Op::Put(name, key, value) => {
                let bucket = name.to_vec();
                let key = key.to_vec();
                let value = value.to_vec();
                let children = match model.get_mut(&bucket) {
                    Some(children) => children,
                    None => continue,
                };
                db.update(|tx| {
                    tx.bucket(b"root")
                        .expect("root")
                        .bucket(&bucket)
                        .expect("nested bucket")
                        .put(&key, &value)?;
                    Ok(())
                })
                .expect("nested put");
                children.insert(key, value);
            }
            Op::Delete(name, key) => {
                let bucket = name.to_vec();
                let key = key.to_vec();
                let children = match model.get_mut(&bucket) {
                    Some(children) => children,
                    None => continue,
                };
                db.update(|tx| {
                    tx.bucket(b"root")
                        .expect("root")
                        .bucket(&bucket)
                        .expect("nested bucket")
                        .delete(&key)?;
                    Ok(())
                })
                .expect("nested delete");
                children.remove(&key);
            }
            Op::Get(name, key) => {
                let expected = model
                    .get(name.as_slice())
                    .and_then(|children| children.get(&key.to_vec()))
                    .map(Vec::as_slice);
                db.view(|tx| {
                    assert_eq!(
                        tx.bucket(b"root")
                            .expect("root")
                            .bucket(&name)
                            .and_then(|bucket| bucket.get(&key)),
                        expected
                    );
                    Ok(())
                })
                .expect("nested view");
            }
            Op::Reopen => {
                let path = dir.path().join("fuzz.db");
                db.clone().close().expect("close before reopen");
                db = DB::open_with(path, Options::default()).expect("reopen");
            }
        }
    }

    db.view(|tx| {
        let root = tx.bucket(b"root").expect("root");
        let mut buckets = Vec::new();
        root.for_each(|name, value| {
            assert!(value.is_none(), "root contains a record");
            buckets.push(name.to_vec());
            Ok(())
        })
        .expect("iterate root");
        assert_eq!(buckets, model.keys().cloned().collect::<Vec<_>>());

        for (name, expected) in &model {
            let mut actual = Vec::new();
            root.bucket(name)
                .expect("nested bucket")
                .for_each(|key, value| {
                    actual.push((key.to_vec(), value.expect("record").to_vec()));
                    Ok(())
                })
                .expect("iterate nested bucket");
            let expected: Vec<_> = expected
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            assert_eq!(actual, expected);
        }
        Ok(())
    })
    .expect("final nested verification");
    db.clone().close().expect("close");
});
