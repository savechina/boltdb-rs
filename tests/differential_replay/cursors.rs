//! Observe native cursor positions. Re-seeking a key would mask stale cursor state.
use super::*;
use boltdb::{DB, Entry, Error, Options};
use serde_json::json;
use std::io::{self, Write};

pub fn quick(path: &Path, name: &str, size: usize) -> Value {
    let input = Command::new(common::interop_bin())
        .args(["quick-inputs", "-"])
        .output()
        .unwrap();
    assert!(input.status.success());
    let batches: Vec<Vec<[String; 2]>> = serde_json::from_slice(&input.stdout).unwrap();
    assert_eq!(batches.len(), 5);
    let mut results = Vec::new();
    let root = b"widgets";
    for (idx, batch) in batches.into_iter().enumerate() {
        let items: Vec<_> = batch
            .iter()
            .map(|[k, v]| (replay::unhex(k).unwrap(), replay::unhex(v).unwrap()))
            .collect();
        let db = DB::open_with(
            path.with_extension(format!("db-{idx}")),
            Options::default().page_size(size),
        )
        .unwrap();
        let single = name == "TestBucket_Put_Single";
        let mut records = Vec::new();
        db.update(|tx| {
            let b = tx.create_bucket(root)?;
            if !single {
                for (k, v) in &items {
                    b.put(k, v)?
                }
            }
            Ok(())
        })
        .unwrap();
        if single || name == "TestBucket_Delete_Quick" {
            for (j, (k, v)) in items.iter().enumerate() {
                db.update(|tx| {
                    let b = tx.bucket(root).unwrap();
                    if single { b.put(k, v) } else { b.delete(k) }
                })
                .unwrap();
                if single {
                    db.view(|tx| {
                        let b = tx.bucket(root).unwrap();
                        for (k, v) in &items[..=j] {
                            let found = b.get(k).unwrap();
                            assert_eq!(found, v);
                            records.push([replay::hex(k), replay::hex(found)]);
                        }
                        Ok(())
                    })
                    .unwrap()
                }
            }
        }
        db.view(|tx| {
            let b = tx.bucket(root).unwrap();
            match name {
                "TestBucket_Put_Multiple" => {
                    for (k, v) in &items {
                        let found = b.get(k).unwrap();
                        assert_eq!(found, v);
                        records.push([replay::hex(k), replay::hex(found)])
                    }
                }
                "TestBucket_Delete_Quick" => {
                    b.for_each(|_, _| panic!("record survived deletion"))?
                }
                "TestCursor_QuickCheck" | "TestCursor_QuickCheck_Reverse" => {
                    let reverse = name.ends_with("_Reverse");
                    let c = b.cursor();
                    let mut current = if reverse { c.last() } else { c.first() };
                    while let Some(e) = current {
                        records.push([replay::hex(e.key()), replay::hex(e.value().unwrap())]);
                        current = if reverse { c.prev() } else { c.next() };
                    }
                    let mut sorted = batch.clone();
                    sorted.sort();
                    if reverse {
                        sorted.reverse()
                    }
                    assert_eq!(records, sorted);
                }
                _ => assert!(single),
            }
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        results.push(records);
    }
    json!(results)
}

pub fn positions(db: &DB, name: &str) -> Value {
    let repeat = name == "TestCursor_RepeatOperations";
    let seek = name == "TestCursor_Seek_Large";
    let del = name == "TestCursor_Delete";
    let root: &[u8] = if repeat { b"data" } else { b"widgets" };
    let key = |i: u64| {
        if repeat {
            format!("{i:05}").into_bytes()
        } else {
            i.to_be_bytes().to_vec()
        }
    };
    let limit = if seek { 10000 } else { 1000 };
    db.update(|tx| {
        let b = tx.create_bucket(root)?;
        for i in (0..limit).step_by(if seek { 2 } else { 1 }) {
            let k = key(i);
            b.put(
                &k,
                if repeat {
                    &k
                } else if seek || del {
                    &[0; 100]
                } else {
                    &[]
                },
            )?;
        }
        if del {
            b.create_bucket(b"sub")?;
        }
        Ok(())
    })
    .unwrap();
    let mut out = Vec::new();
    let mut record =
        |e: Option<Entry<'_>>| out.push(e.map(|v| replay::hex(v.key())).unwrap_or_default());
    if repeat || seek {
        db.view(|tx| {
            let b = tx.bucket(root).unwrap();
            if seek {
                let c = b.cursor();
                for i in 0..limit {
                    let entry = c.seek(&key(i));
                    let expected = i + i % 2;
                    assert_eq!(
                        entry.as_ref().map(|e| e.key()),
                        (expected < limit).then(|| key(expected)).as_deref()
                    );
                    record(entry)
                }
                return Ok(());
            }
            for reverse in [false, true] {
                let c = b.cursor();
                if !reverse {
                    record(c.first());
                }
                record(c.seek(&key(if reverse { 998 } else { 2 })));
                let advance = || if reverse { c.prev() } else { c.next() };
                let retreat = || if reverse { c.next() } else { c.prev() };
                // Walk to the edge, attempt ten more steps, and then reverse.
                for _ in 0..if reverse { 1008 } else { 1007 } {
                    record(advance())
                }
                for _ in 0..1009 {
                    record(retreat())
                }
                for _ in 0..999 {
                    record(advance())
                }
            }
            Ok(())
        })
        .unwrap();
    } else {
        db.update(|tx| {
            let b = tx.bucket(root).unwrap();
            if del {
                let c = b.cursor();
                let mut e = c.first();
                for i in 0..500 {
                    assert_eq!(e.as_ref().unwrap().key(), key(i));
                    record(e);
                    c.delete()?;
                    e = c.next();
                }
                assert_eq!(c.seek(b"sub").unwrap().key(), b"sub");
                assert!(matches!(c.delete(), Err(Error::IncompatibleValue)));
                return Ok(());
            }
            let first = name == "TestCursor_First_EmptyPages";
            for i in if first { 0..600 } else { 200..1000 } {
                b.delete(&key(i))?;
            }
            let c = b.cursor();
            let mut e = if first { c.first() } else { c.last() };
            while e.is_some() {
                record(e);
                e = if first { c.next() } else { c.prev() }
            }
            Ok(())
        })
        .unwrap();
        if del {
            db.view(|tx| {
                let count = tx.bucket(root).unwrap().stats().key_n;
                assert_eq!(count, 501);
                out.push(count.to_string());
                Ok(())
            })
            .unwrap()
        }
    }
    json!(out)
}

struct LimitedWriter {
    bytes: Vec<u8>,
    limit: usize,
}
impl Write for LimitedWriter {
    fn write(&mut self, p: &[u8]) -> io::Result<usize> {
        let n = p.len().min(self.limit - self.bytes.len());
        if n == 0 && !p.is_empty() {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        self.bytes.extend_from_slice(&p[..n]);
        Ok(n)
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

pub fn failed_export(db: &DB, path: &Path, name: &str) -> Value {
    db.update(|tx| {
        let b = tx.create_bucket(b"widgets")?;
        b.put(b"foo", b"bar")?;
        b.put(b"baz", b"bat")
    })
    .unwrap();
    let limit = if name.ends_with("_Meta") {
        0
    } else {
        3 * db.info().page_size
    };
    let mut writer = LimitedWriter {
        bytes: Vec::new(),
        limit,
    };
    let copy = path.with_extension("db.copy");
    db.view(|tx|{assert!(matches!(tx.write_to(&mut writer),Err(Error::Io(e)) if e.kind()==io::ErrorKind::UnexpectedEof));tx.copy_file(&copy)}).unwrap();
    assert_eq!(writer.bytes, std::fs::read(copy).unwrap()[..limit]);
    json!(writer.bytes.len())
}
