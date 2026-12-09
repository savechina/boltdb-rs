//! Cross-implementation parity (goal): Go bbolt v1.4.0 writes → Rust reads,
//! and Rust writes → Go reads. Builds `tests/go/bin/interop` on demand and
//! fails if either direction cannot execute.
mod common;

use boltdb::{DB, Options};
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
