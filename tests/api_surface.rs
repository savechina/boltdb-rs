mod common;

use boltdb::{
    Bucket, BucketStats, BucketStructure, CheckError, CheckOptions, Cursor, DB, DefaultLogger,
    Entry, Error, FreelistType, Info, Logger, MAX_KEY_SIZE, MAX_VALUE_SIZE, OpenFileHook, Options,
    PageInfo, Result, Stats, Tx, TxStats, compact, hex_kv_stringer, open_flags,
};
use common::assert_external_compile_fails;
use std::collections::BTreeSet;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

const EXPORTED_NAMES: &[&str] = &[
    "Bucket",
    "BucketStats",
    "BucketStructure",
    "CheckError",
    "CheckOptions",
    "Cursor",
    "DB",
    "DEFAULT_FILL_PERCENT",
    "DefaultLogger",
    "Entry",
    "Error",
    "FreelistType",
    "Info",
    "Logger",
    "MAX_KEY_SIZE",
    "MAX_VALUE_SIZE",
    "OpenFileHook",
    "Options",
    "PageInfo",
    "PowerFailSchedule",
    "Result",
    "Stats",
    "Tx",
    "TxStats",
    "compact",
    "hex_kv_stringer",
    "open_flags",
];

const METHOD_NAMES: &[&str] = &[
    "add",
    "alloc_size",
    "batch",
    "begin",
    "begin_writable",
    "bucket",
    "check",
    "close",
    "commit",
    "compact",
    "copy",
    "copy_file",
    "create_bucket",
    "create_bucket_if_not_exists",
    "cursor",
    "db",
    "debug",
    "debugf",
    "delete",
    "delete_bucket",
    "difference",
    "enable_debug",
    "enable_timestamps",
    "error",
    "errorf",
    "fatal",
    "fatalf",
    "fill_percent",
    "first",
    "for_each",
    "for_each_bucket",
    "freelist_type",
    "get",
    "hex_kv_stringer",
    "id",
    "info",
    "infof",
    "initial_mmap_size",
    "inspect",
    "is_discard",
    "is_open",
    "is_read_only",
    "is_writable",
    "key",
    "last",
    "logger",
    "max_batch_delay",
    "max_batch_size",
    "mlock",
    "mode",
    "mmap_flags",
    "move_bucket",
    "name",
    "new",
    "next",
    "next_sequence",
    "no_freelist_sync",
    "no_grow_sync",
    "no_sync",
    "on_commit",
    "open",
    "open_file",
    "open_with",
    "page",
    "page_size",
    "panic",
    "panicf",
    "path",
    "pre_load_freelist",
    "prev",
    "put",
    "read_only",
    "rollback",
    "root",
    "seek",
    "sequence",
    "set_alloc_size",
    "set_fill_percent",
    "set_max_batch_delay",
    "set_max_batch_size",
    "set_no_sync",
    "set_sequence",
    "set_strict_mode",
    "set_write_flag",
    "size",
    "stats",
    "strict_mode",
    "sync",
    "test_write_fault",
    "timeout",
    "tx",
    "update",
    "value",
    "view",
    "warning",
    "warningf",
    "with_writer",
    "write_flag",
    "write_to",
];

fn snake_case(name: &str) -> String {
    let mut out = String::new();
    for character in name.chars() {
        if character.is_ascii_uppercase() && !out.is_empty() {
            out.push('_');
        }
        out.push(character.to_ascii_lowercase());
    }
    out
}

fn ledger_rows() -> Vec<(String, String)> {
    include_str!("../docs/specs/001-bolt-foundation/contracts/reference-symbols.md")
        .lines()
        .filter_map(|line| {
            if !line.starts_with("| ") {
                return None;
            }
            let columns: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
            if columns.len() != 7 || !columns[0].chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let symbol = columns[1].trim_matches('`').to_owned();
            Some((symbol, columns[4].to_owned()))
        })
        .collect()
}

#[test]
fn excluded_surface_is_unreachable_from_external_crates() {
    let contract = include_str!("../docs/specs/001-bolt-foundation/api-contract.md");
    let section10 = contract
        .split("\n## 10.")
        .nth(1)
        .and_then(|rest| rest.split("\n## 11.").next())
        .expect("api-contract.md section 10");
    for (symbol, class) in ledger_rows() {
        if class != "Excluded" {
            continue;
        }
        let go_name = symbol
            .split_once(':')
            .map(|(_, name)| name)
            .unwrap_or(&symbol);
        assert!(
            section10.contains(go_name),
            "api-contract §10 does not list excluded symbol {symbol}"
        );
        if let Some((receiver, member)) = symbol.split_once('.') {
            let method = snake_case(member);
            if matches!(receiver, "DB" | "Tx" | "Bucket" | "Options") {
                assert!(
                    !METHOD_NAMES.contains(&method.as_str()),
                    "excluded member {method} leaked into METHOD_NAMES"
                );
                let (variable, ty) = match receiver {
                    "DB" => ("db", "boltdb::DB"),
                    "Tx" => ("tx", "boltdb::Tx<'static>"),
                    "Bucket" => ("bucket", "boltdb::Bucket<'static>"),
                    "Options" => ("options", "boltdb::Options"),
                    _ => unreachable!(),
                };
                let snippet = format!(
                    "extern crate boltdb;\nfn probe({variable}: {ty}) {{ let _ = {variable}.{method}(); }}\nfn main() {{}}\n"
                );
                assert_external_compile_fails(&snippet, "error[E0599]");
            }
        } else if let Some(type_name) = symbol.strip_prefix("pkg:") {
            let snippet =
                format!("extern crate boltdb;\nuse boltdb::{type_name};\nfn main() {{}}\n");
            assert_external_compile_fails(&snippet, "error[E0432]");
        }
    }
    for path in [
        "boltdb::Page",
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
            let name = rest.trim_end_matches(';').rsplit("::").next().unwrap();
            exported.insert(name.to_owned());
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
        include_str!("../src/logger.rs"),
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
    let logger_source = include_str!("../src/logger.rs");
    let mut in_trait = false;
    for line in logger_source.lines() {
        if line.starts_with("pub trait Logger") {
            in_trait = true;
            continue;
        }
        if in_trait {
            if line.starts_with('}') {
                in_trait = false;
                continue;
            }
            let Some(rest) = line.trim_start().strip_prefix("fn ") else {
                continue;
            };
            let name = rest
                .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
                .next()
                .expect("trait method name");
            methods.insert(name.to_owned());
        }
    }
    let expected: BTreeSet<String> = METHOD_NAMES.iter().map(|name| name.to_string()).collect();
    assert_eq!(methods, expected);
}

#[allow(dead_code, deprecated)]
fn assert_public_signatures(
    db: &DB,
    tx: &Tx<'_>,
    bucket: &Bucket<'_>,
    cursor: &Cursor<'_>,
    entry: &Entry<'_>,
    options: Options,
) {
    let _: Stats = db.stats();
    let _: Info = db.info();
    let _: Arc<dyn Logger> = db.logger();
    let hook: OpenFileHook =
        Arc::new(|path: &Path, _flags: i32, _mode: u32| std::fs::File::open(path));
    let _: Result<()> = compact(db, db, 0);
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
    let _: bool = db.strict_mode();
    db.set_strict_mode(true);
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
        .mlock(true)
        .mode(0o600)
        .logger(db.logger())
        .open_file(hook);

    let _: Stats = Stats::default().difference(&Stats::default());
    let _: TxStats = TxStats::default().difference(&TxStats::default());
    let mut bucket_stats = BucketStats::default();
    bucket_stats.add(BucketStats::default());

    let _: u64 = tx.id();
    let _: DB = tx.db();
    let _: Cursor<'_> = tx.cursor();
    let _: bool = tx.is_writable();
    let _: i32 = tx.write_flag();
    tx.set_write_flag(0);
    let _: Result<Bucket<'_>> = tx.create_bucket(b"b");
    let _: Result<Bucket<'_>> = tx.create_bucket_if_not_exists(b"b");
    let _: Option<Bucket<'_>> = tx.bucket(b"b");
    let _: Result<()> = tx.delete_bucket(b"b");
    let _: Result<()> = tx.for_each(|_: &[u8], _: &Bucket<'_>| Ok(()));
    let _: Result<()> = tx.move_bucket(b"c", None, None);
    let _: Result<Option<PageInfo>> = tx.page(0);
    let _: Vec<CheckError> = tx.check(CheckOptions::default());
    let _: BucketStructure = tx.inspect();
    let _: TxStats = tx.stats();
    let _: u64 = tx.size();
    let mut output = Vec::new();
    let _: Result<()> = tx.write_to(&mut output);
    let _: Result<()> = tx.copy(&mut output);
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
    let _: u64 = bucket.root();
    let _: Result<()> = bucket.move_bucket(b"c", bucket);
    let _: BucketStructure = bucket.inspect();
    let _: Tx<'_> = bucket.tx();
    let _: bool = bucket.is_writable();
    let _: BucketStats = bucket.stats();
    let _: f64 = bucket.fill_percent();
    bucket.set_fill_percent(0.5);
    let _: Result<u64> = bucket.sequence();
    let _: Result<()> = bucket.set_sequence(0);
    let _: Result<u64> = bucket.next_sequence();

    let _: i32 = open_flags::O_RDONLY | open_flags::O_RDWR | open_flags::O_CREAT;
    let default_logger = DefaultLogger::new();
    default_logger.enable_timestamps();
    default_logger.enable_debug();
    let _: bool = default_logger.is_discard();
    let _: DefaultLogger = DefaultLogger::with_writer(std::io::sink());
    let _: DefaultLogger = DefaultLogger::with_writer(Box::new(std::io::sink()));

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

    let structure = BucketStructure::default();
    let _: String = structure.name;
    let _: i64 = structure.key_n;
    let _: Vec<BucketStructure> = structure.children;

    let page_info = PageInfo::default();
    let _: u64 = page_info.id;
    let _: String = page_info.r#type;
    let _: usize = page_info.count;
    let _: u32 = page_info.overflow_count;

    let check_options: CheckOptions = CheckOptions::default();
    let _: Option<u64> = check_options.page_id;
    let _: fn(&[u8]) -> String = check_options.key_to_string;
    let _: fn(&[u8]) -> String = check_options.value_to_string;
    let _: fn(&[u8]) -> String = hex_kv_stringer();
    let check_error = CheckError {
        page_id: None,
        message: String::new(),
    };
    let _: Option<u64> = check_error.page_id;
    let _: String = check_error.message;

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
