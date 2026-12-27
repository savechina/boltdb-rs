//! Observe manager authority, callback results and data visible after completion.
use super::*;
use boltdb::{DB, Error, Options, Tx};
use serde_json::json;
use std::io::ErrorKind;
use std::sync::{Arc, Mutex};

fn seed(tx: &Tx<'_>) -> boltdb::Result<()> {
    tx.create_bucket(b"widgets")?.put(b"foo", b"bar")
}
pub(super) fn sentinel() -> Error {
    Error::Io(std::io::Error::new(ErrorKind::UnexpectedEof, "marker"))
}
pub(super) fn is_sentinel(r: boltdb::Result<()>) -> bool {
    matches!(r,Err(Error::Io(e)) if e.kind()==ErrorKind::UnexpectedEof && e.to_string()=="marker")
}

fn exercise(name: &str, size: usize, path: &Path) -> Option<Value> {
    let open = |read_only| {
        DB::open_with(
            path,
            Options::default().page_size(size).read_only(read_only),
        )
        .unwrap()
    };
    let mut db = open(false);
    let mut result = json!({});
    match name {
        "TestDB_Update_ManualCommit"
        | "TestDB_View_ManualCommit"
        | "TestDB_Update_ManualRollback"
        | "TestDB_View_ManualRollback" => {
            let f = |tx: &Tx<'_>| {
                let r = if name.ends_with("Commit") {
                    tx.clone().commit()
                } else {
                    tx.clone().rollback()
                };
                result["denied"] = json!(matches!(r, Err(Error::TxManaged)));
                if tx.is_writable() {
                    return seed(tx);
                }
                result["readable"] = json!(tx.db().path() == db.path());
                Ok(())
            };
            if name.starts_with("TestDB_Update") {
                db.update(f)
            } else {
                db.view(f)
            }
            .unwrap();
        }
        "TestDB_Update_Panic" | "TestDB_View_Panic" => {
            let update = name == "TestDB_Update_Panic";
            if !update {
                db.update(seed).unwrap();
            }
            let panic = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                let f = |tx: &Tx<'_>| -> boltdb::Result<()> {
                    if tx.is_writable() {
                        seed(tx)?;
                    }
                    panic!("omg")
                };
                if update { db.update(f) } else { db.view(f) }
            }))
            .unwrap_err();
            assert_eq!(panic.downcast_ref::<&str>(), Some(&"omg"));
            result["panic"] = json!(panic.downcast_ref::<&str>().unwrap());
            db.update(|_| Ok(())).unwrap();
        }
        "TestDB_View_Error" | "TestTx_ForEach_WithError" => {
            let r = if name == "TestDB_View_Error" {
                db.view(|_| Err(sentinel()))
            } else {
                db.update(|tx| {
                    seed(tx)?;
                    tx.for_each(|_, _| Err(sentinel()))
                })
            };
            assert!(is_sentinel(r));
            return Some(json!({"status":"error","class":"Io"}));
        }
        "TestTx_ForEach_NoError" => {
            let mut names = vec![];
            db.update(|tx| {
                seed(tx)?;
                tx.for_each(|k, _| {
                    names.push(String::from_utf8(k.to_vec()).unwrap());
                    Ok(())
                })
            })
            .unwrap();
            result["visited"] = json!(names);
        }
        "TestTx_OnCommit" | "TestTx_OnCommit_Rollback" => {
            let order = Arc::new(Mutex::new(Vec::new()));
            let r = db.update(|tx| {
                for n in [1, 2] {
                    let log = Arc::clone(&order);
                    tx.on_commit(move || log.lock().unwrap().push(n));
                }
                seed(tx)?;
                if name.ends_with("_Rollback") {
                    Err(sentinel())
                } else {
                    Ok(())
                }
            });
            let rollback = r.is_err();
            if rollback {
                assert!(is_sentinel(r));
            }
            result["rollback"] = json!(rollback);
            result["order"] = json!(*order.lock().unwrap());
        }
        "TestDB_BeginRW" => {
            let tx = db.begin_writable().unwrap();
            result["writable"] = json!(tx.is_writable());
            result["same_db"] = json!(tx.db().path() == db.path());
            tx.commit().unwrap();
        }
        "TestDB_Update" => {
            db.update(|tx| {
                seed(tx)?;
                let b = tx.bucket(b"widgets").unwrap();
                b.put(b"baz", b"bat")?;
                b.delete(b"foo")
            })
            .unwrap();
            db.view(|tx| {
                let b = tx.bucket(b"widgets").unwrap();
                result["deleted"] = json!(b.get(b"foo").is_none());
                result["kept"] = json!(std::str::from_utf8(b.get(b"baz").unwrap()).unwrap());
                Ok(())
            })
            .unwrap();
        }
        "TestTx_Check_ReadOnly" | "TestDB_Open_ReadOnly" => {
            db.update(seed).unwrap();
            db.close().unwrap();
            db = open(true);
            assert!(db.is_read_only());
            db.view(|tx| {
                assert_eq!(
                    tx.bucket(b"widgets").unwrap().get(b"foo"),
                    Some(&b"bar"[..])
                );
                if name == "TestTx_Check_ReadOnly" {
                    result["check_errors"] = std::thread::scope(|s| {
                        let checks = [0, 1].map(|_| s.spawn(|| tx.check(Default::default()).len()));
                        json!(checks.map(|h| h.join().unwrap()))
                    });
                }
                Ok(())
            })
            .unwrap();
            if name == "TestDB_Open_ReadOnly" {
                assert!(matches!(db.begin_writable(), Err(Error::DatabaseReadOnly)));
                return Some(json!({"status":"error","class":"DatabaseReadOnly"}));
            }
        }
        "TestTx_Bucket" | "TestCursor_Bucket" | "TestBucket_Bucket_IncompatibleValue" => {
            db.update(|tx| {
                seed(tx)?;
                let bucket = tx.bucket(b"widgets");
                match name {
                    "TestTx_Bucket" => result["found"] = json!(bucket.is_some()),
                    "TestCursor_Bucket" => {
                        let b = bucket.unwrap();
                        result["owner"] = json!(b.cursor().bucket().name() == b.name());
                    }
                    _ => result["missing"] = json!(bucket.unwrap().bucket(b"foo").is_none()),
                }
                Ok(())
            })
            .unwrap();
        }
        "TestTx_Cursor" => {
            db.update(|tx| {
                tx.create_bucket(b"widgets")?;
                tx.create_bucket(b"woojits")?;
                let c = tx.cursor();
                let mut names = vec![];
                let mut entry = c.first();
                while let Some(item) = entry {
                    assert!(item.value().is_none());
                    names.push(String::from_utf8(item.key().to_vec()).unwrap());
                    entry = c.next();
                }
                result["names"] = json!(names);
                Ok(())
            })
            .unwrap();
        }
        "TestBucket_Sequence" => {
            let mut numbers = vec![];
            db.update(|tx| {
                let b = tx.create_bucket(b"0")?;
                numbers.push(b.sequence()?);
                b.set_sequence(1000)?;
                numbers.push(b.sequence()?);
                Ok(())
            })
            .unwrap();
            db.view(|tx| {
                numbers.push(tx.bucket(b"0").unwrap().sequence()?);
                Ok(())
            })
            .unwrap();
            result["numbers"] = json!(numbers);
        }
        "TestBucket_Put_Single"
        | "TestBucket_Put_Multiple"
        | "TestBucket_Delete_Quick"
        | "TestCursor_QuickCheck"
        | "TestCursor_QuickCheck_Reverse" => result["records"] = cursors::quick(path, name, size),
        "TestCursor_Delete"
        | "TestCursor_Seek_Large"
        | "TestCursor_RepeatOperations"
        | "TestCursor_First_EmptyPages"
        | "TestCursor_Last_EmptyPages" => result["positions"] = cursors::positions(&db, name),
        "TestTx_CopyFile_Error_Meta" | "TestTx_CopyFile_Error_Normal" => {
            result["accepted"] = cursors::failed_export(&db, path, name)
        }
        "TestTx_Rollback" => {
            let mut stored = Vec::new();
            for unsynced in [false, true] {
                let d = DB::open_with(
                    path.with_extension(format!("db-{unsynced}")),
                    Options::default()
                        .page_size(size)
                        .no_freelist_sync(unsynced),
                )
                .unwrap();
                d.update(|tx| {
                    tx.create_bucket(b"mybucket")?;
                    Ok(())
                })
                .unwrap();
                let tx = d.begin_writable().unwrap();
                tx.bucket(b"mybucket").unwrap().put(b"k", b"v").unwrap();
                tx.rollback().unwrap();
                d.view(|tx| {
                    stored.push(tx.bucket(b"mybucket").unwrap().get(b"k").is_some());
                    Ok(())
                })
                .unwrap();
                d.close().unwrap();
            }
            assert_eq!(stored, [false, false]);
            result["stored"] = json!(stored);
        }
        _ => result["bucket_case"] = buckets::exercise(&db, name)?,
    }
    db.view(|tx| {
        result["visible"] = json!(tx.bucket(b"widgets").is_some());
        Ok(())
    })
    .unwrap();
    Some(result)
}

pub fn run(name: &str, size: usize, dir: &Path) -> Option<(Vec<Value>, Vec<Value>)> {
    let rust = exercise(name, size, &dir.join("rust.db"))?;
    let go = Command::new(common::interop_bin())
        .arg("callback")
        .arg(dir.join("go.db"))
        .arg(name)
        .arg(size.to_string())
        .output()
        .unwrap();
    assert!(
        go.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&go.stderr)
    );
    let event = |outcome: Value| vec![json!({"kind":name,"outcome":outcome})];
    Some((
        event(serde_json::from_slice(&go.stdout).unwrap()),
        event(rust),
    ))
}
