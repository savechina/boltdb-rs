//! Open, mutate and reopen separate files with the two engines.
use super::*;
use boltdb::{DB, Error, Options};
use serde_json::json;
use std::fs;

fn corrupt(path: &Path, offset: usize) {
    use std::io::{Read, Seek, SeekFrom, Write};
    let mut f = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .open(path)
        .unwrap();
    f.seek(SeekFrom::Start(offset as u64)).unwrap();
    let mut byte = [0];
    f.read_exact(&mut byte).unwrap();
    f.seek(SeekFrom::Current(-1)).unwrap();
    f.write_all(&[byte[0] + 1]).unwrap();
}

fn exercise(name: &str, path: &Path) -> Option<Value> {
    let page = page_size::get();
    let open = || {
        DB::open(path).unwrap_or_else(|e| {
            panic!(
                "{name} len {}: {e}",
                fs::metadata(path).map(|m| m.len()).unwrap_or(0)
            )
        })
    };
    let size = || fs::metadata(path).unwrap().len();
    let reject = |class: &str| json!({"status":"error","class":class});
    let create = |n| {
        DB::open_with(path, Options::default().page_size(n))
            .unwrap()
            .close()
            .unwrap()
    };
    Some(match name {
        "TestOpen" => {
            let db = open();
            assert_eq!(db.path(), path);
            let result = json!({"same_path":db.path()==path});
            db.close().unwrap();
            result
        }
        "TestOpen_ErrPathRequired" | "TestOpen_ErrNotExists" | "TestDB_Open_ReadOnly_NoCreate" => {
            let target = match name {
                "TestOpen_ErrPathRequired" => Path::new("").to_owned(),
                "TestOpen_ErrNotExists" => path.join("bad-path"),
                _ => path.to_owned(),
            };
            let r = DB::open_with(
                target,
                Options::default().read_only(name == "TestDB_Open_ReadOnly_NoCreate"),
            );
            assert!(
                matches!(r,Err(Error::Io(e)) if e.kind()==std::io::ErrorKind::NotFound),
                "{name}"
            );
            assert!(!path.exists());
            reject("Io")
        }
        "TestOpen_ErrInvalid" => {
            fs::write(path, b"this is not a bolt database\n").unwrap();
            assert!(matches!(DB::open(path), Err(Error::Invalid)));
            reject("Invalid")
        }
        "TestOpen_ErrVersionMismatch" | "TestOpen_ErrChecksum" => {
            create(page);
            // Meta starts after the 16-byte page header. Alter version or pgid on both pages.
            let offset = if name == "TestOpen_ErrChecksum" {
                48
            } else {
                20
            };
            corrupt(path, offset);
            corrupt(path, page + offset);
            match DB::open(path) {
                Err(Error::VersionMismatch) if offset == 20 => reject("VersionMismatch"),
                Err(Error::Checksum) if offset == 48 => reject("Checksum"),
                _ => panic!("wrong open result for {name}"),
            }
        }
        "TestOpen_ReadPageSize_FromMeta1_OS" | "TestOpen_ReadPageSize_FromMeta1_Given" => {
            let mut sizes = Vec::new();
            let os = name.ends_with("_OS");
            for i in 0..=14 {
                let n = if os { page } else { 1024 << i };
                create(n);
                if i % 3 == 0 {
                    corrupt(path, 48)
                }
                let db = open();
                sizes.push(db.info().page_size);
                assert_eq!(db.info().page_size, n);
                db.close().unwrap();
                fs::remove_file(path).unwrap();
                if os {
                    break;
                }
            }
            json!({"pages":sizes})
        }
        "TestOpen_Check" => {
            let mut counts = Vec::new();
            for _ in 0..2 {
                let db = open();
                db.view(|tx| {
                    counts.push(tx.check(Default::default()).len());
                    Ok(())
                })
                .unwrap();
                db.close().unwrap();
            }
            assert_eq!(counts, [0, 0]);
            json!({"checks":counts})
        }
        "TestOpen_FileTooSmall" => {
            create(page);
            fs::OpenOptions::new()
                .write(true)
                .open(path)
                .unwrap()
                .set_len(page as u64)
                .unwrap();
            let original = fs::read(path).unwrap();
            assert!(matches!(DB::open(path), Err(Error::Invalid)));
            assert_eq!(original, fs::read(path).unwrap());
            fs::rename(path, path.with_extension("db.copy")).unwrap();
            json!({"length":original.len()})
        }
        "TestOpen_BigPage" => {
            let sizes = [2 * page, 4 * page].map(|n| {
                create(n);
                let len = size();
                fs::remove_file(path).unwrap();
                len
            });
            assert!(sizes[0] < sizes[1]);
            json!({"sizes":sizes})
        }
        "TestOpen_Size" => {
            let db = open();
            db.update(|tx| {
                let b = tx.create_bucket(b"data")?;
                for i in 0..10000 {
                    b.put(format!("{i:04}").as_bytes(), &[0; 1000])?;
                }
                Ok(())
            })
            .unwrap();
            db.close().unwrap();
            let before = size();
            let db = open();
            db.update(|tx| tx.bucket(b"data").unwrap().put(&[0], &[0]))
                .unwrap();
            db.close().unwrap();
            let bounded = before > 0 && size() > 0 && size() <= before + 5 * page as u64;
            assert!(bounded, "{before} -> {}", size());
            json!({"bounded":bounded})
        }
        "TestOpen_RecoverFreeList" => {
            let unsynced =
                || DB::open_with(path, Options::default().no_freelist_sync(true)).unwrap();
            let db = unsynced();
            db.update(|tx| {
                for i in 0..100 {
                    let k = i.to_string();
                    tx.create_bucket(k.as_bytes())?
                        .put(k.as_bytes(), &[0; 8192])?;
                }
                Ok(())
            })
            .unwrap();
            db.update(|tx| {
                for i in 0..50 {
                    let k = i.to_string();
                    tx.bucket(k.as_bytes()).unwrap().delete(k.as_bytes())?;
                }
                Ok(())
            })
            .unwrap();
            db.close().unwrap();
            let db = unsynced();
            let before = db.stats().free_page_n;
            db.close().unwrap();
            let db = open();
            let after = db.stats().free_page_n;
            db.close().unwrap();
            let recovered = before > 0 && after >= before - 1;
            assert!(recovered, "{before} -> {after}");
            json!({"recovered":recovered})
        }
        _ => return None,
    })
}
pub fn run(name: &str, dir: &Path) -> Option<(Vec<Value>, Vec<Value>)> {
    let rust = exercise(name, &dir.join("rust.db"))?;
    let go = Command::new(common::interop_bin())
        .arg("open-case")
        .arg(dir.join("go.db"))
        .arg(name)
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
