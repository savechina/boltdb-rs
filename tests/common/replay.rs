#![allow(dead_code)]

use boltdb::{Bucket, DB, Error, Options, Tx};
use serde_json::{Value, json};
use std::collections::HashMap;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Header {
    pub page_size: usize,
    pub value_size: usize,
    pub seed: u64,
}

impl Header {
    pub fn to_json(self) -> Value {
        json!({"page_size": self.page_size, "value_size": self.value_size, "seed": self.seed})
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        Some(Self {
            page_size: value.get("page_size")?.as_u64()? as usize,
            value_size: value.get("value_size")?.as_u64()? as usize,
            seed: value.get("seed")?.as_u64()?,
        })
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ReplayOp {
    ManagedPut {
        path: Vec<Vec<u8>>,
        key: Vec<u8>,
        value: Vec<u8>,
    },
    CopySnapshot,
    BeginWrite,
    Commit,
    Rollback,
    CreateBucket(Vec<Vec<u8>>),
    CreateBucketIfNotExists(Vec<Vec<u8>>),
    DeleteBucket(Vec<Vec<u8>>),
    MoveBucket {
        child: Vec<u8>,
        source: Vec<Vec<u8>>,
        dest: Vec<Vec<u8>>,
    },
    Put {
        path: Vec<Vec<u8>>,
        key: Vec<u8>,
        value: Vec<u8>,
    },
    Delete {
        path: Vec<Vec<u8>>,
        key: Vec<u8>,
    },
    Get {
        path: Vec<Vec<u8>>,
        key: Vec<u8>,
    },
    Seek {
        path: Vec<Vec<u8>>,
        key: Vec<u8>,
    },
    First(Vec<Vec<u8>>),
    Last(Vec<Vec<u8>>),
    Next(Vec<Vec<u8>>),
    Prev(Vec<Vec<u8>>),
    CursorDelete(Vec<Vec<u8>>),
    ForEach(Vec<Vec<u8>>),
    NextSequence(Vec<Vec<u8>>),
}

impl ReplayOp {
    pub fn kind(&self) -> &'static str {
        match self {
            ReplayOp::ManagedPut { .. } => "managed_put",
            ReplayOp::CopySnapshot => "copy_snapshot",
            ReplayOp::BeginWrite => "begin_write",
            ReplayOp::Commit => "commit",
            ReplayOp::Rollback => "rollback",
            ReplayOp::CreateBucket(_) => "create_bucket",
            ReplayOp::CreateBucketIfNotExists(_) => "create_bucket_if_not_exists",
            ReplayOp::DeleteBucket(_) => "delete_bucket",
            ReplayOp::MoveBucket { .. } => "move_bucket",
            ReplayOp::Put { .. } => "put",
            ReplayOp::Delete { .. } => "delete",
            ReplayOp::Get { .. } => "get",
            ReplayOp::Seek { .. } => "seek",
            ReplayOp::First(_) => "first",
            ReplayOp::Last(_) => "last",
            ReplayOp::Next(_) => "next",
            ReplayOp::Prev(_) => "prev",
            ReplayOp::CursorDelete(_) => "cursor_delete",
            ReplayOp::ForEach(_) => "for_each",
            ReplayOp::NextSequence(_) => "next_sequence",
        }
    }

    pub fn to_json(&self) -> Value {
        let path = |segments: &[Vec<u8>]| segments.iter().map(|s| hex(s)).collect::<Vec<_>>();
        match self {
            ReplayOp::BeginWrite => json!({"kind": "begin_write"}),
            ReplayOp::Commit => json!({"kind": "commit"}),
            ReplayOp::Rollback => json!({"kind": "rollback"}),
            ReplayOp::CreateBucket(p) => json!({"kind": "create_bucket", "path": path(p)}),
            ReplayOp::CreateBucketIfNotExists(p) => {
                json!({"kind": "create_bucket_if_not_exists", "path": path(p)})
            }
            ReplayOp::DeleteBucket(p) => json!({"kind": "delete_bucket", "path": path(p)}),
            ReplayOp::MoveBucket {
                child,
                source,
                dest,
            } => json!({
                "kind": "move_bucket",
                "child": hex(child),
                "source": path(source),
                "dest": path(dest),
            }),
            ReplayOp::CopySnapshot => json!({"kind":self.kind()}),
            ReplayOp::ManagedPut {
                path: p,
                key,
                value,
            }
            | ReplayOp::Put {
                path: p,
                key,
                value,
            } => json!({
                "kind": self.kind(),
                "path": path(p),
                "key": hex(key),
                "value": hex(value),
            }),
            ReplayOp::Delete { path: p, key } => {
                json!({"kind": "delete", "path": path(p), "key": hex(key)})
            }
            ReplayOp::Get { path: p, key } => {
                json!({"kind": "get", "path": path(p), "key": hex(key)})
            }
            ReplayOp::Seek { path: p, key } => {
                json!({"kind": "seek", "path": path(p), "key": hex(key)})
            }
            ReplayOp::First(p) => json!({"kind": "first", "path": path(p)}),
            ReplayOp::Last(p) => json!({"kind": "last", "path": path(p)}),
            ReplayOp::Next(p) => json!({"kind": "next", "path": path(p)}),
            ReplayOp::Prev(p) => json!({"kind": "prev", "path": path(p)}),
            ReplayOp::CursorDelete(p) => json!({"kind": "cursor_delete", "path": path(p)}),
            ReplayOp::ForEach(p) => json!({"kind": "for_each", "path": path(p)}),
            ReplayOp::NextSequence(p) => json!({"kind": "next_sequence", "path": path(p)}),
        }
    }

    pub fn from_json(value: &Value) -> Option<Self> {
        let kind = value.get("kind")?.as_str()?;
        let path = |field: &str| -> Option<Vec<Vec<u8>>> {
            value
                .get(field)?
                .as_array()?
                .iter()
                .map(|segment| unhex(segment.as_str()?))
                .collect()
        };
        let bytes = |field: &str| -> Option<Vec<u8>> { unhex(value.get(field)?.as_str()?) };
        Some(match kind {
            "managed_put" => ReplayOp::ManagedPut {
                path: path("path")?,
                key: bytes("key")?,
                value: bytes("value")?,
            },
            "copy_snapshot" => ReplayOp::CopySnapshot,
            "begin_write" => ReplayOp::BeginWrite,
            "commit" => ReplayOp::Commit,
            "rollback" => ReplayOp::Rollback,
            "create_bucket" => ReplayOp::CreateBucket(path("path")?),
            "create_bucket_if_not_exists" => ReplayOp::CreateBucketIfNotExists(path("path")?),
            "delete_bucket" => ReplayOp::DeleteBucket(path("path")?),
            "move_bucket" => ReplayOp::MoveBucket {
                child: bytes("child")?,
                source: path("source")?,
                dest: path("dest")?,
            },
            "put" => ReplayOp::Put {
                path: path("path")?,
                key: bytes("key")?,
                value: bytes("value")?,
            },
            "delete" => ReplayOp::Delete {
                path: path("path")?,
                key: bytes("key")?,
            },
            "get" => ReplayOp::Get {
                path: path("path")?,
                key: bytes("key")?,
            },
            "seek" => ReplayOp::Seek {
                path: path("path")?,
                key: bytes("key")?,
            },
            "first" => ReplayOp::First(path("path")?),
            "last" => ReplayOp::Last(path("path")?),
            "next" => ReplayOp::Next(path("path")?),
            "prev" => ReplayOp::Prev(path("path")?),
            "cursor_delete" => ReplayOp::CursorDelete(path("path")?),
            "for_each" => ReplayOp::ForEach(path("path")?),
            "next_sequence" => ReplayOp::NextSequence(path("path")?),
            _ => return None,
        })
    }
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

pub fn unhex(value: &str) -> Option<Vec<u8>> {
    if value.len() % 2 != 0 {
        return None;
    }
    let mut out = Vec::with_capacity(value.len() / 2);
    let bytes = value.as_bytes();
    for pair in bytes.chunks(2) {
        let digit = |b: u8| -> Option<u8> {
            match b {
                b'0'..=b'9' => Some(b - b'0'),
                b'a'..=b'f' => Some(b - b'a' + 10),
                b'A'..=b'F' => Some(b - b'A' + 10),
                _ => None,
            }
        };
        out.push((digit(pair[0])? << 4) | digit(pair[1])?);
    }
    Some(out)
}

pub fn encode_protocol(header: Header, ops: &[ReplayOp]) -> String {
    let mut lines = vec![header.to_json().to_string()];
    lines.extend(ops.iter().map(|op| op.to_json().to_string()));
    lines.join("\n") + "\n"
}

pub fn parse_protocol(text: &str) -> Option<(Header, Vec<ReplayOp>)> {
    let mut lines = text.lines();
    let header = Header::from_json(&serde_json::from_str(lines.next()?).ok()?)?;
    let mut ops = Vec::new();
    for line in lines {
        if line.trim().is_empty() {
            continue;
        }
        let value: Value = serde_json::from_str(line).ok()?;
        ops.push(ReplayOp::from_json(&value)?);
    }
    Some((header, ops))
}

fn next_rand(state: &mut u64) -> u64 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    *state
}

fn generated_value(state: &mut u64, size: usize) -> Vec<u8> {
    (0..size).map(|_| next_rand(state) as u8).collect()
}

pub fn generate_ops(seed: u64, value_size: usize) -> Vec<ReplayOp> {
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let r = b"r".to_vec();
    let p = b"p".to_vec();
    let c = b"c".to_vec();
    let mut ops = vec![
        ReplayOp::BeginWrite,
        ReplayOp::CreateBucketIfNotExists(vec![r.clone()]),
        ReplayOp::CreateBucketIfNotExists(vec![r.clone(), c.clone()]),
        ReplayOp::CreateBucket(vec![p.clone()]),
        ReplayOp::CreateBucket(vec![p.clone(), c.clone()]),
        ReplayOp::MoveBucket {
            child: c,
            source: vec![p.clone()],
            dest: vec![],
        },
        ReplayOp::DeleteBucket(vec![p]),
    ];
    for index in 0..4u8 {
        let key = vec![b'k', index];
        ops.push(ReplayOp::Put {
            path: vec![r.clone()],
            key: key.clone(),
            value: generated_value(&mut state, value_size),
        });
    }
    let seek_key = vec![b'k', 2];
    ops.push(ReplayOp::Get {
        path: vec![r.clone()],
        key: vec![b'k', 1],
    });
    ops.push(ReplayOp::Seek {
        path: vec![r.clone()],
        key: seek_key.clone(),
    });
    ops.push(ReplayOp::First(vec![r.clone()]));
    ops.push(ReplayOp::Next(vec![r.clone()]));
    ops.push(ReplayOp::Last(vec![r.clone()]));
    ops.push(ReplayOp::Prev(vec![r.clone()]));
    ops.push(ReplayOp::ForEach(vec![r.clone()]));
    ops.push(ReplayOp::NextSequence(vec![r.clone()]));
    ops.push(ReplayOp::Seek {
        path: vec![r.clone()],
        key: seek_key,
    });
    ops.push(ReplayOp::CursorDelete(vec![r.clone()]));
    ops.push(ReplayOp::Delete {
        path: vec![r.clone()],
        key: vec![b'k', 3],
    });
    ops.push(ReplayOp::Commit);
    ops.push(ReplayOp::BeginWrite);
    ops.push(ReplayOp::Put {
        path: vec![r.clone()],
        key: vec![b'z', 0],
        value: generated_value(&mut state, value_size),
    });
    ops.push(ReplayOp::Rollback);
    ops.push(ReplayOp::Get {
        path: vec![r.clone()],
        key: vec![b'z', 0],
    });
    ops
}

pub fn reduce_ops(ops: &[ReplayOp], fails: impl Fn(&[ReplayOp]) -> bool) -> Vec<ReplayOp> {
    let mut current = ops.to_vec();
    let mut granularity = 2usize;
    while current.len() >= 2 {
        let chunk = current.len().div_ceil(granularity);
        let mut reduced = false;
        let mut start = 0;
        while start < current.len() {
            let end = (start + chunk).min(current.len());
            let candidate: Vec<_> = current[..start]
                .iter()
                .chain(current[end..].iter())
                .cloned()
                .collect();
            if fails(&candidate) {
                current = candidate;
                granularity = granularity.saturating_sub(1).max(2);
                reduced = true;
                break;
            }
            start += chunk;
        }
        if !reduced {
            if granularity >= current.len() {
                break;
            }
            granularity = (granularity * 2).min(current.len());
        }
    }
    current
}

pub fn classify_go_error(message: &str) -> &'static str {
    let lower = message.to_ascii_lowercase();
    if lower.contains("bucket not found") {
        "BucketNotFound"
    } else if lower.contains("bucket already exists") {
        "BucketExists"
    } else if lower.contains("incompatible value") {
        "IncompatibleValue"
    } else if lower.contains("bucket name required") {
        "BucketNameRequired"
    } else if lower.contains("key required") {
        "KeyRequired"
    } else if lower.contains("tx not writable") {
        "TxNotWritable"
    } else if lower.contains("tx closed") {
        "TxClosed"
    } else if lower.contains("same bucket") {
        "SameBuckets"
    } else if lower.contains("different database") {
        "DifferentDB"
    } else if lower.contains("read-only") {
        "DatabaseReadOnly"
    } else {
        "Invalid"
    }
}

fn error_class(error: &Error) -> &'static str {
    match error {
        Error::Io(_) => "Io",
        Error::DatabaseNotOpen => "DatabaseNotOpen",
        Error::Invalid => "Invalid",
        Error::InvalidMapping => "InvalidMapping",
        Error::VersionMismatch => "VersionMismatch",
        Error::Checksum => "Checksum",
        Error::Timeout => "Timeout",
        Error::TxNotWritable => "TxNotWritable",
        Error::TxClosed => "TxClosed",
        Error::TxManaged => "TxManaged",
        Error::FreePagesNotLoaded => "FreePagesNotLoaded",
        Error::DatabaseReadOnly => "DatabaseReadOnly",
        Error::BucketNotFound => "BucketNotFound",
        Error::BucketExists => "BucketExists",
        Error::BucketNameRequired => "BucketNameRequired",
        Error::KeyRequired => "KeyRequired",
        Error::KeyTooLarge => "KeyTooLarge",
        Error::ValueTooLarge => "ValueTooLarge",
        Error::IncompatibleValue => "IncompatibleValue",
        Error::SameBuckets => "SameBuckets",
        Error::DifferentDB => "DifferentDB",
        Error::CheckFailed(_) => "CheckFailed",
        Error::UnsupportedPlatform => "UnsupportedPlatform",
    }
}

fn error_outcome(error: &Error) -> Value {
    json!({"status": "error", "class": error_class(error)})
}

fn ok_value(error: boltdb::Result<Value>) -> Value {
    match error {
        Ok(value) => value,
        Err(error) => error_outcome(&error),
    }
}

fn resolve_bucket<'tx>(tx: &Tx<'tx>, path: &[Vec<u8>]) -> boltdb::Result<Bucket<'tx>> {
    let Some((first, rest)) = path.split_first() else {
        return Err(Error::BucketNotFound);
    };
    let mut bucket = tx.bucket(first).ok_or(Error::BucketNotFound)?;
    for name in rest {
        bucket = bucket.bucket(name).ok_or(Error::BucketNotFound)?;
    }
    Ok(bucket)
}

fn cursor_outcome(entry: Option<boltdb::Entry<'_>>) -> Value {
    match entry {
        Some(entry) => json!({
            "status": "ok",
            "key": hex(entry.key()),
            "value": entry.value().map(hex).map(Value::String),
        }),
        None => json!({"status": "ok", "key": null, "value": null}),
    }
}

fn read_get(tx: &Tx<'_>, path: &[Vec<u8>], key: &[u8]) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        json!({
            "status": "ok",
            "value": bucket.get(key).map(hex).map(Value::String),
        })
    }))
}

fn read_seek(
    tx: &Tx<'_>,
    path: &[Vec<u8>],
    key: &[u8],
    cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>,
) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        let cursor = bucket.cursor();
        let entry = cursor.seek(key);
        if let Some(entry) = &entry {
            cursors.insert(path.to_vec(), entry.key().to_vec());
        }
        cursor_outcome(entry)
    }))
}

fn read_first(
    tx: &Tx<'_>,
    path: &[Vec<u8>],
    cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>,
) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        let cursor = bucket.cursor();
        let entry = cursor.first();
        if let Some(entry) = &entry {
            cursors.insert(path.to_vec(), entry.key().to_vec());
        }
        cursor_outcome(entry)
    }))
}

fn read_last(tx: &Tx<'_>, path: &[Vec<u8>], cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        let cursor = bucket.cursor();
        let entry = cursor.last();
        if let Some(entry) = &entry {
            cursors.insert(path.to_vec(), entry.key().to_vec());
        }
        cursor_outcome(entry)
    }))
}

fn read_next(tx: &Tx<'_>, path: &[Vec<u8>], cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        let Some(last) = cursors.get(path).cloned() else {
            return json!({"status": "error", "class": "IncompatibleValue"});
        };
        let cursor = bucket.cursor();
        let entry = match cursor.seek(&last) {
            Some(entry) if entry.key() == last.as_slice() => cursor.next(),
            Some(entry) => {
                let found = cursor_outcome(Some(entry));
                if let Some(key) = found.get("key").and_then(Value::as_str) {
                    if let Some(key) = unhex(key) {
                        cursors.insert(path.to_vec(), key);
                    }
                }
                return found;
            }
            None => None,
        };
        if let Some(entry) = &entry {
            cursors.insert(path.to_vec(), entry.key().to_vec());
        }
        cursor_outcome(entry)
    }))
}

fn read_prev(tx: &Tx<'_>, path: &[Vec<u8>], cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>) -> Value {
    ok_value(resolve_bucket(tx, path).map(|bucket| {
        let Some(last) = cursors.get(path).cloned() else {
            return json!({"status": "error", "class": "IncompatibleValue"});
        };
        let cursor = bucket.cursor();
        let entry = match cursor.seek(&last) {
            Some(_) => cursor.prev(),
            None => cursor.last(),
        };
        if let Some(entry) = &entry {
            cursors.insert(path.to_vec(), entry.key().to_vec());
        }
        cursor_outcome(entry)
    }))
}

fn read_for_each(tx: &Tx<'_>, path: &[Vec<u8>]) -> Value {
    ok_value(resolve_bucket(tx, path).and_then(|bucket| {
        let mut entries = Vec::new();
        bucket.for_each(|key, value| {
            entries.push(json!([hex(key), value.map(hex).map(Value::String)]));
            Ok(())
        })?;
        Ok(json!({"status": "ok", "entries": entries}))
    }))
}

fn snapshot_bucket(name: &[u8], bucket: &Bucket<'_>) -> boltdb::Result<Value> {
    let mut values = Vec::new();
    bucket.for_each(|key, value| {
        if let Some(value) = value {
            values.push(json!([hex(key), hex(value)]));
        }
        Ok(())
    })?;
    let mut buckets = Vec::new();
    bucket.for_each_bucket(|child_name, child| {
        buckets.push(snapshot_bucket(child_name, child)?);
        Ok(())
    })?;
    Ok(json!({
        "name": hex(name),
        "sequence": bucket.sequence()?,
        "values": values,
        "buckets": buckets,
    }))
}

pub fn snapshot(db: &DB) -> boltdb::Result<Value> {
    let mut buckets = Vec::new();
    db.view(|tx| {
        tx.for_each(|name, bucket| {
            buckets.push(snapshot_bucket(name, bucket)?);
            Ok(())
        })
    })?;
    Ok(json!({"buckets": buckets}))
}

pub fn run_rust(path: &std::path::Path, header: Header, ops: &[ReplayOp]) -> Vec<Value> {
    let db = DB::open_with(
        path,
        Options::default().page_size(header.page_size).no_sync(true),
    )
    .expect("open replay database");
    let mut tx: Option<Tx<'_>> = None;
    let mut cursors: HashMap<Vec<Vec<u8>>, Vec<u8>> = HashMap::new();
    let mut records = Vec::new();
    for (step, op) in ops.iter().enumerate() {
        let mut committed = false;
        let outcome = match op {
            ReplayOp::ManagedPut { path, key, value } => {
                assert!(tx.is_none());
                let result = db.update(|write| {
                    create_bucket(write, path, true)?;
                    resolve_bucket(write, path)?.put(key, value)
                });
                committed = result.is_ok();
                ok_value(result.map(|_| json!({"status":"ok"})))
            }
            ReplayOp::CopySnapshot => {
                let copy = path.with_extension("db.copy");
                db.view(|read| read.copy_file(&copy)).unwrap();
                // Writable Windows mappings can extend the copy before byte comparison.
                let reopened = DB::open_with(copy, Options::default().read_only(true)).unwrap();
                json!({"snapshot":snapshot(&reopened).unwrap()})
            }
            ReplayOp::BeginWrite => {
                if tx.is_some() {
                    json!({"status": "error", "class": "TxClosed"})
                } else {
                    match db.begin_writable() {
                        Ok(next) => {
                            tx = Some(next);
                            cursors.clear();
                            json!({"status": "ok"})
                        }
                        Err(error) => error_outcome(&error),
                    }
                }
            }
            ReplayOp::Commit => {
                let Some(open) = tx.take() else {
                    records.push(json!({"step": step, "kind": "commit", "outcome": {"status": "error", "class": "TxClosed"}}));
                    continue;
                };
                match open.commit() {
                    Ok(()) => {
                        committed = true;
                        cursors.clear();
                        json!({"status": "ok"})
                    }
                    Err(error) => error_outcome(&error),
                }
            }
            ReplayOp::Rollback => {
                let Some(open) = tx.take() else {
                    records.push(json!({"step": step, "kind": "rollback", "outcome": {"status": "error", "class": "TxClosed"}}));
                    continue;
                };
                match open.rollback() {
                    Ok(()) => {
                        cursors.clear();
                        json!({"status": "ok"})
                    }
                    Err(error) => error_outcome(&error),
                }
            }
            ReplayOp::CreateBucket(p) => match tx.as_ref() {
                Some(tx) => ok_value(create_bucket(tx, p, false).map(|_| json!({"status": "ok"}))),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::CreateBucketIfNotExists(p) => match tx.as_ref() {
                Some(tx) => ok_value(create_bucket(tx, p, true).map(|_| json!({"status": "ok"}))),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::DeleteBucket(p) => match tx.as_ref() {
                Some(tx) => ok_value(delete_bucket(tx, p).map(|_| json!({"status": "ok"}))),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::MoveBucket {
                child,
                source,
                dest,
            } => match tx.as_ref() {
                Some(tx) => ok_value((|| {
                    let src = if source.is_empty() {
                        None
                    } else {
                        Some(resolve_bucket(tx, source)?)
                    };
                    let dst = if dest.is_empty() {
                        None
                    } else {
                        Some(resolve_bucket(tx, dest)?)
                    };
                    tx.move_bucket(child, src.as_ref(), dst.as_ref())?;
                    Ok(json!({"status": "ok"}))
                })()),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::Put {
                path: p,
                key,
                value,
            } => match tx.as_ref() {
                Some(tx) => ok_value(
                    resolve_bucket(tx, p)
                        .and_then(|bucket| bucket.put(key, value))
                        .map(|_| json!({"status": "ok"})),
                ),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::Delete { path: p, key } => match tx.as_ref() {
                Some(tx) => ok_value(
                    resolve_bucket(tx, p)
                        .and_then(|bucket| bucket.delete(key))
                        .map(|_| json!({"status": "ok"})),
                ),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::Get { path: p, key } => read_or_view(&tx, &db, |tx| read_get(tx, p, key)),
            ReplayOp::Seek { path: p, key } => {
                read_or_view_mut(&tx, &db, &mut cursors, |tx, cursors| {
                    read_seek(tx, p, key, cursors)
                })
            }
            ReplayOp::First(p) => read_or_view_mut(&tx, &db, &mut cursors, |tx, cursors| {
                read_first(tx, p, cursors)
            }),
            ReplayOp::Last(p) => read_or_view_mut(&tx, &db, &mut cursors, |tx, cursors| {
                read_last(tx, p, cursors)
            }),
            ReplayOp::Next(p) => read_or_view_mut(&tx, &db, &mut cursors, |tx, cursors| {
                read_next(tx, p, cursors)
            }),
            ReplayOp::Prev(p) => read_or_view_mut(&tx, &db, &mut cursors, |tx, cursors| {
                read_prev(tx, p, cursors)
            }),
            ReplayOp::CursorDelete(p) => match tx.as_ref() {
                Some(tx) => ok_value((|| {
                    let Some(key) = cursors.get(p) else {
                        return Ok(json!({"status": "error", "class": "IncompatibleValue"}));
                    };
                    resolve_bucket(tx, p)?.delete(key)?;
                    Ok(json!({"status": "ok"}))
                })()),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
            ReplayOp::ForEach(p) => read_or_view(&tx, &db, |tx| read_for_each(tx, p)),
            ReplayOp::NextSequence(p) => match tx.as_ref() {
                Some(tx) => ok_value(resolve_bucket(tx, p).and_then(|bucket| {
                    bucket
                        .next_sequence()
                        .map(|value| json!({"status": "ok", "value": value}))
                })),
                None => json!({"status": "error", "class": "TxClosed"}),
            },
        };
        records.push(json!({"step": step, "kind": op.kind(), "outcome": outcome}));
        if committed {
            match snapshot(&db) {
                Ok(snapshot) => {
                    records.push(json!({"step": step, "kind": "snapshot", "outcome": snapshot}))
                }
                Err(error) => records.push(
                    json!({"step": step, "kind": "snapshot", "outcome": error_outcome(&error)}),
                ),
            }
        }
    }
    let _ = tx.take();
    records
}

fn create_bucket(tx: &Tx<'_>, path: &[Vec<u8>], if_not_exists: bool) -> boltdb::Result<()> {
    let Some((first, rest)) = path.split_first() else {
        return Err(Error::BucketNameRequired);
    };
    if rest.is_empty() {
        if if_not_exists {
            tx.create_bucket_if_not_exists(first)?;
        } else {
            tx.create_bucket(first)?;
        }
        return Ok(());
    }
    let mut bucket = tx.bucket(first).ok_or(Error::BucketNotFound)?;
    for (index, name) in rest.iter().enumerate() {
        if index + 1 == rest.len() {
            if if_not_exists {
                bucket.create_bucket_if_not_exists(name)?;
            } else {
                bucket.create_bucket(name)?;
            }
        } else {
            bucket = bucket.bucket(name).ok_or(Error::BucketNotFound)?;
        }
    }
    Ok(())
}

fn delete_bucket(tx: &Tx<'_>, path: &[Vec<u8>]) -> boltdb::Result<()> {
    let Some((last, parent)) = path.split_last() else {
        return Err(Error::BucketNotFound);
    };
    if parent.is_empty() {
        tx.delete_bucket(last)
    } else {
        resolve_bucket(tx, parent)?.delete_bucket(last)
    }
}

fn read_or_view(tx: &Option<Tx<'_>>, db: &DB, f: impl FnOnce(&Tx<'_>) -> Value) -> Value {
    if let Some(tx) = tx.as_ref() {
        return f(tx);
    }
    let read = db.begin().expect("begin replay view");
    let outcome = f(&read);
    let _ = read.rollback();
    outcome
}

fn read_or_view_mut(
    tx: &Option<Tx<'_>>,
    db: &DB,
    cursors: &mut HashMap<Vec<Vec<u8>>, Vec<u8>>,
    f: impl FnOnce(&Tx<'_>, &mut HashMap<Vec<Vec<u8>>, Vec<u8>>) -> Value,
) -> Value {
    if let Some(tx) = tx.as_ref() {
        return f(tx, cursors);
    }
    let read = db.begin().expect("begin replay view");
    let outcome = f(&read, cursors);
    let _ = read.rollback();
    outcome
}
