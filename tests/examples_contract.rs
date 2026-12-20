use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

const DIRECT_EXAMPLES: [&str; 10] = [
    "bucket_put",
    "bucket_delete",
    "bucket_for_each",
    "cursor",
    "cursor_reverse",
    "db_update",
    "db_view",
    "db_begin",
    "tx_rollback",
    "tx_copy_file",
];

const GROUPED_EXAMPLES: [&str; 4] = [
    "grouped_bucket_workflow",
    "grouped_cursor_workflow",
    "grouped_db_transaction_workflow",
    "grouped_tx_durability_workflow",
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

fn project_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).to_path_buf()
}

fn cargo_metadata() -> String {
    let output = Command::new(env!("CARGO"))
        .current_dir(project_root())
        .args(["metadata", "--no-deps", "--format-version", "1"])
        .output()
        .expect("cargo metadata");
    assert!(
        output.status.success(),
        "cargo metadata failed: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout).expect("UTF-8 cargo metadata")
}

fn metadata_has_package_name(document: &str, expected: &str) -> bool {
    document.contains(&format!("\"name\":\"{expected}\""))
}

fn metadata_has_target(document: &str, name: &str, kind: &str) -> bool {
    let mut cursor = 0;
    while let Some(found) = document[cursor..].find(&format!("\"name\":\"{name}\"")) {
        let start = cursor + found;
        let object_start = document[..start].rfind('{').unwrap_or(start);
        let object_end = document[object_start..]
            .find("},{")
            .map_or(document.len(), |relative| object_start + relative + 1);
        let object = &document[object_start..object_end];
        if object.contains(&format!("\"kind\":[\"{kind}\"")) {
            return true;
        }
        cursor = object_end.max(start + 1);
    }
    false
}

fn assert_example_contract(path: &Path, ledger_id: &str, reference: &str) {
    let source =
        fs::read_to_string(path).unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
    assert!(
        source.contains(&format!("Conversion ledger ID: {ledger_id}")),
        "{} must identify ledger row {ledger_id}",
        path.display()
    );
    assert!(
        source.contains(reference),
        "{} must identify reference {reference}",
        path.display()
    );
    assert!(
        source.contains("use boltdb::"),
        "{} must use the public boltdb import surface",
        path.display()
    );
    let forbidden_keyword = format!("uns{}afe", "");
    assert!(
        !source.contains(&forbidden_keyword),
        "{} must not contain {forbidden_keyword}",
        path.display()
    );
}

fn forbidden_import_token() -> String {
    format!("boltdb_{}rs", "")
}

fn collect_files_with_extension(dir: &Path, extension: &str, out: &mut Vec<PathBuf>) {
    if !dir.is_dir() {
        return;
    }
    let entries =
        fs::read_dir(dir).unwrap_or_else(|error| panic!("read {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("supported surface entry").path();
        if path.is_dir() {
            collect_files_with_extension(&path, extension, out);
        } else if path.extension().and_then(|extension| extension.to_str()) == Some(extension) {
            out.push(path);
        }
    }
}

fn supported_surface_audit_files(root: &Path) -> Vec<PathBuf> {
    let mut files = Vec::new();
    let readme = root.join("README.md");
    if readme.is_file() {
        files.push(readme);
    }
    let docs = root.join("docs");
    let specs = docs.join("specs");
    let mut markdown = Vec::new();
    collect_files_with_extension(&docs, "md", &mut markdown);
    files.extend(
        markdown
            .into_iter()
            .filter(|path| !path.starts_with(&specs)),
    );
    for dir in ["tests", "examples", "benches", "src"] {
        collect_files_with_extension(&root.join(dir), "rs", &mut files);
    }
    files.sort();
    files
}

fn forbidden_import_violations(root: &Path) -> Vec<(PathBuf, usize)> {
    let forbidden = forbidden_import_token();
    let mut violations = Vec::new();
    for path in supported_surface_audit_files(root) {
        let source = fs::read_to_string(&path)
            .unwrap_or_else(|error| panic!("read {}: {error}", path.display()));
        for (line_index, line) in source.lines().enumerate() {
            if line.contains(&forbidden) {
                violations.push((path.clone(), line_index + 1));
            }
        }
    }
    violations
}

fn write_surface_file(root: &Path, relative: &str, content: &str) {
    let path = root.join(relative);
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)
            .unwrap_or_else(|error| panic!("create {}: {error}", parent.display()));
    }
    fs::write(&path, content).unwrap_or_else(|error| panic!("write {}: {error}", path.display()));
}

#[test]
fn package_name_and_library_target_match_contract() {
    let metadata = cargo_metadata();
    assert!(
        metadata_has_package_name(&metadata, "boltdb-rs"),
        "Cargo package must remain boltdb-rs"
    );
    assert!(
        metadata_has_target(&metadata, "boltdb", "lib"),
        "public library target must be boltdb"
    );
    let forbidden_target = format!("boltdb_{}rs", "");
    assert!(
        !metadata_has_target(&metadata, &forbidden_target, "lib"),
        "{forbidden_target} must not remain a supported library target"
    );
}

#[test]
fn cargo_declares_exact_direct_and_grouped_examples() {
    let metadata = cargo_metadata();
    for name in DIRECT_EXAMPLES {
        assert!(
            metadata_has_target(&metadata, name, "example"),
            "missing direct example target {name}"
        );
    }
    for name in GROUPED_EXAMPLES {
        assert!(
            metadata_has_target(&metadata, name, "example"),
            "missing grouped example target {name}"
        );
    }
}

#[test]
fn example_files_have_direct_and_grouped_traceability() {
    let examples = project_root().join("examples");
    let direct_references = [
        "ExampleBucket_Put",
        "ExampleBucket_Delete",
        "ExampleBucket_ForEach",
        "ExampleCursor",
        "ExampleCursor_reverse",
        "ExampleDB_Update",
        "ExampleDB_View",
        "ExampleDB_Begin",
        "ExampleTx_Rollback",
        "ExampleTx_CopyFile",
    ];
    for ((name, reference), ledger_id) in DIRECT_EXAMPLES
        .iter()
        .zip(direct_references)
        .zip(DIRECT_LEDGER_IDS)
    {
        assert_example_contract(&examples.join(format!("{name}.rs")), ledger_id, reference);
    }
    assert_example_contract(
        &examples.join("grouped_bucket_workflow.rs"),
        "grouped-bucket-workflow",
        "ExampleBucket_Put",
    );
    assert_example_contract(
        &examples.join("grouped_cursor_workflow.rs"),
        "grouped-cursor-workflow",
        "ExampleCursor",
    );
    assert_example_contract(
        &examples.join("grouped_db_transaction_workflow.rs"),
        "grouped-db-transaction-workflow",
        "ExampleDB_Update",
    );
    assert_example_contract(
        &examples.join("grouped_tx_durability_workflow.rs"),
        "grouped-tx-durability-workflow",
        "ExampleTx_Rollback",
    );
}

#[test]
fn example_runner_names_every_required_target() {
    let script = fs::read_to_string(project_root().join("scripts/run-examples.sh"))
        .expect("scripts/run-examples.sh is required");
    assert!(
        script.contains("cargo run --example \"$target\""),
        "runner must execute each listed target through cargo"
    );
    for name in DIRECT_EXAMPLES.iter().chain(GROUPED_EXAMPLES.iter()) {
        assert!(script.contains(name), "runner must execute example {name}");
    }
}

#[test]
fn supported_surface_has_no_boltdb_import() {
    let violations = forbidden_import_violations(&project_root());
    assert!(
        violations.is_empty(),
        "supported surface contains prohibited import alias at {violations:?}"
    );
}

#[test]
fn supported_surface_audit_rejects_forbidden_import_alias_in_public_docs_and_nested_targets() {
    let token = forbidden_import_token();
    let fixture = tempfile::tempdir().expect("tempdir");
    write_surface_file(fixture.path(), "README.md", "use boltdb::DB;\n");
    write_surface_file(
        fixture.path(),
        "docs/migration.md",
        "use boltdb::Options;\n",
    );
    write_surface_file(fixture.path(), "docs/src/guide.md", "use boltdb::DB;\n");
    write_surface_file(
        fixture.path(),
        "docs/specs/internal.md",
        &format!("{token}::DB is documented as prohibited\n"),
    );
    write_surface_file(
        fixture.path(),
        "tests/common/helper.rs",
        "use boltdb::DB;\n",
    );
    write_surface_file(
        fixture.path(),
        "examples/nested/demo.rs",
        "use boltdb::DB;\n",
    );
    write_surface_file(
        fixture.path(),
        "benches/nested/bench.rs",
        "use boltdb::DB;\n",
    );
    write_surface_file(fixture.path(), "src/lib.rs", "//! use boltdb::DB;\n");
    assert!(
        forbidden_import_violations(fixture.path()).is_empty(),
        "safe fixture and internal docs must not report violations"
    );

    let cases = [
        ("README.md", format!("use {token}::DB;\n")),
        ("docs/migration.md", format!("use {token}::DB;\n")),
        ("docs/src/nested/guide.md", format!("{token}::Result\n")),
        ("tests/common/helper.rs", format!("use {token}::DB;\n")),
        ("tests/nested/deep/case.rs", format!("{token}::DB\n")),
        ("examples/nested/demo.rs", format!("{token}::Result\n")),
        ("benches/nested/bench.rs", format!("{token}::DB\n")),
        ("src/lib.rs", format!("//! use {token}::DB;\n")),
    ];
    for (relative, content) in cases {
        let violation_fixture = tempfile::tempdir().expect("tempdir");
        write_surface_file(violation_fixture.path(), relative, &content);
        let violations = forbidden_import_violations(violation_fixture.path());
        assert_eq!(
            violations,
            vec![(violation_fixture.path().join(relative), 1)],
            "expected a synthetic violation for {relative}"
        );
    }
}
