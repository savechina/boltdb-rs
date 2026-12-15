use boltdb::{
    Bucket, BucketStats, Cursor, DB, Entry, Error, FreelistType, MAX_KEY_SIZE, MAX_VALUE_SIZE,
    Options, Result, Stats, Tx, TxStats,
};
use std::collections::BTreeSet;
use std::path::Path;
use std::time::Duration;

const EXPORTED_NAMES: &[&str] = &[
    "Bucket",
    "BucketStats",
    "Cursor",
    "DB",
    "Entry",
    "Error",
    "FreelistType",
    "MAX_KEY_SIZE",
    "MAX_VALUE_SIZE",
    "Options",
    "Result",
    "Stats",
    "Tx",
    "TxStats",
];

const METHOD_NAMES: &[&str] = &[
    "add",
    "alloc_size",
    "batch",
    "begin",
    "begin_writable",
    "bucket",
    "close",
    "commit",
    "copy_file",
    "create_bucket",
    "create_bucket_if_not_exists",
    "cursor",
    "db",
    "delete",
    "delete_bucket",
    "difference",
    "first",
    "for_each",
    "for_each_bucket",
    "freelist_type",
    "get",
    "id",
    "initial_mmap_size",
    "is_open",
    "is_read_only",
    "is_writable",
    "key",
    "last",
    "max_batch_delay",
    "max_batch_size",
    "mlock",
    "mmap_flags",
    "move_bucket",
    "name",
    "next",
    "next_sequence",
    "no_freelist_sync",
    "no_grow_sync",
    "no_sync",
    "on_commit",
    "open",
    "open_with",
    "page_size",
    "path",
    "pre_load_freelist",
    "prev",
    "put",
    "read_only",
    "rollback",
    "seek",
    "sequence",
    "set_alloc_size",
    "set_max_batch_delay",
    "set_max_batch_size",
    "set_no_sync",
    "set_sequence",
    "size",
    "stats",
    "sync",
    "timeout",
    "tx",
    "update",
    "value",
    "view",
    "write_to",
];

const EXCLUDED_MEMBERS: &[&str] = &[
    "info",
    "logger",
    "strict_mode",
    "string",
    "go_string",
    "open_file",
    "check",
    "page",
    "inspect",
    "root",
    "fill_percent",
    "copy",
];

fn newest_boltdb_rlib() -> std::path::PathBuf {
    let deps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/deps");
    let mut candidates: Vec<_> = std::fs::read_dir(&deps)
        .unwrap_or_else(|error| panic!("read {}: {error}", deps.display()))
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("libboltdb-") && name.ends_with(".rlib"))
        })
        .collect();
    candidates.sort_by_key(|path| {
        std::fs::metadata(path)
            .and_then(|metadata| metadata.modified())
            .ok()
    });
    candidates
        .pop()
        .unwrap_or_else(|| panic!("no libboltdb rlib under {}", deps.display()))
}

fn assert_external_compile_fails(snippet: &str, expected_fragment: &str) {
    let dir = tempfile::tempdir().expect("tempdir");
    let source = dir.path().join("probe.rs");
    std::fs::write(&source, snippet).expect("write compile-fail probe");
    let deps = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("target/debug/deps");
    let rlib = newest_boltdb_rlib();
    let output = std::process::Command::new("rustc")
        .args([
            "--edition=2024",
            "--crate-type=bin",
            "--emit=metadata",
            "-L",
            &format!("dependency={}", deps.display()),
            "--extern",
            &format!("boltdb={}", rlib.display()),
        ])
        .arg(&source)
        .output()
        .expect("run rustc compile-fail probe");
    assert!(
        !output.status.success(),
        "probe unexpectedly compiled: {snippet}"
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains(expected_fragment),
        "probe `{snippet}` failed for the wrong reason (wanted {expected_fragment:?}):\n{stderr}"
    );
}

#[test]
fn excluded_surface_is_unreachable_from_external_crates() {
    let contract = include_str!("../docs/specs/001-bolt-foundation/api-contract.md");
    for item in [
        "`DB.Info`",
        "`DB.Logger`",
        "`DB.StrictMode`",
        "`DB.String`",
        "`DB.GoString`",
        "`Tx.Check`",
        "`Tx.Page`",
        "`Tx.Inspect`",
        "`Bucket.Root`",
        "`Bucket.FillPercent`",
        "`Bucket.Inspect`",
        "`Tx.Copy`",
    ] {
        assert!(
            contract.contains(item),
            "api-contract §10 does not list excluded item {item}"
        );
    }
    for name in EXCLUDED_MEMBERS {
        assert!(
            !METHOD_NAMES.contains(name),
            "excluded member {name} leaked into METHOD_NAMES"
        );
    }
    for (method, receiver) in [
        ("info", "db"),
        ("logger", "db"),
        ("strict_mode", "db"),
        ("string", "db"),
        ("go_string", "db"),
        ("open_file", "db"),
        ("check", "tx"),
        ("page", "tx"),
        ("inspect", "tx"),
        ("copy", "tx"),
        ("root", "bucket"),
        ("fill_percent", "bucket"),
        ("inspect", "bucket"),
    ] {
        let ty = match receiver {
            "db" => "boltdb::DB",
            "tx" => "boltdb::Tx<'static>",
            "bucket" => "boltdb::Bucket<'static>",
            _ => unreachable!(),
        };
        let snippet = format!(
            "extern crate boltdb;\nfn probe({receiver}: {ty}) {{ let _ = {receiver}.{method}(); }}\nfn main() {{}}\n"
        );
        assert_external_compile_fails(&snippet, "error[E0599]");
    }
    for path in [
        "boltdb::Page",
        "boltdb::Logger",
        "boltdb::Info",
        "boltdb::Compact",
        "boltdb::Surgery",
        "boltdb::Repair",
        "boltdb::Command",
    ] {
        let snippet = format!("extern crate boltdb;\nuse {path};\nfn main() {{}}\n");
        assert_external_compile_fails(&snippet, "error[E0432]");
    }
}

#[test]
fn public_export_inventory_is_stable() {
    let source = include_str!("../src/lib.rs");
    let mut exported = BTreeSet::new();
    for line in source.lines() {
        let line = line.trim();
        let Some(rest) = line.strip_prefix("pub use ") else {
            continue;
        };
        let Some(open) = rest.find('{') else {
            continue;
        };
        let Some(close) = rest.find('}') else {
            continue;
        };
        for name in rest[open + 1..close].split(',') {
            let name = name.trim();
            if !name.is_empty() {
                exported.insert(name.to_owned());
            }
        }
    }
    let expected: BTreeSet<String> = EXPORTED_NAMES.iter().map(|name| name.to_string()).collect();
    assert_eq!(exported, expected);
}

#[test]
fn public_method_inventory_is_stable() {
    let mut methods = BTreeSet::new();
    for source in [
        include_str!("../src/db.rs"),
        include_str!("../src/tx.rs"),
        include_str!("../src/bucket.rs"),
        include_str!("../src/cursor.rs"),
    ] {
        for line in source.lines() {
            let line = line.trim_start();
            let Some(rest) = line.strip_prefix("pub fn ") else {
                continue;
            };
            let name = rest
                .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .next()
                .expect("public function name");
            methods.insert(name.to_owned());
        }
    }
    let expected: BTreeSet<String> = METHOD_NAMES.iter().map(|name| name.to_string()).collect();
    assert_eq!(methods, expected);
}

#[allow(dead_code)]
fn assert_public_signatures(
    db: &DB,
    tx: &Tx<'_>,
    bucket: &Bucket<'_>,
    cursor: &Cursor<'_>,
    entry: &Entry<'_>,
    options: Options,
) {
    let _: Stats = db.stats();
    let _: Result<Tx<'_>> = db.begin();
    let _: Result<Tx<'_>> = db.begin_writable();
    let _: Result<()> = db.view(|_: &Tx<'_>| Ok(()));
    let _: Result<()> = db.update(|_: &Tx<'_>| Ok(()));
    let _: Result<()> = db.batch(|_: &Tx<'_>| Ok(()));
    let _: &Path = db.path();
    let _: bool = db.is_read_only();
    let _: bool = db.is_open();
    let _: Result<()> = db.sync();
    let _: bool = db.no_sync();
    db.set_no_sync(true);
    let _: usize = db.max_batch_size();
    let _: Result<()> = db.set_max_batch_size(1);
    let _: Duration = db.max_batch_delay();
    let _: Result<()> = db.set_max_batch_delay(Duration::ZERO);
    let _: u64 = db.alloc_size();
    let _: Result<()> = db.set_alloc_size(0);

    let _: Options = options
        .timeout(Duration::ZERO)
        .no_grow_sync(true)
        .no_freelist_sync(true)
        .pre_load_freelist(true)
        .freelist_type(FreelistType::Array)
        .read_only(true)
        .mmap_flags(0)
        .initial_mmap_size(0)
        .page_size(4096)
        .no_sync(true)
        .mlock(true);

    let _: Stats = Stats::default().difference(&Stats::default());
    let _: TxStats = TxStats::default().difference(&TxStats::default());
    let mut bucket_stats = BucketStats::default();
    bucket_stats.add(BucketStats::default());

    let _: u64 = tx.id();
    let _: DB = tx.db();
    let _: Cursor<'_> = tx.cursor();
    let _: bool = tx.is_writable();
    let _: Result<Bucket<'_>> = tx.create_bucket(b"b");
    let _: Result<Bucket<'_>> = tx.create_bucket_if_not_exists(b"b");
    let _: Option<Bucket<'_>> = tx.bucket(b"b");
    let _: Result<()> = tx.delete_bucket(b"b");
    let _: Result<()> = tx.for_each(|_: &[u8], _: &Bucket<'_>| Ok(()));
    let _: Result<()> = tx.move_bucket(b"c", None, None);
    let _: TxStats = tx.stats();
    let _: u64 = tx.size();
    let mut output = Vec::new();
    let _: Result<()> = tx.write_to(&mut output);
    let _: Result<()> = tx.copy_file(Path::new("copy.db"));
    tx.on_commit(|| {});

    let _: &[u8] = bucket.name();
    let _: Result<()> = bucket.put(b"k", b"v");
    let _: Option<&[u8]> = bucket.get(b"k");
    let _: Result<()> = bucket.delete(b"k");
    let _: Cursor<'_> = bucket.cursor();
    let _: Result<()> = bucket.for_each(|_: &[u8], _: Option<&[u8]>| Ok(()));
    let _: Result<()> = bucket.for_each_bucket(|_: &[u8], _: &Bucket<'_>| Ok(()));
    let _: Result<Bucket<'_>> = bucket.create_bucket(b"c");
    let _: Result<Bucket<'_>> = bucket.create_bucket_if_not_exists(b"c");
    let _: Option<Bucket<'_>> = bucket.bucket(b"c");
    let _: Result<()> = bucket.delete_bucket(b"c");
    let _: Tx<'_> = bucket.tx();
    let _: bool = bucket.is_writable();
    let _: BucketStats = bucket.stats();
    let _: Result<u64> = bucket.sequence();
    let _: Result<()> = bucket.set_sequence(0);
    let _: Result<u64> = bucket.next_sequence();

    let _: &[u8] = entry.key();
    let _: Option<&[u8]> = entry.value();

    let _: Bucket<'_> = cursor.bucket();
    let _: Option<Entry<'_>> = cursor.first();
    let _: Option<Entry<'_>> = cursor.last();
    let _: Option<Entry<'_>> = cursor.next();
    let _: Option<Entry<'_>> = cursor.prev();
    let _: Option<Entry<'_>> = cursor.seek(b"k");
    let _: Result<()> = cursor.delete();
}

#[allow(dead_code)]
fn assert_owned_signatures(db: DB, tx: Tx<'_>) {
    let _: Result<()> = db.close();
    let _: Result<()> = tx.commit();

    let stats = Stats::default();
    let _: TxStats = stats.tx_stats;
    let _: i64 = stats.free_page_n;
    let _: i64 = stats.pending_page_n;
    let _: i64 = stats.free_alloc;
    let _: i64 = stats.freelist_inuse;
    let _: i64 = stats.tx_n;
    let _: i64 = stats.open_tx_n;

    let tx_stats = TxStats::default();
    let _: i64 = tx_stats.page_count;
    let _: i64 = tx_stats.page_alloc;
    let _: i64 = tx_stats.cursor_count;
    let _: i64 = tx_stats.node_count;
    let _: i64 = tx_stats.node_deref;
    let _: i64 = tx_stats.rebalance;
    let _: i64 = tx_stats.rebalance_time_ns;
    let _: i64 = tx_stats.split;
    let _: i64 = tx_stats.spill;
    let _: i64 = tx_stats.spill_time_ns;
    let _: i64 = tx_stats.write;
    let _: i64 = tx_stats.write_time_ns;

    let bucket_stats = BucketStats::default();
    let _: i64 = bucket_stats.branch_page_n;
    let _: i64 = bucket_stats.branch_overflow_n;
    let _: i64 = bucket_stats.leaf_page_n;
    let _: i64 = bucket_stats.leaf_overflow_n;
    let _: i64 = bucket_stats.key_n;
    let _: i64 = bucket_stats.depth;
    let _: i64 = bucket_stats.branch_alloc;
    let _: i64 = bucket_stats.branch_inuse;
    let _: i64 = bucket_stats.leaf_alloc;
    let _: i64 = bucket_stats.leaf_inuse;
    let _: i64 = bucket_stats.bucket_n;
    let _: i64 = bucket_stats.inline_bucket_n;
    let _: i64 = bucket_stats.inline_bucket_inuse;
}

#[allow(dead_code)]
fn assert_rollback_signature(tx: Tx<'_>) {
    let _: Result<()> = tx.rollback();
}

#[test]
fn public_signatures_are_stable() {
    assert_eq!(MAX_KEY_SIZE, 32768);
    assert_eq!(MAX_VALUE_SIZE, (1 << 31) - 2);
    assert!(std::mem::size_of::<Error>() > 0);
}
