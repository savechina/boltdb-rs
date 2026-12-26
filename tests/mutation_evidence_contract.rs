use serde_json::Value;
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

#[test]
fn mutation_evidence_exists_and_is_schema_valid() {
    let path = root().join("verify/evidence/mutation/last-run.json");
    assert!(
        path.is_file(),
        "verify/evidence/mutation/last-run.json must be committed (CD-5 mutation baseline)"
    );
    let evidence = read_json(&path);

    assert_eq!(require_string(&evidence, "schema_version"), "1");
    assert_eq!(
        require_string(&evidence, "generated_date").len(),
        10,
        "generated_date must be an ISO date"
    );

    let tool = evidence.get("tool").expect("tool");
    assert_eq!(require_string(tool, "cargo_mutants"), "27.1.0");
    assert!(!require_string(tool, "rustc").is_empty());

    let scope = evidence
        .get("scope")
        .and_then(Value::as_array)
        .expect("scope array");
    assert!(!scope.is_empty(), "mutation evidence scope is empty");
    for entry in scope {
        let file = entry.as_str().expect("scope string");
        assert!(
            root().join(file).is_file(),
            "mutation evidence scope file missing: {file}"
        );
    }

    let budget = evidence.get("budget").expect("budget");
    assert_eq!(
        budget.get("named_ratio").and_then(Value::as_f64),
        Some(0.90),
        "named budget must pin 0.90"
    );
    assert_eq!(
        budget.get("overall_ratio").and_then(Value::as_f64),
        Some(0.85),
        "overall budget must pin 0.85"
    );

    let summary = evidence.get("summary").expect("summary");
    for field in ["total", "caught", "missed", "timeout", "unviable"] {
        assert!(
            summary.get(field).and_then(Value::as_u64).is_some(),
            "summary lacks {field}"
        );
    }

    for section in ["named", "overall"] {
        let section = evidence.get(section).expect(section);
        assert!(
            section.get("ratio").and_then(Value::as_f64).is_some(),
            "{section} lacks ratio"
        );
    }

    assert!(
        evidence.get("missed").and_then(Value::as_array).is_some(),
        "missed list missing"
    );

    let mode = require_string(&evidence, "mode");
    assert!(
        mode == "baseline" || mode == "enforced",
        "invalid mode {mode}"
    );

    if mode == "enforced" {
        let named_ratio = evidence
            .get("named")
            .and_then(|named| named.get("ratio"))
            .and_then(Value::as_f64)
            .expect("named ratio");
        let overall_ratio = evidence
            .get("overall")
            .and_then(|overall| overall.get("ratio"))
            .and_then(Value::as_f64)
            .expect("overall ratio");
        assert!(
            named_ratio >= 0.90,
            "enforced mutation evidence is below the named budget: {named_ratio}"
        );
        assert!(
            overall_ratio >= 0.85,
            "enforced mutation evidence is below the overall budget: {overall_ratio}"
        );
    }
}

#[test]
fn mutation_validators_wire_the_schema_check() {
    let validator = fs::read_to_string(root().join("scripts/validate-verification.py"))
        .expect("read validate-verification.py");
    for needle in [
        "def check_mutation_evidence(",
        "mutation-evidence.schema.json",
        "check_mutation_evidence()",
        "verify/evidence/mutation/last-run.json",
    ] {
        assert!(
            validator.contains(needle),
            "validate-verification.py lacks mutation evidence check: {needle}"
        );
    }

    let budget_script = fs::read_to_string(root().join("scripts/mutation-budget.py"))
        .expect("read mutation-budget.py");
    for needle in ["_schema_validate", "mutation-evidence.schema.json"] {
        assert!(
            budget_script.contains(needle),
            "mutation-budget.py lacks schema self-validation: {needle}"
        );
    }

    let schema = read_json(root().join("verify/evidence/schemas/mutation-evidence.schema.json"));
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("schema properties");
    let required: Vec<&str> = schema
        .get("required")
        .and_then(|value| value.as_array())
        .expect("schema required")
        .iter()
        .filter_map(Value::as_str)
        .collect();
    assert!(required.contains(&"budget"), "schema must require budget");
    assert!(required.contains(&"mode"), "schema must require mode");
    assert!(
        properties.contains_key("mode"),
        "schema must constrain mode"
    );
}
