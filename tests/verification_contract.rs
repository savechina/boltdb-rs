#[path = "common/report.rs"]
mod report;

use serde_json::Value;
use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const BBOLT_REVISION: &str = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb";

const TRACEABILITY_IDS: [&str; 30] = [
    "FR-008", "FR-009", "FR-017", "FR-023", "FR-029", "FR-030", "FR-034", "FR-063", "FR-064",
    "FR-065", "FR-066", "FR-067", "FR-068", "FR-069", "SC-001", "SC-002", "SC-004", "SC-006",
    "SC-007", "SC-008", "SC-009", "SC-010", "SC-030", "SC-033", "SC-034", "SC-035", "SC-036",
    "SC-037", "SC-038", "SC-039",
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
        "\n  mutation:\n",
        "\n  release-gate:\n",
    ] {
        assert!(ci.contains(job), "CI workflow missing job: {job}");
    }
    for command in [
        "cargo fmt --check",
        "cargo clippy --all-targets -- -D warnings",
        "cargo clippy --all-targets --all-features -- -D warnings",
        "scripts/check-panic-allowlist.sh",
        "scripts/check-doc-comments.sh",
        "scripts/build-reference-symbol-ledger.py --check",
        "cargo check --lib --all-features",
        "cargo nextest run",
        "cargo nextest run --features surgery",
        "cargo test --doc",
        "cargo test --doc --features surgery",
        "cargo doc --no-deps",
        "cargo doc --no-deps --all-features",
        "RUSTDOCFLAGS: \"-D warnings\"",
        "scripts/run-examples.sh",
        "scripts/run-fuzz.sh",
        "scripts/run-integrated-verification.sh",
        "scripts/run-verification.sh",
        "scripts/run-mutation-budget.sh",
    ] {
        assert!(
            ci.contains(command),
            "CI workflow missing command: {command}"
        );
    }
    let lint_start = ci.find("\n  lint:\n").expect("lint job start");
    let lint_end = ci.find("\n  msrv:\n").expect("lint job end");
    let lint_job = &ci[lint_start..lint_end];
    assert!(
        lint_job.contains("- run: scripts/check-doc-comments.sh"),
        "documentation-comment audit must run in the lint job"
    );
    assert!(
        lint_job.contains("repository: etcd-io/bbolt")
            && lint_job.contains("ref: 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb")
            && lint_job.contains(
                "scripts/build-reference-symbol-ledger.py --check --bbolt-dir \"$GITHUB_WORKSPACE/bbolt-oracle\""
            ),
        "reference surface ledger check must run in lint against the pinned Go oracle"
    );
    let doc_start = ci.find("\n  doc:\n").expect("doc job start");
    let doc_end = ci.find("\n  examples:\n").expect("doc job end");
    let doc_job = &ci[doc_start..doc_end];
    assert!(
        doc_job.contains("cargo doc --no-deps")
            && doc_job.contains("cargo doc --no-deps --all-features")
            && doc_job.contains("RUSTDOCFLAGS: \"-D warnings\""),
        "the independent rustdoc warning gate must cover default and all-features in the doc job"
    );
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
    for retired in ["fuzz.yml", "release-verification.yml", "mutation.yml"] {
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
fn kani_gate_evidence_marker_is_persisted_and_skip_free() {
    let evidence = read_json(root().join("verify/evidence/kani/last-run.json"));
    assert_eq!(require_string(&evidence, "schema_version"), "1");
    assert_eq!(
        evidence.get("skip").and_then(Value::as_bool),
        Some(false),
        "Kani gate evidence must record skip=false (FR-062)"
    );
    assert_eq!(
        require_string(&evidence, "result"),
        "PASS",
        "Kani gate evidence must record a PASS result"
    );
    let pin = read_json(kani_dir().join("kani.json"));
    let toolchain = evidence.get("toolchain").expect("Kani toolchain evidence");
    for field in ["kani", "cbmc", "rust_toolchain"] {
        assert_eq!(
            require_string(toolchain, field),
            require_string(&pin, field),
            "Kani gate evidence toolchain.{field} must match the pinned toolchain"
        );
    }
    let manifest = read_json(kani_dir().join("harnesses.json"));
    let mut declared = 0usize;
    for row in require_array(&manifest, "harnesses") {
        declared += row
            .get("proofs")
            .and_then(Value::as_array)
            .map_or(0, Vec::len);
    }
    assert_eq!(
        evidence.get("harness_count").and_then(Value::as_u64),
        Some(declared as u64),
        "Kani gate evidence harness_count must match the manifest total"
    );
    let generated = require_string(&evidence, "generated_date");
    assert!(
        generated.len() == 10
            && generated
                .chars()
                .enumerate()
                .all(|(index, character)| match index {
                    4 | 7 => character == '-',
                    _ => character.is_ascii_digit(),
                }),
        "Kani gate evidence generated_date must be an ISO date: {generated}"
    );
    assert!(
        evidence.get("provenance").is_some(),
        "Kani gate evidence must record provenance"
    );
    let revision = require_string(&evidence, "revision");
    assert!(
        revision.len() == 40
            && revision
                .chars()
                .all(|character| matches!(character, '0'..='9' | 'a'..='f')),
        "Kani gate evidence revision must be a 40-char lowercase-hex git revision"
    );
    let digest = require_string(&evidence, "config_digest");
    assert!(
        digest.len() == 71
            && digest.starts_with("sha256:")
            && digest[7..]
                .chars()
                .all(|character| matches!(character, '0'..='9' | 'a'..='f')),
        "Kani gate evidence config_digest must be a lowercase-hex sha256 digest"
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
            .is_some_and(|path| path == "verify/evidence/verification-report.json.gz"),
        "manifest must declare a machine-readable report path"
    );
}

#[test]
fn verification_evidence_is_not_stale_for_the_checked_out_revision() {
    // cargo-gamma runs tests in an instrumented scratch workspace rather than
    // the real checkout; evidence freshness belongs to the source checkout gates.
    if std::env::var_os("CARGO_GAMMA").is_some() {
        return;
    }
    let manifest = read_json(root().join("verify/evidence/manifest.json"));
    let package = manifest.get("package").expect("manifest package");
    let recorded = require_string(package, "revision");
    assert!(
        recorded.len() == 40
            && recorded
                .chars()
                .all(|character| matches!(character, '0'..='9' | 'a'..='f'))
            && recorded != "working-tree",
        "verification evidence must record a concrete package revision"
    );
    let digest = require_string(package, "implementation_tree_digest");
    assert!(
        digest.len() == 71
            && digest.starts_with("sha256:")
            && digest[7..]
                .chars()
                .all(|character| matches!(character, '0'..='9' | 'a'..='f')),
        "verification evidence must record a sha256 implementation_tree_digest"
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
    let clean = Command::new("python3")
        .args(["scripts/evidence_guard.py", "check-clean", "manifest"])
        .current_dir(root())
        .output()
        .expect("run evidence_guard.py check-clean");
    assert!(
        clean.status.success(),
        "verification evidence is checked out at {head} with a dirty implementation/verification tree:\n{}{}\ncommit the implementation and regenerate evidence",
        String::from_utf8_lossy(&clean.stdout),
        String::from_utf8_lossy(&clean.stderr)
    );

    let current = Command::new("python3")
        .args(["scripts/evidence_guard.py", "digest", "manifest"])
        .current_dir(root())
        .output()
        .expect("run evidence_guard.py digest");
    assert!(
        current.status.success(),
        "cannot compute the manifest guard tree digest: {}",
        String::from_utf8_lossy(&current.stderr)
    );
    let current = String::from_utf8(current.stdout)
        .expect("digest is UTF-8")
        .trim()
        .to_owned();
    assert_eq!(
        current, digest,
        "verification evidence is stale: implementation or verification sources changed since recorded revision {recorded}; regenerate the evidence at the current revision"
    );
}

#[test]
fn kani_marker_writer_refuses_dirty_guard_tree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    fs::create_dir_all(repo.join("src")).expect("create src");
    fs::create_dir_all(repo.join("verify/formal/kani")).expect("create Kani dir");
    fs::create_dir_all(repo.join("target/verification")).expect("create target dir");
    fs::write(repo.join("src/lib.rs"), "pub fn clean() {}\n").expect("write clean source");
    fs::write(
        repo.join("verify/formal/kani/kani.json"),
        "{\"kani\":\"0.68.0\",\"cbmc\":\"6.11.0\",\"rust_toolchain\":\"1.95.0\"}\n",
    )
    .expect("write Kani pin");
    fs::write(
        repo.join("verify/formal/kani/harnesses.json"),
        "{\"schema_version\":1,\"harnesses\":[{\"proofs\":[\"proof\"]}]}\n",
    )
    .expect("write harness manifest");
    fs::write(repo.join("target/verification/kani.status"), "0\n").expect("write Kani status");

    let run_git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("run git in fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Evidence Test"]);
    run_git(&["config", "user.email", "evidence-test@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "tag.gpgsign", "false"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-q", "-m", "fixture"]);

    fs::write(repo.join("src/lib.rs"), "pub fn dirty() {}\n").expect("dirty guarded source");
    let output = Command::new("python3")
        .arg(root().join("scripts/write-kani-evidence.py"))
        .current_dir(repo)
        .output()
        .expect("run write-kani-evidence.py");
    assert!(
        !output.status.success(),
        "write-kani-evidence.py must refuse a dirty guard tree\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dirty") && stderr.contains("src/lib.rs"),
        "dirty refusal must name the dirty guard path: {stderr}"
    );
    assert!(
        !repo.join("verify/evidence/kani/last-run.json").exists(),
        "a refused run must not write verify/evidence/kani/last-run.json"
    );
}

#[test]
fn validator_rejects_marker_at_head_or_old_revision_with_dirty_guard_tree() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    fs::create_dir_all(repo.join("src")).expect("create src");
    fs::write(repo.join("src/lib.rs"), "pub fn clean() {}\n").expect("write clean source");
    let run_git = |args: &[&str]| -> String {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("run git in fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
        String::from_utf8_lossy(&output.stdout).trim().to_owned()
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Evidence Test"]);
    run_git(&["config", "user.email", "evidence-test@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "tag.gpgsign", "false"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-q", "-m", "fixture"]);
    let head = run_git(&["rev-parse", "HEAD"]);
    fs::write(repo.join("src/lib.rs"), "pub fn dirty() {}\n").expect("dirty guarded source");

    let probe = r#"
import importlib.util
import pathlib
import sys

script, repo, digest_revision, recorded_revision, mode = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.ROOT = pathlib.Path(repo)
if mode == "kani":
    label, paths = "kani gate evidence", module.KANI_GUARD_PATHS
elif mode == "performance":
    label, paths = "performance evidence", module.PERF_GUARD_PATHS
else:
    label, paths = "fuzz evidence", module.FUZZ_GUARD_PATHS
digest = module.evidence_guard.tree_digest(module.ROOT, digest_revision, paths)
try:
    module._git_revision_fresh(recorded_revision, digest, label, paths)
except SystemExit as error:
    if error.code == 1:
        print(f"{mode}: rejected", file=sys.stderr)
        sys.exit(0)
    raise
print(f"{mode}: accepted a marker recorded with a dirty guard tree", file=sys.stderr)
sys.exit(2)
"#;
    let old_revision = "0".repeat(40);
    for recorded in [head.as_str(), old_revision.as_str()] {
        for mode in ["kani", "fuzz", "performance"] {
            let output = Command::new("python3")
                .args([
                    "-c",
                    probe,
                    root()
                        .join("scripts/validate-verification.py")
                        .to_str()
                        .expect("validator path"),
                    repo.to_str().expect("fixture path"),
                    &head,
                    recorded,
                    mode,
                ])
                .current_dir(repo)
                .output()
                .expect("run validator probe");
            assert!(
                output.status.success(),
                "validator must reject a dirty {mode} marker recorded at {recorded}\nstdout:\n{}\nstderr:\n{}",
                String::from_utf8_lossy(&output.stdout),
                String::from_utf8_lossy(&output.stderr)
            );
            let stderr = String::from_utf8_lossy(&output.stderr);
            assert!(
                stderr.contains("dirty implementation/verification tree")
                    && stderr.contains("src/lib.rs"),
                "validator dirty rejection message must name the tree and dirty path: {stderr}"
            );
        }
    }
}

#[test]
fn validator_rejects_manifest_with_dirty_guard_tree_even_at_old_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    fs::create_dir_all(repo.join("src")).expect("create src");
    fs::write(repo.join("src/lib.rs"), "pub fn clean() {}\n").expect("write clean source");
    let run_git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("run git in fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Evidence Test"]);
    run_git(&["config", "user.email", "evidence-test@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "tag.gpgsign", "false"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-q", "-m", "fixture"]);
    fs::write(repo.join("src/lib.rs"), "pub fn dirty() {}\n").expect("dirty guarded source");

    let probe = r#"
import importlib.util
import pathlib
import sys

script, repo = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.ROOT = pathlib.Path(repo)
digest = module.evidence_guard.tree_digest(module.ROOT, "HEAD", module.MANIFEST_GUARD_PATHS)
manifest = {
    "package": {
        "revision": "0" * 40,
        "implementation_tree_digest": digest,
    }
}
try:
    module.check_evidence_revision(manifest)
except SystemExit as error:
    if error.code == 1:
        print("manifest: rejected", file=sys.stderr)
        sys.exit(0)
    raise
print("manifest: accepted a dirty guard tree at an older recorded revision", file=sys.stderr)
sys.exit(2)
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/validate-verification.py")
                .to_str()
                .expect("validator path"),
            repo.to_str().expect("fixture path"),
        ])
        .current_dir(repo)
        .output()
        .expect("run manifest dirty-tree probe");
    assert!(
        output.status.success(),
        "validator must reject a manifest on a dirty guard tree even when recorded revision is older\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("dirty implementation/verification tree") && stderr.contains("src/lib.rs"),
        "manifest dirty rejection must name the tree and dirty path: {stderr}"
    );
}

#[test]
fn tree_digest_binding_ignores_non_guarded_commits_and_rejects_guarded_edits() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    fs::create_dir_all(repo.join("src")).expect("create src");
    fs::write(repo.join("src/lib.rs"), "pub fn clean() {}\n").expect("write clean source");
    let run_git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("run git in fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Evidence Test"]);
    run_git(&["config", "user.email", "evidence-test@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "tag.gpgsign", "false"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-q", "-m", "implementation"]);
    let probe = r#"
import importlib.util
import pathlib
import subprocess
import sys

script, repo = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.ROOT = pathlib.Path(repo)
paths = ["src"]

def git(*args):
    return subprocess.check_output(["git", *args], cwd=repo, text=True).strip()

revision = git("rev-parse", "HEAD")
digest = module.evidence_guard.tree_digest(module.ROOT, revision, paths)
pathlib.Path(repo, "docs").mkdir()
pathlib.Path(repo, "docs/note.md").write_text("non-guarded change\n")
git("add", "-A")
git("commit", "-q", "-m", "docs")
module._git_revision_fresh(revision, digest, "probe evidence", paths)
pathlib.Path(repo, "src/lib.rs").write_text("pub fn changed() {}\n")
git("add", "-A")
git("commit", "-q", "-m", "guarded change")
try:
    module._git_revision_fresh(revision, digest, "probe evidence", paths)
except SystemExit as error:
    if error.code == 1:
        print("stale digest rejected", file=sys.stderr)
        sys.exit(0)
    raise
print("accepted a stale guarded tree digest", file=sys.stderr)
sys.exit(2)
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/validate-verification.py")
                .to_str()
                .expect("validator path"),
            repo.to_str().expect("fixture path"),
        ])
        .current_dir(repo)
        .output()
        .expect("run digest binding probe");
    assert!(
        output.status.success(),
        "tree digest binding probe failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("stale digest rejected"),
        "probe must reject the guarded edit: {stderr}"
    );
}

#[test]
fn tree_digest_ignores_only_package_version_metadata() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    fs::create_dir_all(repo.join("src")).expect("create src");
    fs::write(repo.join("src/lib.rs"), "pub fn clean() {}\n").expect("write source");
    fs::write(
        repo.join("Cargo.toml"),
        "[package]\nname = \"boltdb-rs\"\nversion = \"0.0.1\"\n\nedition = \"2021\"\n",
    )
    .expect("write Cargo.toml");
    fs::write(
        repo.join("Cargo.lock"),
        "[[package]]\nname = \"boltdb-rs\"\nversion = \"0.0.1\"\ndependencies = []\n",
    )
    .expect("write Cargo.lock");
    let run_git = |args: &[&str]| {
        let output = Command::new("git")
            .args(args)
            .current_dir(repo)
            .output()
            .expect("run git in fixture");
        assert!(
            output.status.success(),
            "git {args:?} failed: {}",
            String::from_utf8_lossy(&output.stderr)
        );
    };
    run_git(&["init", "-q"]);
    run_git(&["config", "user.name", "Evidence Test"]);
    run_git(&["config", "user.email", "evidence-test@example.com"]);
    run_git(&["config", "commit.gpgsign", "false"]);
    run_git(&["config", "tag.gpgsign", "false"]);
    run_git(&["add", "-A"]);
    run_git(&["commit", "-q", "-m", "initial"]);
    let probe = r#"
import importlib.util
import pathlib
import subprocess
import sys

script, repo = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
root = pathlib.Path(repo)
paths = ["src", "Cargo.toml", "Cargo.lock"]

def git(*args):
    subprocess.run(["git", *args], cwd=repo, check=True, capture_output=True)

first = module.evidence_guard.tree_digest(root, "HEAD", paths)
for name in ("Cargo.toml", "Cargo.lock"):
    path = root / name
    path.write_text(path.read_text().replace('0.0.1', '0.0.2'))
git("add", "-A")
git("commit", "-q", "-m", "version bump")
second = module.evidence_guard.tree_digest(root, "HEAD", paths)
if second != first:
    sys.exit(f"package version bump changed the guarded tree digest: {first} != {second}")
cargo_toml = root / "Cargo.toml"
cargo_toml.write_text(cargo_toml.read_text().replace('edition = "2021"', 'edition = "2021"\ndependencies = []'))
git("add", "-A")
git("commit", "-q", "-m", "dependency metadata")
third = module.evidence_guard.tree_digest(root, "HEAD", paths)
if third == first:
    sys.exit("non-version Cargo.toml change did not change the guarded tree digest")
print("version metadata ignored; dependency edit detected")
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/validate-verification.py")
                .to_str()
                .expect("validator path"),
            repo.to_str().expect("fixture path"),
        ])
        .current_dir(repo)
        .output()
        .expect("run version normalization probe");
    assert!(
        output.status.success(),
        "package version normalization probe failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("version metadata ignored; dependency edit detected"),
        "probe did not report success"
    );
}

#[test]
fn evidence_refresh_helper_updates_all_revisions_and_fails_on_stale_or_dirty_trees() {
    let dir = tempfile::tempdir().expect("tempdir");
    let repo = dir.path();
    let probe = r#"
import hashlib
import importlib.util
import json
import pathlib
import subprocess
import sys

script, repo = sys.argv[1:]
root = pathlib.Path(repo)
spec = importlib.util.spec_from_file_location("refresh_verification_evidence", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
guard = module.evidence_guard

for directory in [
    "src", "tests", "examples", "verify/formal/kani", "verify/specs",
    "fuzz", "benches", "docs/specs/001-bolt-foundation", "scripts",
    "verify/evidence/fuzz", "verify/evidence/kani",
    "verify/evidence/performance", "verify/evidence/datasets",
]:
    (root / directory).mkdir(parents=True, exist_ok=True)
for relative in [
    "src/lib.rs", "tests/zero_copy_read.rs", "Cargo.toml", "Cargo.lock",
    "verify/formal/kani/harnesses.json", "verify/specs/model.tla",
    "docs/specs/001-bolt-foundation/parity-matrix.md",
    "scripts/run-verification.sh", "scripts/run-examples.sh",
    "scripts/make-verification-datasets.py", "scripts/build-conversion-ledger.py",
    "scripts/build-verification-report.py", "scripts/validate-verification.py",
    "scripts/verification_report.py",
    "scripts/_schema_validate.py", "scripts/verify.sh",
    "scripts/evidence_guard.py", "scripts/run-fuzz.sh",
    "scripts/run-performance-profile.sh", "scripts/run-bench.sh",
    "scripts/write-kani-evidence.py",
]:
    (root / relative).write_text(f"fixture {relative}\n")

def git(*args):
    return subprocess.check_output(["git", *args], cwd=root, text=True).strip()

git("init", "-q")
git("config", "user.name", "Evidence Test")
git("config", "user.email", "evidence-test@example.com")
git("config", "commit.gpgsign", "false")
git("config", "tag.gpgsign", "false")
git("add", "-A")
git("commit", "-q", "-m", "fixture")
head = git("rev-parse", "HEAD")
old = "0" * 40

def digest(paths):
    return guard.tree_digest(root, "HEAD", paths)

def write(path, document):
    (root / path).write_text(json.dumps(document, indent=2) + "\n")

manifest_digest = digest(guard.MANIFEST_GUARD_PATHS)
write("verify/evidence/manifest.json", {
    "package": {"revision": old, "implementation_tree_digest": manifest_digest}
})
import gzip
report_path = root / "verify/evidence/verification-report.json.gz"
with gzip.open(report_path, "wt") as archive:
    json.dump({
        "verdict": "PASS",
        "package": {"revision": old, "implementation_tree_digest": manifest_digest},
        "inputs": {"manifest_sha256": "", "ledger_sha256": "", "dataset_sha256": ""},
        "run_evidence": {"pinned_revisions": {"boltdb" + "_rs": old}},
        "fuzz_evidence": {"path": "verify/evidence/fuzz/last-run.json", "sha256": ""},
    }, archive)
for name, guard_set in [
    ("fuzz", guard.FUZZ_GUARD_PATHS),
    ("kani", guard.KANI_GUARD_PATHS),
    ("performance", guard.PERF_GUARD_PATHS),
]:
    write(f"verify/evidence/{name}/last-run.json", {
        "revision": old, "implementation_tree_digest": digest(guard_set)
    })
write("verify/evidence/conversion-ledger.json", {"rows": []})

revision = module.refresh(root)
if revision != head:
    sys.exit(f"refresh returned {revision}, expected {head}")
with gzip.open(report_path, "rt") as archive:
    report = json.load(archive)
manifest = json.loads((root / "verify/evidence/manifest.json").read_text())
if manifest["package"]["revision"] != head or report["package"]["revision"] != head:
    sys.exit("refresh did not align manifest/report revision")
for name in ("fuzz", "kani", "performance"):
    document = json.loads((root / f"verify/evidence/{name}/last-run.json").read_text())
    if document["revision"] != head:
        sys.exit(f"refresh did not align {name} revision")
def sha(path):
    return "sha256:" + hashlib.sha256(path.read_bytes()).hexdigest()
if report["inputs"]["manifest_sha256"] != sha(root / "verify/evidence/manifest.json"):
    sys.exit("refresh did not update report manifest hash")
if report["fuzz_evidence"]["sha256"] != sha(root / "verify/evidence/fuzz/last-run.json"):
    sys.exit("refresh did not update report fuzz hash")
if report["run_evidence"]["pinned_revisions"]["boltdb" + "_rs"] != head:
    sys.exit("refresh did not update report pinned_revisions")

(root / "src/lib.rs").write_text("fixture stale\n")
git("add", "-A")
git("commit", "-q", "-m", "guarded change")
try:
    module.refresh(root)
except SystemExit as error:
    if "stale at HEAD" not in str(error):
        raise
else:
    sys.exit("refresh accepted stale guarded digests")
(root / "src/lib.rs").write_text("fixture dirty\n")
try:
    module.refresh(root)
except SystemExit as error:
    if "clean guarded tree" in str(error):
        print("refresh rejected stale digests and dirty guarded tree")
        sys.exit(0)
    raise
sys.exit("refresh accepted a dirty guarded tree")
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/refresh-verification-evidence.py")
                .to_str()
                .expect("refresh script path"),
            repo.to_str().expect("fixture path"),
        ])
        .current_dir(repo)
        .output()
        .expect("run refresh probe");
    assert!(
        output.status.success(),
        "refresh helper probe failed\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(
        String::from_utf8_lossy(&output.stdout)
            .contains("refresh rejected stale digests and dirty guarded tree"),
        "refresh probe did not report stale/dirty rejection"
    );
}

#[test]
fn validator_rejects_weekly_fuzz_evidence_below_extended_budget() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("weekly-last-run.json");
    let mut document = read_json(root().join("verify/evidence/fuzz/weekly-last-run.json"));
    document["budget"]["run_limit"] = Value::from(256);
    fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).expect("write fixture");
    let probe = r#"
import importlib.util
import pathlib
import sys

script, repo, evidence = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.ROOT = pathlib.Path(repo)
try:
    module._check_fuzz_document(pathlib.Path(evidence), "weekly fuzz evidence", True, True)
except SystemExit as error:
    if error.code == 1:
        print("weekly budget rejected", file=sys.stderr)
        sys.exit(0)
    raise
print("weekly evidence below the extended budget was accepted", file=sys.stderr)
sys.exit(2)
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/validate-verification.py")
                .to_str()
                .expect("validator path"),
            root().to_str().expect("repo path"),
            path.to_str().expect("fixture path"),
        ])
        .current_dir(root())
        .output()
        .expect("run validator probe");
    assert!(
        output.status.success(),
        "validator must reject weekly evidence below 200000 runs\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("below the weekly extended budget"),
        "weekly budget rejection must name the extended budget: {stderr}"
    );
}

#[test]
fn validator_rejects_weekly_fuzz_digest_that_does_not_match_recorded_revision() {
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("weekly-last-run.json");
    let mut document = read_json(root().join("verify/evidence/fuzz/weekly-last-run.json"));
    document["implementation_tree_digest"] = Value::String(format!("sha256:{}", "0".repeat(64)));
    fs::write(&path, serde_json::to_string_pretty(&document).unwrap()).expect("write fixture");
    let probe = r#"
import importlib.util
import pathlib
import sys

script, repo, evidence = sys.argv[1:]
spec = importlib.util.spec_from_file_location("validate_verification", script)
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
module.ROOT = pathlib.Path(repo)
try:
    module._check_fuzz_document(pathlib.Path(evidence), "weekly fuzz evidence", True, True)
except SystemExit as error:
    if error.code == 1:
        print("weekly digest mismatch rejected", file=sys.stderr)
        sys.exit(0)
    raise
print("weekly digest mismatch accepted", file=sys.stderr)
sys.exit(2)
"#;
    let output = Command::new("python3")
        .args([
            "-c",
            probe,
            root()
                .join("scripts/validate-verification.py")
                .to_str()
                .expect("validator path"),
            root().to_str().expect("repo path"),
            path.to_str().expect("fixture path"),
        ])
        .current_dir(root())
        .output()
        .expect("run validation probe");
    assert!(
        output.status.success(),
        "validator must reject weekly fuzz digest mismatch\nstdout:\n{}\nstderr:\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    let stderr = String::from_utf8_lossy(&output.stderr);
    assert!(
        stderr.contains("weekly digest mismatch rejected")
            && stderr.contains("does not match recorded revision"),
        "weekly digest mismatch probe did not report rejection: {stderr}"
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
        "verify/evidence/schemas/performance-evidence.schema.json",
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
    let report = report::read(&root());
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
fn crate_manifest_metadata_and_package_include_are_complete() {
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("read Cargo.toml");
    for needle in [
        "name = \"boltdb-rs\"",
        "[lib]",
        "name = \"boltdb\"",
        "description = ",
        "license = \"Apache-2.0\"",
        "repository = \"https://github.com/savechina/boltdb-rs\"",
        "documentation = \"https://docs.rs/boltdb-rs\"",
        "readme = \"README.md\"",
        "keywords = [\"boltdb\", \"bbolt\", \"embedded-database\", \"key-value\", \"database\"]",
        "categories = [\"database-implementations\"]",
        "include = [\"/src/**\", \"/examples/**\", \"/LICENSE\", \"/README.md\", \"/Cargo.toml\"]",
    ] {
        assert!(
            manifest.contains(needle),
            "Cargo.toml lacks required package metadata: {needle}"
        );
    }
    let package_version = manifest
        .split("\n[")
        .next()
        .unwrap_or(&manifest)
        .lines()
        .find_map(|line| line.trim().strip_prefix("version = \""))
        .and_then(|rest| rest.strip_suffix('"'))
        .expect("Cargo.toml must declare a package version");
    assert!(
        !package_version.is_empty(),
        "Cargo.toml package version must not be empty"
    );
    let readme = fs::read_to_string(root().join("README.md")).expect("read README");
    assert!(
        readme.contains(&format!("boltdb-rs = \"{package_version}\"")),
        "README dependency example must match the Cargo.toml version ({package_version})"
    );
    let changelog = fs::read_to_string(root().join("CHANGELOG.md")).expect("read CHANGELOG.md");
    assert!(
        changelog.contains("## [Unreleased]"),
        "CHANGELOG needs Unreleased"
    );
    assert!(
        changelog.contains("v1.4.0"),
        "CHANGELOG names the bbolt boundary"
    );
    assert!(changelog.to_lowercase().contains("compatibility boundary"));
    let security = fs::read_to_string(root().join("SECURITY.md")).expect("read SECURITY.md");
    assert!(
        security.contains("7 days"),
        "SECURITY.md names response target"
    );

    let listed = Command::new("cargo")
        .args(["package", "--allow-dirty", "--list"])
        .current_dir(root())
        .output()
        .expect("run cargo package --list");
    assert!(
        listed.status.success(),
        "cargo package --list failed: {}",
        String::from_utf8_lossy(&listed.stderr)
    );
    let stdout = String::from_utf8(listed.stdout).expect("package list UTF-8");
    let files: Vec<&str> = stdout
        .lines()
        .map(str::trim)
        .filter(|line| !line.is_empty())
        .collect();
    assert!(!files.is_empty(), "cargo package --list returned no files");
    for file in &files {
        let allowed = *file == "Cargo.lock"
            || *file == "Cargo.toml.orig"
            || *file == ".cargo_vcs_info.json"
            || *file == "Cargo.toml"
            || *file == "LICENSE"
            || *file == "README.md"
            || file.starts_with("src/")
            || file.starts_with("examples/");
        assert!(
            allowed,
            "cargo package --list includes a file outside the package allow-list: {file}"
        );
    }
    for required in [
        "src/lib.rs",
        "examples/bucket_put.rs",
        "LICENSE",
        "README.md",
        "Cargo.toml",
        "Cargo.lock",
    ] {
        assert!(
            files.contains(&required),
            "cargo package --list is missing {required}"
        );
    }
    for forbidden in [
        ".opencode/",
        "verify/",
        "docs/",
        "tests/",
        "scripts/",
        "fuzz/",
    ] {
        assert!(
            files.iter().all(|file| !file.starts_with(forbidden)),
            "cargo package --list leaks {forbidden}"
        );
    }

    let dry_run = Command::new("cargo")
        .args(["package", "--allow-dirty", "--no-verify"])
        .current_dir(root())
        .output()
        .expect("run cargo package dry run");
    assert!(
        dry_run.status.success(),
        "cargo package dry run failed: {}",
        String::from_utf8_lossy(&dry_run.stderr)
    );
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
        "verify/specs/BoltCommon.tla",
        "verify/specs/BoltCommit.tla",
        "verify/specs/BoltCommit.cfg",
        "verify/specs/BoltBtree.tla",
        "verify/specs/BoltBtree.cfg",
        "verify/specs/outcomes.json",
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
        "BoltCommit.tla",
        "benches/",
        "fuzz/",
        "verify/evidence/",
        "docs/specs/",
    ] {
        assert!(layout.contains(section), "layout contract omits {section}");
    }
}

#[test]
fn mutation_budget_evidence_is_recorded_and_enforced() {
    for path in [
        "scripts/mutation-budget.py",
        "scripts/run-mutation-budget.sh",
        "verify/evidence/schemas/mutation-evidence.schema.json",
        "verify/evidence/mutation/last-run.json",
    ] {
        assert!(
            root().join(path).is_file(),
            "mutation budget artifact is missing: {path}"
        );
    }
    let evidence = read_json(root().join("verify/evidence/mutation/last-run.json"));
    assert_eq!(require_string(&evidence, "schema_version"), "1");
    let evidence_budget = evidence.get("budget").expect("mutation evidence budget");
    assert_eq!(
        evidence_budget.get("named_ratio").and_then(Value::as_f64),
        Some(0.90)
    );
    assert_eq!(
        evidence_budget.get("overall_ratio").and_then(Value::as_f64),
        Some(0.85)
    );
    assert!(
        evidence
            .get("scope")
            .and_then(Value::as_array)
            .is_some_and(|scope| !scope.is_empty()),
        "mutation evidence must declare its scope"
    );
    let mode = require_string(&evidence, "mode");
    assert!(mode == "baseline" || mode == "enforced");
    assert!(
        evidence
            .get("summary")
            .and_then(|summary| summary.get("total"))
            .and_then(Value::as_u64)
            .is_some(),
        "mutation evidence must include a summary total"
    );
    assert!(
        root()
            .join("verify/evidence/schemas/mutation-evidence.schema.json")
            .is_file(),
        "mutation evidence schema must exist"
    );
    let budget_script = fs::read_to_string(root().join("scripts/mutation-budget.py"))
        .expect("read mutation budget");
    for needle in [
        "NAMED_BUDGET = 0.90",
        "OVERALL_BUDGET = 0.85",
        "rebalance|merge|split|spill|seek|next|prev",
        "verify/evidence/mutation/last-run.json",
        "outcomes.json",
        "mutants.json",
        "caught.txt",
        "missed.txt",
        "timeout.txt",
        "unviable.txt",
        "record[\"kind\"] != \"unviable\"",
        "mode = \"enforced\" if existing else \"baseline\"",
    ] {
        assert!(
            budget_script.contains(needle),
            "mutation budget script lacks {needle}"
        );
    }
    let runner = fs::read_to_string(root().join("scripts/run-mutation-budget.sh"))
        .expect("read mutation runner");
    for needle in [
        "--file src/node.rs",
        "--file src/cursor.rs",
        "--file src/freelist.rs",
        "--timeout 120",
        "--output target/mutants",
        "--test-tool nextest",
        "scripts/mutation-budget.py",
        "--shard",
        "--no-budget",
    ] {
        assert!(runner.contains(needle), "mutation runner lacks {needle}");
    }
    let merger = root().join("scripts/merge-mutation-shards.py");
    assert!(
        merger.is_file(),
        "mutation shard merger is missing: scripts/merge-mutation-shards.py"
    );
    let merger = fs::read_to_string(&merger).expect("read merge-mutation-shards.py");
    for needle in ["--expected-shards", "outcomes.json", "mutants.json"] {
        assert!(
            merger.contains(needle),
            "mutation shard merger lacks {needle}"
        );
    }
    let schema = read_json(root().join("verify/evidence/schemas/mutation-evidence.schema.json"));
    assert_eq!(require_string(&schema, "title"), "Mutation budget evidence");
    let properties = schema
        .get("properties")
        .and_then(Value::as_object)
        .expect("mutation schema properties");
    let budget = properties
        .get("budget")
        .and_then(|value| value.get("properties"))
        .expect("mutation schema budget properties");
    assert_eq!(
        budget
            .get("named_ratio")
            .and_then(|value| value.get("const"))
            .and_then(Value::as_f64),
        Some(0.90)
    );
    assert_eq!(
        budget
            .get("overall_ratio")
            .and_then(|value| value.get("const"))
            .and_then(Value::as_f64),
        Some(0.85)
    );

    let ci = fs::read_to_string(root().join(".github/workflows/ci.yml")).expect("read CI");
    let mutation_start = ci.find("\n  mutation:\n").expect("mutation job start");
    let mutation_end = ci.find("\n  release-gate:\n").expect("mutation job end");
    let mutation_job = &ci[mutation_start..mutation_end];
    for needle in [
        "cargo install cargo-mutants --version 27.1.0 --locked",
        "run: scripts/run-mutation-budget.sh",
        "scripts/run-mutation-budget.sh --shard \"${{ matrix.shard }}\" --no-budget",
        "scripts/merge-mutation-shards.py --expected-shards 8",
        "python3 scripts/mutation-budget.py target/mutants/mutants.out",
        "shard: [\"0/8\", \"1/8\", \"2/8\", \"3/8\", \"4/8\", \"5/8\", \"6/8\", \"7/8\"]",
    ] {
        assert!(mutation_job.contains(needle), "mutation job lacks {needle}");
    }
    assert!(
        !mutation_job.contains("Baseline run is the first scheduled run"),
        "mutation job must enforce the budget instead of only summarizing it"
    );

    // CER-013: fuzz target inventory, the industrial contract table, and SC-024
    // must name the same ten targets.
    let mut targets = BTreeSet::new();
    for entry in fs::read_dir(root().join("fuzz/fuzz_targets")).expect("read fuzz targets") {
        let path = entry.expect("fuzz target entry").path();
        if path.extension().and_then(|extension| extension.to_str()) == Some("rs") {
            targets.insert(
                path.file_stem()
                    .and_then(|stem| stem.to_str())
                    .expect("fuzz target stem")
                    .to_owned(),
            );
        }
    }
    assert_eq!(
        targets.len(),
        10,
        "fuzz target inventory drifted: {targets:?}"
    );
    let contract = fs::read_to_string(
        root().join("docs/specs/001-bolt-foundation/contracts/industrial-verification.md"),
    )
    .expect("read industrial verification contract");
    let section = contract
        .split("## 5. Continuous dynamic, fuzz, and DST harnesses")
        .nth(1)
        .and_then(|text| text.split("## 6.").next())
        .expect("industrial verification section 5");
    let mut table_targets = BTreeSet::new();
    for line in section.lines() {
        let line = line.trim();
        if let Some(rest) = line.strip_prefix("| `") {
            if let Some(name) = rest.split('`').next() {
                table_targets.insert(name.to_owned());
            }
        }
    }
    assert_eq!(
        table_targets, targets,
        "industrial verification §5 table must match fuzz/fuzz_targets"
    );
    let spec = fs::read_to_string(root().join("docs/specs/001-bolt-foundation/spec.md"))
        .expect("read spec");
    let sc024 = spec
        .lines()
        .find(|line| line.contains("**SC-024**"))
        .expect("SC-024 line");
    assert!(sc024.contains("All 10"), "SC-024 must name ten targets");
    for target in &targets {
        assert!(
            sc024.contains(&format!("`{target}`")),
            "SC-024 does not name fuzz target {target}"
        );
    }
}

#[test]
fn fuzz_is_separate_workspace_wired_to_published_library() {
    let manifest_path = root().join("fuzz/Cargo.toml");
    let manifest = fs::read_to_string(&manifest_path).expect("read fuzz Cargo.toml");
    assert!(
        manifest.contains(r#"package = "boltdb-rs", path = "..""#),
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
    assert!(
        fuzz_script.contains("BOLTDB_FUZZ_MARKER_DIR")
            && fuzz_script.contains("oracle_checked")
            && fuzz_script.contains("FUZZ_EVIDENCE_PATH")
            && fuzz_script.contains("run_kind"),
        "fuzz runner must derive instrumentation from runtime markers and support weekly evidence"
    );
    assert!(
        root()
            .join("verify/evidence/fuzz/weekly-last-run.json")
            .is_file(),
        "weekly extended fuzz evidence must be committed"
    );
    let validate = fs::read_to_string(root().join("scripts/validate-verification.py"))
        .expect("read validator");
    assert!(
        validate.contains("--require-fuzz")
            && validate.contains("FUZZ_WEEKLY_MIN_RUN_LIMIT")
            && validate.contains("weekly-last-run.json"),
        "validator must support fail-closed fuzz and weekly evidence"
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
    let common = fs::read_to_string(root().join("verify/specs/BoltCommon.tla"))
        .expect("read BoltCommon.tla");
    let commit = fs::read_to_string(root().join("verify/specs/BoltCommit.tla"))
        .expect("read BoltCommit.tla");
    let commit_cfg = fs::read_to_string(root().join("verify/specs/BoltCommit.cfg"))
        .expect("read BoltCommit.cfg");
    let btree =
        fs::read_to_string(root().join("verify/specs/BoltBtree.tla")).expect("read BoltBtree.tla");
    let btree_cfg =
        fs::read_to_string(root().join("verify/specs/BoltBtree.cfg")).expect("read BoltBtree.cfg");
    let outcomes = read_json(root().join("verify/specs/outcomes.json"));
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
        "DataSyncLost",
        "Rollback",
        "Remap",
        "BatchQueue",
        "BatchCommit",
        "BatchRetry",
        "ReleasePending",
        "UseHandle",
        "CloseDB",
        "ReopenDB",
        "SelectionHighestValid",
        "PinWithSnapshot",
        "NoReuseOfPinned",
        "FixedLockOrder",
        "CloseRequiresIdle",
        "HandlePinned",
        "ClosedHandlesDisabled",
        "MetaNeverAheadOfData",
    ] {
        assert!(commit.contains(needle), "BoltCommit.tla lacks {needle}");
    }
    for needle in [
        "PutKey",
        "DeleteKey",
        "SplitNode",
        "MergeNodes",
        "RemoveEmptyNode",
        "CollapseRoot",
        "SpillNode",
        "PublishTree",
        "OrderedLeaves",
        "SeparatorIsFirstChild",
        "ReachableEqualsStaged",
        "NoPageZeroReference",
        "LiveFreeDisjoint",
        "FreedExactlyOnce",
        "MergedPairAdjacent",
    ] {
        assert!(btree.contains(needle), "BoltBtree.tla lacks {needle}");
    }
    assert!(common.contains("AllDefects"));
    assert!(
        !commit.contains("MetaParity"),
        "BoltCommit.tla must not require physical-slot parity"
    );
    for defect in [
        "SiblingByAccessOrder",
        "SurvivorNotRewritten",
        "PlaceholderSeparator",
        "PagesDroppedOnRemove",
        "FreeFromStaleSnapshot",
        "NoDataSync",
        "PinAfterSnapshot",
    ] {
        assert!(
            outcomes.to_string().contains(defect),
            "outcomes.json lacks defect {defect}"
        );
    }
    for erf in 1..=9 {
        assert!(
            outcomes.to_string().contains(&format!("ERF-{erf:03}")),
            "outcomes.json lacks ERF-{erf:03}"
        );
    }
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
    assert!(commit_cfg.contains("CONSTRAINT StateConstraint"));
    assert!(commit_cfg.contains("INVARIANTS"));
    assert!(commit.contains("Safety =="));
    assert!(commit_cfg.contains("MaxBatchCommits = 1"));
    assert!(commit_cfg.contains("MaxBatchRetries = 1"));
    assert!(commit_cfg.contains("MaxTxid = 3"));
    assert!(btree_cfg.contains("CONSTRAINT StateConstraint"));
    assert!(btree_cfg.contains("OrderedLeaves"));
    assert!(btree_cfg.contains("MaxTxid = 3"));
    assert!(btree_cfg.contains("Keys ="));
}

#[test]
fn release_build_disables_mapping_failure_env_hook() {
    let source = fs::read_to_string(root().join("src/db.rs")).unwrap();
    let lines = source.lines().collect::<Vec<_>>();
    for (index, line) in lines.iter().enumerate() {
        if !line.contains("BOLTDB_TEST_MAPPING_FAILURE") {
            continue;
        }
        let start = index.saturating_sub(12);
        let end = (index + 4).min(lines.len());
        let context = lines[start..end].join("\n");
        assert!(
            context.contains("#[cfg(any(test, debug_assertions))]"),
            "BOLTDB_TEST_MAPPING_FAILURE must be gated out of release builds:\n{context}"
        );
    }
}

#[test]
fn verify_dispatcher_rejects_trailing_arguments() {
    let script = root().join("scripts/verify.sh");
    let run = |args: &[&str]| {
        Command::new("bash")
            .arg(&script)
            .args(args)
            .current_dir(root())
            .output()
            .expect("run scripts/verify.sh")
    };

    let help = run(&["--help"]);
    assert!(help.status.success(), "--help must exit 0");
    assert!(
        String::from_utf8_lossy(&help.stdout).contains("usage: scripts/verify.sh"),
        "--help must print usage to stdout"
    );

    for args in [
        vec!["verus", "--help"],
        vec!["kani", "extra"],
        vec!["--help", "extra"],
    ] {
        let output = run(&args);
        assert_eq!(
            output.status.code(),
            Some(2),
            "{args:?} must be a usage error"
        );
        assert!(
            String::from_utf8_lossy(&output.stderr).contains("error: unexpected argument"),
            "{args:?} must report the unexpected argument on stderr"
        );
    }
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
        "clippy::indexing_slicing",
    ] {
        assert!(lib.contains(lint), "src/lib.rs lacks {lint}");
    }
    let script = fs::read_to_string(root().join("scripts/check-panic-allowlist.sh"))
        .expect("read panic allowlist script");
    for needle in [
        "PANIC-ALLOW",
        "assert(?:_eq|_ne)?!",
        "cfg",
        "stale",
        "INVARIANT(indexing)",
        "unwrap_re",
        "expect_re",
        "bail_macros_re",
    ] {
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
        "src/tx.rs:253",
        "src/db.rs:132",
        "src/db.rs:846",
        "src/db.rs:1420",
    ] {
        assert!(
            inventory.contains(site),
            "memory-safety inventory lacks {site}"
        );
    }
    for (path, line) in [
        ("src/tx.rs", 253usize),
        ("src/db.rs", 132),
        ("src/db.rs", 846),
        ("src/db.rs", 1420),
    ] {
        let source = fs::read_to_string(root().join(path)).expect("read memory-safety source");
        let actual = source
            .lines()
            .nth(line - 1)
            .expect("memory-safety site line");
        assert!(
            actual.contains("un\u{73}afe {"),
            "memory-safety site {path}:{line} does not carry the audited marker: {actual}"
        );
        let source_before = source.lines().take(line).collect::<Vec<_>>().join("\n");
        let enclosing = source_before
            .lines()
            .rev()
            .find(|source_line| {
                source_line.trim_start().starts_with("pub(crate) fn ")
                    || source_line.trim_start().starts_with("fn ")
            })
            .unwrap_or_default();
        let expected_fn = match (path, line) {
            ("src/tx.rs", 253) => "byte_alloc",
            ("src/db.rs", 132) => "slice_tx",
            ("src/db.rs", 846) => "new",
            ("src/db.rs", 1420) => "build_mapping",
            _ => "",
        };
        assert!(
            enclosing.contains(expected_fn),
            "memory-safety site {path}:{line} is not in expected function {expected_fn}: {enclosing}"
        );
    }
    let script = fs::read_to_string(root().join("scripts/check-allowlist.sh"))
        .expect("read memory-safety allowlist script");
    for needle in [
        "-ne 4",
        "try_pod_read_unaligned",
        "check_allowed_site src/tx.rs 253 byte_alloc",
        "check_allowed_site src/db.rs 132 slice_tx",
        "check_allowed_site src/db.rs 846 new",
        "check_allowed_site src/db.rs 1420 build_mapping",
    ] {
        assert!(
            script.contains(needle),
            "memory-safety allowlist lacks {needle}"
        );
    }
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
    let performance = read_json(root().join("verify/evidence/performance/last-run.json"));
    assert_eq!(
        performance
            .get("revision")
            .and_then(Value::as_str)
            .map(str::len),
        Some(40),
        "performance evidence must be bound to a 40-hex revision"
    );
    let measurements = performance
        .get("criterion_measurements")
        .and_then(Value::as_object)
        .expect("performance criterion_measurements");
    for case in [
        "point_get",
        "ordered_range_scan",
        "update_commit",
        "put_path_discard_logger",
        "remap_churn",
        "reader_writer_churn",
    ] {
        let row = measurements
            .get(case)
            .unwrap_or_else(|| panic!("performance evidence lacks Criterion case {case}"));
        assert!(
            row.get("mean_ns")
                .and_then(Value::as_f64)
                .is_some_and(|value| value > 0.0),
            "performance evidence lacks measured mean_ns for {case}"
        );
        assert!(
            row.get("baseline_mean_ns")
                .and_then(Value::as_f64)
                .is_some_and(|value| value > 0.0),
            "performance evidence lacks baseline_mean_ns for {case}"
        );
        assert_eq!(
            row.get("status").and_then(Value::as_str),
            Some("PASS"),
            "performance evidence Criterion case is not PASS: {case}"
        );
    }
    let allocation_counts = performance
        .get("allocation_counts")
        .expect("performance allocation_counts");
    for field in ["read_point_get_records", "scan_records", "commit_update"] {
        assert!(
            allocation_counts
                .get(field)
                .and_then(Value::as_u64)
                .is_some(),
            "performance evidence lacks numeric allocation count {field}"
        );
    }
    assert_eq!(
        allocation_counts
            .get("read_point_get_records")
            .and_then(Value::as_u64),
        Some(0),
        "mapped point reads must record zero allocations"
    );
    assert_eq!(
        allocation_counts
            .get("scan_records")
            .and_then(Value::as_u64),
        Some(0),
        "mapped scans must record zero allocations"
    );
    let lock_hold = performance
        .get("lock_hold_timings_ns")
        .expect("performance lock_hold_timings_ns");
    for field in ["read_begin", "scan", "commit"] {
        assert!(
            lock_hold
                .get(field)
                .and_then(Value::as_u64)
                .is_some_and(|value| value > 0),
            "performance evidence lacks positive lock-hold timing {field}"
        );
    }
    let manifest = fs::read_to_string(root().join("Cargo.toml")).expect("read Cargo.toml");
    assert!(
        !manifest.contains("[package.metadata.cargo-machete]"),
        "verified crates must be wired, not ignored by cargo-machete"
    );
    assert!(
        !manifest.contains("features = [\"derive\"]"),
        "bytemuck derives stay prohibited; only safe zeroing is wired"
    );
    for dependency in ["bytemuck =", "bytes =", "fnv ="] {
        assert!(
            manifest.contains(dependency),
            "missing actively wired verified crate: {dependency}"
        );
    }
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

#[test]
fn recovery_mutations_have_reachable_counterexample_contracts() {
    let matrix = read_json(root().join("verify/specs/outcomes.json"));
    for defect in [
        "CloneCommit",
        "CloneRollback",
        "EarlyPublish",
        "DoubleFinish",
        "LeavePending",
        "StaleCache",
        "RootOnlyPin",
        "StaleChild",
        "ZeroChild",
        "DeleteMoved",
        "PageTopLevel",
        "ReplaceFullBatch",
        "WrongRetryOwner",
    ] {
        assert!(
            matrix["runs"]
                .as_array()
                .unwrap()
                .iter()
                .any(|run| run["defects"] == serde_json::json!([defect])
                    && run["expect"] == "violation"
                    && run["invariant"].is_string()),
            "{defect}"
        );
    }
}

#[test]
fn discovery_and_cursor_models_have_clean_runs_and_named_counterexamples() {
    let matrix = read_json(root().join("verify/specs/outcomes.json"));
    let runs = matrix["runs"].as_array().unwrap();
    for (model, defect, invariant) in [
        ("BoltCommit", "PublishByParity", "AlternatePublication"),
        ("BoltBtree", "PublishByParity", "AlternatePublication"),
        ("BoltCompact", "ReadErrorAsEof", "Complete"),
        ("BoltOpen", "LeakOpenLock", "RetryEnabled"),
        ("BoltOpen", "DirtyRejectedWrite", "NoPartialInit"),
        ("BoltOpen", "PublishFailedOpen", "NoFailedHandle"),
        ("BoltGrowth", "NoSparePage", "Reserved"),
        ("BoltGrowth", "RoundChunk", "ChunkBound"),
        ("BoltBranch", "KeepRemovedPage", "PairedInodes"),
        ("BoltBranch", "CacheSibling", "OrderedRanges"),
        ("BoltBranch", "StaleSeparator", "ExactSeparators"),
        ("BoltBranch", "LeakOnlyChild", "AccountedPages"),
        ("BoltBranch", "RouteEqualLeft", "ExactRouting"),
        ("BoltRebalance", "SkipMovedSubtree", "InlineAfterDrain"),
        ("BoltRebalance", "ClampRebalance", "RawFillThreshold"),
        ("BoltSplit", "RetainSuffix", "LinearSlots"),
        ("BoltProbe", "SmallProbeLimit", "RecoverAvailable"),
        ("BoltProbe", "HeaderOnly", "FullSlots"),
        ("BoltProbe", "PreferLower", "NewestGeneration"),
        ("BoltProbe", "ExportByParity", "SnapshotOrder"),
        ("BoltCursor", "StopAtLeafEnd", "SeekLowerBound"),
        ("BoltCursor", "StopAtEmpty", "OrderedTraversal"),
        ("BoltFreelist", "ReloadPinned", "ReloadDisjoint"),
        ("BoltFreelist", "KeepEmptyCache", "CacheMembership"),
        ("BoltFreelist", "WrapReader", "ExactRelease"),
        ("BoltFreelist", "ReleaseAcrossReader", "ExactRelease"),
    ] {
        assert!(
            runs.iter().any(|r| r["model"] == model
                && r["defects"] == serde_json::json!([])
                && r["expect"] == "no_violation"),
            "missing clean {model}"
        );
        assert!(
            runs.iter().any(|r| r["model"] == model
                && r["defects"] == serde_json::json!([defect])
                && r["expect"] == "violation"
                && r["invariant"] == invariant),
            "{model} {defect}"
        );
        let cfg =
            std::fs::read_to_string(root().join(format!("verify/specs/{model}.cfg"))).unwrap();
        assert!(cfg.lines().any(|line| line.trim() == invariant));
    }
}

#[test]
fn formal_inventory_covers_every_tlc_configuration() {
    let ledger = read_json(root().join("verify/evidence/formal-coverage-ledger.json"));
    let matrix = read_json(root().join("verify/specs/outcomes.json"));
    let mut names = BTreeSet::new();
    for entry in fs::read_dir(root().join("verify/specs")).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().is_some_and(|ext| ext == "cfg") {
            names.insert(path.file_stem().unwrap().to_str().unwrap().to_owned());
        }
    }
    assert!(!names.is_empty());
    for (field, suffix) in [("models", "tla"), ("configs", "cfg")] {
        let paths = require_array(&ledger["tla_model"], field);
        assert_eq!(paths.len(), names.len(), "incomplete TLA+ {field}");
        for name in &names {
            let path = format!("verify/specs/{name}.{suffix}");
            assert!(
                paths.iter().any(|v| v == &path) && root().join(&path).is_file(),
                "{path}"
            );
        }
    }
    for name in names {
        let clean = matrix["runs"]
            .as_array()
            .unwrap()
            .iter()
            .filter(|r| {
                r["model"] == name
                    && r["defects"] == serde_json::json!([])
                    && r["expect"] == "no_violation"
            })
            .count();
        assert_eq!(clean, 1, "expected one clean run for {name}");
    }
}

#[test]
fn fuzz_validation_requires_weekly_history_and_current_digest_version() {
    let probe = r#"
import importlib.util, json, pathlib, tempfile
spec = importlib.util.spec_from_file_location("validator", "scripts/validate-verification.py")
module = importlib.util.module_from_spec(spec)
spec.loader.exec_module(module)
directory = pathlib.Path("verify/evidence/fuzz")
accepted = []
with tempfile.TemporaryDirectory() as tmp:
    path = pathlib.Path(tmp) / "marker.json"
    for weekly, version in [(True, None), (False, None), (False, 1)]:
        source = directory / ("weekly-last-run.json" if weekly else "last-run.json")
        document = json.loads(source.read_text())
        if weekly:
            document["revision"] = "0" * 40
        elif version is None:
            document.pop("digest_version", None)
        else:
            document["digest_version"] = version
        path.write_text(json.dumps(document))
        try:
            module._check_fuzz_document(path, "probe", False, weekly)
        except SystemExit as error:
            assert error.code == 1
        else:
            accepted.append((weekly, version))
assert not accepted, accepted
"#;
    let output = Command::new("python3")
        .current_dir(root())
        .args(["-c", probe])
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    assert!(errors.contains("recorded revision unavailable"), "{errors}");
    assert_eq!(
        errors.matches("requires digest_version 2").count(),
        2,
        "{errors}"
    );
}
