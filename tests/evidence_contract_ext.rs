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

const ASSERTION_CLASSES: [&str; 3] = ["error-kind", "return-shape", "committed-state"];

#[test]
fn in_scope_ledger_rows_declare_a_reference_assertion_class() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_rows(&ledger) {
        let id = require_string(row, "id");
        let coverage = require_string(row, "coverage");
        if coverage == "excluded" {
            assert!(
                row.get("assertion_class").is_none(),
                "excluded row must not claim an assertion class (FR-058): {id}"
            );
            continue;
        }
        let assertion_class = require_string(row, "assertion_class");
        assert!(
            ASSERTION_CLASSES.contains(&assertion_class.as_str()),
            "row {id} declares invalid assertion class {assertion_class}; constant-only mappings do not qualify (FR-058)"
        );
        let mode = require_string(row.get("comparator").expect("comparator"), "mode");
        if assertion_class == "error-kind" {
            assert_eq!(
                mode, "error-kind",
                "row {id} claims the error-kind assertion class but its comparator mode is {mode}: adjacent mapping (FR-058)"
            );
        }
    }
}

#[test]
fn formal_ledger_evidence_references_resolve() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_rows(&ledger) {
        let verification = row.get("verification").expect("verification");
        let formal = verification.get("formal");
        let Some(formal) = formal else {
            continue;
        };
        if formal.is_null() {
            continue;
        }
        let formal = formal.as_str().expect("formal is a string or null");
        assert!(
            !formal.is_empty(),
            "row {} has an empty formal link",
            require_string(row, "id")
        );
        for token in formal.replace('+', " ").split_whitespace() {
            let token = token.trim_matches(|c| c == ',' || c == ';');
            if token.ends_with(".rs") || token.contains('/') {
                let path = root().join(token);
                assert!(
                    path.is_file(),
                    "row {} formal evidence cites a missing file: {token}",
                    require_string(row, "id")
                );
            }
        }
    }
}

#[test]
fn verification_runner_preserves_failure_evidence() {
    let runner = fs::read_to_string(root().join("scripts/run-verification.sh"))
        .expect("read run-verification.sh");
    assert!(
        !runner.contains("set -e\n"),
        "run-verification.sh must not abort on the first failing stage (FR-059)"
    );
    for needle in [
        "run_stage",
        "FAILED=1",
        "build-verification-report.py",
        "--go-status",
        "INTEROP_LOG_FILE",
        "VERIFICATION RUN: FAILED",
    ] {
        assert!(
            runner.contains(needle),
            "run-verification.sh lacks the failure-evidence contract: {needle}"
        );
    }
    let report_pos = runner
        .find("build-verification-report.py")
        .expect("report stage");
    let go_stage = runner.find("pinned bbolt go test").expect("go stage");
    assert!(
        go_stage < report_pos,
        "the report must be emitted after the Go stage even when stages fail"
    );

    let builder = fs::read_to_string(root().join("scripts/build-verification-report.py"))
        .expect("read build-verification-report.py");
    for needle in [
        "def parse_go_results(",
        "def parse_interop_results(",
        "--go-status",
        "--interop-log",
        "run_evidence",
        "packages_failed",
    ] {
        assert!(
            builder.contains(needle),
            "build-verification-report.py lacks real-output parsing: {needle}"
        );
    }
    assert!(
        !builder.contains("\"status\": \"PASS\",\n    }\n    test_results"),
        "build-verification-report.py must not hardcode the Go suite status"
    );
    assert!(
        !builder.contains("refusing to build a verification report"),
        "build-verification-report.py must publish the report even when the Rust suite fails (FR-059)"
    );
}

#[test]
fn integrated_kani_gate_fails_closed_and_records_skip_free_evidence() {
    let integrated = fs::read_to_string(root().join("scripts/run-integrated-verification.sh"))
        .expect("read run-integrated-verification.sh");
    assert!(
        integrated.contains("BOLTDB_KANI_ALLOW_SKIP"),
        "integrated gate must reject the Kani skip escape hatch (FR-062)"
    );
    let guard_pos = integrated
        .find("BOLTDB_KANI_ALLOW_SKIP")
        .expect("guard position");
    let kani_stage = integrated.rfind("verify.sh kani").expect("kani stage");
    assert!(
        guard_pos < kani_stage,
        "the skip rejection must run before the Kani stage"
    );
    assert!(
        integrated.contains("scripts/write-kani-evidence.py"),
        "integrated gate must use the factored Kani marker writer"
    );
    assert!(
        integrated.contains("verify/evidence/kani/last-run.json"),
        "integrated gate must record skip-free Kani evidence"
    );
    let marker_pos = integrated
        .rfind("verify/evidence/kani/last-run.json")
        .expect("marker write position");
    let validator_pos = integrated
        .rfind("scripts/validate-verification.py --strict --require-fuzz")
        .expect("strict validation position");
    let contract_pos = integrated
        .rfind("cargo test --test verification_contract")
        .expect("verification contract position");
    assert!(
        kani_stage < marker_pos && marker_pos < validator_pos,
        "the skip-free Kani marker must be written before strict evidence validation"
    );
    assert!(
        marker_pos < contract_pos,
        "verification contracts must run after the skip-free Kani marker is written"
    );
    assert!(
        integrated.contains("BOLTDB_KANI_ALLOW_SKIP")
            && integrated.contains("is rejected by the integrated gate"),
        "integrated gate must reject BOLTDB_KANI_ALLOW_SKIP=1 before any stage runs"
    );

    let validator = fs::read_to_string(root().join("scripts/validate-verification.py"))
        .expect("read validate-verification.py");
    for needle in [
        "kani gate evidence is stale",
        "kani gate evidence harness_count mismatch",
        "kani gate evidence config_digest mismatch",
        "kani gate evidence result is not PASS",
        "kani gate evidence records a skip",
        "missing Kani gate evidence",
        "kani-gate.schema.json",
        "check_kani_gate_evidence(required=strict)",
        "kani gate evidence must record the 40-hex implementation revision it exercised",
        "KANI_GUARD_PATHS",
        "dirty implementation/verification tree",
        "commit the implementation and regenerate evidence",
        "--porcelain",
    ] {
        assert!(
            validator.contains(needle),
            "validate-verification.py lacks Kani gate fail-closed contract: {needle}"
        );
    }

    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("read CI workflow");
    let release_gate = ci
        .find("\n  release-gate:\n")
        .map(|start| &ci[start..])
        .expect("release-gate job");
    assert!(
        release_gate.contains("verify/evidence/kani/last-run.json"),
        "release-gate artifact must include the skip-free Kani gate marker"
    );
    let evidence_readme =
        fs::read_to_string(root().join("verify/evidence/README.md")).expect("read evidence README");
    assert!(
        evidence_readme.contains("kani/last-run.json"),
        "verify/evidence/README.md must document the Kani gate marker"
    );

    let verify = fs::read_to_string(root().join("scripts/verify.sh")).expect("read verify.sh");
    assert!(
        verify.contains("BOLTDB_KANI_ALLOW_SKIP") && verify.contains("skipping local Kani run"),
        "verify.sh must keep the local-only skip semantics"
    );

    let schema = read_json(root().join("verify/evidence/schemas/kani-gate.schema.json"));
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("schema properties");
    let skip = properties.get("skip").expect("skip property");
    assert_eq!(
        skip.get("const").and_then(Value::as_bool),
        Some(false),
        "kani-gate schema must pin skip=false so a skip is never evidence"
    );
    assert!(
        properties.contains_key("config_digest"),
        "kani-gate schema must accept the recorded configuration digest"
    );
    let required = schema
        .get("required")
        .and_then(Value::as_array)
        .expect("schema required list");
    let required_names: Vec<&str> = required.iter().filter_map(Value::as_str).collect();
    assert!(
        required_names.contains(&"config_digest"),
        "kani-gate schema must require the configuration digest so a forged marker cannot omit it"
    );
    assert!(
        required_names.contains(&"revision"),
        "kani-gate schema must require the implementation revision it exercised"
    );
    assert!(
        required_names.contains(&"implementation_tree_digest"),
        "kani-gate schema must require the guarded tree digest"
    );
    assert!(
        required_names.contains(&"provenance"),
        "kani-gate schema must require provenance"
    );
}

#[test]
fn schemas_register_the_extended_evidence_contracts() {
    for schema in [
        "verify/evidence/schemas/fuzz-evidence.schema.json",
        "verify/evidence/schemas/mutation-evidence.schema.json",
        "verify/evidence/schemas/kani-gate.schema.json",
        "verify/evidence/schemas/formal-coverage-ledger.schema.json",
    ] {
        assert!(root().join(schema).is_file(), "missing schema {schema}");
    }

    let fuzz_schema = read_json(root().join("verify/evidence/schemas/fuzz-evidence.schema.json"));
    let runs = fuzz_schema
        .get("properties")
        .and_then(|properties| properties.get("runs"))
        .expect("runs property");
    assert_eq!(
        runs.get("minItems").and_then(Value::as_u64),
        Some(10),
        "fuzz evidence schema must require all ten targets (FR-053)"
    );
    let run_items = runs.get("items").expect("run items");
    let run_properties = run_items
        .get("properties")
        .and_then(Value::as_object)
        .expect("run properties");
    let seed = run_properties.get("seed").expect("seed property");
    assert!(
        seed.get("minLength").and_then(Value::as_u64).is_some()
            && !seed.to_string().contains("null"),
        "fuzz run seed must be a non-empty string"
    );
    assert!(
        run_properties.contains_key("instrumentation"),
        "fuzz runs must record instrumentation/coverage metadata"
    );
    let instrumentation_properties = run_properties
        .get("instrumentation")
        .and_then(|instrumentation| instrumentation.get("properties"))
        .and_then(Value::as_object)
        .expect("instrumentation properties");
    for flag in [
        "coverage_guided",
        "invariants_checked",
        "model_compared",
        "oracle_checked",
    ] {
        assert!(
            instrumentation_properties.contains_key(flag),
            "fuzz instrumentation schema must declare {flag}"
        );
    }
    let fuzz_required: Vec<&str> = fuzz_schema
        .get("required")
        .and_then(|value| value.as_array())
        .expect("fuzz required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    for field in [
        "budget",
        "scope",
        "revision",
        "run_kind",
        "implementation_tree_digest",
    ] {
        assert!(
            fuzz_required.contains(&field),
            "fuzz evidence schema must require {field} (CF-16)"
        );
    }
}

fn require_rows(ledger: &Value) -> impl Iterator<Item = &Value> {
    ledger
        .get("rows")
        .and_then(Value::as_array)
        .expect("ledger rows")
        .iter()
}

#[test]
fn fuzz_evidence_meets_the_declared_budget_and_scope() {
    for (path, weekly) in [
        ("verify/evidence/fuzz/last-run.json", false),
        ("verify/evidence/fuzz/weekly-last-run.json", true),
    ] {
        let evidence = read_json(root().join(path));
        let budget = evidence
            .get("budget")
            .and_then(|budget| budget.get("run_limit"))
            .and_then(Value::as_u64)
            .unwrap_or_else(|| panic!("{path} lacks declared run-limit budget"));
        if weekly {
            assert!(
                budget >= 200_000,
                "weekly fuzz evidence budget {budget} is below the extended budget"
            );
            assert_eq!(
                evidence.get("run_kind").and_then(Value::as_str),
                Some("weekly_extended"),
                "weekly fuzz evidence must declare run_kind weekly_extended"
            );
            let workflow_run = require_string(&evidence, "workflow_run");
            assert!(
                workflow_run.starts_with("https://github.com/")
                    && workflow_run.contains("/actions/runs/"),
                "weekly fuzz evidence must cite its workflow run URL"
            );
        } else {
            assert!(
                matches!(
                    evidence.get("run_kind").and_then(Value::as_str),
                    Some("ci" | "weekly_extended")
                ),
                "fuzz evidence must declare run_kind"
            );
        }
        let scope = evidence.get("scope").expect("scope");
        let scope_targets: BTreeSet<String> = scope
            .get("targets")
            .and_then(Value::as_array)
            .expect("scope targets")
            .iter()
            .map(|target| target.as_str().expect("scope target string").to_owned())
            .collect();
        assert_eq!(scope_targets.len(), 10, "scope must name ten targets");
        assert!(
            !require_string(scope, "seed").is_empty(),
            "scope seed must be non-empty"
        );
        let runs = evidence
            .get("runs")
            .and_then(Value::as_array)
            .expect("runs");
        assert_eq!(runs.len(), 10, "fuzz evidence must cover all ten targets");
        let mut seen = BTreeSet::new();
        for run in runs {
            let target = require_string(run, "target");
            assert!(
                seen.insert(target.clone()),
                "duplicate fuzz target {target}"
            );
            let seed = require_string(run, "seed");
            assert!(!seed.is_empty(), "fuzz run {target} has an empty seed");
            assert!(
                scope_targets.contains(&target),
                "fuzz run {target} is outside the declared scope"
            );
            let run_limit = run
                .get("run_limit")
                .and_then(Value::as_u64)
                .unwrap_or_else(|| panic!("fuzz run {target} lacks run_limit"));
            assert!(
                run_limit >= budget,
                "fuzz run {target} is below the declared run-limit budget"
            );
            let instrumentation = run.get("instrumentation").expect("instrumentation");
            let model_target = matches!(
                target.as_str(),
                "kv_model"
                    | "nested_bucket_model"
                    | "cursor_order"
                    | "transaction_export"
                    | "freelist_churn"
                    | "durable_reopen"
                    | "regime_model"
            );
            let invariant_target = target != "meta_semantic_constraints";
            assert_eq!(
                instrumentation
                    .get("oracle_checked")
                    .and_then(Value::as_bool),
                Some(true),
                "fuzz run {target} lacks oracle_checked instrumentation"
            );
            assert_eq!(
                instrumentation
                    .get("invariants_checked")
                    .and_then(Value::as_bool),
                Some(invariant_target),
                "fuzz run {target} has incorrect invariants_checked instrumentation"
            );
            assert_eq!(
                instrumentation
                    .get("model_compared")
                    .and_then(Value::as_bool),
                Some(model_target),
                "fuzz run {target} has incorrect model_compared instrumentation"
            );
            assert!(
                instrumentation
                    .get("coverage_guided")
                    .and_then(Value::as_bool)
                    .is_some(),
                "fuzz run {target} lacks coverage_guided instrumentation"
            );
        }
        assert_eq!(
            seen, scope_targets,
            "run targets must equal the declared scope"
        );
    }
}
