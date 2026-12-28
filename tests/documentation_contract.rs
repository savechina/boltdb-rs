//! Documentation-comment coverage contract tests (FR-063/SC-033).
//!
//! Synthetic roots prove scanner behavior while the repository audit guards
//! the live production source against missing required rustdoc.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Output};

fn repository_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn script_path() -> PathBuf {
    repository_root().join("scripts/check-doc-comments.sh")
}

fn run_audit(root: &Path) -> Output {
    Command::new("bash")
        .arg(script_path())
        .arg("--root")
        .arg(root)
        .output()
        .expect("run documentation-comment audit")
}

fn write_fixture(root: &Path, files: &[(&str, &str)]) {
    fs::create_dir_all(root.join("src")).expect("create fixture src directory");
    for (relative, contents) in files {
        let path = root.join(relative);
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).expect("create fixture parent directory");
        }
        fs::write(path, contents).expect("write fixture source");
    }
}

fn fixture_audit(files: &[(&str, &str)]) -> Output {
    let temp = tempfile::tempdir().expect("create fixture root");
    write_fixture(temp.path(), files);
    run_audit(temp.path())
}

fn stderr(output: &Output) -> String {
    String::from_utf8_lossy(&output.stderr).into_owned()
}

fn stdout(output: &Output) -> String {
    String::from_utf8_lossy(&output.stdout).into_owned()
}

#[test]
fn documented_exported_items_and_structs_pass() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::{Mode, Thing, LIMIT};\n"),
        (
            "src/api.rs",
            r#"
/// A public thing.
pub struct Thing {
    /// The stored value.
    pub value: u32,
    /// Private field documentation is required too.
    unused: bool,
}

impl Thing {
    /// Construct a thing.
    pub fn new(value: u32) -> Self {
        Self { value, unused: false }
    }
}

/// Public mode selector.
pub enum Mode {
    /// First mode.
    A,
}

/// Public limit.
pub const LIMIT: usize = 1;

/// Private helper struct documentation.
struct Internal {
    /// Private field documentation.
    count: usize,
}
"#,
        ),
    ]);

    assert!(
        output.status.success(),
        "documented fixture should pass: {}",
        stderr(&output)
    );
    assert!(
        stdout(&output).contains("documentation comments ok:"),
        "success output should name the audit result: {}",
        stdout(&output)
    );
    assert!(
        stdout(&output).contains("required item(s) audited"),
        "success output should include the audited-item summary: {}",
        stdout(&output)
    );
    assert!(
        stderr(&output).is_empty(),
        "success should not emit diagnostics"
    );
}

#[test]
fn missing_public_method_fails() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::Thing;\n"),
        (
            "src/api.rs",
            r#"
/// A public thing.
pub struct Thing {
    /// The stored value.
    value: u32,
}

impl Thing {
    pub fn undocumented(&self) -> u32 {
        self.value
    }
}
"#,
        ),
    ]);

    assert!(!output.status.success());
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("missing documentation for method undocumented"),
        "missing public method must be reported: {diagnostics}"
    );
    assert!(
        diagnostics.contains("src/api.rs:"),
        "diagnostic must use path:line form: {diagnostics}"
    );
}

#[test]
fn missing_enum_variant_fails() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::Mode;\n"),
        (
            "src/api.rs",
            r#"
/// Public mode selector.
pub enum Mode {
    /// Documented variant.
    Documented,
    Missing,
}
"#,
        ),
    ]);

    assert!(!output.status.success());
    let diagnostics = stderr(&output);
    assert!(
        diagnostics.contains("missing documentation for variant Missing"),
        "missing enum variant must be reported: {diagnostics}"
    );
}

#[test]
fn missing_private_and_pub_crate_fields_fail() {
    let output = fixture_audit(&[
        ("src/lib.rs", ""),
        (
            "src/api.rs",
            r#"
/// Internal state.
struct Internal {
    private_field: usize,
    pub(crate) crate_field: usize,
}

/// Tuple wrapper.
pub struct Wrapper(pub(crate) usize);
"#,
        ),
    ]);

    assert!(!output.status.success());
    let diagnostics = stderr(&output);
    for expected in [
        "missing documentation for field private_field",
        "missing documentation for field crate_field",
        "missing documentation for field 0",
    ] {
        assert!(
            diagnostics.contains(expected),
            "expected diagnostic `{expected}` in: {diagnostics}"
        );
    }
}

#[test]
fn ordinary_empty_and_hidden_docs_fail() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::{Mode, Thing, LIMIT};\n"),
        (
            "src/api.rs",
            r#"
// Ordinary comments do not count.
pub struct Thing {
    // Ordinary field comment.
    value: u32,
}

///
/// Public mode selector.
pub enum Mode {
    /** */
    EmptyBlock,
    #[doc = ""]
    EmptyAttribute,
    #[doc(hidden)]
    Hidden,
}

/// Public limit.
pub const LIMIT: usize = 1;
"#,
        ),
    ]);

    assert!(!output.status.success());
    let diagnostics = stderr(&output);
    for expected in [
        "missing documentation for struct Thing",
        "missing documentation for field value",
        "missing documentation for variant EmptyBlock",
        "missing documentation for variant EmptyAttribute",
        "missing documentation for variant Hidden",
    ] {
        assert!(
            diagnostics.contains(expected),
            "expected diagnostic `{expected}` in: {diagnostics}"
        );
    }
}

#[test]
fn doc_attribute_and_block_docs_pass() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::Thing;\n"),
        (
            "src/api.rs",
            r#"
#[derive(Debug)]
#[doc = "Thing documentation in an attribute."]
pub struct Thing {
    /** Block documentation for a public field. */
    pub value: u32,
    #[doc = "Attribute documentation for a private field."]
    hidden: bool,
}
"#,
        ),
    ]);

    assert!(
        output.status.success(),
        "accepted doc attribute and block forms should pass: {}",
        stderr(&output)
    );
}

#[test]
fn cfg_test_and_excluded_files_are_ignored() {
    let output = fixture_audit(&[
        ("src/lib.rs", "pub use api::Thing;\n"),
        (
            "src/api.rs",
            r#"
/// A public thing.
pub struct Thing {
    /// The stored value.
    pub value: u32,
    /// Test-only seam.
    #[cfg(test)]
    hidden: u32,
}

#[cfg(test)]
mod tests {
    struct NotDocumented {
        field: u32,
    }

    impl super::Thing {
        pub fn test_only_method(&self) {}
    }
}

#[cfg(test)]
struct AlsoIgnored {
    x: u32,
}
"#,
        ),
        (
            "src/testing.rs",
            "pub(crate) struct TestDb { field: u32 }\n",
        ),
        ("src/formal_pin.rs", "struct FormalPin { field: u32 }\n"),
    ]);

    assert!(
        output.status.success(),
        "#[cfg(test)] items and excluded files must be ignored: {}",
        stderr(&output)
    );
}

#[test]
fn repository_sources_satisfy_documentation_audit() {
    // cargo-gamma instruments a scratch workspace whose rewritten source is
    // not the production checkout; source audits belong to checkout gates.
    if std::env::var_os("CARGO_GAMMA").is_some() {
        return;
    }
    let output = run_audit(&repository_root());
    assert!(
        output.status.success(),
        "repository documentation audit failed: {}",
        stderr(&output)
    );
    assert!(
        stderr(&output).is_empty(),
        "repository audit should have zero diagnostics: {}",
        stderr(&output)
    );
    assert!(
        stdout(&output).contains("documentation comments ok:"),
        "repository audit should report success: {}",
        stdout(&output)
    );
    assert!(
        stdout(&output).contains("required item(s) audited"),
        "repository audit should report the audited-item summary: {}",
        stdout(&output)
    );
}

#[test]
fn bitflags_struct_needs_only_type_level_docs() {
    let missing = fixture_audit(&[
        ("src/lib.rs", "pub use flags::PageFlags;\n"),
        (
            "src/flags.rs",
            r#"
bitflags::bitflags! {
    #[derive(Debug)]
    pub struct PageFlags: u16 {
        const BRANCH_PAGE = 0x01;
    }
}
"#,
        ),
    ]);
    assert!(!missing.status.success());
    let diagnostics = stderr(&missing);
    assert!(
        diagnostics.contains("missing documentation for struct PageFlags"),
        "missing bitflags type doc must be reported: {diagnostics}"
    );
    assert!(
        !diagnostics.contains("field bits"),
        "generated bitflags fields must not be required: {diagnostics}"
    );

    let documented = fixture_audit(&[
        ("src/lib.rs", "pub use flags::PageFlags;\n"),
        (
            "src/flags.rs",
            r#"
bitflags::bitflags! {
    /// Page type flags.
    #[derive(Debug)]
    pub struct PageFlags: u16 {
        const BRANCH_PAGE = 0x01;
    }
}
"#,
        ),
    ]);
    assert!(
        documented.status.success(),
        "documented bitflags struct should pass: {}",
        stderr(&documented)
    );
}

#[test]
fn public_module_members_require_documentation() {
    let output = fixture_audit(&[
        ("src/lib.rs", "/// Public API module.\npub mod api;\n"),
        (
            "src/api.rs",
            r#"
//! Public API module internals.

/// A documented public type.
pub struct Thing;

impl Thing {
    /// Documented method.
    pub fn documented(&self) {}

    pub fn missing_method(&self) {}
}

pub fn missing_function() {}

pub mod nested {
    pub fn missing_nested() {}
}
"#,
        ),
    ]);

    assert!(
        !output.status.success(),
        "missing documentation in public module members must fail"
    );
    let diagnostics = stderr(&output);
    for expected in [
        "missing documentation for method missing_method",
        "missing documentation for function missing_function",
        "missing documentation for function missing_nested",
    ] {
        assert!(
            diagnostics.contains(expected),
            "expected diagnostic `{expected}` in: {diagnostics}"
        );
    }
}

#[test]
fn cfg_split_reexported_module_constants_require_documentation() {
    let missing = fixture_audit(&[
        ("src/lib.rs", "pub use api::open_flags;\n"),
        (
            "src/api.rs",
            r#"
/// Go-style open flags.
pub mod open_flags {
    /// Read-only flag.
    pub const O_RDONLY: i32 = 0;
    #[cfg(unix)]
    pub const O_CREAT: i32 = 0x200;
    #[cfg(not(unix))]
    pub const O_CREAT: i32 = 0o100;
}
"#,
        ),
    ]);
    assert!(
        !missing.status.success(),
        "undocumented cfg-split re-exported module constants must fail"
    );
    let diagnostics = stderr(&missing);
    assert!(
        diagnostics.contains("missing documentation for constant O_CREAT"),
        "expected missing constant diagnostic: {diagnostics}"
    );

    let documented = fixture_audit(&[
        ("src/lib.rs", "pub use api::open_flags;\n"),
        (
            "src/api.rs",
            r#"
/// Go-style open flags.
pub mod open_flags {
    /// Read-only flag.
    pub const O_RDONLY: i32 = 0;
    /// Unix create flag.
    #[cfg(unix)]
    pub const O_CREAT: i32 = 0x200;
    /// Portable create flag.
    #[cfg(not(unix))]
    pub const O_CREAT: i32 = 0o100;
}
"#,
        ),
    ]);
    assert!(
        documented.status.success(),
        "documented cfg-split module constants should pass: {}",
        stderr(&documented)
    );
}

#[test]
fn public_module_declaration_requires_outer_or_inner_doc() {
    let missing = fixture_audit(&[
        ("src/lib.rs", "pub mod api;\n"),
        ("src/api.rs", "/// Member docs.\npub fn documented() {}\n"),
    ]);
    assert!(
        !missing.status.success(),
        "a public module without outer or inner docs must fail"
    );
    assert!(
        stderr(&missing).contains("missing documentation for module api"),
        "expected module diagnostic: {}",
        stderr(&missing)
    );

    let documented = fixture_audit(&[
        ("src/lib.rs", "/// Module docs.\npub mod api;\n"),
        ("src/api.rs", "/// Member docs.\npub fn documented() {}\n"),
    ]);
    assert!(
        documented.status.success(),
        "outer module docs should pass: {}",
        stderr(&documented)
    );

    let inner = fixture_audit(&[
        ("src/lib.rs", "pub mod api;\n"),
        (
            "src/api.rs",
            "//! Module docs live inside the file.\n/// Member docs.\npub fn documented() {}\n",
        ),
    ]);
    assert!(
        inner.status.success(),
        "inner module docs should pass: {}",
        stderr(&inner)
    );
}
