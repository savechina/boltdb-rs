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

fn require_string_array(value: &Value, field: &str) -> Vec<String> {
    require_array(value, field)
        .into_iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("non-string entry in {field}"))
                .to_owned()
        })
        .collect()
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
fn node_split_proof_scope_matches_the_declared_frontier() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let inventory = read_json(root().join("verify/formal/kani/harnesses.json"));
    let arena = require_array(&inventory, "harnesses")
        .into_iter()
        .find(|row| row["feature"] == "node_arena")
        .expect("node arena harness");
    let frontier = require_array(&ledger, "bounded_frontiers")
        .into_iter()
        .find(|row| row["id"] == "frontier-kani-node-arena")
        .expect("node arena frontier");
    let bounds = require_string(&arena, "bounds");
    assert_eq!(bounds, require_string(&frontier, "description"));
    assert_eq!(arena["path"], frontier["artifact"]);

    // Pin the proof inputs as well as the prose. A narrower assumption
    // must trigger review even if discovery still finds the same proof.
    let src = fs::read_to_string(root().join(require_string(&arena, "path"))).unwrap();
    let proof = src
        .split_once("fn split_index_is_bounded() {")
        .unwrap()
        .1
        .split_once("\n}")
        .unwrap()
        .0;
    let assumptions: Vec<_> = proof
        .lines()
        .map(str::trim)
        .filter(|line| line.contains("kani::assume"))
        .collect();
    assert_eq!(assumptions, ["kani::assume(count <= 7);"]);
    assert!(proof.contains("let threshold = usize::from(kani::any::<u8>());"));
    assert!(bounds.contains("0..=7 uniform leaf entries and thresholds 0..=255"));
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

fn assert_citation_resolves(citation: &str, label: &str) {
    for chunk in citation.split('+') {
        let chunk = chunk.trim();
        let (path, symbols) = chunk.rsplit_once(':').unwrap_or_else(|| {
            panic!("{label}: regression citation must be 'path: symbols': {chunk}")
        });
        let path = path.trim();
        let source = fs::read_to_string(root().join(path))
            .unwrap_or_else(|error| panic!("{label}: regression file {path} missing: {error}"));
        for symbol in symbols.split(',') {
            let symbol = symbol.trim();
            assert!(
                !symbol.is_empty(),
                "{label}: empty regression symbol in {chunk}"
            );
            assert!(
                source.contains(&format!("fn {symbol}("))
                    || source.contains(&format!("fn {symbol} ")),
                "{label}: regression symbol missing: {path}:{symbol}"
            );
        }
    }
}

#[test]
fn outcomes_regression_citations_resolve_to_existing_tests() {
    let outcomes = read_json(root().join("verify/specs/outcomes.json"));
    let findings = outcomes.get("findings").expect("findings");
    for (erf, finding) in findings.as_object().expect("findings object") {
        let citation = require_string(finding, "regression");
        assert!(!citation.is_empty(), "{erf} lacks a regression citation");
        assert_citation_resolves(&citation, erf);
    }
}

#[test]
fn formal_ledger_proof_count_matches_source_derivation() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let verus = ledger.get("verus_modules").expect("verus_modules");
    let recorded = verus
        .get("proof_count")
        .and_then(Value::as_u64)
        .expect("verus_modules.proof_count");
    let source_dir = root().join(require_string(verus, "source_dir"));

    let mut derived = 0u64;
    let entries = fs::read_dir(&source_dir)
        .unwrap_or_else(|error| panic!("read {}: {error}", source_dir.display()));
    for entry in entries {
        let path = entry.expect("source entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("rs") {
            continue;
        }
        let text = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        for line in text.lines() {
            let trimmed = line.trim_start();
            if trimmed.starts_with("proof fn ") || trimmed.starts_with("pub proof fn ") {
                derived += 1;
            }
        }
    }
    assert_eq!(
        recorded,
        derived,
        "formal ledger proof_count {recorded} != {derived} proof fn declarations in {}",
        source_dir.display()
    );
}

#[test]
fn formal_ledger_fr045_dynamic_tests_resolve_to_symbols() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let categories = require_array(&ledger, "fr045_unsafe_categories");
    for category in &categories {
        let id = require_string(category, "id");
        for entry in require_array(category, "dynamic_tests") {
            let entry = entry.as_str().expect("dynamic_tests entries are strings");
            assert_citation_resolves(entry, &format!("{id} dynamic_tests"));
        }
    }
}

#[test]
fn formal_ledger_records_sampled_properties_and_fuzz_seed_scope() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));

    let sampled = require_array(&ledger, "sampled_properties");
    assert!(
        !sampled.is_empty(),
        "formal ledger must record sampled_properties (FR-050/FR-051)"
    );
    let mut seen = BTreeSet::new();
    for property in &sampled {
        let id = require_string(property, "id");
        assert!(seen.insert(id.clone()), "duplicate sampled property {id}");
        assert!(
            !require_string(property, "property").is_empty(),
            "{id} lacks property"
        );
        let artifact = require_string(property, "artifact");
        assert_citation_resolves(&artifact, &format!("sampled property {id}"));
        assert!(
            !require_string(property, "budget").is_empty(),
            "{id} lacks budget"
        );
        assert!(
            !require_string(property, "command").is_empty(),
            "{id} lacks command"
        );
    }

    let scope = ledger.get("fuzz_seed_scope").expect("fuzz_seed_scope");
    assert_eq!(
        scope.get("targets").and_then(Value::as_u64),
        Some(10),
        "fuzz seed scope must cover the ten targets"
    );
    assert!(
        !require_string(scope, "default_seed").is_empty(),
        "fuzz seed scope lacks the default seed"
    );
    assert!(
        !require_string(scope, "seed_source").is_empty(),
        "fuzz seed scope lacks seed_source"
    );
    assert!(
        !require_string(scope, "corpus").is_empty(),
        "fuzz seed scope lacks the persistent corpus"
    );
    let evidence = require_string(scope, "evidence");
    ensure_file(&evidence);
    if scope.get("weekly_extended").and_then(Value::as_bool) == Some(true) {
        let weekly_evidence = require_string(scope, "weekly_evidence");
        ensure_file(&weekly_evidence);
        assert!(
            scope
                .get("weekly_run_limit")
                .and_then(Value::as_u64)
                .is_some_and(|limit| limit >= 200_000),
            "weekly extended fuzz scope must declare at least 200000 runs"
        );
    }
}

#[test]
fn formal_ledger_provenance_is_complete() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let provenance = ledger
        .get("provenance")
        .expect("formal ledger provenance (FR-060)");
    assert!(
        matches!(
            require_string(provenance, "origin").as_str(),
            "human" | "llm-assisted"
        ),
        "invalid provenance origin"
    );
    assert!(
        !require_string(provenance, "model_tool_version").is_empty(),
        "provenance lacks model_tool_version"
    );
    let digest = require_string(provenance, "task_digest");
    assert!(
        digest.starts_with("sha256:") && digest.len() == 71,
        "provenance task_digest must be a sha256 digest"
    );
    assert!(
        !require_string(provenance, "reviewer").is_empty(),
        "provenance lacks reviewer"
    );
    let review_date = require_string(provenance, "review_date");
    assert_eq!(review_date.len(), 10, "review_date must be an ISO date");
    let evidence = require_string_array(provenance, "evidence");
    assert!(!evidence.is_empty(), "provenance lacks evidence links");
    for artifact in evidence {
        if artifact.contains('/') {
            assert!(
                root().join(&artifact).exists(),
                "provenance evidence artifact missing: {artifact}"
            );
        }
    }
}
