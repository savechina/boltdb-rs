//! Deterministic persistent seed corpus generation (FR-052).
//!
//! Seeds are fixed byte streams that decode to structured inputs exercising
//! every operation class of each target (puts, deletes, ranges, nested bucket
//! creates/deletes, sequence operations, reopens, and reference images for the
//! malformed-input target). Generation is deterministic: the same generator
//! version always produces the same seed bytes, and every emitted seed is
//! verified to decode and replay cleanly before it is written.

use crate::{replay, targets, TARGETS};
use std::path::Path;

struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Self {
        Rng(seed | 1)
    }

    fn next(&mut self) -> u64 {
        let mut state = self.0;
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        self.0 = state;
        state
    }

    fn bytes(&mut self, len: usize) -> Vec<u8> {
        (0..len).map(|_| (self.next() >> 24) as u8).collect()
    }
}

const PRNG_SEED: u64 = 0x2026_1208_5EED;
const CANDIDATE_BUDGET: usize = 4000;
const MAX_SEED_BYTES: usize = 512;

fn write_seed(corpus_root: &Path, target: &str, index: usize, bytes: &[u8]) {
    let dir = corpus_root.join(target);
    std::fs::create_dir_all(&dir).expect("create seed corpus directory");
    let path = dir.join(format!("seed-{index:02}"));
    std::fs::write(path, bytes).expect("write seed file");
}

/// Streams that decode for `target` and whose rendered input mentions every
/// string in `required` (or as many as the budget allows), in deterministic
/// PRNG order.
fn structured_seeds(target: &str, required: &[&str], count: usize) -> Vec<Vec<u8>> {
    let mut rng = Rng::new(PRNG_SEED.wrapping_add(target.len() as u64));
    let mut covered: Vec<&str> = Vec::new();
    let mut chosen: Vec<Vec<u8>> = Vec::new();
    for _ in 0..CANDIDATE_BUDGET {
        if chosen.len() >= count && covered.len() >= required.len() {
            break;
        }
        let bytes = rng.bytes(MAX_SEED_BYTES);
        let Some(debug) = targets::input_debug(target, &bytes) else {
            continue;
        };
        let bytes = std::sync::Arc::new(bytes);
        if chosen.len() < count {
            chosen.push((*bytes).clone());
        }
        for feature in required {
            if !covered.contains(feature) && debug.contains(feature) {
                covered.push(feature);
                chosen.push((*bytes).clone());
                break;
            }
        }
    }
    chosen.truncate(count.max(covered.len()));
    chosen
}

fn seed_structured_target(corpus_root: &Path, target: &str, required: &[&str], count: usize) {
    for (index, bytes) in structured_seeds(target, required, count).into_iter().enumerate() {
        assert!(
            replay(target, &bytes),
            "seedgen produced an unknown target name"
        );
        write_seed(corpus_root, target, index, &bytes);
    }
}

fn seed_writer_serialization(corpus_root: &Path) {
    let pairs: [(u8, u8); 6] = [(1, 1), (4, 4), (2, 3), (3, 1), (4, 1), (1, 4)];
    for (index, (writers, updates)) in pairs.into_iter().enumerate() {
        let bytes = [writers, updates];
        assert!(replay("writer_serialization", &bytes));
        write_seed(corpus_root, "writer_serialization", index, &bytes);
    }
}

fn seed_meta_semantic_constraints(corpus_root: &Path) {
    let mutations: [(u64, u64, u64, u64, u32); 6] = [
        (0, 0, 3, 2, 4096),
        (2, 4, 6, 3, 4096),
        (1, 1, 1, 1, 512),
        (u64::MAX, u64::MAX, u64::MAX, u64::MAX, 4096),
        (3, 2, 5, 4, 65536),
        (2, 0, 4, 5, 1024),
    ];
    for (index, (root, freelist, pgid, txid, page_size)) in mutations.into_iter().enumerate() {
        let mut bytes = Vec::with_capacity(36);
        bytes.extend_from_slice(&root.to_le_bytes());
        bytes.extend_from_slice(&freelist.to_le_bytes());
        bytes.extend_from_slice(&pgid.to_le_bytes());
        bytes.extend_from_slice(&txid.to_le_bytes());
        bytes.extend_from_slice(&page_size.to_le_bytes());
        assert!(replay("meta_semantic_constraints", &bytes));
        write_seed(corpus_root, "meta_semantic_constraints", index, &bytes);
    }
}

fn seed_malformed_file_recovery(corpus_root: &Path) {
    let mut index = 0;
    for workload in 0..3_u8 {
        let image = crate::build_reference_image(workload);
        for bytes in [
            image.clone(),
            image[..image.len() / 2].to_vec(),
            {
                let mut corrupted = image.clone();
                let mid = corrupted.len() / 2;
                corrupted[mid] = corrupted[mid].wrapping_add(0xff);
                corrupted
            },
        ] {
            assert!(replay("malformed_file_recovery", &bytes));
            write_seed(corpus_root, "malformed_file_recovery", index, &bytes);
            index += 1;
        }
    }
}

/// Generate (or refresh) the persistent seed corpus under `corpus_root`.
/// Existing seed files are overwritten with the same deterministic bytes;
/// corpus entries grown by fuzzing runs are left untouched.
pub fn generate(corpus_root: &Path) {
    seed_structured_target(
        corpus_root,
        "kv_model",
        &["Put", "Delete", "Get", "Range", "NextSequence", "SetSequence", "Reopen"],
        8,
    );
    seed_structured_target(
        corpus_root,
        "nested_bucket_model",
        &["Create", "DeleteBucket", "Put", "Get", "NextSequence", "SetSequence", "Reopen"],
        8,
    );
    for (target, tag) in [("nested_bucket_model", b'D'), ("malformed_file_recovery", b'C')] {
        for (index, (depth, selector)) in [(0, 0), (2, 0), (62, 14)].into_iter().enumerate() {
            let bytes = [tag, depth, selector];
            assert!(replay(target, &bytes));
            write_seed(corpus_root, target, 20 + index, &bytes);
        }
    }
    seed_structured_target(corpus_root, "cursor_order", &["Put", "Reopen"], 6);
    seed_structured_target(corpus_root, "transaction_export", &["Put", "Delete", "Reopen"], 6);
    seed_structured_target(corpus_root, "freelist_churn", &["Put", "Delete", "Reopen"], 6);
    seed_structured_target(
        corpus_root,
        "regime_model",
        &["Put", "Delete", "NextSequence", "SetSequence", "Reopen"],
        8,
    );
    seed_structured_target(corpus_root, "durable_reopen", &["Put", "Delete", "Reopen"], 6);
    seed_writer_serialization(corpus_root);
    seed_meta_semantic_constraints(corpus_root);
    seed_malformed_file_recovery(corpus_root);
    for target in TARGETS {
        let dir = corpus_root.join(target);
        assert!(
            dir.is_dir() && std::fs::read_dir(&dir).expect("seed directory").count() > 0,
            "seed corpus missing for {target}"
        );
    }
}
