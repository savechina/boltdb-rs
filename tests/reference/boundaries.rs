//! Compare independent module observations on identical files.
use super::{Command, DB, Options, interop_bin};
use serde_json::{Value, json};
use std::{fs, path::Path, time::Duration};

#[test]
fn snapshot_inventory_matches_bbolt_for_both_parities() {
    let temp = tempfile::tempdir().unwrap();
    let dir = std::env::var_os("BOLTDB_BOUNDARY_DIR")
        .map(|base| {
            let dir = std::path::PathBuf::from(base).join("exports");
            fs::create_dir(&dir).unwrap();
            dir
        })
        .unwrap_or_else(|| temp.path().to_path_buf());
    let out = Command::new(interop_bin())
        .arg("snapshot_inventory")
        .arg(&dir)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let mut parities = [false; 2];
    for i in 0..2 {
        let file = |suffix: &str| dir.join(format!("{i}.{suffix}"));
        let db = DB::open(file("db")).unwrap();
        let tx = db.begin().unwrap();
        let id = tx.id();
        parities[(id % 2) as usize] = true;
        tx.write_to(std::fs::File::create(file("rust.write")).unwrap())
            .unwrap();
        tx.copy_file(file("rust.copy")).unwrap();
        tx.rollback().unwrap();
        db.close().unwrap();
        let reference = std::fs::read(file("go.write")).unwrap();
        for suffix in ["go.copy", "rust.write", "rust.copy"] {
            let bytes = std::fs::read(file(suffix)).unwrap();
            assert_eq!(bytes.len(), reference.len());
            let mismatch = bytes.iter().zip(&reference).position(|(a, b)| a != b);
            assert_eq!(mismatch, None, "txid={id} {suffix} first differing byte");
            let reopened = DB::open(file(suffix)).unwrap();
            reopened
                .view(|tx| {
                    assert_eq!(tx.id(), id);
                    assert_eq!(
                        tx.bucket(b"users").unwrap().get(b"alice"),
                        Some(i.to_string().as_bytes())
                    );
                    Ok(())
                })
                .unwrap();
            reopened.close().unwrap();
        }
    }
    assert_eq!(parities, [true, true]);
}

fn capture(name: &str, value: &Value) {
    if let Some(base) = std::env::var_os("BOLTDB_BOUNDARY_DIR") {
        fs::write(
            Path::new(&base).join(name),
            serde_json::to_vec(value).unwrap(),
        )
        .unwrap();
    }
}

fn go_probe(op: &str, path: &Path) -> String {
    let out = Command::new(interop_bin())
        .arg(op)
        .arg(path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap().trim().to_owned()
}

#[test]
fn surviving_meta() {
    let dir = tempfile::tempdir().unwrap();
    go_probe("snapshot_inventory", dir.path());
    let original = fs::read(dir.path().join("1.db")).unwrap();
    let mut go = vec![];
    let mut rust = vec![];
    for slot in 0..2 {
        let path = dir.path().join(format!("bad-{slot}.db"));
        let mut damaged = original.clone();
        // bbolt v1.4.0 page header (16), then metadata checksum at offset 56.
        damaged[slot * 4096 + 16 + 56] ^= 1;
        fs::write(&path, &damaged).unwrap();
        go.push(serde_json::from_str::<Value>(&go_probe("surviving_meta", &path)).unwrap());
        assert_eq!(fs::read(&path).unwrap(), damaged);
        let db = DB::open_with(&path, Options::default().read_only(true)).unwrap();
        db.view(|tx| {
            let b = tx.bucket(b"users").unwrap();
            rust.push(json!([
                tx.id(),
                std::str::from_utf8(b.get(b"alice").unwrap()).unwrap()
            ]));
            Ok(())
        })
        .unwrap();
        db.close().unwrap();
        assert_eq!(fs::read(&path).unwrap(), damaged);
    }
    assert_eq!(go, rust);
    assert_eq!(go, [json!([3, "1"]), json!([2, "0"])]);
    capture("recovery-go.json", &json!(go));
    capture("recovery-rust.json", &json!(rust));
}

#[test]
fn process_lock() {
    if let Some(path) = std::env::var_os("BOLTDB_BOUNDARY_LOCK_CHILD") {
        match DB::open_with(path, Options::default().timeout(Duration::from_millis(50))) {
            Err(boltdb::Error::Timeout) => println!("\nTimeout"),
            _ => panic!("second open did not time out"),
        }
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("locked.db");
    let db = DB::open(&path).unwrap();
    // The interprocess lock must not cover any database bytes.
    assert!(!fs::read(&path).unwrap().is_empty());
    let go = go_probe("try_lock", &path);
    let out = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "boundaries::process_lock", "--nocapture"])
        .env("BOLTDB_BOUNDARY_LOCK_CHILD", &path)
        .output()
        .unwrap();
    assert!(out.status.success(), "{out:?}");
    let stdout = String::from_utf8(out.stdout).unwrap();
    let rust = stdout
        .lines()
        .find(|line| *line == "Timeout")
        .expect("missing child response");
    assert_eq!(go, rust);
    db.close().unwrap();
    assert_eq!(go_probe("try_lock", &path), "OK");
    DB::open(&path).unwrap().close().unwrap();
    capture("lock-go.json", &json!(go));
    capture("lock-rust.json", &json!(rust));
}

#[test]
fn metadata_mutations() {
    let temp = tempfile::tempdir().unwrap();
    let dir = temp.path();
    go_probe("snapshot_inventory", dir);
    let original = fs::read(dir.join("1.db")).unwrap();
    let dataset: Value = serde_json::from_str(include_str!(
        "../../verify/evidence/datasets/fuzz-malformed-metadata-recovery.json"
    ))
    .unwrap();
    let op = &dataset["inputs"]["operations"][0];
    let full = std::env::var_os("BOLTDB_BOUNDARY_DIR").is_some();
    let count = if full {
        op["count"].as_u64().unwrap()
    } else {
        48
    };
    let mut state = op["seed"]
        .as_str()
        .unwrap()
        .bytes()
        .fold(0u64, |s, b| s.wrapping_mul(257).wrapping_add(b.into()));
    let mut random = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        state as usize
    };
    let mut cases = vec![];
    let mut expected = vec![];
    for i in 0..count {
        let slot = random() % 2;
        let base = slot * 4096;
        let mut edits = vec![];
        // Vary header count/overflow independently of the metadata checksum.
        let offset = match i % 4 {
            0 => base + 10 + random() % 6,
            1 => base + 28 + random() % 44,
            2 => base + 72 + random() % 8,
            _ => {
                edits.push([(1 - slot) * 4096 + 16 + random() % 4, 1 + random() % 255]);
                base + 16 + random() % 4
            }
        };
        edits.push([offset, 1 + random() % 255]);
        cases.push(edits);
        expected.push(match i % 4 {
            3 => json!("Invalid"),
            0 => json!([3, "1"]),
            _ if slot == 0 => json!([3, "1"]),
            _ => json!([2, "0"]),
        });
    }
    fs::write(dir.join("changes"), serde_json::to_vec(&cases).unwrap()).unwrap();
    let go: Vec<Value> = serde_json::from_str(&go_probe("metadata_mutations", dir)).unwrap();
    let mut rust = vec![];
    let path = dir.join("mutant.rust");
    for edits in cases {
        let mut image = original.clone();
        for [offset, mask] in edits {
            image[offset] ^= mask as u8;
        }
        fs::write(&path, &image).unwrap();
        match DB::open_with(&path, Options::default().read_only(true)) {
            Err(boltdb::Error::Invalid) => rust.push(json!("Invalid")),
            Err(err) => panic!("unexpected open error {err}"),
            Ok(db) => {
                db.view(|tx| {
                    let b = tx.bucket(b"users").unwrap();
                    rust.push(json!([
                        tx.id(),
                        std::str::from_utf8(b.get(b"alice").unwrap()).unwrap()
                    ]));
                    Ok(())
                })
                .unwrap();
                db.close().unwrap();
            }
        }
        assert_eq!(fs::read(&path).unwrap(), image);
    }
    for (engine, observed) in [("go", go), ("rust", rust)] {
        assert_eq!(observed.len(), expected.len());
        for (i, (actual, want)) in observed.iter().zip(&expected).enumerate() {
            assert_eq!(actual, want, "{engine} mutation {i}");
        }
        capture(&format!("mutations-{engine}.json"), &json!(observed));
    }
}

#[cfg(unix)]
#[test]
fn readonly_descriptor_rejects_initial_metadata_write_and_allows_retry() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("meta.rust");
    fs::File::create(&path).unwrap();
    let options = Options::default()
        .page_size(4096)
        .open_file(std::sync::Arc::new(|path, _, _| fs::File::open(path)));
    let error = DB::open_with(&path, options).unwrap_err();
    let boltdb::Error::Io(error) = error else {
        panic!("unexpected initialization error {error}")
    };
    assert_eq!(error.raw_os_error(), Some(9)); // EBADF on supported Unix targets
    let initial = fs::metadata(&path).unwrap().len();
    assert_eq!(initial, 0);
    let db = DB::open_with(
        &path,
        Options::default()
            .page_size(4096)
            .timeout(Duration::from_secs(1)),
    )
    .unwrap();
    db.close().unwrap();
    let actual = json!([
        error.raw_os_error(),
        initial,
        fs::metadata(&path).unwrap().len()
    ]);
    let go: Value =
        serde_json::from_str(&go_probe("init_write_error", &dir.path().join("meta.go"))).unwrap();
    if let Some(base) = std::env::var_os("BOLTDB_BOUNDARY_DIR") {
        for (engine, result) in [("rust", &actual), ("go", &go)] {
            fs::write(
                Path::new(&base).join(format!("init-{engine}.json")),
                result.to_string(),
            )
            .unwrap();
        }
    }
    assert_eq!(go, actual);
}
