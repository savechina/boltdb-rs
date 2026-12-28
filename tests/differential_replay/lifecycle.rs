//! Exercise stale handles directly. The replay protocol drops finished handles.
use super::*;
use boltdb::{DB, Error, Options};
use serde_json::json;

fn exercise(db: &DB, name: &str) -> Option<boltdb::Result<()>> {
    Some(match name {
        "TestDB_Begin_ErrDatabaseNotOpen" | "TestDB_BeginRW_Closed" | "TestDB_Update_Closed" => {
            db.clone().close().unwrap();
            match name {
                "TestDB_Update_Closed" => db.update(|_| Ok(())),
                "TestDB_BeginRW_Closed" => db.begin_writable().map(drop),
                _ => db.begin().map(drop),
            }
        }
        "TestTx_Commit_ErrTxClosed"
        | "TestTx_Rollback_ErrTxClosed"
        | "TestTx_CreateBucket_ErrTxClosed"
        | "TestTx_DeleteBucket_ErrTxClosed" => {
            let tx = db.begin_writable().unwrap();
            if name == "TestTx_Rollback_ErrTxClosed" {
                tx.clone().rollback().unwrap();
                tx.rollback()
            } else {
                if name == "TestTx_Commit_ErrTxClosed" {
                    tx.create_bucket(b"foo").unwrap();
                }
                tx.clone().commit().unwrap();
                match name {
                    "TestTx_CreateBucket_ErrTxClosed" => tx.create_bucket(b"foo").map(drop),
                    "TestTx_DeleteBucket_ErrTxClosed" => tx.delete_bucket(b"foo"),
                    _ => tx.commit(),
                }
            }
        }
        "TestTx_Commit_ErrTxNotWritable"
        | "TestTx_CreateBucket_ErrTxNotWritable"
        | "TestTx_DeleteBucket_ReadOnly" => {
            let tx = db.begin().unwrap();
            match name {
                "TestTx_CreateBucket_ErrTxNotWritable" => tx.create_bucket(b"foo").map(drop),
                "TestTx_DeleteBucket_ReadOnly" => tx.delete_bucket(b"foo"),
                _ => tx.commit(),
            }
        }
        "TestBucket_Put_Closed"
        | "TestBucket_Put_ReadOnly"
        | "TestBucket_Delete_Closed"
        | "TestBucket_Delete_ReadOnly"
        | "TestBucket_NextSequence_Closed"
        | "TestBucket_NextSequence_ReadOnly"
        | "TestBucket_ForEach_Closed" => {
            let tx = db.begin_writable().unwrap();
            let mut b = tx.create_bucket(b"widgets").unwrap();
            let read;
            if name.ends_with("_Closed") {
                tx.rollback().unwrap();
            } else {
                tx.commit().unwrap();
                read = db.begin().unwrap();
                b = read.bucket(b"widgets").unwrap();
            }
            match name {
                "TestBucket_Put_Closed" | "TestBucket_Put_ReadOnly" => b.put(b"foo", b"bar"),
                "TestBucket_Delete_Closed" | "TestBucket_Delete_ReadOnly" => b.delete(b"foo"),
                "TestBucket_ForEach_Closed" => b.for_each(|_, _| Ok(())),
                _ => b.next_sequence().map(drop),
            }
        }
        _ => return None,
    })
}

pub fn run(name: &str, size: usize, dir: &Path) -> Option<(Vec<Value>, Vec<Value>)> {
    if !name.ends_with("_Closed")
        && !name.ends_with("_ReadOnly")
        && !name.contains("_ErrTx")
        && !name.ends_with("_ErrDatabaseNotOpen")
    {
        return None;
    }
    let db = DB::open_with(dir.join("rust.db"), Options::default().page_size(size)).unwrap();
    let rust = match exercise(&db, name)?.unwrap_err() {
        Error::TxClosed => "TxClosed",
        Error::TxNotWritable => "TxNotWritable",
        Error::DatabaseNotOpen => "DatabaseNotOpen",
        e => panic!("{name}: {e:?}"),
    };
    let out = Command::new(common::interop_bin())
        .arg("lifecycle")
        .arg(dir.join("go.db"))
        .arg(name)
        .arg(size.to_string())
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    let event = |class: &str| vec![json!({"kind":name,"outcome":{"status":"error","class":class}})];
    Some((
        event(std::str::from_utf8(&out.stdout).unwrap()),
        event(rust),
    ))
}
