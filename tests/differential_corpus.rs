mod common;

use common::replay;
use std::path::Path;
use std::process::Command;

fn go_available() -> bool {
    Command::new("go")
        .arg("version")
        .output()
        .is_ok_and(|out| out.status.success())
}

#[test]
fn replay_every_differential_corpus_file() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let dir = root.join("tests/corpus/differential");
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .unwrap()
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.extension().and_then(|ext| ext.to_str()) == Some("jsonl"))
        .collect();
    files.sort();
    assert!(
        dir.join("README.md").is_file(),
        "corpus directory must document its protocol"
    );
    let go = go_available();
    for file in files {
        let text = std::fs::read_to_string(&file).unwrap();
        let (header, ops) = replay::parse_protocol(&text)
            .unwrap_or_else(|| panic!("invalid replay corpus {}", file.display()));
        let temp = tempfile::tempdir().unwrap();
        let rust_path = temp.path().join("rust.db");
        let rust = replay::run_rust(&rust_path, header, &ops);
        if go {
            let go_path = temp.path().join("go.db");
            let out = Command::new(common::interop_bin())
                .args(["replay", go_path.to_str().unwrap(), file.to_str().unwrap()])
                .output()
                .unwrap();
            assert!(
                out.status.success(),
                "go replay failed for {}: {}",
                file.display(),
                String::from_utf8_lossy(&out.stderr)
            );
            let go_records: Vec<serde_json::Value> = String::from_utf8(out.stdout)
                .unwrap()
                .lines()
                .map(|line| serde_json::from_str(line).unwrap())
                .collect();
            assert_eq!(
                rust,
                go_records,
                "corpus replay diverged for {}",
                file.display()
            );
            common::go_check(&rust_path);
        }
    }
}
