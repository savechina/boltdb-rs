use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BBOLT_REVISION: &str = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb";

const TRACEABILITY_IDS: [&str; 16] = [
    "FR-008", "FR-009", "FR-017", "FR-023", "FR-029", "FR-030", "FR-034", "SC-001", "SC-002",
    "SC-004", "SC-006", "SC-007", "SC-008", "SC-009", "SC-010", "SC-030",
];

const DIRECT_LEDGER_IDS: [&str; 10] = [
    "bbolt-example-bucket-put",
    "bbolt-example-bucket-delete",
    "bbolt-example-bucket-for-each",
    "bbolt-example-cursor",
    "bbolt-example-cursor-reverse",
    "bbolt-example-db-update",
    "bbolt-example-db-view",
    "bbolt-example-db-begin",
    "bbolt-example-tx-rollback",
    "bbolt-example-tx-copy-file",
];

const GROUPED_LEDGER_IDS: [&str; 4] = [
    "grouped-bucket-workflow",
    "grouped-cursor-workflow",
    "grouped-db-transaction-workflow",
    "grouped-tx-durability-workflow",
];

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn read_json(path: impl AsRef<Path>) -> Value {
    let path = path.as_ref();
    let text =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    serde_json::from_str(&text).unwrap_or_else(|error| panic!("parse {}: {error}", path.display()))
}

fn require_array(value: &Value, field: &str) -> Vec<Value> {
    value
        .get(field)
        .and_then(Value::as_array)
        .unwrap_or_else(|| panic!("missing array {field}"))
        .clone()
}

fn require_string(value: &Value, field: &str) -> String {
    value
        .get(field)
        .and_then(Value::as_str)
        .unwrap_or_else(|| panic!("missing string {field} in {value}"))
        .to_owned()
}

fn ensure_file(path: &str) {
    let absolute = root().join(path);
    assert!(absolute.is_file(), "ledger artifact does not exist: {path}");
}

fn kani_dir() -> PathBuf {
    root().join("verify/formal/kani")
}

fn collect_rust_files(dir: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let Ok(entries) = fs::read_dir(dir) else {
        return files;
    };
    for entry in entries {
        let path = entry.expect("read directory entry").path();
        if path.is_dir() {
            files.extend(collect_rust_files(&path));
        } else if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            files.push(path);
        }
    }
    files
}

fn discover_kani_proofs(path: &Path) -> BTreeSet<String> {
    let text = fs::read_to_string(path)
        .unwrap_or_else(|error| panic!("read Kani harness {}: {error}", path.display()));
    let lines: Vec<&str> = text.lines().map(str::trim).collect();
    let mut proofs = BTreeSet::new();
    for (index, line) in lines.iter().enumerate() {
        if *line != "#[kani::proof]" {
            continue;
        }
        let signature = lines[index + 1..]
            .iter()
            .find(|candidate| {
                !candidate.is_empty()
                    && !candidate.starts_with("//")
                    && !candidate.starts_with("#[")
            })
            .unwrap_or_else(|| panic!("proof attribute without a function in {}", path.display()));
        let fn_offset = signature
            .find("fn ")
            .unwrap_or_else(|| panic!("proof signature lacks `fn` in {}", path.display()));
        let name = signature[fn_offset + 3..]
            .split(|character: char| !(character.is_ascii_alphanumeric() || character == '_'))
            .next()
            .expect("proof function name");
        assert!(
            !name.is_empty() && proofs.insert(name.to_owned()),
            "duplicate or empty proof name in {}",
            path.display()
        );
    }
    proofs
}

fn require_string_array(value: &Value, field: &str) -> Vec<String> {
    require_array(value, field)
        .into_iter()
        .map(|entry| {
            entry
                .as_str()
                .unwrap_or_else(|| panic!("{field} entries must be strings"))
                .to_owned()
        })
        .collect()
}

#[test]
fn ci_workflow_is_single_per_step_pipeline() {
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml"))
        .expect("read merged CI workflow");
    for event in [
        "pull_request:",
        "schedule:",
        "tags: ['v*']",
        "workflow_dispatch:",
    ] {
        assert!(ci.contains(event), "CI workflow missing event: {event}");
    }
    for job in [
        "\n  format:\n",
        "\n  lint:\n",
        "\n  msrv:\n",
        "\n  test:\n",
        "\n  doc:\n",
        "\n  examples:\n",
        "\n  integrated-verification:\n",
        "\n  fuzz:\n",
        "\n  miri:\n",
        "\n  sanitizers:\n",
        "\n  release-gate:\n",
    ] {
        assert!(ci.contains(job), "CI workflow missing job: {job}");
    }
    for command in [
        "cargo fmt --check",
        "cargo clippy --all-targets -- -D warnings",
        "scripts/check-panic-allowlist.sh",
        "cargo check --lib --all-features",
        "cargo nextest run",
        "cargo test --doc",
        "cargo doc --no-deps",
        "RUSTDOCFLAGS: \"-D warnings\"",
        "scripts/run-examples.sh",
        "scripts/run-fuzz.sh",
        "scripts/run-integrated-verification.sh",
        "scripts/run-verification.sh",
    ] {
        assert!(
            ci.contains(command),
            "CI workflow missing command: {command}"
        );
    }
    for platform in ["ubuntu-latest", "macos-latest", "windows-latest"] {
        assert!(
            ci.contains(platform),
            "CI test matrix must cover the declared platform: {platform}"
        );
    }
    assert!(
        ci.contains("needs: [format, lint, msrv, test, doc, examples]"),
        "release gate must depend on the MSRV and rustdoc gates"
    );
    for retired in ["fuzz.yml", "release-verification.yml"] {
        assert!(
            !root().join(".github/workflows").join(retired).exists(),
            "separate workflow must be merged into ci.yml: {retired}"
        );
    }
}

#[test]
fn kani_manifest_is_canonical_and_matches_harness_sources() {
    let manifest = read_json(kani_dir().join("harnesses.json"));
    assert_eq!(
        manifest.get("schema_version").and_then(Value::as_u64),
        Some(1),
        "Kani manifest schema_version must be 1"
    );
    let rows = require_array(&manifest, "harnesses");
    assert!(!rows.is_empty(), "Kani manifest must register harnesses");

    let lib = fs::read_to_string(root().join("src/lib.rs")).expect("read src/lib.rs");
    let mut features = BTreeSet::new();
    let mut paths = BTreeSet::new();
    let mut modules = BTreeSet::new();
    let mut all_proofs = BTreeSet::new();

    for row in &rows {
        let feature = require_string(row, "feature");
        let path = require_string(row, "path");
        let module = require_string(row, "module");
        let requirements = require_string_array(row, "requirements");
        let bounds = require_string(row, "bounds");
        let owner = require_string(row, "owner");

        assert!(!feature.is_empty(), "empty Kani feature");
        assert!(
            features.insert(feature.clone()),
            "duplicate feature {feature}"
        );
        assert!(
            paths.insert(path.clone()),
            "duplicate Kani harness path {path}"
        );
        assert!(modules.insert(module.clone()), "duplicate module {module}");
        assert!(
            path.starts_with("verify/formal/kani/")
                && path.ends_with(".rs")
                && !path.contains("..")
                && Path::new(&path).is_relative(),
            "non-canonical Kani path {path}"
        );
        assert!(
            requirements
                .iter()
                .any(|requirement| requirement.starts_with("FR-")),
            "{feature} must name at least one FR"
        );
        assert!(!bounds.trim().is_empty(), "{feature} must define bounds");
        assert!(!owner.trim().is_empty(), "{feature} must define an owner");

        let absolute = root().join(&path);
        assert!(absolute.is_file(), "missing Kani harness {path}");
        assert!(
            lib.contains(&format!("#[path = \"../{path}\"]")),
            "src/lib.rs does not mount {path}"
        );
        assert!(
            lib.contains(&format!("mod {module};")),
            "src/lib.rs does not mount module {module}"
        );

        let manifest_proofs = require_string_array(row, "proofs");
        assert!(!manifest_proofs.is_empty(), "{feature} has no proofs");
        let mut row_proofs = BTreeSet::new();
        for proof in manifest_proofs {
            assert!(
                row_proofs.insert(proof.clone()),
                "duplicate proof {proof} in {feature}"
            );
            assert!(
                all_proofs.insert(proof.clone()),
                "proof {proof} is registered more than once"
            );
        }
        assert_eq!(
            row_proofs,
            discover_kani_proofs(&absolute),
            "manifest/source proof mismatch for {feature}"
        );
    }

    let on_disk: BTreeSet<String> = collect_rust_files(&kani_dir())
        .into_iter()
        .map(|path| {
            path.strip_prefix(root())
                .expect("Kani harness under repository root")
                .to_string_lossy()
                .replace('\\', "/")
        })
        .collect();
    assert_eq!(
        on_disk, paths,
        "every verify/formal/kani/*.rs file must be registered"
    );
    assert!(
        !kani_dir().join("samples").exists(),
        "verify/formal/kani/samples must not exist"
    );
    for path in collect_rust_files(&root().join("verify/formal/src")) {
        let text = fs::read_to_string(&path).expect("read Verus source");
        assert!(
            !text.contains("#[kani::proof]"),
            "Kani proofs must not live under verify/formal/src: {}",
            path.display()
        );
    }
}

#[test]
fn kani_toolchain_pin_and_gate_contract_are_present() {
    let pin = read_json(kani_dir().join("kani.json"));
    assert_eq!(require_string(&pin, "kani"), "0.68.0");
    assert_eq!(require_string(&pin, "cbmc"), "6.11.0");
    assert_eq!(require_string(&pin, "rust_toolchain"), "1.95.0");

    let verify =
        fs::read_to_string(root().join("scripts/verify.sh")).expect("read Kani dispatcher");
    for needle in [
        "run_kani",
        "cargo kani --version",
        "cargo kani list --format json",
        "verify/formal/kani/kani.json",
        "verify/formal/kani/harnesses.json",
        "--output-format terse",
    ] {
        assert!(
            verify.contains(needle),
            "scripts/verify.sh missing Kani gate contract: {needle}"
        );
    }
    assert!(
        !verify.contains("skipping optional Kani proofs"),
        "release Kani gate must not silently skip"
    );

    let integrated = fs::read_to_string(root().join("scripts/run-integrated-verification.sh"))
        .expect("read integrated verification runner");
    assert!(
        integrated.contains("scripts/verify.sh kani"),
        "integrated verification must invoke the Kani gate"
    );
}

#[test]
fn verification_manifest_pins_both_implementations_and_report_contract() {
    let manifest = read_json(root().join("verify/evidence/manifest.json"));
    assert_eq!(require_string(&manifest, "schema_version"), "1");
    let reference = manifest.get("reference").expect("manifest reference");
    assert_eq!(require_string(reference, "revision"), BBOLT_REVISION);
    assert_eq!(require_string(reference, "version"), "v1.4.0");
    let package = manifest.get("package").expect("manifest package");
    assert_eq!(require_string(package, "name"), "boltdb-rs");
    assert_eq!(require_string(package, "library"), "boltdb");
    assert!(
        manifest
            .get("report")
            .and_then(|report| report.get("path"))
            .and_then(Value::as_str)
            .is_some_and(|path| path.ends_with("verification-report.json")),
        "manifest must declare a machine-readable report path"
    );
}

#[test]
fn verification_evidence_is_not_stale_for_the_checked_out_revision() {
    let manifest = read_json(root().join("verify/evidence/manifest.json"));
    let package = manifest.get("package").expect("manifest package");
    let recorded = require_string(package, "revision");
    assert_ne!(
        recorded, "working-tree",
        "verification evidence must record a concrete package revision"
    );

    let head = Command::new("git")
        .args(["rev-parse", "HEAD"])
        .current_dir(root())
        .output()
        .expect("run git rev-parse HEAD");
    assert!(
        head.status.success(),
        "verification evidence requires a git checkout: git rev-parse HEAD failed"
    );
    let head = String::from_utf8(head.stdout)
        .expect("git rev-parse HEAD returned UTF-8")
        .trim()
        .to_owned();
    if recorded == head {
        return;
    }

    // Evidence generated at an ancestor remains valid only while no
    // implementation or verification source changed between that revision
    // and the checked-out HEAD.
    let ancestor = Command::new("git")
        .args([
            "merge-base",
            "--is-ancestor",
            recorded.as_str(),
            head.as_str(),
        ])
        .current_dir(root())
        .status()
        .expect("run git merge-base");
    assert!(
        ancestor.success(),
        "verification evidence revision {recorded} is not an ancestor of HEAD {head}; regenerate the evidence"
    );

    let unchanged = Command::new("git")
        .args([
            "diff",
            "--quiet",
            recorded.as_str(),
            "HEAD",
            "--",
            "src",
            "tests",
            "examples",
            "benches",
            "fuzz",
            "verify",
            "Cargo.toml",
            "Cargo.lock",
        ])
        .current_dir(root())
        .status()
        .expect("run git diff");
    assert!(
        unchanged.success(),
        "verification evidence is stale: implementation or verification sources changed since recorded revision {recorded}; regenerate the evidence at the current revision"
    );
}

#[test]
fn conversion_ledger_has_unique_complete_pinned_rows() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    assert_eq!(require_string(&ledger, "schema_version"), "1");
    let reference = ledger.get("reference").expect("ledger reference");
    assert_eq!(require_string(reference, "revision"), BBOLT_REVISION);
    let rows = require_array(&ledger, "rows");
    assert!(
        rows.len() >= 282,
        "ledger must cover all 282 reference rows"
    );
    let mut ids = BTreeSet::new();
    for row in &rows {
        let id = require_string(row, "id");
        assert!(ids.insert(id.clone()), "duplicate ledger id {id}");
        require_string(row, "kind");
        require_string(row, "coverage");
        row.get("reference").expect("ledger row reference");
        row.get("contracts")
            .and_then(Value::as_array)
            .expect("ledger contracts");
        row.get("rust_artifacts")
            .and_then(Value::as_array)
            .expect("ledger artifacts");
        row.get("comparator").expect("ledger comparator");
        let status = require_string(
            row.get("verification").expect("ledger verification"),
            "latest",
        );
        assert!(
            matches!(status.as_str(), "pass" | "excluded"),
            "stale row {id}: {status}"
        );
    }
    for id in DIRECT_LEDGER_IDS.iter().chain(GROUPED_LEDGER_IDS.iter()) {
        assert!(ids.contains(*id), "missing required ledger row {id}");
    }
}

#[test]
fn ledger_artifacts_comparators_and_schemas_exist() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_array(&ledger, "rows") {
        if require_string(&row, "coverage") == "excluded" {
            continue;
        }
        for artifact in require_array(&row, "rust_artifacts") {
            ensure_file(artifact.as_str().expect("artifact string"));
        }
        let comparator = row.get("comparator").expect("comparator");
        let schema = comparator
            .get("schema")
            .and_then(Value::as_str)
            .expect("comparator schema");
        ensure_file(schema);
    }
    for schema in [
        "verify/evidence/schemas/conversion-ledger.schema.json",
        "verify/evidence/schemas/provenance.schema.json",
        "verify/evidence/schemas/dataset.schema.json",
        "verify/evidence/schemas/comparator.schema.json",
        "verify/evidence/schemas/result-event.schema.json",
        "verify/evidence/schemas/error-kind.schema.json",
        "verify/evidence/schemas/manifest.schema.json",
        "verify/evidence/schemas/verification-report.schema.json",
        "verify/evidence/schemas/fuzz-evidence.schema.json",
        "verify/evidence/schemas/requirements-traceability.schema.json",
    ] {
        ensure_file(schema);
    }
}

#[test]
fn requirements_traceability_appendix_covers_untraced_ids() {
    let appendix = read_json(root().join("verify/evidence/requirements-traceability.json"));
    assert_eq!(
        appendix.get("schema_version").and_then(Value::as_u64),
        Some(1),
        "traceability appendix schema_version must be 1"
    );
    let rows = require_array(&appendix, "requirements");
    let mut seen = BTreeSet::new();
    for row in &rows {
        let id = require_string(row, "id");
        assert!(
            seen.insert(id.clone()),
            "duplicate traceability requirement: {id}"
        );
        assert!(
            matches!(
                require_string(row, "kind").as_str(),
                "behavior" | "process" | "quality"
            ),
            "invalid traceability kind for {id}"
        );
        let tasks = require_string_array(row, "tasks");
        assert!(!tasks.is_empty(), "traceability row lacks tasks: {id}");
        for task in tasks {
            assert!(
                task.len() == 4
                    && task.starts_with('T')
                    && task[1..].chars().all(|c| c.is_ascii_digit()),
                "invalid traceability task id for {id}: {task}"
            );
        }
        let evidence = require_string_array(row, "evidence");
        assert!(
            !evidence.is_empty(),
            "traceability row lacks evidence: {id}"
        );
        for artifact in evidence {
            ensure_file(&artifact);
        }
        assert!(
            !require_string(row, "note").is_empty(),
            "traceability row lacks note: {id}"
        );
    }
    for required in TRACEABILITY_IDS {
        assert!(
            seen.contains(required),
            "traceability appendix omits {required}"
        );
    }
}

#[test]
fn ledger_targets_resolve_to_source_symbols() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_array(&ledger, "rows") {
        if require_string(&row, "coverage") == "excluded" {
            continue;
        }
        let id = require_string(&row, "id");
        let kind = require_string(&row, "kind");
        let targets = row
            .get("rust_targets")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if kind != "example" && kind != "workflow" {
            assert!(!targets.is_empty(), "{id} lacks named executable targets");
        }
        for target in targets {
            let target = target.as_str().expect("target string");
            let (path, symbol) = target.rsplit_once(':').expect("target path:symbol");
            let source = fs::read_to_string(root().join(path))
                .unwrap_or_else(|error| panic!("read target {target}: {error}"));
            assert!(
                source.contains(&format!("fn {symbol}"))
                    || source.contains(&format!("\"{symbol}\""))
                    || source.contains(&format!("::{symbol}")),
                "target symbol missing: {target}"
            );
        }
    }
}

#[test]
fn all_direct_and_grouped_example_rows_pass_latest() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_array(&ledger, "rows") {
        let id = require_string(&row, "id");
        if DIRECT_LEDGER_IDS.contains(&id.as_str()) || GROUPED_LEDGER_IDS.contains(&id.as_str()) {
            assert_eq!(require_string(&row, "coverage"), "direct");
            let verification = row.get("verification").expect("verification");
            assert_eq!(require_string(verification, "latest"), "pass");
            assert!(
                verification.get("command").is_some(),
                "{id} must record its Cargo run command"
            );
            assert!(
                verification.get("evidence").is_some(),
                "{id} must record its latest evidence"
            );
        }
    }
}

#[test]
fn external_release_report_passes_without_pending_rows() {
    let report = read_json(root().join("verify/evidence/verification-report.json"));
    assert_eq!(require_string(&report, "verdict"), "PASS");
    assert_eq!(
        report
            .pointer("/reference/revision")
            .and_then(Value::as_str),
        Some(BBOLT_REVISION)
    );
    for row in require_array(&report, "rows") {
        let status = require_string(&row, "status");
        let scope = require_string(&row, "scope");
        if scope == "release" {
            assert!(
                matches!(status.as_str(), "PASS" | "EXCLUDED"),
                "release row failed: {status}"
            );
            let comparator = row
                .get("comparator")
                .expect("release row comparator evidence");
            assert_eq!(
                comparator.get("match").and_then(Value::as_bool),
                Some(true),
                "release row comparator must match"
            );
        }
    }
    let inputs = report.get("inputs").expect("report input hashes");
    for field in ["manifest_sha256", "ledger_sha256", "dataset_sha256"] {
        assert!(
            inputs
                .get(field)
                .and_then(Value::as_str)
                .is_some_and(|value| value.starts_with("sha256:")),
            "report lacks {field}"
        );
    }
}

#[test]
fn llm_assisted_rows_have_complete_provenance() {
    let ledger = read_json(root().join("verify/evidence/conversion-ledger.json"));
    for row in require_array(&ledger, "rows") {
        let provenance = row.get("provenance").expect("provenance");
        if require_string(provenance, "origin") != "llm-assisted" {
            continue;
        }
        let id = require_string(&row, "id");
        assert!(
            provenance.get("model_tool_version").is_some(),
            "{id} lacks model/tool/version"
        );
        assert!(
            provenance.get("task_digest").is_some(),
            "{id} lacks task/prompt digest"
        );
        assert!(
            provenance.get("reviewer").is_some(),
            "{id} lacks human reviewer"
        );
        assert!(
            provenance.get("review_date").is_some(),
            "{id} lacks review date"
        );
    }
}

#[test]
fn continuous_verification_harness_layout_is_complete() {
    let manifest =
        fs::read_to_string(root().join("fuzz/Cargo.toml")).expect("read fuzz Cargo.toml");
    let expected = [
        "kv_model",
        "nested_bucket_model",
        "cursor_order",
        "transaction_export",
        "freelist_churn",
        "writer_serialization",
        "malformed_file_recovery",
        "durable_reopen",
    ];
    for target in expected {
        assert!(
            manifest.contains(&format!(r#"name = "{target}""#)),
            "fuzz target {target} is not declared"
        );
        assert!(
            root()
                .join("fuzz/fuzz_targets")
                .join(format!("{target}.rs"))
                .is_file(),
            "fuzz target source is missing: {target}"
        );
    }
    assert!(
        manifest.contains("[package.metadata]") && manifest.contains("cargo-fuzz = true"),
        "fuzz workspace must declare `[package.metadata] cargo-fuzz = true`"
    );

    for artifact in [
        "verify/formal/Cargo.toml",
        "verify/formal/verus.json",
        "verify/formal/src/lib.rs",
        "verify/formal/src/trusted.rs",
        "verify/formal/src/page_verify.rs",
        "verify/formal/src/page_element_verify.rs",
        "verify/formal/src/node_order_verify.rs",
        "verify/formal/src/tx_state_verify.rs",
        "verify/formal/src/page_index_verify.rs",
        "verify/formal/src/bucket_verify.rs",
        "verify/formal/kani/kani.json",
        "verify/formal/kani/harnesses.json",
        "verify/formal/kani/page_format.rs",
        "verify/specs/README.md",
        "verify/specs/Bolt.tla",
        "verify/specs/Bolt.cfg",
        "src/formal_pin.rs",
    ] {
        assert!(
            root().join(artifact).is_file(),
            "formal verification artifact is missing: {artifact}"
        );
    }
    let formal_manifest =
        fs::read_to_string(root().join("verify/formal/Cargo.toml")).expect("read verus Cargo.toml");
    assert!(
        formal_manifest.contains("[package.metadata.verus]")
            && formal_manifest.contains("verify = true"),
        "formal sidecar must declare `[package.metadata.verus] verify = true`"
    );

    for script in ["run-fuzz.sh", "verify.sh", "run-integrated-verification.sh"] {
        let path = root().join("scripts").join(script);
        let metadata = path
            .metadata()
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        assert!(metadata.is_file(), "{script} must be a file");
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_ne!(
                metadata.permissions().mode() & 0o111,
                0,
                "{script} must be executable"
            );
        }
    }

    let verify =
        fs::read_to_string(root().join("scripts/verify.sh")).expect("read verification dispatcher");
    for subcommand in ["verus", "tla", "kani"] {
        assert!(
            verify.contains(subcommand),
            "verify.sh must dispatch the {subcommand} subcommand"
        );
    }

    let integrated = fs::read_to_string(root().join("scripts/run-integrated-verification.sh"))
        .expect("read integrated verification runner");
    for needle in [
        "PROPERTY_CASES",
        "DST_ITERATIONS",
        "property_verification",
        "deterministic_simulation",
    ] {
        assert!(
            integrated.contains(needle),
            "integrated runner must widen the inline tests/ gate: missing {needle}"
        );
    }

    let layout = fs::read_to_string(root().join("docs/project-layout.md"))
        .expect("read project layout contract");
    for section in [
        "deterministic_simulation.rs",
        "property_verification.rs",
        "verify/",
        "verify/formal/",
        "verify/formal/kani/",
        "verify/specs/",
        "Bolt.tla",
        "benches/",
        "fuzz/",
        "verify/evidence/",
        "docs/specs/",
    ] {
        assert!(layout.contains(section), "layout contract omits {section}");
    }
}

#[test]
fn fuzz_is_separate_workspace_wired_to_published_library() {
    let manifest_path = root().join("fuzz/Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path).expect("read fuzz Cargo.toml");
    assert!(
        manifest.contains(r#"boltdb-rs = { path = ".." }"#),
        "fuzz workspace must test the root boltdb-rs package"
    );
    assert!(
        !root().join("tests/fuzz").exists(),
        "cargo-fuzz targets must remain in the dedicated fuzz workspace"
    );
    let fuzz_script =
        fs::read_to_string(root().join("scripts/run-fuzz.sh")).expect("read fuzz runner");
    assert!(
        fuzz_script.contains("cargo fuzz run --sanitizer none"),
        "stable fuzz fallback must use the coverage-instrumented cargo-fuzz harness"
    );
    assert!(
        fuzz_script.contains("meta_semantic_constraints"),
        "meta semantic fuzz target must be registered"
    );
    assert!(
        fuzz_script.contains("verify/evidence/fuzz/last-run.json"),
        "fuzz runner must emit machine-readable evidence"
    );
    let validate = fs::read_to_string(root().join("scripts/validate-verification.py"))
        .expect("read validator");
    assert!(
        validate.contains("--require-fuzz"),
        "validator must support fail-closed fuzz evidence"
    );
    assert!(
        root().join("fuzz/sanitizer_stubs.c").is_file()
            && fuzz_script.contains("fuzz/sanitizer_stubs.c"),
        "stable fuzz fallback must link the weak sanitizer stubs"
    );
    let root_manifest = fs::read_to_string(root().join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        !root_manifest.contains("libfuzzer-sys"),
        "libFuzzer must not become an ordinary test dependency"
    );

    let property = fs::read_to_string(root().join("tests/property_verification.rs"))
        .expect("read property integration gate");
    assert!(
        property.contains("proptest!"),
        "property harness is missing"
    );
    assert!(
        property.contains("OrderedModel"),
        "property gate must use the independent ordered model"
    );

    assert!(
        kani_dir().join("harnesses.json").is_file(),
        "Kani harness manifest is missing"
    );
    assert!(
        kani_dir().join("kani.json").is_file(),
        "Kani toolchain pin is missing"
    );
}

#[test]
fn tla_model_pin_and_fail_closed_wiring_contract() {
    let model = fs::read_to_string(root().join("verify/specs/Bolt.tla")).expect("read Bolt.tla");
    let cfg = fs::read_to_string(root().join("verify/specs/Bolt.cfg")).expect("read Bolt.cfg");
    let pin = read_json(root().join("verify/specs/tla2tools.json"));
    let verify = fs::read_to_string(root().join("scripts/verify.sh")).expect("read verify.sh");
    let integrated = fs::read_to_string(root().join("scripts/run-integrated-verification.sh"))
        .expect("read integrated runner");
    let release = fs::read_to_string(root().join("scripts/run-verification.sh"))
        .expect("read release runner");

    for needle in [
        "BeginRead",
        "EndRead",
        "CommitSuccess",
        "CommitFailure",
        "CommitResizeFailure",
        "Rollback",
        "Remap",
        "BatchQueue",
        "BatchCommit",
        "BatchRetry",
        "ReleasePending",
        "UseHandle",
        "CloseDB",
        "ReopenDB",
        "SplitLeaf",
        "MergeLeaf",
        "RebalanceLeaf",
        "SpillLeaf",
        "RepairTree",
        "SelectionHighestValid",
        "NoReuseOfPinned",
        "FixedLockOrder",
        "RepairedAtRest",
        "CloseRequiresIdle",
    ] {
        assert!(model.contains(needle), "Bolt.tla lacks {needle}");
    }
    assert!(
        !model.contains("MetaParity"),
        "Bolt.tla must not require physical-slot parity"
    );
    assert!(
        !verify.contains("releases/latest"),
        "TLA+ gate must not use releases/latest"
    );
    assert!(
        verify.contains("verify/specs/tla2tools.json"),
        "TLA+ gate must read the pinned toolchain"
    );
    assert!(
        integrated.contains("scripts/verify.sh tla"),
        "integrated verification must run TLA+"
    );
    assert!(
        release.contains("scripts/verify.sh tla"),
        "release verification must run TLA+"
    );
    assert_eq!(require_string(&pin, "version"), "v1.7.4");
    assert_eq!(
        require_string(&pin, "sha256"),
        "936a262061c914694dfd669a543be24573c45d5aa0ff20a8b96b23d01e050e88"
    );
    assert!(cfg.contains("CONSTRAINT StateConstraint"));
    assert!(cfg.contains("INVARIANTS"));
    assert!(cfg.contains("Safety"));
    assert!(cfg.contains("MaxBatchCommits = 1"));
    assert!(cfg.contains("MaxBatchRetries = 1"));
}

#[test]
fn panic_source_gate_is_fail_closed() {
    let lib = fs::read_to_string(root().join("src/lib.rs")).expect("read src/lib.rs");
    for lint in [
        "clippy::unwrap_used",
        "clippy::expect_used",
        "clippy::panic",
        "clippy::unreachable",
        "clippy::todo",
        "clippy::unimplemented",
    ] {
        assert!(lib.contains(lint), "src/lib.rs lacks {lint}");
    }
    let script = fs::read_to_string(root().join("scripts/check-panic-allowlist.sh"))
        .expect("read panic allowlist script");
    for needle in ["PANIC-ALLOW", "assert(?:_eq|_ne)?!", "cfg", "stale"] {
        assert!(
            script.contains(needle),
            "panic allowlist script lacks {needle}"
        );
    }
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("read CI");
    assert!(ci.contains("scripts/check-panic-allowlist.sh"));
}

#[test]
fn memory_safety_inventory_and_allowlist_are_pinned() {
    let inventory =
        fs::read_to_string(root().join("docs/un\u{73}afe.md")).expect("read memory-safety docs");
    for site in [
        "src/tx.rs:112",
        "src/db.rs:80",
        "src/db.rs:512",
        "src/db.rs:800",
    ] {
        assert!(
            inventory.contains(site),
            "memory-safety inventory lacks {site}"
        );
    }
    let script = fs::read_to_string(root().join("scripts/check-allowlist.sh"))
        .expect("read memory-safety allowlist script");
    assert!(
        script.contains("-ne 4"),
        "memory-safety allowlist must pin exactly four sites"
    );
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("read CI");
    for needle in [
        "\n  miri:\n",
        "\n  sanitizers:\n",
        "cargo +nightly miri test",
    ] {
        assert!(ci.contains(needle), "CI lacks sanitizer wiring: {needle}");
    }
}

#[test]
fn migration_verification_and_performance_evidence_are_wired() {
    for path in [
        "docs/migration.md",
        "docs/verification.md",
        "docs/un\u{73}afe.md",
        "scripts/run-performance-profile.sh",
        "verify/evidence/performance/last-run.json",
        "verify/evidence/fuzz/last-run.json",
    ] {
        assert!(
            root().join(path).is_file(),
            "missing evidence/doc artifact: {path}"
        );
    }
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("read Cargo.toml");
    assert!(manifest.contains("[package.metadata.cargo-machete]"));
    assert!(manifest.contains("ignored = [\"bytemuck\", \"bytes\", \"fnv\"]"));
    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("read CI");
    assert!(ci.contains("cargo install cargo-machete --version 0.7.0 --locked"));
}

#[test]
fn go_differential_and_btree_regressions_are_pinned() {
    let interop = fs::read_to_string(root().join("tests/interop.rs")).expect("read interop");
    assert!(interop.contains("differential_same_operation_sequence_matches_go_bbolt"));
    assert!(interop.contains("go_check_accepts_rust_written_databases"));
    assert!(interop.contains("DIFF_CASES"));
    assert!(interop.contains("seed_13_delete_recreate_parent_then_child_reopens"));
    let regression =
        fs::read_to_string(root().join("tests/btree_regression.rs")).expect("read regression");
    for case in [
        "prepend_to_split_leaf_preserves_all_keys_after_reopen",
        "deleting_nested_bucket_with_overflow_subtree_is_not_double_freed",
        "deleting_child_keeps_values_when_bucket_root_is_a_branch",
        "recreating_child_under_branch_root_uses_the_owning_leaf",
        "inline_conversion_preserves_sorted_values",
        "deleting_large_branch_tree_keeps_file_valid",
        "delete_recreate_parent_then_create_child_persists_empty_child",
        "empty_top_level_inline_bucket_reopens",
    ] {
        assert!(regression.contains(case), "missing regression: {case}");
    }
    let integrated = fs::read_to_string(root().join("scripts/run-integrated-verification.sh"))
        .expect("read integrated verification");
    assert!(integrated.contains("differential_same_operation_sequence_matches_go_bbolt"));
    assert!(integrated.contains("DIFF_CASES:-16"));
}
