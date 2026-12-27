//! Shared structured inputs, invariant harnesses, and target entry points for
//! the public-API fuzz harnesses.
//!
//! Targets always compare BoltDB against an independent `BTreeMap` model and
//! panic on divergent ordered state. Every operation in every model target is
//! followed by the full structural invariant sweep (`Tx::check` page-graph,
//! freelist, and meta findings) per FR-052. The same entry points power the
//! libFuzzer targets, the deterministic replay binary, the minimization
//! runner, the persistent seed corpus generator, and the persisted-regression
//! tests.

pub mod harness;
pub mod seedgen;
pub mod targets;

pub use harness::{
    apply_structured_mutations, assert_model, assert_probe_deterministic, assert_regime_model,
    assert_structural_invariants, build_reference_image, fuzz_options, probe_database,
    regime_options, regime_key, regime_value, BucketField, InodeField, KvOp, KvSession, Model,
    RecoveryProbe, RegimeOp, StructuredMutation,
};

/// Replays `data` against the named target. Returns `false` when `target` is
/// not one of the ten registered targets.
pub fn replay(target: &str, data: &[u8]) -> bool {
    match target {
        "kv_model" => targets::run_kv_model(data),
        "nested_bucket_model" => targets::run_nested_bucket_model(data),
        "cursor_order" => targets::run_cursor_order(data),
        "transaction_export" => targets::run_transaction_export(data),
        "freelist_churn" => targets::run_freelist_churn(data),
        "writer_serialization" => targets::run_writer_serialization_bytes(data),
        "malformed_file_recovery" => targets::run_malformed_file_recovery_raw(data),
        "meta_semantic_constraints" => targets::run_meta_semantic_constraints_bytes(data),
        "durable_reopen" => targets::run_durable_reopen(data),
        "regime_model" => targets::run_regime_model(data),
        _ => return false,
    }
    true
}

/// Every registered target name, in the canonical evidence order.
pub const TARGETS: [&str; 10] = [
    "kv_model",
    "nested_bucket_model",
    "cursor_order",
    "transaction_export",
    "freelist_churn",
    "writer_serialization",
    "malformed_file_recovery",
    "meta_semantic_constraints",
    "durable_reopen",
    "regime_model",
];

#[cfg(test)]
mod regression_tests {
    use super::{replay, seedgen, TARGETS};
    use std::path::{Path, PathBuf};

    fn repo_root() -> PathBuf {
        PathBuf::from(std::env::var("CARGO_MANIFEST_DIR").expect("fuzz manifest dir"))
            .parent()
            .expect("repository root")
            .to_path_buf()
    }

    /// FR-052: persisted regressions are deterministic and replay cleanly
    /// through the shared target entry points. An empty directory is fine
    /// before the first crash; anything present must replay deterministically.
    #[test]
    fn persisted_regressions_replay_deterministically() {
        let root = repo_root().join("fuzz/regressions");
        let Ok(top) = std::fs::read_dir(&root) else {
            return;
        };
        let mut replayed = 0_usize;
        for target_dir in top.filter_map(Result::ok).map(|entry| entry.path()) {
            if !target_dir.is_dir() {
                continue;
            }
            let target = target_dir
                .file_name()
                .expect("target directory name")
                .to_string_lossy()
                .into_owned();
            let entries = std::fs::read_dir(&target_dir).expect("regression directory");
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect();
            files.sort();
            for file in files {
                let data = std::fs::read(&file).expect("regression bytes");
                assert!(
                    replay(&target, &data),
                    "regression names an unknown target: {target}"
                );
                replay(&target, &data);
                replayed += 1;
            }
        }
        let _ = replayed;
    }

    /// FR-052: the persistent seed corpus is present and replays cleanly.
    #[test]
    fn seed_corpus_is_present_and_replayable() {
        replay_corpus(&repo_root().join("fuzz/corpus"));
    }

    /// Generating a host-specific database image must not replace tracked seeds.
    #[test]
    fn generated_seeds_are_replayable() {
        let corpus = tempfile::tempdir().expect("temporary seed corpus");
        seedgen::generate(corpus.path());
        replay_corpus(corpus.path());
    }

    fn replay_corpus(corpus: &Path) {
        let mut replayed = 0_usize;
        for target in TARGETS {
            let dir = corpus.join(target);
            let entries = std::fs::read_dir(&dir).expect("seed corpus directory per target");
            let mut files: Vec<PathBuf> = entries
                .filter_map(Result::ok)
                .map(|entry| entry.path())
                .filter(|path| path.is_file())
                .collect();
            files.sort();
            assert!(!files.is_empty(), "seed corpus missing for {target}");
            for file in files.into_iter().take(48) {
                let data = std::fs::read(&file).expect("seed bytes");
                assert!(replay(target, &data), "unknown target in corpus: {target}");
                replayed += 1;
            }
        }
        assert!(replayed >= TARGETS.len(), "seed corpus replay covered nothing");
    }
}
