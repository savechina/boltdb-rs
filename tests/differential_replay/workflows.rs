//! Executable translations of pinned tests. Both engines consume the same ops.
use super::*;
use ReplayOp::*;

pub fn operations(name: &str, dataset: &Value) -> Option<Vec<ReplayOp>> {
    let inputs = dataset["inputs"]["source_inputs"].as_array()?;
    let root = vec![b"widgets".to_vec()];
    let child = |key: &[u8]| vec![root[0].clone(), key.to_vec()];
    let put = |key: &[u8], value: &[u8]| Put {
        path: root.clone(),
        key: key.to_vec(),
        value: value.to_vec(),
    };
    let get = |key: &[u8]| Get {
        path: root.clone(),
        key: key.to_vec(),
    };
    let delete = |key: &[u8]| Delete {
        path: root.clone(),
        key: key.to_vec(),
    };
    let create = CreateBucket(root.clone());
    let mut ops = vec![BeginWrite, create.clone()];
    match name {
        "TestBucket_Get_NonExistent" => ops.push(get(b"foo")),
        "TestBucket_Get_FromNode" | "TestBucket_Put" => {
            ops.extend([put(b"foo", b"bar"), get(b"foo")])
        }
        "TestBucket_Get_IncompatibleValue" => {
            ops.extend([CreateBucket(child(b"foo")), get(b"foo")])
        }
        "TestBucket_Put_Repeat" => {
            ops.extend([put(b"foo", b"bar"), put(b"foo", b"baz"), get(b"foo")])
        }
        "TestBucket_Put_Large" => {
            let count = inputs[3].as_str()?.parse::<usize>().ok()?;
            let factor = inputs[4].as_str()?.parse::<usize>().ok()?;
            assert_eq!((count, factor), (100, 200));
            for i in 1..count {
                ops.push(put(
                    &vec![b'0'; i * factor],
                    &vec![b'X'; (count - i) * factor],
                ));
            }
            ops.push(Commit);
            for i in 1..count {
                ops.push(get(&vec![b'0'; i * factor]));
            }
            return Some(ops);
        }
        "TestBucket_Put_IncompatibleValue" => {
            ops.extend([CreateBucket(child(b"foo")), put(b"foo", b"bar")])
        }
        "TestBucket_Delete" => ops.extend([put(b"foo", b"bar"), delete(b"foo"), get(b"foo")]),
        "TestBucket_Delete_Large" => {
            let keys: Vec<_> = (0..100).map(|i| i.to_string()).collect();
            ops.extend(keys.iter().map(|k| put(k.as_bytes(), &[b'*'; 1024])));
            ops.extend([Commit, BeginWrite]);
            ops.extend(keys.iter().map(|k| delete(k.as_bytes())));
            ops.push(Commit);
            ops.extend(keys.iter().map(|k| get(k.as_bytes())));
            return Some(ops);
        }
        "TestBucket_Delete_NonExisting" => ops.extend([
            CreateBucket(child(b"nested")),
            Commit,
            BeginWrite,
            delete(b"foo"),
            ForEach(root.clone()),
        ]),
        "TestBucket_Delete_Bucket" => ops.extend([CreateBucket(child(b"foo")), delete(b"foo")]),
        "TestBucket_DeleteBucket_Nested" | "TestBucket_DeleteBucket_Nested2" => {
            let mut path = child(b"foo");
            path.push(b"bar".to_vec());
            ops.extend([
                CreateBucket(child(b"foo")),
                CreateBucket(path.clone()),
                Put {
                    path,
                    key: b"baz".to_vec(),
                    value: b"bat".to_vec(),
                },
            ]);
            if name.ends_with('2') {
                ops.extend([Commit, BeginWrite, DeleteBucket(root.clone())]);
            } else {
                ops.push(DeleteBucket(child(b"foo")));
            }
        }
        "TestBucket_DeleteBucket_Large" => {
            ops.push(CreateBucket(child(b"foo")));
            ops.extend((0..1000).map(|i| Put {
                path: child(b"foo"),
                key: i.to_string().into_bytes(),
                value: format!("{i:0100}").into_bytes(),
            }));
            ops.extend([Commit, BeginWrite, DeleteBucket(root.clone())]);
        }
        "TestBucket_CreateBucket_IncompatibleValue" => {
            ops.extend([put(b"foo", b"bar"), CreateBucket(child(b"foo"))])
        }
        "TestBucket_DeleteBucket_IncompatibleValue" => {
            ops.extend([put(b"foo", b"bar"), DeleteBucket(child(b"foo"))])
        }
        "TestBucket_NextSequence" => {
            let other = vec![b"woojits".to_vec()];
            ops.extend([
                CreateBucket(other.clone()),
                NextSequence(root.clone()),
                NextSequence(root.clone()),
                NextSequence(other),
            ]);
        }
        "TestBucket_NextSequence_Persist" => ops.extend([
            Commit,
            BeginWrite,
            NextSequence(root.clone()),
            Commit,
            BeginWrite,
            NextSequence(root.clone()),
        ]),
        "TestBucket_ForEach" => {
            ops.extend([
                put(b"foo", b"0000"),
                put(b"baz", b"0001"),
                put(b"bar", b"0002"),
                CreateBucket(child(b"csubbucket")),
                ForEach(root.clone()),
                Commit,
                ForEach(root),
            ]);
            return Some(ops);
        }
        "TestBucket_Put_EmptyKey" => ops.extend([put(b"", b"bar"), put(b"", b"bar")]),
        "TestBucket_Put_KeyTooLarge" => ops.push(put(&vec![0; 32769], b"bar")),
        "TestCursor_Seek" => {
            ops.extend([
                put(b"foo", b"0001"),
                put(b"bar", b"0002"),
                put(b"baz", b"0003"),
                CreateBucket(child(b"bkt")),
                Commit,
            ]);
            for key in ["bar", "bas", "", "zzz", "bkt"] {
                ops.push(Seek {
                    path: root.clone(),
                    key: key.as_bytes().to_vec(),
                });
            }
            return Some(ops);
        }
        "TestCursor_EmptyBucket" | "TestCursor_EmptyBucketReverse" => {
            ops.extend([
                Commit,
                if name.ends_with("Reverse") {
                    Last(root)
                } else {
                    First(root)
                },
            ]);
            return Some(ops);
        }
        "TestCursor_Iterate_Leaf"
        | "TestCursor_LeafRootReverse"
        | "TestCursor_QuickCheck_BucketsOnly"
        | "TestCursor_QuickCheck_BucketsOnly_Reverse" => {
            if name.contains("BucketsOnly") {
                ops.extend([b"foo", b"bar", b"baz"].map(|k| CreateBucket(child(k))));
            } else {
                ops.extend([put(b"baz", b""), put(b"foo", &[0]), put(b"bar", &[1])]);
            }
            ops.push(Commit);
            let reverse = name.ends_with("Reverse");
            ops.push(if reverse {
                Last(root.clone())
            } else {
                First(root.clone())
            });
            for _ in 0..3 {
                ops.push(if reverse {
                    Prev(root.clone())
                } else {
                    Next(root.clone())
                });
            }
            return Some(ops);
        }
        "TestCursor_Restart" => {
            ops.extend([
                put(b"bar", b""),
                put(b"foo", b""),
                Commit,
                First(root.clone()),
                Next(root.clone()),
                First(root.clone()),
                Next(root),
            ]);
            return Some(ops);
        }
        "TestTx_Get_NotFound" => ops.extend([put(b"foo", b"bar"), get(b"no_such_key")]),
        "TestTx_CreateBucket" => {
            ops.extend([Commit, ForEach(root)]);
            return Some(ops);
        }
        "TestTx_CreateBucketIfNotExists" => {
            let op = CreateBucketIfNotExists(root.clone());
            return Some(vec![BeginWrite, op.clone(), op, Commit, ForEach(root)]);
        }
        "TestTx_CreateBucketIfNotExists_ErrBucketNameRequired" => {
            return Some(vec![
                BeginWrite,
                CreateBucketIfNotExists(vec![vec![]]),
                Rollback,
            ]);
        }
        "TestTx_CreateBucket_ErrBucketNameRequired" => {
            return Some(vec![BeginWrite, CreateBucket(vec![vec![]]), Rollback]);
        }
        "TestTx_CreateBucket_ErrBucketExists" => ops.extend([Commit, BeginWrite, create]),
        "TestTx_DeleteBucket" => ops.extend([
            put(b"foo", b"bar"),
            Commit,
            BeginWrite,
            DeleteBucket(root.clone()),
            Commit,
            BeginWrite,
            create,
        ]),
        "TestTx_DeleteBucket_NotFound" => {
            return Some(vec![BeginWrite, DeleteBucket(root), Rollback]);
        }
        "TestTx_CopyFile" => {
            ops.extend([
                put(b"foo", b"bar"),
                put(b"baz", b"bat"),
                Commit,
                CopySnapshot,
            ]);
            return Some(ops);
        }
        _ => return None,
    }
    ops.push(Commit);
    Some(ops)
}
