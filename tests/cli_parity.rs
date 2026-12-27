use std::fs::OpenOptions;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::OnceLock;

use boltdb::{BucketStructure, DB, Options};
use fs4::fs_std::FileExt;
use tempfile::{TempDir, tempdir};

mod common;

struct Bins {
    rust: PathBuf,
    go: PathBuf,
}

struct Fixture {
    _dir: TempDir,
    path: PathBuf,
    leaf_id: u64,
}

static BINS: OnceLock<Option<Bins>> = OnceLock::new();
static FIXTURE: OnceLock<Fixture> = OnceLock::new();

fn manifest_dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn target_dir() -> PathBuf {
    std::env::var_os("CARGO_TARGET_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| manifest_dir().join("target"))
}

fn cli_lock() -> std::fs::File {
    let lock_path = target_dir().join(".cli_parity_build.lock");
    if let Some(parent) = lock_path.parent() {
        std::fs::create_dir_all(parent).unwrap();
    }
    OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(&lock_path)
        .expect("open cli parity build lock")
}

fn bins() -> Option<&'static Bins> {
    BINS.get_or_init(|| {
        let oracle = match std::env::var("BBOLT_ROOT") {
            Ok(oracle) if !oracle.trim().is_empty() => PathBuf::from(oracle),
            _ => {
                let required = std::env::var_os("BOLTDB_REQUIRE_CLI_PARITY").is_some()
                    || (std::env::var_os("CI").is_some() && !cfg!(windows));
                assert!(
                    !required,
                    "BBOLT_ROOT must point at the pinned bbolt v1.4.0 checkout in gated CI/release runs (CLI parity cannot skip silently)"
                );
                return None;
            }
        };
        let manifest = manifest_dir();
        // Nextest runs each test in its own process, so several test processes
        // can initialize `BINS` at once. Serialize the shared example output
        // paths so one process never replaces a binary another is executing.
        let lock = cli_lock();
        <std::fs::File as FileExt>::lock_exclusive(&lock).expect("lock cli parity build");
        let status = Command::new("cargo")
            .args([
                "build",
                "--quiet",
                "--example",
                "bbolt",
                "--features",
                "surgery",
            ])
            .current_dir(&manifest)
            .status()
            .expect("build Rust CLI example");
        assert!(status.success(), "cargo build --example bbolt failed");
        let rust = target_dir().join("debug/examples/bbolt");
        assert!(rust.is_file(), "missing Rust CLI at {}", rust.display());
        let go = manifest.join("tests/go/bin/bbolt");
        std::fs::create_dir_all(go.parent().unwrap()).unwrap();
        let status = Command::new("go")
            .args(["build", "-o", go.to_str().unwrap(), "./cmd/bbolt"])
            .current_dir(&oracle)
            .status()
            .expect("build Go CLI");
        assert!(status.success(), "go build ./cmd/bbolt failed");
        drop(lock);
        Some(Bins { rust, go })
    })
    .as_ref()
}

fn fixture() -> &'static Fixture {
    FIXTURE.get_or_init(|| {
        let dir = tempdir().unwrap();
        let path = dir.path().join("fixture.db");
        let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
        db.update(|tx| {
            let foo_bucket = tx.create_bucket(b"foo")?;
            foo_bucket.set_sequence(7)?;
            foo_bucket.put(b"foo-0", b"val-foo-0")?;
            foo_bucket.put(b"foo-1", b"val-foo-1")?;
            foo_bucket.put(b"foo-2", b"val-foo-2")?;
            let sub = foo_bucket.create_bucket(b"sub")?;
            sub.put(b"inner", b"value")?;
            let bar = tx.create_bucket(b"bar")?;
            bar.put(b"k0", b"v0")?;
            bar.put(b"k1", b"v1")?;
            Ok(())
        })
        .unwrap();
        let mut leaf_id = 0u64;
        db.view(|tx| {
            let mut id = 0u64;
            while let Some(page) = tx.page(id)? {
                if page.r#type == "leaf" && page.count >= 2 {
                    leaf_id = page.id;
                    break;
                }
                id += 1;
            }
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        assert_ne!(leaf_id, 0, "fixture must contain a multi-item leaf page");
        Fixture {
            _dir: dir,
            path,
            leaf_id,
        }
    })
}

#[test]
fn cli_execution_excludes_rebuilds_but_allows_other_readers() {
    with_cli_reader(|| {
        let other = cli_lock();
        assert!(!FileExt::try_lock_exclusive(&other).unwrap());
        assert!(FileExt::try_lock_shared(&other).unwrap());
    });
}

fn with_cli_reader<T>(execute: impl FnOnce() -> T) -> T {
    let lock = cli_lock();
    FileExt::lock_shared(&lock).expect("protect CLI executables from concurrent builds");
    execute()
}

fn run(bin: &Path, args: &[&str]) -> Output {
    with_cli_reader(|| {
        Command::new(bin)
            .args(args)
            .output()
            .unwrap_or_else(|error| panic!("run {}: {error}", bin.display()))
    })
}

fn path_arg(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

// During evidence collection libtest names each thread after its test.
// Keep each target's ordered invocations separate, including failed commands.
fn capture(engine: &str, output: &Output, bytes: Option<&[u8]>, bench: bool) {
    let Some(dir) = std::env::var_os("BOLTDB_CLI_OBSERVATIONS") else {
        return;
    };
    use std::io::Write;
    let thread = std::thread::current();
    let target = thread.name().expect("named libtest thread");
    let mut file = OpenOptions::new()
        .create(true)
        .append(true)
        .open(PathBuf::from(dir).join(format!("{target}.{engine}.jsonl")))
        .unwrap();
    let mut record = serde_json::json!({"exit":output.status.code().unwrap()});
    if bench {
        // Elapsed times differ. Keep the observed phases in execution order.
        record["phases"] = serde_json::json!(
            String::from_utf8_lossy(&output.stdout)
                .lines()
                .filter_map(|line| line.strip_prefix("# ")?.split_whitespace().next())
                .collect::<Vec<_>>()
        );
    } else {
        record["stdout"] = common::replay::hex(&output.stdout).into();
        record["stderr"] = common::replay::hex(&output.stderr).into();
    }
    if let Some(db) = bytes {
        record["bytes"] = common::replay::hex(db).into();
    }
    writeln!(file, "{record}").unwrap();
}

fn compare(args: &[&str]) {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let rust = run(&bins.rust, args);
    let go = run(&bins.go, args);
    capture("go", &go, None, false);
    capture("rust", &rust, None, false);
    assert_eq!(
        rust.status.code(),
        go.status.code(),
        "exit code differs for {args:?}\nrust stderr: {}\ngo stderr: {}",
        String::from_utf8_lossy(&rust.stderr),
        String::from_utf8_lossy(&go.stderr)
    );
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        String::from_utf8_lossy(&go.stdout),
        "stdout differs for {args:?}"
    );
    assert_eq!(
        String::from_utf8_lossy(&rust.stderr),
        String::from_utf8_lossy(&go.stderr),
        "stderr differs for {args:?}"
    );
}

#[test]
fn info_command_run() {
    let f = fixture();
    compare(&["info", &path_arg(&f.path)]);
}

#[test]
fn stats_command_run_empty_database() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("empty.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.close().unwrap();
    compare(&["stats", &path_arg(&path)]);
}

#[test]
fn stats_command_run() {
    let f = fixture();
    compare(&["stats", &path_arg(&f.path)]);
}

#[test]
fn dump_command_run() {
    let f = fixture();
    compare(&["dump", &path_arg(&f.path), "0"]);
    compare(&["dump", &path_arg(&f.path), "1"]);
}

#[test]
fn page_command_run() {
    let f = fixture();
    compare(&["page", &path_arg(&f.path), "0"]);
    compare(&["page", &path_arg(&f.path), &f.leaf_id.to_string()]);
}

#[test]
fn page_item_command_run() {
    let f = fixture();
    compare(&["page-item", &path_arg(&f.path), &f.leaf_id.to_string(), "0"]);
    compare(&[
        "page-item",
        "--key-only",
        &path_arg(&f.path),
        &f.leaf_id.to_string(),
        "0",
    ]);
}

#[test]
fn buckets_command_run() {
    let f = fixture();
    compare(&["buckets", &path_arg(&f.path)]);
}

#[test]
fn keys_command_run() {
    let f = fixture();
    compare(&["keys", &path_arg(&f.path), "foo"]);
    compare(&["keys", &path_arg(&f.path), "foo", "sub"]);
}

#[test]
fn get_command_run() {
    let f = fixture();
    compare(&["get", &path_arg(&f.path), "foo", "foo-1"]);
    compare(&["get", &path_arg(&f.path), "foo", "sub", "inner"]);
}

#[test]
fn pages_command_run() {
    let f = fixture();
    compare(&["pages", &path_arg(&f.path)]);
}

#[test]
fn bench_command_run() {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let dir = tempdir().unwrap();
    for (name, bin) in [("rust", &bins.rust), ("go", &bins.go)] {
        let path = dir.path().join(format!("{name}.db"));
        let path = path_arg(&path);
        let output = run(
            bin,
            &["bench", "-count", "10", "-batch-size", "10", "-path", &path],
        );
        capture(name, &output, None, true);
        assert_eq!(output.status.code(), Some(0), "{name} bench failed");
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        assert!(stdout.contains("# Write"), "{name}: {stdout}");
        assert!(stdout.contains("# Read"), "{name}: {stdout}");
        assert!(
            stderr.contains("starting write benchmark."),
            "{name}: {stderr}"
        );
        assert!(
            stderr.contains("starting read benchmark."),
            "{name}: {stderr}"
        );
    }
}

#[test]
fn compact_command_run() {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let f = fixture();
    let dir = tempdir().unwrap();
    let rust_dst = dir.path().join("rust-compact.db");
    let go_dst = dir.path().join("go-compact.db");
    let rust = run(
        &bins.rust,
        &["compact", "-o", &path_arg(&rust_dst), &path_arg(&f.path)],
    );
    let go = run(
        &bins.go,
        &["compact", "-o", &path_arg(&go_dst), &path_arg(&f.path)],
    );
    assert_eq!(rust.status.code(), Some(0));
    assert_eq!(go.status.code(), Some(0));
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        String::from_utf8_lossy(&go.stdout)
    );
    capture("rust", &rust, None, false);
    capture("go", &go, None, false);
    common::go_check(&rust_dst);
    common::go_check(&go_dst);
}

#[test]
fn check_command_run() {
    let f = fixture();
    compare(&["check", &path_arg(&f.path)]);
    compare(&["check", "--from-page", "3", &path_arg(&f.path)]);
    let dir = tempdir().unwrap();
    let corrupt = dir.path().join("corrupt.db");
    let mut bytes = std::fs::read(&f.path).unwrap();
    for offset in [16usize, 4096 + 16] {
        bytes[offset..offset + 4].fill(0);
    }
    std::fs::write(&corrupt, bytes).unwrap();
    compare(&["check", &path_arg(&corrupt)]);
}

#[test]
fn inspect_command_run() {
    let f = fixture();
    compare(&["inspect", &path_arg(&f.path)]);
}

/// Bucket names carrying `encoding/json`-escaped characters and invalid UTF-8
/// must render exactly like the reference CLI's `json.MarshalIndent`: `<`, `>`,
/// `&`, U+2028, and U+2029 are escaped, and every invalid byte becomes one
/// U+FFFD.
#[test]
fn inspect_command_escapes_names_like_go_json() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("escape.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let html = tx.create_bucket(b"a<b>&c\xe2\x80\xa8\xe2\x80\xa9")?;
        html.put(b"k", b"v")?;
        html.create_bucket(b"<child>&\xe2\x82")?;
        tx.create_bucket(b"a\xf0\x9f\x92")?;
        tx.create_bucket(b"\xed\xa0\x80")?;
        // A genuine U+FFFD character stays raw while an invalid byte renders
        // as the `\ufffd` escape, and control characters use the Go shorthands.
        tx.create_bucket(b"g:\xef\xbf\xbd")?;
        tx.create_bucket(b"ctrl\x01\x08\x0c\x1f")?;
        tx.create_bucket(b"plain")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    compare(&["inspect", &path_arg(&path)]);
}

/// The example's raw-key `inspect` walk and the library's `Tx::inspect()` must
/// describe the same tree: the parsed CLI JSON equals the library structure on
/// the same file, including the per-byte U+FFFD names.
#[test]
fn inspect_cli_json_agrees_with_tx_inspect() {
    let dir = tempdir().unwrap();
    let path = dir.path().join("agreement.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let html = tx.create_bucket(b"a<b>&c\xe2\x80\xa8\xe2\x80\xa9")?;
        html.put(b"k", b"v")?;
        html.create_bucket(b"<child>&\xe2\x82")?;
        tx.create_bucket(b"a\xf0\x9f\x92")?;
        tx.create_bucket(b"g:\xef\xbf\xbd")?;
        tx.create_bucket(b"plain")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let db = DB::open_with(&path, Options::default().read_only(true)).unwrap();
    let mut expected = BucketStructure::default();
    db.view(|tx| {
        expected = tx.inspect();
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping the example CLI comparison");
        return;
    };
    let output = run(&bins.rust, &["inspect", &path_arg(&path)]);
    assert!(
        output.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let parsed: serde_json::Value =
        serde_json::from_slice(&output.stdout).expect("inspect output is JSON");
    assert_json_matches(&parsed, &expected);
}

fn assert_json_matches(value: &serde_json::Value, structure: &BucketStructure) {
    assert_eq!(value["name"].as_str(), Some(structure.name.as_str()));
    assert_eq!(value["keyN"].as_i64(), Some(structure.key_n));
    let children = value["buckets"].as_array().cloned().unwrap_or_default();
    assert_eq!(children.len(), structure.children.len());
    for (child, expected) in children.iter().zip(&structure.children) {
        assert_json_matches(child, expected);
    }
}

#[test]
fn commands_run_no_args() {
    compare(&[]);
    compare(&["get"]);
    compare(&["keys"]);
}

#[test]
fn surgery_required_flags() {
    let f = fixture();
    let path = path_arg(&f.path);
    for args in [
        vec!["surgery", "copy-page", &path],
        vec!["surgery", "clear-page", &path],
        vec!["surgery", "clear-page-elements", &path],
        vec!["surgery", "revert-meta-page", &path],
        vec!["surgery", "freelist", "abandon", &path],
        vec!["surgery", "freelist", "rebuild", &path],
        vec!["surgery", "meta", "update", &path],
    ] {
        compare(&args);
    }
}

#[test]
fn surgery_commands_run() {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let f = fixture();
    let dir = tempdir().unwrap();
    for (name, bin) in [("rust", &bins.rust), ("go", &bins.go)] {
        let validate = run(bin, &["surgery", "meta", "validate", &path_arg(&f.path)]);
        assert_eq!(
            validate.status.code(),
            Some(0),
            "{name} validate: {validate:?}"
        );
        let output = run(
            bin,
            &[
                "surgery",
                "freelist",
                "abandon",
                "--output",
                &path_arg(&dir.path().join(format!("{name}-abandon.db"))),
                &path_arg(&f.path),
            ],
        );
        assert_eq!(output.status.code(), Some(0));
        assert!(String::from_utf8_lossy(&output.stdout).contains("freelist was abandoned"));
    }
}

#[test]
fn surgery_meta_update_repeated_fields_match_go() {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let f = fixture();
    let dir = tempdir().unwrap();
    for (name, bin) in [("rust", &bins.rust), ("go", &bins.go)] {
        let output = dir.path().join(format!("{name}-meta-update.db"));
        let result = run(
            bin,
            &[
                "surgery",
                "meta",
                "update",
                &path_arg(&f.path),
                "--output",
                &path_arg(&output),
                "--meta-page",
                "0",
                "--fields",
                "root:50",
                "--fields",
                "freelist:40",
                "--fields",
                "pgid:600",
            ],
        );
        assert_eq!(result.status.code(), Some(0), "{name}: {result:?}");
        assert!(
            String::from_utf8_lossy(&result.stdout).contains("meta page 0 has been updated"),
            "{name}: {}",
            String::from_utf8_lossy(&result.stdout)
        );
        let bytes = std::fs::read(&output).unwrap();
        let base = 16;
        assert_eq!(
            u64::from_le_bytes(bytes[base + 16..base + 24].try_into().unwrap()),
            50
        );
        assert_eq!(
            u64::from_le_bytes(bytes[base + 32..base + 40].try_into().unwrap()),
            40
        );
        assert_eq!(
            u64::from_le_bytes(bytes[base + 40..base + 48].try_into().unwrap()),
            600
        );
    }
}

fn run_strings(bin: &Path, args: &[String]) -> Output {
    let refs: Vec<&str> = args.iter().map(String::as_str).collect();
    run(bin, &refs)
}

fn compare_surgery(
    source: &Path,
    args: impl Fn(&Path, &Path) -> Vec<String>,
    compare_output_bytes: bool,
) {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let dir = tempdir().unwrap();
    let work = dir.path().join("work.db");
    let output = dir.path().join("out.db");

    let run_one = |bin: &Path| {
        std::fs::copy(source, &work).unwrap();
        let _ = std::fs::remove_file(&output);
        let args = args(&work, &output);
        let result = run_strings(bin, &args);
        let bytes = std::fs::read(&output).ok();
        (result, bytes)
    };

    let (rust, rust_bytes) = run_one(&bins.rust);
    let (go, go_bytes) = run_one(&bins.go);
    capture(
        "rust",
        &rust,
        rust_bytes.as_deref().filter(|_| compare_output_bytes),
        false,
    );
    capture(
        "go",
        &go,
        go_bytes.as_deref().filter(|_| compare_output_bytes),
        false,
    );
    assert_eq!(
        rust.status.code(),
        go.status.code(),
        "exit code differs for surgery comparison\nrust stdout: {}\nrust stderr: {}\ngo stdout: {}\ngo stderr: {}",
        String::from_utf8_lossy(&rust.stdout),
        String::from_utf8_lossy(&rust.stderr),
        String::from_utf8_lossy(&go.stdout),
        String::from_utf8_lossy(&go.stderr),
    );
    assert_eq!(
        String::from_utf8_lossy(&rust.stdout),
        String::from_utf8_lossy(&go.stdout),
        "stdout differs for surgery comparison"
    );
    assert_eq!(
        String::from_utf8_lossy(&rust.stderr),
        String::from_utf8_lossy(&go.stderr),
        "stderr differs for surgery comparison"
    );
    if compare_output_bytes {
        match (&rust_bytes, &go_bytes) {
            (Some(rust), Some(go)) => {
                if rust != go {
                    let mismatch = rust
                        .iter()
                        .zip(go.iter())
                        .position(|(left, right)| left != right);
                    panic!(
                        "surgery output database differs between Rust and Go: rust_len={} go_len={} first_mismatch={mismatch:?}",
                        rust.len(),
                        go.len()
                    );
                }
            }
            (left, right) => assert_eq!(left.is_some(), right.is_some()),
        }
    }
}

fn write_dense_database() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("dense.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"data")?;
        for index in 0..1_000u32 {
            bucket.put(
                format!("{index:04}").as_bytes(),
                vec![(index % 251) as u8; 32].as_slice(),
            )?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    (dir, path)
}

fn write_overflow_database() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("overflow.db");
    let db = DB::open_with(&path, Options::default().page_size(4096)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"data")?;
        for (index, size) in [500usize, 500, 500, 2600].into_iter().enumerate() {
            bucket.put(
                format!("{index:04}").as_bytes(),
                vec![index as u8; size].as_slice(),
            )?;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    (dir, path)
}

fn write_no_freelist_database() -> (TempDir, PathBuf) {
    let dir = tempdir().unwrap();
    let path = dir.path().join("nofreelist.db");
    let db = DB::open_with(
        &path,
        Options::default().page_size(4096).no_freelist_sync(true),
    )
    .unwrap();
    db.update(|tx| {
        tx.create_bucket(b"data")?.put(b"k", b"v")?;
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    (dir, path)
}

fn find_page(path: &Path, leaf: Option<bool>, need_overflow: bool, min_count: usize) -> u64 {
    let db = DB::open_with(
        path,
        Options::default()
            .page_size(4096)
            .read_only(true)
            .pre_load_freelist(true),
    )
    .unwrap();
    let mut found = None;
    db.view(|tx| {
        let mut id = 2u64;
        while let Some(page) = tx.page(id)? {
            let kind_matches = match leaf {
                Some(true) => page.r#type == "leaf",
                Some(false) => page.r#type == "branch",
                None => true,
            };
            if kind_matches
                && page.count >= min_count
                && (!need_overflow || page.overflow_count > 0)
                && page.r#type != "free"
            {
                found = Some(id);
                break;
            }
            id += 1;
        }
        Ok(())
    })
    .unwrap();
    db.close().unwrap();
    found.expect("suitable page in fixture")
}

fn path_string(path: &Path) -> String {
    path.to_string_lossy().into_owned()
}

#[test]
fn surgery_freelist_abandon_matches_go() {
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "freelist".into(),
                "abandon".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
            ]
        },
        true,
    );
}

#[test]
fn surgery_freelist_rebuild_matches_go() {
    let (_dir, no_freelist) = write_no_freelist_database();
    compare_surgery(
        &no_freelist,
        |work, out| {
            vec![
                "surgery".into(),
                "freelist".into(),
                "rebuild".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
            ]
        },
        true,
    );
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "freelist".into(),
                "rebuild".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
            ]
        },
        false,
    );
}

#[test]
fn surgery_meta_validate_matches_go() {
    let f = fixture();
    compare(&["surgery", "meta", "validate", &path_arg(&f.path)]);
}

#[test]
fn surgery_meta_update_matches_go() {
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "meta".into(),
                "update".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
                "--meta-page".into(),
                "0".into(),
                "--fields".into(),
                "root:50,freelist:40,pgid:600".into(),
            ]
        },
        true,
    );
}

#[test]
fn surgery_revert_meta_page_matches_go() {
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "revert-meta-page".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
            ]
        },
        true,
    );
}

#[test]
fn surgery_copy_page_matches_go() {
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "copy-page".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
                "--from-page".into(),
                "3".into(),
                "--to-page".into(),
                "2".into(),
            ]
        },
        true,
    );
}

#[test]
fn surgery_clear_page_matches_go() {
    let f = fixture();
    compare_surgery(
        &f.path,
        |work, out| {
            vec![
                "surgery".into(),
                "clear-page".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
                "--pageId".into(),
                "3".into(),
            ]
        },
        true,
    );
}

#[test]
fn surgery_clear_page_elements_without_overflow_matches_go() {
    let (_dir, dense) = write_dense_database();
    let page = find_page(&dense, Some(true), false, 10);
    compare_surgery(
        &dense,
        |work, out| {
            vec![
                "surgery".into(),
                "clear-page-elements".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
                "--pageId".into(),
                page.to_string(),
                "--from-index".into(),
                "4".into(),
                "--to-index".into(),
                "8".into(),
            ]
        },
        false,
    );
}

#[test]
fn surgery_clear_page_elements_with_overflow_matches_go() {
    let (_dir, overflow) = write_overflow_database();
    let page = find_page(&overflow, None, true, 1);
    compare_surgery(
        &overflow,
        |work, out| {
            vec![
                "surgery".into(),
                "clear-page-elements".into(),
                path_string(work),
                "--output".into(),
                path_string(out),
                "--pageId".into(),
                page.to_string(),
                "--from-index".into(),
                "3".into(),
                "--to-index".into(),
                "4".into(),
            ]
        },
        false,
    );
}

#[test]
fn version_command_matches_go_except_go_runtime_deviation() {
    let Some(bins) = bins() else {
        eprintln!("BBOLT_ROOT is unset; skipping Go CLI comparison");
        return;
    };
    let rust = run(&bins.rust, &["version"]);
    let go = run(&bins.go, &["version"]);
    assert_eq!(rust.status.code(), Some(0));
    assert_eq!(go.status.code(), Some(0));
    assert!(rust.stderr.is_empty() && go.stderr.is_empty());
    // Compare all lines; the only recorded deviation is the Go runtime string.
    let rust_lines: Vec<String> = String::from_utf8_lossy(&rust.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    let go_lines: Vec<String> = String::from_utf8_lossy(&go.stdout)
        .lines()
        .map(str::to_owned)
        .collect();
    assert_eq!(rust_lines.len(), go_lines.len());
    assert_eq!(rust_lines[0], go_lines[0], "bbolt version line");
    assert!(rust_lines[1].starts_with("Go Version: "));
    assert!(go_lines[1].starts_with("Go Version: "));
    assert_eq!(rust_lines[1], "Go Version: rustc");
    // FR-068a deviation: Go reports runtime.Version(); Rust has no Go runtime.
    assert_ne!(rust_lines[1], go_lines[1]);
    assert_eq!(rust_lines[2], go_lines[2], "Go OS/Arch line");
}

#[test]
fn bench_modes_exercise_actual_buckets() {
    let Some(bins) = bins() else { return };
    let dir = tempdir().unwrap();
    for mode in ["seq-nest", "rnd-nest", "rnd", "seq"] {
        for read in ["rnd", "seq"] {
            for (engine, bin) in [("rust", &bins.rust), ("go", &bins.go)] {
                let file = dir.path().join(format!("{engine}-{mode}-{read}"));
                let out = run(
                    bin,
                    &[
                        "bench",
                        "-work",
                        "-path",
                        &path_arg(&file),
                        "-count",
                        "12",
                        "-batch-size",
                        "4",
                        "-write-mode",
                        mode,
                        "-read-mode",
                        read,
                        "-fill-percent",
                        "0.8",
                    ],
                );
                assert!(out.status.success(), "{engine} {out:?}");
                DB::open(&file)
                    .unwrap()
                    .view(|tx| {
                        let top = tx.bucket(b"bench").unwrap();
                        let mut children = 0;
                        let mut keys = Vec::new();
                        let mut record = |key: &[u8], value: Option<&[u8]>| {
                            assert_eq!(value.unwrap().len(), 32);
                            keys.push(u32::from_be_bytes(key[..4].try_into().unwrap()));
                            Ok(())
                        };
                        top.for_each(|key, value| {
                            if let Some(child) = top.bucket(key) {
                                children += 1;
                                child.for_each(&mut record)
                            } else {
                                record(key, value)
                            }
                        })?;
                        assert_eq!(
                            children,
                            if mode.ends_with("-nest") { 3 } else { 0 },
                            "{engine} {mode}"
                        );
                        assert_eq!(keys.len(), 12);
                        assert_eq!(keys.iter().any(|k| *k > 15), mode.starts_with("rnd"));
                        Ok(())
                    })
                    .unwrap();
            }
        }
    }
    for flag in ["-read-mode", "-cpuprofile", "-memprofile", "-blockprofile"] {
        assert!(
            !run(&bins.rust, &["bench", flag, "unsupported", "-count", "4"])
                .status
                .success()
        );
    }
}

#[test]
fn bench_invalid_numbers_and_existing_paths_do_not_write() {
    let Some(bins) = bins() else { return };
    let dir = tempdir().unwrap();
    let path = dir.path().join("bench.db");
    for flag in [
        "-count",
        "-batch-size",
        "-key-size",
        "-value-size",
        "-fill-percent",
    ] {
        let out = run(
            &bins.rust,
            &["bench", "-path", &path_arg(&path), flag, "invalid"],
        );
        assert!(!out.status.success(), "{flag}");
        assert!(!path.exists());
    }
    std::fs::write(&path, b"keep").unwrap();
    assert!(
        !run(&bins.rust, &["bench", "-path", &path_arg(&path)])
            .status
            .success()
    );
    assert_eq!(std::fs::read(&path).unwrap(), b"keep");
}
