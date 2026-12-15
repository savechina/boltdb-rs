mod common;

use common::replay::{self, Header, ReplayOp};
use serde_json::Value;
use std::path::Path;
use std::process::Command;

pub const EXCLUDED_STEPS: [&str; 2] = [
    "cursor delete followed by next (CT-5 documented Rust rule)",
    "move into own descendant (CT-4 safety rejection)",
];

fn run_go(path: &Path, protocol: &Path) -> Vec<Value> {
    let out = Command::new(common::interop_bin())
        .args(["replay", path.to_str().unwrap(), protocol.to_str().unwrap()])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "go replay failed: stdout={} stderr={}",
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    String::from_utf8(out.stdout)
        .unwrap()
        .lines()
        .map(|line| serde_json::from_str(line).unwrap())
        .collect()
}

fn run_case(
    dir: &Path,
    header: Header,
    ops: &[ReplayOp],
) -> (Vec<Value>, Vec<Value>, std::path::PathBuf) {
    let protocol = dir.join("protocol.jsonl");
    std::fs::write(&protocol, replay::encode_protocol(header, ops)).unwrap();
    let go_path = dir.join("go.db");
    let rust_path = dir.join("rust.db");
    let go = run_go(&go_path, &protocol);
    let rust = replay::run_rust(&rust_path, header, ops);
    (go, rust, rust_path)
}

fn first_difference(left: &[Value], right: &[Value]) -> Option<(usize, String)> {
    if left.len() != right.len() {
        return Some((0, format!("record count {} != {}", left.len(), right.len())));
    }
    for (index, (a, b)) in left.iter().zip(right).enumerate() {
        if a != b {
            return Some((index, format!("left={a} right={b}")));
        }
    }
    None
}

#[test]
fn differential_replay_matches_go_and_writes_corpus_on_mismatch() {
    let cases = std::env::var("DIFF_CASES")
        .ok()
        .and_then(|value| value.parse().ok())
        .unwrap_or(8u64);
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let corpus_dir = root.join("tests/corpus/differential");
    std::fs::create_dir_all(&corpus_dir).unwrap();
    for seed in 0..cases {
        let header = Header {
            page_size: 1024,
            value_size: 40,
            seed,
        };
        let ops = replay::generate_ops(seed, header.value_size);
        let dir = tempfile::tempdir().unwrap();
        let (go, rust, rust_path) = run_case(dir.path(), header, &ops);
        if let Some((index, detail)) = first_difference(&go, &rust) {
            let reduced = replay::reduce_ops(&ops, |candidate| {
                let sub = tempfile::tempdir().unwrap();
                let (go, rust, _) = run_case(sub.path(), header, candidate);
                first_difference(&go, &rust).is_some()
            });
            let corpus = corpus_dir.join(format!("seed-{seed}.jsonl"));
            std::fs::write(&corpus, replay::encode_protocol(header, &reduced)).unwrap();
            panic!(
                "replay seed {seed} diverged at record {index}: {detail}; reduced to {} ops in {}",
                reduced.len(),
                corpus.display()
            );
        }
        common::go_check(&rust_path);
    }
    let _ = EXCLUDED_STEPS;
}
