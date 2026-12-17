//! Public API contract tests (T006): export inventory, limit constants, option
//! builder/defaults, freelist variants, and error mapping (api-contract.md §§1,3,8).
//! Internals (RawDb/RawTx/Page/Node/DbApi/...) are `pub(crate)` and not nameable
//! here, which proves the excluded-surface boundary.
use boltdb::{
    Bucket, BucketStats, Cursor, DB, Entry, Error, FreelistType, Info, MAX_KEY_SIZE,
    MAX_VALUE_SIZE, Options, Result, Stats, Tx, TxStats,
};
use std::time::Duration;

mod common;

#[test]
fn export_inventory_is_nameable_and_sized() {
    // Referencing each public type proves it is exported and concrete.
    assert!(std::mem::size_of::<DB>() > 0);
    assert!(std::mem::size_of::<Tx<'static>>() > 0);
    assert!(std::mem::size_of::<Bucket<'static>>() > 0);
    assert!(std::mem::size_of::<Cursor<'static>>() > 0);
    assert!(std::mem::size_of::<Entry<'static>>() > 0);
    assert!(std::mem::size_of::<Options>() > 0);
    assert!(std::mem::size_of::<Stats>() > 0);
    assert!(std::mem::size_of::<TxStats>() > 0);
    assert!(std::mem::size_of::<BucketStats>() > 0);
    assert!(std::mem::size_of::<FreelistType>() > 0);
    assert!(std::mem::size_of::<Error>() > 0);
    assert!(std::mem::size_of::<Info>() > 0);
    fn _result_alias<T>(r: Result<T>) -> Result<T> {
        r
    }
}

#[test]
fn unsafe_audit_matches_fr045_allowlist() {
    // cargo-gamma rewrites src/ with instrumentation guards that duplicate
    // audited raw-pointer blocks; source-level audit is only meaningful on the
    // unmodified checkout.
    if std::env::var_os("CARGO_GAMMA").is_some() {
        return;
    }
    let manifest = env!("CARGO_MANIFEST_DIR");
    let output = std::process::Command::new("bash")
        .arg(std::path::Path::new(manifest).join("scripts/check-allowlist.sh"))
        .output()
        .expect("run FR-045 allowlist audit");
    assert!(
        output.status.success(),
        "allowlist audit failed: {}\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr),
    );
    assert!(String::from_utf8_lossy(&output.stderr).is_empty());
}

#[test]
fn limit_constants_match_reference() {
    assert_eq!(MAX_KEY_SIZE, 32 * 1024);
    assert_eq!(MAX_VALUE_SIZE, (1usize << 31) - 2);
}

#[test]
fn options_default_timeout_zero_and_builder() {
    let def = Options::default();
    assert!(
        format!("{def:?}").contains("timeout: 0ns"),
        "default timeout must be zero: {def:?}"
    );
    let built = Options::default()
        .timeout(Duration::from_secs(5))
        .read_only(true)
        .freelist_type(FreelistType::HashMap)
        .page_size(8192);
    let s = format!("{built:?}");
    assert!(s.contains("timeout: 5s"));
    assert!(s.contains("read_only: true"));
    assert!(s.contains("page_size: 8192"));
}

#[test]
fn stats_snapshots_are_equatable() {
    fn assert_equatable<T: PartialEq + Eq>(value: T) -> T {
        value
    }
    let stats = assert_equatable(Stats::default());
    assert_eq!(stats, Stats::default());
    let bucket_stats = assert_equatable(BucketStats::default());
    assert_eq!(bucket_stats, BucketStats::default());
}

#[test]
fn freelist_type_variants() {
    assert_ne!(FreelistType::Array, FreelistType::HashMap);
    assert_eq!(FreelistType::Array, FreelistType::Array);
}

#[test]
fn error_variants_and_io_source() {
    assert!(matches!(Error::Invalid, Error::Invalid));
    assert!(matches!(Error::TxNotWritable, Error::TxNotWritable));
    assert!(matches!(
        Error::UnsupportedPlatform,
        Error::UnsupportedPlatform
    ));
    let io = Error::from(std::io::Error::new(std::io::ErrorKind::NotFound, "x"));
    // the underlying io::Error is preserved (not flattened to a string)
    match io {
        Error::Io(e) => assert_eq!(e.kind(), std::io::ErrorKind::NotFound),
        _ => panic!("expected Error::Io"),
    }
}

mod us3 {
    use boltdb::{DB, Error, MAX_KEY_SIZE, MAX_VALUE_SIZE, Options};

    fn opts() -> Options {
        Options::default().page_size(4096)
    }

    #[test]
    fn bucket_lifecycle_and_errors() {
        let t = tempfile::tempdir().unwrap();
        let db = DB::open_with(t.path().join("x.db"), opts()).unwrap();
        db.update(|tx| {
            assert!(matches!(
                tx.create_bucket(b""),
                Err(Error::BucketNameRequired)
            ));
            let _b = tx.create_bucket(b"b")?;
            assert!(matches!(tx.create_bucket(b"b"), Err(Error::BucketExists)));
            let b2 = tx.create_bucket_if_not_exists(b"b")?;
            b2.put(b"k", b"v")?;
            assert!(tx.bucket(b"missing").is_none());
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.delete_bucket(b"b")?;
            assert!(tx.bucket(b"b").is_none());
            assert!(matches!(tx.delete_bucket(b"b"), Err(Error::BucketNotFound)));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn create_bucket_rejects_record_key() {
        let t = tempfile::tempdir().unwrap();
        let db = DB::open_with(t.path().join("x.db"), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"record", b"value")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            assert!(matches!(
                tx.bucket(b"b").unwrap().create_bucket(b"record"),
                Err(Error::IncompatibleValue)
            ));
            assert!(matches!(
                tx.bucket(b"b")
                    .unwrap()
                    .create_bucket_if_not_exists(b"record"),
                Err(Error::IncompatibleValue)
            ));
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"record"),
                Some(b"value".as_slice())
            );
            Ok(())
        })
        .unwrap();
        db.view(|tx| {
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"record"),
                Some(b"value".as_slice())
            );
            assert!(tx.bucket(b"b").unwrap().bucket(b"record").is_none());
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn key_value_limits() {
        let t = tempfile::tempdir().unwrap();
        let db = DB::open_with(t.path().join("x.db"), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            assert!(matches!(b.put(b"", b"v"), Err(Error::KeyRequired)));
            let big_key = vec![0u8; MAX_KEY_SIZE + 1];
            assert!(matches!(b.put(&big_key, b"v"), Err(Error::KeyTooLarge)));
            let big_val = vec![0u8; MAX_VALUE_SIZE + 1];
            assert!(matches!(b.put(b"k", &big_val), Err(Error::ValueTooLarge)));
            Ok(())
        })
        .unwrap();
    }

    #[test]
    fn read_only_tx_rejects_mutation() {
        let t = tempfile::tempdir().unwrap();
        let db = DB::open_with(t.path().join("x.db"), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?;
            Ok(())
        })
        .unwrap();
        let r = db.view(|tx| {
            assert!(matches!(tx.create_bucket(b"c"), Err(Error::TxNotWritable)));
            assert!(matches!(
                tx.bucket(b"b").unwrap().put(b"k", b"v"),
                Err(Error::TxNotWritable)
            ));
            Ok(())
        });
        assert!(r.is_ok());
    }
}

#[test]
fn db_debug_is_nameable_and_bucket_name_is_stable() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("debug.db");
    let db = DB::open_with(&path, Options::default()).unwrap();
    let rendered = format!("{db:?}");
    assert_eq!(rendered, format!("DB<{path:?}>"));
    assert!(db.is_open());

    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        let child = root.create_bucket(b"child")?;
        assert_eq!(root.name(), b"root");
        assert_eq!(child.name(), b"child");
        assert_eq!(tx.cursor().bucket().name(), b"");
        Ok(())
    })
    .unwrap();
}

#[test]
fn info_reports_page_size_and_mapping_length() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("info.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    let info: Info = db.info();
    assert_eq!(info.page_size, 4096);
    let file_len = std::fs::metadata(&path).unwrap().len() as usize;
    assert!(
        info.mapped_bytes >= file_len && info.mapped_bytes > 0,
        "mapping length {} must cover file length {file_len}",
        info.mapped_bytes
    );
}

#[test]
fn db_display_matches_reference_string() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("display.db");
    let db = DB::open_with(&path, Options::default()).unwrap();
    let expected = format!("DB<{path:?}>");
    assert_eq!(format!("{db}"), expected);
    assert_eq!(format!("{db:?}"), expected);
}

#[test]
fn copy_alias_writes_identical_bytes() {
    let t = tempfile::tempdir().unwrap();
    let path = t.path().join("copy.db");
    let db = DB::open_with(&path, Options::default()).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    let tx = db.begin().unwrap();
    let mut expected = Vec::new();
    tx.write_to(&mut expected).unwrap();
    let mut actual = Vec::new();
    #[allow(deprecated)]
    tx.copy(&mut actual).unwrap();
    assert_eq!(actual, expected);
    tx.rollback().unwrap();
}

#[test]
fn get_returns_borrowed_slice_without_capacity_hazard() {
    // bbolt's TestBucket_Get_Capacity checks that a returned value slice has
    // spare capacity for an in-place append. Rust returns `Option<&'tx [u8]>`,
    // so there is no capacity or append surface to misuse: the borrow checker
    // rejects any attempt to extend the view. Pin the borrowed type and the
    // exact view length instead of asserting an unrelated size limit.
    fn assert_borrowed_slice(value: Option<&[u8]>) -> Option<&[u8]> {
        value
    }

    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let b = tx.create_bucket(b"b")?;
        b.put(b"k", b"0123456789")?;
        Ok(())
    })
    .unwrap();

    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        let value = assert_borrowed_slice(b.get(b"k")).unwrap();
        assert_eq!(value.len(), 10);
        assert_eq!(value, b"0123456789");
        Ok(())
    })
    .unwrap();
}

#[test]
fn public_handle_types_are_send_sync_debug_clone() {
    fn assert_send_sync_debug_clone<T: Send + Sync + std::fmt::Debug + Clone>() {}
    assert_send_sync_debug_clone::<DB>();
    assert_send_sync_debug_clone::<Options>();
    assert_send_sync_debug_clone::<Stats>();
    assert_send_sync_debug_clone::<TxStats>();
    assert_send_sync_debug_clone::<BucketStats>();
    assert_send_sync_debug_clone::<FreelistType>();

    // Transaction-derived handles are cloneable and thread-safe by contract;
    // `Entry` is a borrowed view and only needs to cross threads with its
    // transaction lifetime.
    fn assert_tx_handles<'tx, T>()
    where
        T: Send + Sync + Clone + 'tx,
    {
    }
    assert_tx_handles::<'static, Tx<'static>>();
    assert_tx_handles::<'static, Bucket<'static>>();
    assert_tx_handles::<'static, Cursor<'static>>();
    fn assert_entry<'tx, T>()
    where
        T: Send + Sync + 'tx,
    {
    }
    assert_entry::<'static, Entry<'static>>();

    fn assert_error_bounds<
        T: std::fmt::Debug + std::fmt::Display + std::error::Error + Send + Sync + 'static,
    >() {
    }
    assert_error_bounds::<Error>();
}
