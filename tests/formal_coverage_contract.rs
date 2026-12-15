use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_json(path: impl AsRef<Path>) -> Value {
    let path = path.as_ref();
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn require_string(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string {field} in {value}"))
        .to_owned()
}

fn require_array(value: &Value, field: &str) -> Vec<Value> {
    value
        .get(field)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing array {field}"))
        .clone()
}

fn ensure_file(path: &str) {
    let absolute = root().join(path);
    assert!(absolute.is_file(), "ledger artifact does not exist: {path}");
}

const FR045_CATEGORY_IDS: [&str; 4] = ["FR-045-cat1", "FR-045-cat2", "FR-045-cat3", "FR-045-cat4"];

#[test]
fn formal_ledger_schema_and_tool_versions_are_present() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    assert_eq!(require_string(&ledger, "schema_version"), "1");

    let versions = ledger.get("tool_versions").expect("tool_versions");
    assert!(!require_string(versions, "verus").is_empty());
    assert!(!require_string(versions, "kani").is_empty());
    assert!(!require_string(versions, "cbmc").is_empty());
    assert!(!require_string(versions, "rustc").is_empty());
}

#[test]
fn formal_ledger_tool_versions_match_pinned_sources() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let versions = ledger.get("tool_versions").expect("tool_versions");

    let verus_pin = read_json(root().join("verify/formal/verus.json"));
    assert_eq!(
        require_string(versions, "verus"),
        require_string(&verus_pin, "version"),
        "ledger verus version must match verify/formal/verus.json"
    );

    let kani_pin = read_json(root().join("verify/formal/kani/kani.json"));
    assert_eq!(
        require_string(versions, "kani"),
        require_string(&kani_pin, "kani"),
        "ledger kani version must match verify/formal/kani/kani.json"
    );
    assert_eq!(
        require_string(versions, "cbmc"),
        require_string(&kani_pin, "cbmc"),
        "ledger cbmc version must match verify/formal/kani/kani.json"
    );

    let rustc_output = std::process::Command::new("rustc")
        .arg("--version")
        .output()
        .expect("run rustc --version");
    let rustc_version = String::from_utf8(rustc_output.stdout)
        .expect("utf-8")
        .split_whitespace()
        .nth(1)
        .expect("rustc version field")
        .to_owned();
    assert_eq!(
        require_string(versions, "rustc"),
        rustc_version,
        "ledger rustc version must match installed rustc"
    );
}

#[test]
fn formal_ledger_covers_every_fr045_category_exactly_once() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let categories = require_array(&ledger, "fr045_unsafe_categories");

    let mut seen = BTreeSet::new();
    for category in &categories {
        let id = require_string(category, "id");
        assert!(seen.insert(id.clone()), "duplicate FR-045 category {id}");
    }
    for expected in &FR045_CATEGORY_IDS {
        assert!(
            seen.contains(*expected),
            "missing FR-045 category {expected}"
        );
    }
    assert_eq!(
        seen.len(),
        FR045_CATEGORY_IDS.len(),
        "ledger must have exactly {} FR-045 categories",
        FR045_CATEGORY_IDS.len()
    );
}

#[test]
fn formal_ledger_fr045_rows_name_artifacts_and_evidence() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let categories = require_array(&ledger, "fr045_unsafe_categories");

    for category in &categories {
        let id = require_string(category, "id");
        let contract_model = require_string(category, "contract_model");
        assert!(
            !contract_model.is_empty(),
            "{id} must name a contract_model"
        );

        let source_boundary = require_string(category, "source_boundary");
        assert!(
            !source_boundary.is_empty(),
            "{id} must name a source_boundary"
        );

        let evidence_kind = require_string(category, "evidence_kind");
        assert!(!evidence_kind.is_empty(), "{id} must declare evidence_kind");

        let dynamic_tests = require_array(category, "dynamic_tests");
        assert!(
            !dynamic_tests.is_empty(),
            "{id} must name at least one dynamic test"
        );

        let proof_status = require_string(category, "proof_status");
        assert!(!proof_status.is_empty(), "{id} must declare proof_status");
        assert_ne!(
            proof_status, "proven",
            "{id}: FR-045 categories are contract models, not full proofs"
        );
    }
}

#[test]
fn formal_ledger_named_artifacts_exist_on_disk() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));

    let categories = require_array(&ledger, "fr045_unsafe_categories");
    for category in &categories {
        let id = require_string(category, "id");
        for field in ["contract_model", "source_boundary"] {
            let value = require_string(category, field);
            let primary_path = value
                .split([':', ',', ' '])
                .find(|segment| segment.contains('/') && segment.ends_with(".rs"))
                .unwrap_or_else(|| {
                    value
                        .split([':', ',', ' '])
                        .find(|segment| segment.contains('/'))
                        .unwrap_or("")
                });
            if !primary_path.is_empty() {
                let path_only = primary_path.split(':').next().unwrap_or(primary_path);
                ensure_file(path_only);
            }
        }
        for test_entry in require_array(category, "dynamic_tests") {
            let test_str = test_entry
                .as_str()
                .expect("dynamic_tests entries are strings");
            let path_part = test_str.split(':').next().unwrap_or(test_str);
            if path_part.contains('/') {
                ensure_file(path_part);
            }
        }
        let _ = id;
    }

    let invariants = require_array(&ledger, "foundational_formal_invariants");
    for invariant in &invariants {
        let artifacts = require_array(invariant, "artifacts");
        assert!(
            !artifacts.is_empty(),
            "invariant {} must name at least one artifact",
            require_string(invariant, "id")
        );
        for artifact in &artifacts {
            let artifact_str = artifact.as_str().expect("artifact entries are strings");
            let path_part = artifact_str.split(':').next().unwrap_or(artifact_str);
            if path_part.contains('/') && !path_part.contains("TLC") {
                ensure_file(path_part);
            }
        }
    }
}

#[test]
fn formal_ledger_proof_holes_and_frontiers_are_explicit() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));

    let holes = require_array(&ledger, "proof_holes");
    assert!(
        !holes.is_empty(),
        "ledger must record at least one proof hole"
    );
    for hole in &holes {
        let id = require_string(hole, "id");
        let description = require_string(hole, "description");
        assert!(!id.is_empty(), "proof hole must have an id");
        assert!(
            !description.is_empty(),
            "proof hole {id} must have a description"
        );
    }

    let frontiers = require_array(&ledger, "bounded_frontiers");
    assert!(
        !frontiers.is_empty(),
        "ledger must record at least one bounded frontier"
    );
    let frontier_ids: BTreeSet<String> = frontiers
        .iter()
        .map(|frontier| require_string(frontier, "id"))
        .collect();
    assert!(
        frontier_ids.iter().any(|id| id.contains("t208")),
        "T208 Kani limit must be a bounded frontier"
    );
    assert!(
        frontier_ids.iter().any(|id| id.contains("t210")),
        "T210 Kani limit must be a bounded frontier"
    );
    for frontier in &frontiers {
        let id = require_string(frontier, "id");
        let description = require_string(frontier, "description");
        let limit = require_string(frontier, "limit");
        assert!(!id.is_empty());
        assert!(
            !description.is_empty(),
            "frontier {id} must have a description"
        );
        assert!(!limit.is_empty(), "frontier {id} must have a limit");
    }
}

#[test]
fn formal_ledger_no_covered_claim_without_evidence() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let categories = require_array(&ledger, "fr045_unsafe_categories");

    for category in &categories {
        let id = require_string(category, "id");
        let proof_status = require_string(category, "proof_status");
        let evidence_kind = require_string(category, "evidence_kind");

        if proof_status == "proven" {
            assert!(
                evidence_kind.contains("verus_proven"),
                "{id}: proven status requires verus_proven evidence"
            );
        }
        if proof_status == "contract_model" {
            assert!(
                evidence_kind.contains("contract_model"),
                "{id}: contract_model status requires contract_model evidence"
            );
        }
        assert!(
            evidence_kind.contains("dynamic_test") || evidence_kind.contains("congruence_pin"),
            "{id}: every category must have dynamic or congruence evidence, not prose alone"
        );
    }

    let invariants = require_array(&ledger, "foundational_formal_invariants");
    for invariant in &invariants {
        let id = require_string(invariant, "id");
        let evidence_kind = require_string(invariant, "evidence_kind");
        assert!(
            !evidence_kind.is_empty(),
            "invariant {id} must declare evidence_kind"
        );
    }
}

#[test]
fn formal_ledger_external_contract_assumptions_are_named() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let assumptions = require_array(&ledger, "external_contract_assumptions");
    assert!(
        !assumptions.is_empty(),
        "ledger must record external contract assumptions"
    );
    for assumption in &assumptions {
        let id = require_string(assumption, "id");
        let name = require_string(assumption, "name");
        let text = require_string(assumption, "assumption");
        assert!(!id.is_empty());
        assert!(!name.is_empty());
        assert!(
            !text.is_empty(),
            "assumption {id} must describe the contract"
        );
    }
}

#[test]
fn formal_outcomes_name_erf_001_to_009() {
    let outcomes = read_json(root().join("verify/specs/outcomes.json"));
    let findings = outcomes.get("findings").expect("findings");
    for index in 1..=9 {
        let id = format!("ERF-{index:03}");
        assert!(
            findings.get(&id).is_some(),
            "outcomes.json findings lacks {id}"
        );
    }
}
