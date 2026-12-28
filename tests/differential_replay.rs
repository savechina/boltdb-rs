#[path = "differential_replay/buckets.rs"]
mod buckets;
#[path = "differential_replay/callbacks.rs"]
mod callbacks;
mod common;
#[path = "differential_replay/cursors.rs"]
mod cursors;
#[path = "differential_replay/lifecycle.rs"]
mod lifecycle;
#[path = "differential_replay/open.rs"]
mod open;
#[path = "differential_replay/simulation.rs"]
mod simulation;
#[path = "differential_replay/workflows.rs"]
mod workflows;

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

/// Translate concrete example inputs only. Reference-op rows lack arguments.
fn example_operations(dataset: &Value) -> Vec<ReplayOp> {
    use ReplayOp::*;
    let mut ops = vec![];
    let mut bucket = vec![];
    let mut writing = false;
    let mut puts = 0;
    for (index, op) in dataset["inputs"]["operations"]
        .as_array()
        .unwrap()
        .iter()
        .enumerate()
    {
        assert_eq!(op["sequence"], index);
        let bytes = |field: &str| op[field].as_str().unwrap().as_bytes().to_vec();
        if op["bucket"].is_string() {
            bucket = vec![bytes("bucket")];
        }
        let path = bucket.clone();
        let kind = op["kind"].as_str().unwrap();
        if !writing && matches!(kind, "create_bucket" | "delete") {
            ops.push(BeginWrite);
            writing = true;
        }
        if writing && matches!(kind, "begin_read" | "for_each" | "cursor_first_next") {
            ops.push(Commit);
            writing = false;
        }
        match kind {
            "begin_writable" => {
                ops.push(BeginWrite);
                writing = true;
            }
            "commit" | "rollback" => {
                ops.push(if kind == "commit" { Commit } else { Rollback });
                writing = false;
            }
            "create_bucket" => ops.push(CreateBucket(path)),
            "create_bucket_if_not_exists" => ops.push(CreateBucketIfNotExists(path)),
            "put" => {
                puts += 1;
                ops.push(Put {
                    path,
                    key: bytes("key"),
                    value: bytes("value"),
                });
            }
            "delete" => ops.push(Delete {
                path,
                key: bytes("key"),
            }),
            "for_each" => ops.push(ForEach(path)),
            "cursor_first_next" | "cursor_last_prev" => {
                let reverse = kind == "cursor_last_prev";
                ops.push(if reverse {
                    Last(path.clone())
                } else {
                    First(path.clone())
                });
                for _ in 0..puts {
                    ops.push(if reverse {
                        Prev(path.clone())
                    } else {
                        Next(path.clone())
                    });
                }
            }
            "managed_view" => ops.push(Get {
                path,
                key: bytes("key"),
            }),
            "managed_update" => ops.push(ManagedPut {
                path,
                key: bytes("key"),
                value: bytes("value"),
            }),
            "begin_read" | "open_copy" => {} // CopySnapshot opens a read and reopens its copy.
            "copy_file" => ops.push(CopySnapshot),
            _ => panic!("unhandled example operation {kind}"),
        }
    }
    if writing {
        ops.push(Commit);
    }
    match dataset["id"].as_str().unwrap() {
        "bucket-for-each" => ops.push(ForEach(bucket)),
        "cursor" => {
            ops.push(First(bucket.clone()));
            ops.extend(vec![Next(bucket); puts]);
        }
        "cursor-reverse" => {
            ops.push(Last(bucket.clone()));
            ops.extend(vec![Prev(bucket); puts]);
        }
        "tx-rollback" => ops.push(ForEach(bucket)),
        _ => {}
    }
    ops
}

fn semantic_event((sequence, event): (usize, Value)) -> Value {
    let mut outcome = event["outcome"].clone();
    if event["kind"] == "next_sequence" && outcome["status"] == "ok" {
        let count = outcome.as_object_mut().unwrap().remove("value").unwrap();
        outcome["count"] = count;
    }
    let status = match outcome["status"].as_str() {
        Some("error") => "ERROR",
        Some("ok") if outcome.get("key").is_some_and(Value::is_null) => "NONE",
        _ => "OK",
    };
    serde_json::json!({
        "sequence": sequence,
        "op": event["kind"],
        "status": status,
        "observable": outcome,
    })
}

#[test]
fn paired_example_observations() {
    use serde_json::json;
    let ledger: Value =
        serde_json::from_str(include_str!("../verify/evidence/conversion-ledger.json")).unwrap();
    let mut pairs = json!({});
    let mut mismatches = vec![];
    for row in ledger["rows"].as_array().unwrap() {
        let id = row["id"].as_str().unwrap();
        let simulation = row["reference"]["entry"]
            .as_str()
            .is_some_and(|s| s.starts_with("TestSimulate"));
        let example = id.starts_with("grouped-") || id.starts_with("bbolt-example-");
        if !example && !simulation && !id.starts_with("bbolt-test-") {
            continue;
        }
        let dataset: Value = serde_json::from_slice(
            &std::fs::read(row["inputs"]["dataset"].as_str().unwrap()).unwrap(),
        )
        .unwrap();
        let program = workflows::operations(row["reference"]["entry"].as_str().unwrap(), &dataset);

        let header = Header {
            page_size: dataset["options"]["page_size"].as_u64().unwrap() as usize,
            value_size: 0,
            seed: 0,
        };
        let tmp = tempfile::tempdir().unwrap();
        let name = row["reference"]["entry"].as_str().unwrap();
        let (go, rust) = if let Some(events) = open::run(name, tmp.path()) {
            events
        } else if let Some(events) = lifecycle::run(name, header.page_size, tmp.path()) {
            events
        } else if !example && !simulation && program.is_none() {
            let Some(events) = callbacks::run(name, header.page_size, tmp.path()) else {
                continue;
            };
            events
        } else if simulation {
            simulation::run(row, &dataset, tmp.path())
        } else {
            let (go, rust, _) = run_case(
                tmp.path(),
                header,
                &program.unwrap_or_else(|| example_operations(&dataset)),
            );
            (go, rust)
        };
        let mode = &row["comparator"]["mode"];
        if go != rust {
            mismatches.push(id);
        }
        for (engine, events) in [("go", go), ("rust", rust)] {
            let output = if mode == "error-kind" {
                assert_eq!(events.len(), 1);
                assert_eq!(events[0]["outcome"]["status"], "error");
                json!({"sequence":0,"op":events[0]["kind"],"status":"ERROR","error_kind":events[0]["outcome"]["class"]})
            } else if mode == "file-bytes" {
                Value::String(replay::hex(
                    &std::fs::read(tmp.path().join(format!("{engine}.db.copy"))).unwrap(),
                ))
            } else {
                Value::Array(events.into_iter().enumerate().map(semantic_event).collect())
            };
            pairs[id][engine] = json!({
                "id": id,
                "dataset_sha256": dataset["sha256"],
                "mode": mode,
                "output": output,
            });
        }
        if pairs[id]["go"] != pairs[id]["rust"] {
            mismatches.push(id);
        }
    }

    if let Some(path) = std::env::var_os("BOLTDB_PAIRED_OUTPUTS") {
        std::fs::write(path, serde_json::to_vec_pretty(&pairs).unwrap()).unwrap();
    }
    for number in [
        5, 17, 33, 34, 35, 42, 43, 44, 45, 47, 48, 49, 81, 84, 85, 91, 92, 93, 94, 99, 101, 102,
        103, 104, 105, 106, 107, 108, 110, 112, 115, 116, 117, 271, 272, 273,
    ] {
        let id = format!("bbolt-test-{number:03}");
        assert!(pairs.get(&id).is_some(), "no observations for {id}");
    }
    assert_eq!(pairs.as_object().unwrap().len(), 151);
    assert!(mismatches.is_empty(), "{mismatches:?}");
}

/// Compare both engines with a logically independent ordered map. Shrink
/// whole transactions so the reduced workload always has valid handles.
#[test]
fn nested_snapshots_match_independent_model() {
    use ReplayOp::*;
    use serde_json::json;
    use std::collections::BTreeMap;

    fn compare(header: Header, rounds: &[u8]) -> Option<String> {
        let root = vec![b"r".to_vec()];
        let path = vec![b"r".to_vec(), b"c".to_vec()];
        let mut ops = vec![
            BeginWrite,
            CreateBucket(root),
            CreateBucket(path.clone()),
            Commit,
        ];
        let mut committed = BTreeMap::<u8, u8>::new();
        let mut sequence = 0;
        let mut observations = Vec::new();
        for &round in rounds {
            let mut staged = committed.clone();
            let k = round % 5;
            ops.push(BeginWrite);
            if round % 3 == 0 {
                staged.remove(&k);
                ops.push(Delete {
                    path: path.clone(),
                    key: vec![k],
                });
            } else {
                staged.insert(k, round);
                ops.push(Put {
                    path: path.clone(),
                    key: vec![k],
                    value: vec![round],
                });
            }
            ops.push(NextSequence(path.clone()));
            if round % 4 == 0 {
                ops.push(Rollback);
            } else {
                ops.push(Commit);
                committed = staged;
                sequence += 1;
            }
            ops.push(Seek {
                path: path.clone(),
                key: vec![k],
            });
            let item = committed.range(k..).next();
            observations.push(json!({"status":"ok",
                "key":item.map(|(k,_)|format!("{k:02x}")),
                "value":item.map(|(_,v)|format!("{v:02x}"))}));
            ops.push(CopySnapshot);
            let values: Vec<_> = committed
                .iter()
                .map(|(k, v)| [format!("{k:02x}"), format!("{v:02x}")])
                .collect();
            observations.push(json!({"snapshot":{"buckets":[{"name":"72","sequence":0,
                "values":[],"buckets":[{"name":"63","sequence":sequence,"values":values,"buckets":[]}]}]}}));
        }
        let dir = tempfile::tempdir().unwrap();
        let (go, rust, _) = run_case(dir.path(), header, &ops);
        if let Some((i, detail)) = first_difference(&go, &rust) {
            return Some(format!("engine divergence at {i} {detail}"));
        }
        let actual: Vec<_> = rust
            .iter()
            .filter(|r| matches!(r["kind"].as_str(), Some("seek" | "copy_snapshot")))
            .map(|r| r["outcome"].clone())
            .collect();
        first_difference(&observations, &actual)
            .map(|(i, d)| format!("model divergence at {i} {d}"))
    }

    for seed in [1, 17, 91] {
        let header = Header {
            seed,
            page_size: 4096,
            value_size: 1,
        };
        let mut rounds: Vec<u8> = (0..16).map(|i| (seed as u8).wrapping_add(i * 11)).collect();
        if let Some(detail) = compare(header, &rounds) {
            for i in (0..rounds.len()).rev() {
                let mut shorter = rounds.clone();
                shorter.remove(i);
                if compare(header, &shorter).is_some() {
                    rounds = shorter;
                }
            }
            panic!("seed {seed}, reduced transaction inputs {rounds:?}, {detail}");
        }
    }
}
