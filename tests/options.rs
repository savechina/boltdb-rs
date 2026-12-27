//! Phase 10 (T076–T078): reference option behaviors — batch defaults,
//! no_freelist_sync + scan reconstruction, pre_load_freelist, mlock, mmap_flags.
mod common;

use boltdb::{DB, Error, OpenFileHook, Options, open_flags};
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex};

fn opts() -> Options {
    Options::default().page_size(4096)
}

fn harmless_flag() -> i32 {
    #[cfg(any(
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "openbsd",
        target_os = "netbsd",
        target_os = "dragonfly"
    ))]
    {
        0x1000000
    }
    #[cfg(target_os = "linux")]
    {
        0x80000
    }
    #[cfg(not(unix))]
    {
        0x4000
    }
}

fn recording_hook(calls: Arc<Mutex<Vec<(PathBuf, i32, u32)>>>) -> OpenFileHook {
    Arc::new(move |path, flags, mode| {
        calls
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .push((path.to_path_buf(), flags, mode));
        let mut options = std::fs::OpenOptions::new();
        options.read(true);
        if flags & open_flags::O_RDWR != 0 {
            options.write(true).create(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(mode);
            }
        }
        #[cfg(unix)]
        {
            use std::os::unix::fs::OpenOptionsExt;
            let extra = flags & !(open_flags::O_RDWR | open_flags::O_CREAT);
            if extra != 0 {
                options.custom_flags(extra);
            }
        }
        options.open(path)
    })
}

#[test]
fn open_file_hook_receives_reference_flags_and_mode() {
    let t = common::TempDb::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hook = recording_hook(calls.clone());
    let db = DB::open_with(t.path(), opts().mode(0o600).open_file(hook.clone())).unwrap();
    db.close().unwrap();
    {
        let calls = calls.lock().unwrap();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].1, open_flags::O_RDWR | open_flags::O_CREAT);
        assert_eq!(calls[0].2, 0o600);
    }
    calls.lock().unwrap().clear();
    let db = DB::open_with(t.path(), opts().read_only(true).open_file(hook)).unwrap();
    db.close().unwrap();
    let calls = calls.lock().unwrap();
    assert_eq!(calls.len(), 1);
    assert_eq!(calls[0].1, open_flags::O_RDONLY);
}

#[test]
fn open_file_hook_injects_open_failure() {
    let t = common::TempDb::new();
    let hook: OpenFileHook =
        Arc::new(|_, _, _| Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied)));
    let result = DB::open_with(t.path(), opts().open_file(hook));
    match result {
        Err(Error::Io(error)) => assert_eq!(error.kind(), std::io::ErrorKind::PermissionDenied),
        other => panic!("expected Io(PermissionDenied), got {other:?}"),
    }
    assert!(!t.path().exists());
}

#[test]
fn open_file_hook_wraps_file_to_observe_sync_child() {
    let Ok(path) = std::env::var("BOLTDB_OPTIONS_OPEN_FILE_CHILD") else {
        return;
    };
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hook = recording_hook(calls.clone());
    let db = DB::open_with(path, opts().open_file(hook)).unwrap();
    assert_eq!(calls.lock().unwrap().len(), 1);
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.sync().unwrap();
    db.close().unwrap();
}

#[test]
fn open_file_hook_wraps_file_to_observe_sync() {
    let t = common::TempDb::new();
    let trace = t.dir().join("io.trace");
    let status = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "open_file_hook_wraps_file_to_observe_sync_child",
            "--nocapture",
        ])
        .env("BOLTDB_OPTIONS_OPEN_FILE_CHILD", t.path())
        .env("BOLTDB_TEST_IO_TRACE", &trace)
        .status()
        .unwrap();
    assert!(status.success());
    let trace = std::fs::read_to_string(&trace).unwrap();
    assert!(
        trace.lines().any(|line| line.starts_with("sync ")),
        "{trace}"
    );
}

#[test]
fn open_file_default_path_is_unchanged() {
    let default_db = common::TempDb::new();
    let hooked_db = common::TempDb::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hook = recording_hook(calls);
    for (path, options) in [
        (default_db.path(), opts()),
        (hooked_db.path(), opts().open_file(hook.clone())),
    ] {
        let db = DB::open_with(path, options).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
    }
    assert_eq!(
        std::fs::read(default_db.path()).unwrap(),
        std::fs::read(hooked_db.path()).unwrap()
    );
}

#[test]
fn open_file_hook_is_used_by_write_to_reopen() {
    let t = common::TempDb::new();
    let calls = Arc::new(Mutex::new(Vec::new()));
    let hook = recording_hook(calls.clone());
    let db = DB::open_with(t.path(), opts().open_file(hook)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    calls.lock().unwrap().clear();
    let tx = db.begin().unwrap();
    let flag = harmless_flag();
    tx.set_write_flag(flag);
    let mut copy = Vec::new();
    tx.write_to(&mut copy).unwrap();
    let calls = calls.lock().unwrap();
    assert!(
        calls
            .iter()
            .any(|(_, flags, mode)| { *mode == 0 && *flags == (open_flags::O_RDONLY | flag) }),
        "{calls:?}"
    );
    let copy_path = t.dir().join("write-flag-copy.db");
    std::fs::write(&copy_path, &copy).unwrap();
    common::go_check(&copy_path);
    tx.rollback().unwrap();
    db.close().unwrap();
}

#[test]
fn batch_reference_defaults() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    assert_eq!(db.max_batch_size(), 1000);
    assert_eq!(db.max_batch_delay(), std::time::Duration::from_millis(10));
    assert_eq!(db.alloc_size(), 16 << 20);
}

#[test]
fn no_freelist_sync_roundtrip_and_reuse() {
    let t = common::TempDb::new();
    let big = vec![4u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            for i in 0..20u32 {
                b.put(&i.to_be_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        let size_first = std::fs::metadata(t.path()).unwrap().len();
        // In-memory freelist still reuses pages while no-sync is active.
        for round in 0..8u32 {
            db.update(|tx| {
                let b = tx.bucket(b"b").unwrap();
                for i in 0..20u32 {
                    let mut v = big.clone();
                    v[0] = round as u8;
                    b.put(&i.to_be_bytes(), &v)?;
                }
                Ok(())
            })
            .unwrap();
        }
        let size_churn = std::fs::metadata(t.path()).unwrap().len();
        // The durable high-water mark remains bounded; mmap growth is
        // power-of-two granular and may land exactly on 2x at this size.
        assert!(size_churn <= size_first * 2, "no-sync churn grew the file");
    }
    // Reopen with default options: scan reconstructs the free set, then the
    // transition flush syncs a freelist page (bbolt Open semantics).
    let db2 = DB::open_with(t.path(), opts()).unwrap();
    assert!(db2.stats().free_page_n + db2.stats().pending_page_n > 0);
    db2.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        for i in 0..20u32 {
            let v = b.get(&i.to_be_bytes()).unwrap();
            assert_eq!(v.len(), big.len());
            assert_eq!(v[0], 7);
        }
        Ok(())
    })
    .unwrap();
    // The synced freelist keeps working after the transition.
    db2.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"extra", b"v")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn no_freelist_sync_reopen_reconstructs_free_pages() {
    let t = common::TempDb::new();
    let big = vec![3u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        db.update(|tx| {
            for i in 0..100u32 {
                let name = i.to_string();
                let bucket = tx.create_bucket(name.as_bytes())?;
                bucket.put(name.as_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            for i in 0..50u32 {
                tx.delete_bucket(i.to_string().as_bytes())?;
            }
            Ok(())
        })
        .unwrap();
    }

    let no_sync_free = {
        let db = DB::open_with(t.path(), opts().no_freelist_sync(true)).unwrap();
        let free = db.stats().free_page_n;
        assert!(free > 0, "no free pages on NoFreelistSync reopen");
        free
    };

    // bbolt reconstructs the free set when the synced options reopen the file
    // and spends at most one page syncing that freelist on open.
    let db = DB::open_with(t.path(), opts()).unwrap();
    let stats = db.stats();
    assert!(
        stats.free_page_n + stats.pending_page_n >= no_sync_free - 1,
        "closed with {no_sync_free} free pages, reopened with {} free + {} pending",
        stats.free_page_n,
        stats.pending_page_n
    );
    db.view(|tx| {
        let bucket = tx.bucket(b"99").unwrap();
        assert_eq!(bucket.get(b"99").unwrap().len(), big.len());
        Ok(())
    })
    .unwrap();
}

#[test]
fn pre_load_freelist_gauges() {
    let t = common::TempDb::new();
    let big = vec![2u8; 8 * 1024];
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            let b = tx.create_bucket(b"b")?;
            for i in 0..10u32 {
                b.put(&i.to_be_bytes(), &big)?;
            }
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            let b = tx.bucket(b"b").unwrap();
            for i in 0..10u32 {
                b.put(&i.to_be_bytes(), b"small")?;
            }
            Ok(())
        })
        .unwrap();
    }
    // Read-only without preload: freelist stays unloaded (bbolt semantics).
    let ro = DB::open_with(t.path(), opts().read_only(true)).unwrap();
    assert_eq!(ro.stats().free_page_n, 0);
    ro.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(&0u32.to_be_bytes()),
            Some(b"small".as_slice())
        );
        Ok(())
    })
    .unwrap();
    // With preload the gauges report the free set.
    let ro2 = DB::open_with(t.path(), opts().read_only(true).pre_load_freelist(true)).unwrap();
    assert!(ro2.stats().free_page_n > 0);
}

#[cfg(unix)]
#[test]
fn mlock_open_and_write() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().mlock(true)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn mmap_flags_populate_accepted() {
    let t = common::TempDb::new();
    // MAP_POPULATE (0x8000) is applied on Linux via memmap2 populate();
    // other platforms accept the raw flag best-effort.
    let db = DB::open_with(t.path(), opts().mmap_flags(0x8000)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn alloc_size_drives_remap_growth() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_alloc_size(128 * 1024).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"growth")?;
        Ok(())
    })
    .unwrap();

    let value = vec![7u8; 4096];
    for round in 0..64u32 {
        db.update(|tx| {
            let b = tx.bucket(b"growth").unwrap();
            for i in 0..4u32 {
                let key = format!("r{round}-k{i}");
                b.put(key.as_bytes(), &value)?;
            }
            Ok(())
        })
        .unwrap();
        let mut logical_size = 0u64;
        db.view(|tx| {
            logical_size = tx.size();
            Ok(())
        })
        .unwrap();
        if logical_size > 128 * 1024 {
            let file_len = std::fs::metadata(t.path()).unwrap().len() as usize;
            // A minimum mmap for this data size is <=256 KiB. Crossing the
            // configured allocation threshold must reserve the alloc chunk.
            assert!(
                file_len > 256 * 1024,
                "alloc_size did not drive growth: logical={} file={file_len}",
                logical_size
            );
            return;
        }
    }
    panic!("test data did not cross the allocation threshold");
}

#[test]
fn no_grow_sync_growth_path_remains_durable() {
    // FR-015/AF-015: exercise the `no_grow_sync` growth path. The fsync
    // elision itself is not observable from a passing commit; T260 adds the
    // commit-time failure-injection proof that the last committed state
    // survives an interrupted growth boundary.
    let t = common::TempDb::new();
    let big = vec![7u8; 64 * 1024];
    {
        let db = DB::open_with(
            t.path(),
            opts().no_grow_sync(true).initial_mmap_size(32 * 1024),
        )
        .unwrap();
        for round in 0..4u32 {
            db.update(|tx| {
                let b = tx.create_bucket_if_not_exists(b"grow")?;
                for i in 0..8u32 {
                    let mut value = big.clone();
                    value[0] = round as u8;
                    b.put(&[round as u8, i as u8], &value)?;
                }
                Ok(())
            })
            .unwrap();
        }
    }

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"grow").unwrap();
        for round in 0..4u32 {
            for i in 0..8u32 {
                assert_eq!(b.get(&[round as u8, i as u8]).unwrap().len(), 64 * 1024);
            }
        }
        Ok(())
    })
    .unwrap();
}

#[test]
fn page_size_zero_uses_the_os_default() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), Options::default().page_size(0)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn invalid_page_size_is_rejected_before_creating_the_file() {
    let t = common::TempDb::new();
    let path = t.dir().join("invalid-page-size.db");
    let result = DB::open_with(&path, Options::default().page_size(1000));
    assert!(matches!(result, Err(Error::Invalid)), "{result:?}");
    assert!(!path.exists(), "invalid options must not create a file");
}

#[test]
fn power_of_two_page_sizes_open_and_reopen() {
    let t = common::TempDb::new();
    for page_size in [512, 1024, 4096, 8192] {
        let path = t.dir().join(format!("page-{page_size}.db"));
        {
            let db = DB::open_with(&path, Options::default().page_size(page_size)).unwrap();
            db.update(|tx| {
                tx.create_bucket(b"b")?.put(b"k", b"v")?;
                Ok(())
            })
            .unwrap();
        }
        let db = DB::open_with(&path, Options::default()).unwrap();
        db.view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
    }
}

#[test]
fn initial_mmap_size_must_be_page_aligned() {
    let t = common::TempDb::new();
    let path = t.dir().join("unaligned-mmap.db");
    let result = DB::open_with(
        &path,
        Options::default().page_size(4096).initial_mmap_size(4097),
    );
    assert!(matches!(result, Err(Error::Invalid)), "{result:?}");
    assert!(!path.exists(), "invalid options must not create a file");
}

#[test]
fn initial_mmap_size_smaller_than_the_file_has_no_effect() {
    let t = common::TempDb::new();
    let path = t.dir().join("mmap-smaller.db");
    {
        let db = DB::open_with(
            &path,
            Options::default()
                .page_size(4096)
                .initial_mmap_size(1 << 20),
        )
        .unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let before = std::fs::metadata(&path).unwrap().len();
    let db = DB::open_with(&path, Options::default().initial_mmap_size(4096)).unwrap();
    assert_eq!(std::fs::metadata(&path).unwrap().len(), before);
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn timeout_zero_waits_indefinitely() {
    let t = common::TempDb::new();
    let db = DB::open_with(
        t.path(),
        Options::default().timeout(std::time::Duration::ZERO),
    )
    .unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
}

#[test]
fn no_sync_close_persists_and_releases_the_lock() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts().no_sync(true)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let reopened = DB::open_with(t.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
            Ok(())
        })
        .unwrap();
}

#[cfg(unix)]
#[test]
fn creation_mode_is_applied_to_new_files() {
    use std::os::unix::fs::PermissionsExt;
    let t = common::TempDb::new();
    let path = t.dir().join("mode.db");
    let db = DB::open_with(&path, opts().mode(0o600)).unwrap();
    db.close().unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o600, "explicit creation mode was not applied");
}

#[cfg(unix)]
#[test]
fn default_creation_mode_is_unchanged() {
    use std::os::unix::fs::PermissionsExt;
    let t = common::TempDb::new();
    let reference = t.dir().join("reference-mode");
    std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&reference)
        .unwrap();
    let expected = std::fs::metadata(&reference).unwrap().permissions().mode() & 0o777;
    let path = t.dir().join("default-mode.db");
    let db = DB::open_with(&path, opts()).unwrap();
    db.close().unwrap();
    let actual = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(actual, expected, "default creation mode changed");
}

#[cfg(unix)]
#[test]
fn creation_mode_leaves_existing_files_untouched() {
    use std::os::unix::fs::PermissionsExt;
    let t = common::TempDb::new();
    let path = t.dir().join("existing-mode.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o640)).unwrap();
    let db = DB::open_with(&path, opts().mode(0o600)).unwrap();
    db.close().unwrap();
    let mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    assert_eq!(mode, 0o640, "opening an existing file changed its mode");
}

#[test]
fn read_only_open_never_creates_a_file() {
    let t = common::TempDb::new();
    let path = t.dir().join("readonly-missing.db");
    let result = DB::open_with(&path, opts().read_only(true).mode(0o600));
    assert!(
        matches!(result, Err(Error::Io(ref error)) if error.kind() == std::io::ErrorKind::NotFound),
        "expected NotFound, got {result:?}"
    );
    assert!(!path.exists(), "read-only open created a file");
}

#[cfg(unix)]
#[test]
fn copy_file_preserves_source_mode_over_options_mode() {
    use std::os::unix::fs::PermissionsExt;
    let t = common::TempDb::new();
    let path = t.dir().join("source-mode.db");
    let db = DB::open_with(&path, opts().mode(0o640)).unwrap();
    db.update(|tx| {
        tx.create_bucket(b"b")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o604)).unwrap();
    let source_mode = std::fs::metadata(&path).unwrap().permissions().mode() & 0o777;
    let destination = t.dir().join("copy-mode.db");
    db.view(|tx| tx.copy_file(&destination)).unwrap();
    db.close().unwrap();
    let copied_mode = std::fs::metadata(&destination)
        .unwrap()
        .permissions()
        .mode()
        & 0o777;
    assert_eq!(
        copied_mode, source_mode,
        "copy_file must preserve the source mode despite Options::mode"
    );
}

#[test]
fn read_only_ignores_sync_flags() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let db = DB::open_with(
        t.path(),
        opts().read_only(true).no_sync(true).no_grow_sync(true),
    )
    .unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn growth_beyond_alloc_size_reserves_one_chunk() {
    let t = common::TempDb::new();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.set_alloc_size(128 * 1024).unwrap();
    db.update(|tx| tx.create_bucket(b"growth")?.put(b"k", &vec![7; 300 * 1024]))
        .unwrap();
    let logical = db.begin().unwrap().size();
    let actual = std::fs::metadata(t.path()).unwrap().len();
    assert_eq!(
        actual,
        logical + db.info().page_size as u64 + db.alloc_size()
    );
    db.close().unwrap();
}
