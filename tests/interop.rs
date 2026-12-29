//! Cross-implementation parity (goal): Go bbolt v1.4.0 writes → Rust reads,
//! and Rust writes → Go reads. Builds `tests/go/bin/interop` on demand and
//! fails if either direction cannot execute.
mod common;

use boltdb::{Bucket, DB, FreelistType, Options, Tx};
use std::collections::BTreeMap;
use std::process::Command;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

fn interop_bin() -> &'static str {
    static BIN: OnceLock<String> = OnceLock::new();
    BIN.get_or_init(|| {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
        let bin = root.join("tests/go/bin/interop");
        let tmp = root.join(format!("tests/go/bin/interop.{}.tmp", std::process::id()));
        let status = Command::new("go")
            .args([
                "build",
                "-o",
                tmp.to_str().expect("interop temp path is UTF-8"),
                "./interop",
            ])
            .current_dir(root.join("tests/go"))
            .status()
            .expect("go build tests/go/interop");
        assert!(status.success(), "go build tests/go/interop failed");
        std::fs::rename(&tmp, &bin).expect("install tests/go/bin/interop");
        bin.to_str().expect("interop path is UTF-8").to_string()
    })
}

static GO_TO_RUST: AtomicUsize = AtomicUsize::new(0);
static RUST_TO_GO: AtomicUsize = AtomicUsize::new(0);

#[test]
fn interop_executes_both_directions() {
    let bin = interop_bin();

    let go_db = common::TempDb::new();
    let status = Command::new(bin)
        .args(["write", go_db.path().to_str().unwrap()])
        .status()
        .unwrap();
    assert!(status.success(), "go write failed");
    let db = DB::open(go_db.path()).unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"users").unwrap().get(b"alice"),
            Some(b"1".as_slice())
        );
        Ok(())
    })
    .unwrap();
    GO_TO_RUST.fetch_add(1, Ordering::SeqCst);

    let rust_db = common::TempDb::new();
    {
        let db = DB::open_with(rust_db.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"users")?.put(b"alice", b"1")?;
            Ok(())
        })
        .unwrap();
    }
    let status = Command::new(bin)
        .args(["read", rust_db.path().to_str().unwrap()])
        .status()
        .unwrap();
    assert!(status.success(), "go read failed");
    RUST_TO_GO.fetch_add(1, Ordering::SeqCst);

    assert!(GO_TO_RUST.load(Ordering::SeqCst) >= 1);
    assert!(RUST_TO_GO.load(Ordering::SeqCst) >= 1);
}

#[test]
fn rust_reads_go_written_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    let out = Command::new(bin)
        .args(["write", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write failed: {:?}", out);

    let db = DB::open(&path).unwrap();
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));
        assert_eq!(users.get(b"bob"), Some(b"2".as_slice()));
        let nums = tx.bucket(b"nums").expect("nums bucket");
        assert_eq!(nums.get(b"n1"), Some(b"100".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_written_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            b.put(b"bob", b"2")?;
            let n = tx.create_bucket(b"nums")?;
            n.put(b"n1", b"100")?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read failed: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"alice\":\"1\""), "json: {json}");
    assert!(json.contains("\"bob\":\"2\""), "json: {json}");
    assert!(json.contains("\"n1\":\"100\""), "json: {json}");
}

#[test]
fn rust_reads_go_nested_and_sequence() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    let out = Command::new(bin)
        .args(["write_nested", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_nested failed: {:?}", out);
    let db = DB::open(&path).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").expect("root");
        assert_eq!(root.sequence()?, 7);
        let child = root.bucket(b"child").expect("child");
        assert_eq!(child.get(b"ck"), Some(b"cv".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_nested_and_sequence() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let root = tx.create_bucket(b"root")?;
            let child = root.create_bucket(b"child")?;
            child.put(b"ck", b"cv")?;
            root.set_sequence(7)?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read_nested", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read_nested failed: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"child_key\":\"cv\""), "json: {json}");
    assert!(json.contains("\"root_seq\":7"), "json: {json}");
}

#[test]
fn rust_reads_go_large_multipage() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    let out = Command::new(bin)
        .args(["write_large", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_large: {:?}", out);
    let db = DB::open(&path).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"big").expect("big");
        assert_eq!(b.get(b"key000500"), Some(b"value000500".as_slice()));
        let c = b.cursor();
        assert_eq!(c.first().unwrap().key(), b"key000000");
        assert_eq!(c.last().unwrap().key(), b"key000999");
        let mut count = 0;
        let mut e = c.first();
        while e.is_some() {
            count += 1;
            e = c.next();
        }
        assert_eq!(count, 1000);
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_large_multipage() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"big")?;
            for i in 0..1000u32 {
                let k = format!("key{:06}", i);
                let v = format!("value{:06}", i);
                b.put(k.as_bytes(), v.as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read_large", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read_large: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"count\":1000"), "json: {json}");
    assert!(json.contains("\"first\":\"key000000\""), "json: {json}");
    assert!(json.contains("\"last\":\"key000999\""), "json: {json}");
    assert!(json.contains("\"sample\":\"value000500\""), "json: {json}");
}

#[test]
fn go_reads_rust_copy_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    let copy = path.with_extension("copy.db");
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            b.put(b"bob", b"2")?;
            Ok(())
        })
        .unwrap();
        let tx = db.begin().unwrap();
        tx.copy_file(&copy).unwrap();
        tx.rollback().unwrap();
    }
    let out = Command::new(bin)
        .args(["read", copy.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read copy: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"alice\":\"1\""), "json: {json}");
    assert!(json.contains("\"bob\":\"2\""), "json: {json}");
}

#[test]
fn rust_reads_go_big_value() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let out = Command::new(bin)
        .args(["write_big", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success());
    let db = DB::open(t.path()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"big").unwrap();
        let v = b.get(b"blob").unwrap();
        assert_eq!(v.len(), 10000);
        assert!(v.iter().enumerate().all(|(i, c)| *c == (i % 251) as u8));
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_big_value() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"big")?;
            let blob: Vec<u8> = (0..10000).map(|i| (i % 251) as u8).collect();
            b.put(b"blob", &blob)?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read_big", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read_big: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"len\":10000"), "json: {json}");
    assert!(json.contains("\"ok\":true"), "json: {json}");
}

#[test]
fn go_reads_rust_churned_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            b.put(b"bob", b"2")?;
            let n = tx.create_bucket(b"nums")?;
            n.put(b"n1", b"100")?;
            Ok(())
        })
        .unwrap();
        // Heavy churn: multi-page overwrites, bucket creation/deletion, then
        // restore the reference values. Exercises old-tree freeing (T071).
        let big = vec![8u8; 8 * 1024];
        for round in 0..8u32 {
            db.update(|tx| {
                let tmp = tx.create_bucket(b"tmp")?;
                for i in 0..10u32 {
                    tmp.put(&i.to_be_bytes(), &big)?;
                }
                let u = tx.bucket(b"users").unwrap();
                u.put(b"alice", format!("tmp{round}").as_bytes())?;
                Ok(())
            })
            .unwrap();
            db.update(|tx| tx.delete_bucket(b"tmp")).unwrap();
        }
        db.update(|tx| {
            tx.bucket(b"users").unwrap().put(b"alice", b"1")?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read failed: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"alice\":\"1\""), "json: {json}");
    assert!(json.contains("\"bob\":\"2\""), "json: {json}");
    assert!(json.contains("\"n1\":\"100\""), "json: {json}");
}

#[test]
fn rust_opens_go_write_to_even_and_odd_snapshots() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let odd = t.path().with_extension("odd.db");
    let even = t.path().with_extension("even.db");
    let out = Command::new(bin)
        .args([
            "snapshots_write_to",
            t.path().to_str().unwrap(),
            odd.to_str().unwrap(),
            even.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "go snapshots_write_to: {:?}", out);
    for (path, value) in [(&odd, b"1".as_slice()), (&even, b"2".as_slice())] {
        let db = DB::open(path).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
        db.view(|tx| {
            assert_eq!(tx.bucket(b"users").unwrap().get(b"alice"), Some(value));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn rust_opens_go_copy_file_even_and_odd_snapshots() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let odd = t.path().with_extension("odd-copy.db");
    let even = t.path().with_extension("even-copy.db");
    let out = Command::new(bin)
        .args([
            "snapshots_copy_file",
            t.path().to_str().unwrap(),
            odd.to_str().unwrap(),
            even.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "go snapshots_copy_file: {:?}", out);
    for (path, value) in [(&odd, b"1".as_slice()), (&even, b"2".as_slice())] {
        let db = DB::open(path).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
        db.view(|tx| {
            assert_eq!(tx.bucket(b"users").unwrap().get(b"alice"), Some(value));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn rust_stats_match_go_inline_fixture() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let out = Command::new(bin)
        .args(["write_inline", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_inline: {:?}", out);
    let db = DB::open(t.path()).unwrap();
    db.view(|tx| {
        let root = tx.bucket(b"root").unwrap();
        let stats = root.bucket(b"child").unwrap().stats();
        assert_eq!(stats.inline_bucket_n, 1);
        assert_eq!(stats.inline_bucket_inuse, 34);
        Ok(())
    })
    .unwrap();
}

fn rust_bucket_stats_map(db: &DB) -> BTreeMap<String, boltdb::BucketStats> {
    fn walk(
        prefix: &str,
        bucket: &Bucket<'_>,
        out: &mut BTreeMap<String, boltdb::BucketStats>,
    ) -> boltdb::Result<()> {
        out.insert(prefix.to_owned(), bucket.stats());
        bucket.for_each_bucket(|name, child| {
            let next = if prefix.is_empty() {
                String::from_utf8_lossy(name).into_owned()
            } else {
                format!("{prefix}/{}", String::from_utf8_lossy(name))
            };
            walk(&next, child, out)
        })
    }
    let mut out = BTreeMap::new();
    db.view(|tx| {
        tx.for_each(|name, bucket| {
            let prefix = String::from_utf8_lossy(name).into_owned();
            walk(&prefix, bucket, &mut out)
        })
    })
    .expect("rust stats view");
    out
}

fn go_bucket_stats_map(bin: &str, path: &std::path::Path) -> BTreeMap<String, boltdb::BucketStats> {
    let out = Command::new(bin)
        .args(["stats", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "go stats failed for {}: {}",
        path.display(),
        String::from_utf8_lossy(&out.stderr)
    );
    let value: serde_json::Value = serde_json::from_slice(&out.stdout)
        .unwrap_or_else(|error| panic!("parse go stats JSON: {error}"));
    let object = value.as_object().expect("go stats JSON object");
    object
        .iter()
        .map(|(name, stats)| {
            let field = |key: &str| {
                stats
                    .get(key)
                    .and_then(serde_json::Value::as_i64)
                    .unwrap_or_else(|| panic!("missing stats field {key} for {name}"))
            };
            (
                name.clone(),
                boltdb::BucketStats {
                    branch_page_n: field("branch_page_n"),
                    branch_overflow_n: field("branch_overflow_n"),
                    leaf_page_n: field("leaf_page_n"),
                    leaf_overflow_n: field("leaf_overflow_n"),
                    key_n: field("key_n"),
                    depth: field("depth"),
                    branch_alloc: field("branch_alloc"),
                    branch_inuse: field("branch_inuse"),
                    leaf_alloc: field("leaf_alloc"),
                    leaf_inuse: field("leaf_inuse"),
                    bucket_n: field("bucket_n"),
                    inline_bucket_n: field("inline_bucket_n"),
                    inline_bucket_inuse: field("inline_bucket_inuse"),
                },
            )
        })
        .collect()
}

fn assert_go_rust_stats_match(bin: &str, path: &std::path::Path) {
    let go = go_bucket_stats_map(bin, path);
    let db = DB::open(path).unwrap_or_else(|error| panic!("open {}: {error}", path.display()));
    let rust = rust_bucket_stats_map(&db);
    assert_eq!(rust, go, "bucket stats diverged for {}", path.display());
}

#[test]
fn bucket_stats_match_go_on_both_implementations_files() {
    let bin = interop_bin();

    let fixture_dir =
        std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bbolt/v1.4.0");
    let mut fixtures = 0usize;
    for entry in std::fs::read_dir(&fixture_dir).expect("read fixture directory") {
        let path = entry.expect("fixture entry").path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("db") {
            assert_go_rust_stats_match(bin, &path);
            fixtures += 1;
        }
    }
    assert!(
        fixtures >= 3,
        "expected pinned Go fixtures, found {fixtures}"
    );

    for kind in [
        common::regime::Regime::Merge,
        common::regime::Regime::Deep,
        common::regime::Regime::Prepend,
    ] {
        let t = common::TempDb::new();
        let path = t.path();
        {
            let db = common::regime::open(&path, kind).unwrap();
            common::regime::fill(&db, kind, 7).unwrap();
        }
        assert_go_rust_stats_match(bin, &path);
    }

    // CER-002 probe shape: a multi-page bucket whose pages were shaped by
    // range deletes before the statistics comparison.
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let bucket = tx.create_bucket(b"b")?;
            let value = [b'p'; 64];
            for index in 0..2000u32 {
                bucket.put(format!("k{index:04}").as_bytes(), &value)?;
            }
            for index in 100..260u32 {
                bucket.delete(format!("k{index:04}").as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
    }
    assert_go_rust_stats_match(bin, &path);
}

#[test]
fn go_reads_rust_large_freelist_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let big = tx.create_bucket(b"big")?;
            let value = vec![7u8; 4096];
            for i in 0..700u32 {
                big.put(format!("{i:06}").as_bytes(), &value)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.delete_bucket(b"big")?;
            tx.create_bucket(b"after")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read large freelist: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"k\":\"v\""), "json: {json}");
}

#[test]
fn rust_updates_go_large_freelist_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let out = Command::new(bin)
        .args(["write_large_freelist", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_large_freelist: {:?}", out);
    let db = DB::open(t.path()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"after")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"after").unwrap().get(b"k"),
            Some(b"v".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_no_freelist_sync_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let path = t.path();
    {
        // no_freelist_sync: meta carries the sentinel; Go reconstructs the
        // free set by scanning on open (T077 format parity).
        let db = DB::open_with(
            &path,
            Options::default().page_size(4096).no_freelist_sync(true),
        )
        .unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            b.put(b"bob", b"2")?;
            let n = tx.create_bucket(b"nums")?;
            n.put(b"n1", b"100")?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read failed: {:?}", out);
    let json = String::from_utf8(out.stdout).unwrap();
    assert!(json.contains("\"alice\":\"1\""), "json: {json}");
    assert!(json.contains("\"n1\":\"100\""), "json: {json}");
}

#[test]
fn rust_reads_go_hashmap_freelist_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let out = Command::new(bin)
        .args(["write_hashmap_freelist", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_hashmap_freelist: {:?}", out);
    let db = DB::open_with(
        t.path(),
        Options::default()
            .page_size(4096)
            .freelist_type(FreelistType::HashMap),
    )
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"users").unwrap().get(b"alice"),
            Some(b"1".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn go_reads_rust_hashmap_freelist_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    {
        let db = DB::open_with(
            t.path(),
            Options::default()
                .page_size(4096)
                .freelist_type(FreelistType::HashMap),
        )
        .unwrap();
        db.update(|tx| {
            tx.create_bucket(b"users")?.put(b"alice", b"1")?;
            Ok(())
        })
        .unwrap();
    }
    let out = Command::new(bin)
        .args(["read", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go read hashmap file: {:?}", out);
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("\"alice\":\"1\"")
    );
}

#[test]
fn rust_reads_go_no_freelist_sync_file() {
    let bin = interop_bin();
    let t = common::TempDb::new();
    let out = Command::new(bin)
        .args(["write_no_freelist_sync", t.path().to_str().unwrap()])
        .output()
        .unwrap();
    assert!(out.status.success(), "go write_no_freelist_sync: {:?}", out);
    for preload in [false, true] {
        let db = DB::open_with(
            t.path(),
            Options::default()
                .read_only(true)
                .pre_load_freelist(preload),
        )
        .unwrap();
        let copy = t.dir().join("go-sentinel-copy.db");
        db.view(|tx| tx.copy_file(&copy)).unwrap();
        go_check(&copy);
    }
    let db = DB::open_with(
        t.path(),
        Options::default().page_size(4096).no_freelist_sync(true),
    )
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"users").unwrap().get(b"alice"),
            Some(b"1".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

fn go_check(path: &std::path::Path) {
    let bin = interop_bin();
    let out = Command::new(bin)
        .args(["check", path.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "go tx.Check failed for {}: stdout={} stderr={}",
        path.display(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    assert!(
        String::from_utf8(out.stdout)
            .unwrap()
            .contains("\"ok\":true")
    );
}

#[test]
fn go_check_accepts_rust_written_databases() {
    let t = common::TempDb::new();

    {
        let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let users = tx.create_bucket(b"users")?;
            users.put(b"alice", b"1")?;
            users.put(b"bob", b"2")?;
            let nested = tx.create_bucket(b"nested")?;
            let child = nested.create_bucket(b"child")?;
            child.put(b"k", b"v")?;
            nested.set_sequence(9)?;
            let big = tx.create_bucket(b"big")?;
            big.put(b"blob", &vec![7u8; 16 * 1024])?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let big = tx.bucket(b"big").unwrap();
            for i in 0..200u32 {
                big.put(&i.to_be_bytes(), &vec![9u8; 4096])?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| tx.delete_bucket(b"big")).unwrap();
        db.update(|tx| {
            tx.bucket(b"users").unwrap().put(b"alice", b"after-churn")?;
            Ok(())
        })
        .unwrap();
    }
    go_check(&t.path());

    let hash = t.path().with_extension("hashmap.db");
    {
        let db = DB::open_with(
            &hash,
            Options::default()
                .page_size(4096)
                .freelist_type(FreelistType::HashMap),
        )
        .unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            let big = tx.create_bucket(b"big")?;
            big.put(b"blob", &vec![1u8; 12 * 1024])?;
            Ok(())
        })
        .unwrap();
    }
    go_check(&hash);

    let no_sync = t.path().with_extension("no-freelist-sync.db");
    {
        let db = DB::open_with(
            &no_sync,
            Options::default().page_size(4096).no_freelist_sync(true),
        )
        .unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"users")?;
            b.put(b"alice", b"1")?;
            Ok(())
        })
        .unwrap();
    }
    go_check(&no_sync);
}

#[derive(Debug, Clone)]
enum DiffOp {
    Create(Vec<Vec<u8>>),
    Put(Vec<Vec<u8>>, Vec<u8>, Vec<u8>),
    Delete(Vec<Vec<u8>>, Vec<u8>),
    DeleteBucket(Vec<Vec<u8>>),
    SetSequence(Vec<Vec<u8>>, u64),
}

fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for &byte in bytes {
        out.push(DIGITS[(byte >> 4) as usize] as char);
        out.push(DIGITS[(byte & 0x0f) as usize] as char);
    }
    out
}

fn diff_op_json(op: &DiffOp) -> serde_json::Value {
    let path = |segments: &[Vec<u8>]| {
        segments
            .iter()
            .map(|segment| serde_json::Value::String(hex(segment)))
            .collect::<Vec<_>>()
    };
    match op {
        DiffOp::Create(path_bytes) => {
            serde_json::json!({"kind": "create", "path": path(path_bytes)})
        }
        DiffOp::Put(path_bytes, key, value) => serde_json::json!({
            "kind": "put",
            "path": path(path_bytes),
            "key": hex(key),
            "value": hex(value),
        }),
        DiffOp::Delete(path_bytes, key) => serde_json::json!({
            "kind": "delete",
            "path": path(path_bytes),
            "key": hex(key),
        }),
        DiffOp::DeleteBucket(path_bytes) => {
            serde_json::json!({"kind": "delete_bucket", "path": path(path_bytes)})
        }
        DiffOp::SetSequence(path_bytes, sequence) => serde_json::json!({
            "kind": "set_sequence",
            "path": path(path_bytes),
            "sequence": sequence,
        }),
    }
}

fn ensure_diff_bucket<'tx>(tx: &Tx<'tx>, path: &[Vec<u8>]) -> boltdb::Result<Bucket<'tx>> {
    let mut bucket = tx.create_bucket_if_not_exists(&path[0])?;
    for name in &path[1..] {
        bucket = bucket.create_bucket_if_not_exists(name)?;
    }
    Ok(bucket)
}

fn existing_diff_bucket<'tx>(tx: &Tx<'tx>, path: &[Vec<u8>]) -> boltdb::Result<Bucket<'tx>> {
    let mut bucket = tx.bucket(&path[0]).expect("differential bucket exists");
    for name in &path[1..] {
        bucket = bucket
            .bucket(name)
            .expect("differential nested bucket exists");
    }
    Ok(bucket)
}

fn apply_diff_op(db: &DB, op: &DiffOp) -> boltdb::Result<()> {
    match op {
        DiffOp::Create(path) => db.update(|tx| {
            ensure_diff_bucket(tx, path)?;
            Ok(())
        }),
        DiffOp::Put(path, key, value) => db.update(|tx| {
            ensure_diff_bucket(tx, path)?.put(key, value)?;
            Ok(())
        }),
        DiffOp::Delete(path, key) => db.update(|tx| {
            ensure_diff_bucket(tx, path)?.delete(key)?;
            Ok(())
        }),
        DiffOp::DeleteBucket(path) => db.update(|tx| {
            if path.len() == 1 {
                tx.delete_bucket(&path[0])?;
            } else {
                existing_diff_bucket(tx, &path[..path.len() - 1])?
                    .delete_bucket(&path[path.len() - 1])?;
            }
            Ok(())
        }),
        DiffOp::SetSequence(path, sequence) => db.update(|tx| {
            ensure_diff_bucket(tx, path)?.set_sequence(*sequence)?;
            Ok(())
        }),
    }
}

fn diff_bucket_snapshot(name: &[u8], bucket: &Bucket<'_>) -> boltdb::Result<serde_json::Value> {
    let mut values = Vec::new();
    bucket.for_each(|key, value| {
        if let Some(value) = value {
            values.push(serde_json::json!([hex(key), hex(value)]));
        }
        Ok(())
    })?;
    let mut buckets = Vec::new();
    bucket.for_each_bucket(|child_name, child| {
        buckets.push(diff_bucket_snapshot(child_name, child)?);
        Ok(())
    })?;
    let sequence = bucket.sequence()?;
    Ok(serde_json::json!({
        "name": hex(name),
        "sequence": sequence,
        "values": values,
        "buckets": buckets,
    }))
}

fn diff_snapshot(db: &DB) -> boltdb::Result<serde_json::Value> {
    let mut buckets = Vec::new();
    db.view(|tx| {
        tx.for_each(|name, bucket| {
            buckets.push(diff_bucket_snapshot(name, bucket)?);
            Ok(())
        })
    })?;
    Ok(serde_json::json!({"buckets": buckets}))
}

fn first_json_difference(
    left: &serde_json::Value,
    right: &serde_json::Value,
    path: &str,
) -> Option<String> {
    match (left, right) {
        (serde_json::Value::Object(a), serde_json::Value::Object(b)) => {
            for key in a.keys().chain(b.keys()) {
                match (a.get(key), b.get(key)) {
                    (Some(a), Some(b)) => {
                        if let Some(diff) = first_json_difference(a, b, &format!("{path}.{key}")) {
                            return Some(diff);
                        }
                    }
                    _ => return Some(format!("{path}.{key}: present on one side only")),
                }
            }
            None
        }
        (serde_json::Value::Array(a), serde_json::Value::Array(b)) => {
            if a.len() != b.len() {
                return Some(format!("{path}: length {} != {}", a.len(), b.len()));
            }
            for (index, (a, b)) in a.iter().zip(b).enumerate() {
                if let Some(diff) = first_json_difference(a, b, &format!("{path}[{index}]")) {
                    return Some(diff);
                }
            }
            None
        }
        (a, b) if a == b => None,
        (a, b) => {
            let a = a.to_string();
            let b = b.to_string();
            Some(format!(
                "{path}: {} != {}",
                &a[..a.len().min(96)],
                &b[..b.len().min(96)]
            ))
        }
    }
}

fn diff_op_brief(op: &DiffOp) -> String {
    let path = |segments: &[Vec<u8>]| {
        segments
            .iter()
            .map(|segment| hex(segment))
            .collect::<Vec<_>>()
            .join("/")
    };
    match op {
        DiffOp::Create(path_bytes) => format!("create {}", path(path_bytes)),
        DiffOp::Put(path_bytes, key, value) => {
            format!(
                "put {} key={} vlen={}",
                path(path_bytes),
                hex(key),
                value.len()
            )
        }
        DiffOp::Delete(path_bytes, key) => {
            format!("delete {} key={}", path(path_bytes), hex(key))
        }
        DiffOp::DeleteBucket(path_bytes) => format!("delete_bucket {}", path(path_bytes)),
        DiffOp::SetSequence(path_bytes, sequence) => {
            format!("set_sequence {} = {sequence}", path(path_bytes))
        }
    }
}

fn generated_diff_ops(seed: u64) -> Vec<DiffOp> {
    let paths = [
        vec![b"root".to_vec()],
        vec![b"root".to_vec(), b"a".to_vec()],
        vec![b"root".to_vec(), b"a".to_vec(), b"deep".to_vec()],
        vec![b"z".to_vec()],
        vec![b"\x00\xff".to_vec()],
    ];
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state
    };
    let mut ops = Vec::new();
    for _ in 0..96 {
        let path = paths[(next() as usize) % paths.len()].clone();
        let key = {
            let len = 1 + (next() as usize % 8);
            let mut key = Vec::with_capacity(len);
            for _ in 0..len {
                key.push(next() as u8);
            }
            key
        };
        match next() % 5 {
            0 => ops.push(DiffOp::Create(path)),
            1 => {
                let len = if next() % 10 == 0 {
                    16 * 1024 + (next() as usize % 4096)
                } else {
                    next() as usize % 160
                };
                let mut value = Vec::with_capacity(len);
                for _ in 0..len {
                    value.push(next() as u8);
                }
                ops.push(DiffOp::Create(path.clone()));
                ops.push(DiffOp::Put(path, key, value));
            }
            2 => {
                ops.push(DiffOp::Create(path.clone()));
                ops.push(DiffOp::Delete(path, key));
            }
            3 => {
                ops.push(DiffOp::Create(path.clone()));
                ops.push(DiffOp::DeleteBucket(path));
            }
            _ => {
                ops.push(DiffOp::Create(path.clone()));
                ops.push(DiffOp::SetSequence(path, next()));
            }
        }
    }

    ops
}

fn run_differential(seed: u64) {
    let bin = interop_bin();
    let dir = tempfile::tempdir().expect("differential directory");
    let go_path = dir.path().join(format!("go-diff-{seed}.db"));
    let rust_path = dir.path().join(format!("rust-diff-{seed}.db"));
    let ops_path = dir.path().join(format!("ops-{seed}.json"));

    let ops = generated_diff_ops(seed);

    let encoded: Vec<_> = ops.iter().map(diff_op_json).collect();
    std::fs::write(&ops_path, serde_json::to_vec(&encoded).unwrap()).unwrap();

    let out = Command::new(bin)
        .args([
            "diff",
            go_path.to_str().unwrap(),
            ops_path.to_str().unwrap(),
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "go differential failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    let go_lines: Vec<_> = String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| line.to_string())
        .collect();
    assert_eq!(go_lines.len(), ops.len(), "Go snapshot count mismatch");

    let db = DB::open_with(&rust_path, Options::default().page_size(4096).no_sync(true)).unwrap();
    for (index, op) in ops.iter().enumerate() {
        apply_diff_op(&db, op).unwrap_or_else(|error| {
            let start = index.saturating_sub(12);
            let recent = ops[start..=index]
                .iter()
                .enumerate()
                .map(|(offset, candidate)| {
                    format!("{}: {}", start + offset, diff_op_brief(candidate))
                })
                .collect::<Vec<_>>()
                .join("\n");
            panic!(
                "seed {seed} Rust differential op {index} failed: {}: {error}\n{recent}",
                diff_op_brief(op)
            )
        });
        let rust = diff_snapshot(&db)
            .unwrap_or_else(|error| panic!("seed {seed} op {index} snapshot failed: {error}"));
        let go: serde_json::Value = serde_json::from_str(&go_lines[index]).unwrap();
        if rust != go {
            panic!(
                "seed {seed} state diverged after op {index}: {op:?}: {}",
                first_json_difference(&rust, &go, "$").unwrap_or_else(|| "unknown".into())
            );
        }
    }
}

#[test]
fn differential_same_operation_sequence_matches_go_bbolt() {
    let cases = std::env::var("DIFF_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8u64);
    for seed in 0..cases {
        run_differential(seed);
    }
}

#[test]
fn seed_13_delete_recreate_parent_then_child_reopens() {
    let dir = tempfile::tempdir().expect("seed13 directory");
    let path = dir.path().join("seed13.db");
    let db = DB::open_with(&path, Options::default().page_size(4096).no_sync(true)).unwrap();
    let ops = generated_diff_ops(13);
    for op in &ops[..=49] {
        apply_diff_op(&db, op).expect("apply seed13 prefix");
    }
    db.view(|tx| {
        let root = tx.bucket(b"root").expect("root");
        let a = root.bucket(b"a").expect("recreated parent");
        assert!(a.bucket(b"deep").is_some(), "child must survive reopen");
        assert_eq!(a.sequence()?, 0);
        Ok(())
    })
    .unwrap();
}

#[path = "reference/boundaries.rs"]
mod boundaries;

#[path = "reference/seeded.rs"]
mod seeded;

// Go supplies the original separator layout. Rust deletes first keys and
// whole sibling ranges, then Go checks and reads each published tree.
#[test]
fn branch_routing_after_rollback_merge_and_collapse_matches_bbolt() {
    let bin = interop_bin();
    let key = |i: usize| format!("k{i:04}").into_bytes();
    for backend in [FreelistType::Array, FreelistType::HashMap] {
        let tmp = common::TempDb::new();
        let path = tmp.path();
        assert!(
            Command::new(bin)
                .arg("write_fill_percent")
                .arg(&path)
                .arg("0.5")
                .status()
                .unwrap()
                .success()
        );
        let open = || {
            DB::open_with(
                &path,
                Options::default().page_size(1024).freelist_type(backend),
            )
            .unwrap()
        };
        let mut visible: BTreeMap<_, _> = (0..600).map(|i| (key(i), vec![b'v'; 64])).collect();
        for stage in 0..3 {
            let db = open();
            let remove = |i| match stage {
                0 => true, // force rollback of a complete drain
                1 => i % 5 == 0 || (140..300).contains(&i),
                _ => ![17, 322, 598].contains(&i),
            };
            let result = db.update(|tx| {
                let bucket = tx.bucket(b"b").unwrap();
                if stage == 0 {
                    assert!(bucket.stats().depth >= 3);
                }
                // Materialize alternating siblings in reverse order.
                for parity in [1, 0] {
                    for i in (0..600).rev().filter(|&i| i % 2 == parity && remove(i)) {
                        bucket.delete(&key(i))?;
                    }
                }
                if stage == 0 {
                    return Err(boltdb::Error::Invalid);
                }
                Ok(())
            });
            if stage == 0 {
                assert!(matches!(result, Err(boltdb::Error::Invalid)));
            } else {
                result.unwrap();
                for i in (0..600).filter(|&i| remove(i)) {
                    visible.remove(&key(i));
                }
            }
            db.close().unwrap();

            let db = open();
            db.view(|tx| {
                let errors = tx.check(boltdb::CheckOptions::default());
                assert!(errors.is_empty(), "{backend:?}, stage {stage}: {errors:?}");
                let bucket = tx.bucket(b"b").unwrap();
                if stage == 2 {
                    assert_eq!(bucket.stats().depth, 1);
                }
                let cursor = bucket.cursor();
                for i in 0..=600 {
                    let probe = key(i);
                    assert_eq!(
                        bucket.get(&probe),
                        visible.get(&probe).map(Vec::as_slice),
                        "wrong lookup route at key {i}"
                    );
                    let expected = visible.range(probe.clone()..).next();
                    let found = cursor.seek(&probe);
                    assert_eq!(
                        found.as_ref().map(|v| v.key()),
                        expected.map(|(k, _)| k.as_slice()),
                        "{backend:?}, stage {stage}, key {i}"
                    );
                }
                let mut entry = cursor.last();
                for (k, v) in visible.iter().rev() {
                    let current = entry.unwrap();
                    assert_eq!(current.key(), k);
                    assert_eq!(current.value(), Some(v.as_slice()));
                    entry = cursor.prev();
                }
                assert!(entry.is_none());
                Ok(())
            })
            .unwrap();
            let snapshot = diff_snapshot(&db).unwrap();
            db.close().unwrap();
            go_check(&path);
            let dump = Command::new(bin).arg("dump").arg(&path).output().unwrap();
            assert!(
                dump.status.success(),
                "{}",
                String::from_utf8_lossy(&dump.stderr)
            );
            let from_go: serde_json::Value = serde_json::from_slice(&dump.stdout).unwrap();
            assert_eq!(from_go, snapshot, "{backend:?}, stage {stage}");
        }
    }
}
