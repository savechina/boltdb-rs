//! Bucket structure, statistics and callback observations.
use super::callbacks::{is_sentinel, sentinel};
use boltdb::{Bucket, BucketStructure, DB};
use serde_json::{Value, json};

fn inspect(node: &BucketStructure) -> Value {
    let mut out = json!({"name":node.name,"keyN":node.key_n});
    if !node.children.is_empty() {
        out["buckets"] = Value::Array(node.children.iter().map(inspect).collect())
    }
    out
}

fn check(db: &DB) {
    db.view(|tx| {
        assert!(tx.check(Default::default()).is_empty());
        Ok(())
    })
    .unwrap();
}

fn children(b: &Bucket<'_>) -> Vec<String> {
    let mut names = Vec::new();
    b.for_each_bucket(|k, _| {
        names.push(String::from_utf8(k.to_vec()).unwrap());
        Ok(())
    })
    .unwrap();
    names
}

pub fn exercise(db: &DB, name: &str) -> Option<Value> {
    let root = b"widgets";
    let mut result = Value::Null;
    match name {
        "TestBucket_Get_Capacity" => {
            db.update(|tx| tx.create_bucket(b"bucket")?.put(b"key", b"val"))
                .unwrap();
            db.view(|tx| {
                let b = tx.bucket(b"bucket").unwrap();
                let c = b.cursor();
                let entry = c.first().unwrap();
                // Rust's read-only slices cannot be extended in place.
                let append = |v: &[u8]| String::from_utf8([v, b"123"].concat()).unwrap();
                result = json!([
                    append(entry.key()),
                    append(entry.value().unwrap()),
                    std::str::from_utf8(b.get(b"key").unwrap()).unwrap()
                ]);
                Ok(())
            })
            .unwrap();
        }
        "TestBucket_ForEachBucket" | "TestBucket_ForEachBucket_NoBuckets" => {
            let nested = name == "TestBucket_ForEachBucket";
            let mut visits = Vec::new();
            db.update(|tx| {
                let b = tx.create_bucket(root)?;
                b.put(b"foo", b"0000")?;
                if nested {
                    b.create_bucket(b"zsubbucket")?;
                }
                b.put(b"baz", b"0001")?;
                b.put(b"bar", b"0002")?;
                if nested {
                    b.create_bucket(b"csubbucket")?;
                }
                visits.push(children(&b));
                Ok(())
            })
            .unwrap();
            db.view(|tx| {
                visits.push(children(&tx.bucket(root).unwrap()));
                Ok(())
            })
            .unwrap();
            result = json!(visits)
        }
        "TestBucket_ForEach_ShortCircuit" => {
            db.update(|tx| {
                let b = tx.create_bucket(root)?;
                for k in [b"bar", b"baz", b"foo"] {
                    b.put(k, b"0000")?;
                }
                let mut seen = Vec::new();
                let r = b.for_each(|k, _| {
                    seen.push(String::from_utf8(k.to_vec()).unwrap());
                    if k == b"baz" {
                        return Err(sentinel());
                    }
                    Ok(())
                });
                assert!(is_sentinel(r));
                assert_eq!(seen, ["bar", "baz"]);
                result = json!(seen);
                Ok(())
            })
            .unwrap();
        }
        "TestBucket_Stats_Small" | "TestBucket_Stats_EmptyBucket" | "TestBucket_Stats_Nested" => {
            let root: &[u8] = if name.ends_with("_Nested") {
                b"foo"
            } else {
                b"whozawhats"
            };
            db.update(|tx| {
                let mut b = tx.create_bucket(root)?;
                if name.ends_with("_Small") {
                    b.put(b"foo", b"bar")?;
                }
                if name.ends_with("_Nested") {
                    for i in 0..100 {
                        let k = format!("{i:02}");
                        b.put(k.as_bytes(), k.as_bytes())?;
                    }
                    for child in [b"bar", b"baz"] {
                        b = b.create_bucket(child)?;
                        for i in 0..10 {
                            let k = i.to_string();
                            b.put(k.as_bytes(), k.as_bytes())?;
                        }
                    }
                }
                Ok(())
            })
            .unwrap();
            check(db);
            db.view(|tx| {
                let s = tx.bucket(root).unwrap().stats();
                result = json!([
                    s.branch_page_n,
                    s.branch_overflow_n,
                    s.leaf_page_n,
                    s.leaf_overflow_n,
                    s.key_n,
                    s.depth,
                    s.branch_alloc,
                    s.branch_inuse,
                    s.leaf_alloc,
                    s.leaf_inuse,
                    s.bucket_n,
                    s.inline_bucket_n,
                    s.inline_bucket_inuse
                ]);
                Ok(())
            })
            .unwrap();
        }
        "TestBucket_Inspect" => {
            db.update(|tx| {
                for (name, n) in [
                    ("b1", 3),
                    ("b2", 4),
                    ("b1_1", 6),
                    ("b1_2", 7),
                    ("b1_3", 8),
                    ("b2_1", 10),
                    ("b2_2", 12),
                    ("b2_3", 11),
                    ("b2_2_1", 2),
                    ("b2_2_2", 3),
                ] {
                    let mut b = if let Some((first, _)) = name.split_once('_') {
                        tx.bucket(first.as_bytes()).unwrap()
                    } else {
                        tx.create_bucket(name.as_bytes())?
                    };
                    if let Some((parent, _)) = name.rsplit_once('_') {
                        if parent.contains('_') {
                            b = b.bucket(parent.as_bytes()).unwrap();
                        }
                        b = b.create_bucket(name.as_bytes())?;
                    }
                    for i in 0..n {
                        let k = format!("{i:02}");
                        b.put(k.as_bytes(), k.as_bytes())?;
                    }
                }
                Ok(())
            })
            .unwrap();
            check(db);
            db.view(|tx| {
                result = inspect(&tx.inspect());
                Ok(())
            })
            .unwrap();
        }
        "TestBucket_Nested" => {
            db.update(|tx| {
                let b = tx.create_bucket(root)?;
                b.create_bucket(b"foo")?;
                b.put(b"bar", b"0000")
            })
            .unwrap();
            check(db);
            db.update(|tx| tx.bucket(root).unwrap().put(b"bar", b"xxxx"))
                .unwrap();
            check(db);
            db.update(|tx| {
                let b = tx.bucket(root).unwrap();
                for i in 0..10000 {
                    let k = i.to_string();
                    b.put(k.as_bytes(), k.as_bytes())?;
                }
                Ok(())
            })
            .unwrap();
            check(db);
            db.update(|tx| {
                tx.bucket(root)
                    .unwrap()
                    .bucket(b"foo")
                    .unwrap()
                    .put(b"baz", b"yyyy")
            })
            .unwrap();
            check(db);
            db.view(|tx| {
                let b = tx.bucket(root).unwrap();
                let child = b.bucket(b"foo").unwrap();
                let read = |bucket: &Bucket<'_>, k: &[u8]| {
                    String::from_utf8(bucket.get(k).unwrap().to_vec()).unwrap()
                };
                let mut values = vec![read(&b, b"bar"), read(&child, b"baz")];
                for i in 0..10000 {
                    values.push(read(&b, i.to_string().as_bytes()));
                }
                result = json!(values);
                Ok(())
            })
            .unwrap();
        }
        _ => return None,
    }
    Some(result)
}
