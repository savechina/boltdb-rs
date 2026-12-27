//! Replay manydbs_test.go and movebucket_test.go on independent files.
use crate::{Bucket, DB, Error, Options, Tx};
use serde_json::{Value, json};
use std::{fs, path::Path, thread};

const CHILD: &[u8] = b"bucketToMove";

fn open(path: &Path) -> DB {
    DB::open_with(path, Options::default().page_size(4096)).unwrap()
}

fn many(keys: &Value) -> Vec<Vec<String>> {
    let dir = tempfile::tempdir().unwrap();
    thread::scope(|scope| {
        let workers: Vec<_> = keys
            .as_array()
            .unwrap()
            .iter()
            .enumerate()
            .map(|(index, group)| {
                let path = dir.path().join(index.to_string());
                scope.spawn(move || {
                    let db = open(&path);
                    for k in group.as_array().unwrap() {
                        db.update(|tx| {
                            tx.create_bucket_if_not_exists(b"bucket")?
                                .put(k.as_str().unwrap().as_bytes(), b"")
                        })
                        .unwrap();
                    }
                    db.close().unwrap();
                    let db = open(&path);
                    let mut observed = vec![];
                    db.view(|tx| {
                        tx.bucket(b"bucket").unwrap().for_each(|key, value| {
                            assert_eq!(value, Some(&[][..]));
                            observed.push(String::from_utf8(key.to_vec()).unwrap());
                            Ok(())
                        })
                    })
                    .unwrap();
                    db.close().unwrap();
                    observed
                })
            })
            .collect();
        workers.into_iter().map(|w| w.join().unwrap()).collect()
    })
}

fn fill(bucket: &Bucket<'_>, records: &Value) {
    for pair in records.as_array().unwrap() {
        bucket
            .put(
                pair[0].as_str().unwrap().as_bytes(),
                pair[1].as_str().unwrap().as_bytes(),
            )
            .unwrap();
    }
}

fn child<'a>(tx: &Tx<'a>, parent: Option<&Bucket<'a>>, key: &[u8]) -> Option<Bucket<'a>> {
    match parent {
        Some(b) => b.bucket(key),
        None => tx.bucket(key),
    }
}

fn create<'a>(tx: &Tx<'a>, parent: Option<&Bucket<'a>>, key: &[u8]) -> Bucket<'a> {
    match parent {
        Some(b) => b.create_bucket(key),
        None => tx.create_bucket(key),
    }
    .unwrap()
}

fn path_bucket<'a>(tx: &Tx<'a>, path: &str, seed: Option<&Value>) -> Option<Bucket<'a>> {
    let mut parent = None;
    for name in path.split('/').filter(|s| !s.is_empty()) {
        let key = name.as_bytes();
        let bucket = child(tx, parent.as_ref(), key).unwrap_or_else(|| {
            let rows = seed.expect("missing existing parent");
            let b = create(tx, parent.as_ref(), key);
            fill(&b, rows);
            b
        });
        parent = Some(bucket);
    }
    parent
}

fn snapshot(tx: &Tx<'_>, path: &str) -> Value {
    let parent = path_bucket(tx, path, None);
    if let Some(bucket) = child(tx, parent.as_ref(), CHILD) {
        let mut rows = vec![];
        bucket
            .for_each(|k, v| {
                rows.push(json!([
                    std::str::from_utf8(k).unwrap(),
                    std::str::from_utf8(v.unwrap()).unwrap()
                ]));
                Ok(())
            })
            .unwrap();
        Value::Array(rows)
    } else {
        json!(
            parent
                .as_ref()
                .and_then(|b| b.get(CHILD))
                .map(|v| std::str::from_utf8(v).unwrap())
        )
    }
}

fn outcome(result: crate::Result<()>) -> &'static str {
    match result {
        Ok(()) => "OK",
        Err(Error::BucketNotFound) => "BucketNotFound",
        Err(Error::BucketExists) => "BucketExists",
        Err(Error::IncompatibleValue) => "IncompatibleValue",
        Err(Error::SameBuckets) => "SameBuckets",
        Err(Error::DifferentDB) => "DifferentDB",
        Err(Error::TxNotWritable) => "TxNotWritable",
        Err(other) => panic!("unexpected move result {other:?}"),
    }
}

fn moved(case: &Value, records: &Value) -> Value {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("db");
    let db = open(&path);
    let paths = [case[0].as_str().unwrap(), case[1].as_str().unwrap()];
    db.update(|tx| {
        for (i, name) in paths.iter().enumerate() {
            let parent = path_bucket(tx, name, Some(&records["parent"]));
            match case[i + 2].as_str().unwrap() {
                "" => (),
                "record" => parent.unwrap().put(CHILD, b"bar")?,
                kind => fill(&create(tx, parent.as_ref(), CHILD), &records[kind]),
            }
        }
        Ok(())
    })
    .unwrap();
    let tx = db.begin_writable().unwrap();
    let before = paths.map(|name| snapshot(&tx, name));
    let [src, dst] = paths.map(|name| path_bucket(&tx, name, None));
    let status = outcome(tx.move_bucket(CHILD, src.as_ref(), dst.as_ref()));
    drop((src, dst));
    let after = paths.map(|name| snapshot(&tx, name));
    tx.commit().unwrap();
    db.close().unwrap();
    let db = open(&path);
    let tx = db.begin().unwrap();
    let persisted = paths.map(|name| snapshot(&tx, name));
    tx.rollback().unwrap();
    db.close().unwrap();
    json!([before, status, after, persisted])
}

fn foreign(different: bool, src_write: bool, rows: &Value) -> &'static str {
    let dir = tempfile::tempdir().unwrap();
    let left = open(&dir.path().join("left"));
    let right = if different {
        open(&dir.path().join("right"))
    } else {
        left.clone()
    };
    for (db, path) in [(&left, "sb1/sb2"), (&right, "db1/db2")] {
        db.update(|tx| {
            path_bucket(tx, path, Some(rows));
            Ok(())
        })
        .unwrap();
    }
    let a = if src_write {
        left.begin_writable()
    } else {
        left.begin()
    }
    .unwrap();
    let b = if different || !src_write {
        right.begin_writable()
    } else {
        right.begin()
    }
    .unwrap();
    let src = path_bucket(&a, "sb1/sb2", None).unwrap();
    let dst = path_bucket(&b, "db1/db2", None).unwrap();
    let result = outcome(src.move_bucket(CHILD, &dst));
    drop((src, dst));
    b.rollback().unwrap();
    a.rollback().unwrap();
    if different {
        right.close().unwrap();
    }
    left.close().unwrap();
    result
}

#[test]
fn paired() {
    let Some(path) = std::env::var_os("BOLTDB_NAMESPACE_OUTPUT") else {
        assert_eq!(foreign(false, false, &json!([])), "TxNotWritable");
        return;
    };
    let plan: Value = serde_json::from_slice(
        &fs::read(std::env::var_os("BOLTDB_NAMESPACE_INPUT").unwrap()).unwrap(),
    )
    .unwrap();
    let moves: Vec<_> = plan["cases"]
        .as_array()
        .unwrap()
        .iter()
        .map(|case| moved(case, &plan["records"]))
        .collect();
    let rows = &plan["records"]["parent"];
    let trace = json!({
        "TestTx_MoveBucket":moves,
        "TestBucket_MoveBucket_DiffDB":foreign(true,true,rows),
        "TestBucket_MoveBucket_DiffTx":[foreign(false,true,rows),foreign(false,false,rows)],
        "TestManyDBs":many(&plan["keys"])
    });
    fs::write(path, serde_json::to_vec(&trace).unwrap()).unwrap();
}
