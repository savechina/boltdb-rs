//! Validation test for the hidden-state and transition inventory
//! (FR-047 / SC-021).
//!
//! Parses `docs/specs/001-bolt-foundation/hidden-state-inventory.md` and
//! enforces:
//! - All 12 required domains are present (HS-01 through HS-12).
//! - Every row ID is unique.
//! - Every required column is non-empty.
//! - Every row names at least one FR/API/file-format requirement.
//! - Every row names at least one existing executable/proof/TLA artifact path
//!   or named test/proof.
//! - No placeholder text (TODO, TBD, placeholder, etc.).

use std::fs;
use std::path::Path;

const INVENTORY_PATH: &str = "docs/specs/001-bolt-foundation/hidden-state-inventory.md";

/// Required domain IDs (HS-01 through HS-12).
const REQUIRED_DOMAINS: &[&str] = &[
    "HS-01", "HS-02", "HS-03", "HS-04", "HS-05", "HS-06", "HS-07", "HS-08", "HS-09", "HS-10",
    "HS-11", "HS-12",
];

/// Placeholder patterns that must not appear in any row.
const PLACEHOLDER_PATTERNS: &[&str] = &[
    "TODO",
    "TBD",
    "FIXME",
    "placeholder",
    "PLACEHOLDER",
    "insert here",
    "add later",
];

/// FR/API/file-format requirement patterns.
const REQUIREMENT_PATTERNS: &[&str] = &[
    "FR-002",
    "FR-003",
    "FR-004",
    "FR-005",
    "FR-011",
    "FR-019",
    "FR-022",
    "FR-031",
    "FR-032",
    "FR-033",
    "FR-037",
    "FR-038",
    "FR-039",
    "FR-040",
    "FR-041",
    "FR-043",
    "FR-044",
    "FR-045",
    "FR-047",
    "FR-048",
    "FR-049",
    "FR-057",
    "FR-062",
    "SC-021",
    "api-contract",
    "file-format",
];

/// Executable artifact patterns (test files, formal proofs, TLA+ specs, fuzz targets).
const ARTIFACT_PATTERNS: &[&str] = &[
    "tests/",
    "verify/formal/src/",
    "verify/formal/kani/",
    "verify/specs/",
    "fuzz/fuzz_targets/",
    "src/formal_pin.rs",
    "src/freelist.rs:",
    "src/common/meta.rs",
    "src/common/page.rs",
    "src/node.rs",
    "src/db.rs:",
    "src/tx.rs:",
    "BoltCommon.tla",
    "BoltCommit.tla",
    "BoltBtree.tla",
];

#[test]
fn hidden_state_inventory_exists() {
    let path = Path::new(INVENTORY_PATH);
    assert!(
        path.exists(),
        "hidden-state inventory not found at {INVENTORY_PATH}"
    );
}

#[test]
fn hidden_state_inventory_has_all_domains() {
    let content = fs::read_to_string(INVENTORY_PATH)
        .unwrap_or_else(|e| panic!("failed to read {INVENTORY_PATH}: {e}"));

    for domain in REQUIRED_DOMAINS {
        assert!(
            content.contains(domain),
            "missing required domain {domain} in hidden-state inventory"
        );
    }
}

#[test]
fn hidden_state_inventory_rows_are_valid() {
    let content = fs::read_to_string(INVENTORY_PATH)
        .unwrap_or_else(|e| panic!("failed to read {INVENTORY_PATH}: {e}"));

    let table_rows = extract_table_rows(&content);
    assert!(
        !table_rows.is_empty(),
        "no table rows found in hidden-state inventory"
    );

    resolve_verification_citations(Path::new(env!("CARGO_MANIFEST_DIR")), &content);
    resolve_owner_and_source_citations(Path::new(env!("CARGO_MANIFEST_DIR")), &content);
    let mut seen_ids = std::collections::HashSet::new();

    for (row_idx, row) in table_rows.iter().enumerate() {
        let cells = parse_table_row(row);
        assert!(
            cells.len() >= 9,
            "row {row_idx} has {} columns, expected at least 9: {:?}",
            cells.len(),
            row
        );

        let id = cells[0].trim();
        let domain = cells[1].trim();
        let owner = cells[2].trim();
        let transitions = cells[3].trim();
        let invariants = cells[4].trim();
        let observable = cells[5].trim();
        let compatibility = cells[6].trim();
        let verification = cells[7].trim();
        let source_refs = cells[8].trim();

        // Check unique ID
        assert!(!id.is_empty(), "row {row_idx} has empty ID");
        assert!(seen_ids.insert(id.to_string()), "duplicate row ID: {id}");

        // Check all required columns are non-empty
        assert!(!domain.is_empty(), "row {id} has empty domain");
        assert!(!owner.is_empty(), "row {id} has empty owner");
        assert!(!transitions.is_empty(), "row {id} has empty transitions");
        assert!(!invariants.is_empty(), "row {id} has empty invariants");
        assert!(
            !observable.is_empty(),
            "row {id} has empty observable effect"
        );
        assert!(
            !compatibility.is_empty(),
            "row {id} has empty compatibility boundary"
        );
        assert!(
            !verification.is_empty(),
            "row {id} has empty verification artifact"
        );
        assert!(!source_refs.is_empty(), "row {id} has empty source refs");

        // Check for placeholder text
        for cell in &[
            id,
            domain,
            owner,
            transitions,
            invariants,
            observable,
            compatibility,
            verification,
            source_refs,
        ] {
            for pattern in PLACEHOLDER_PATTERNS {
                assert!(
                    !cell.contains(pattern),
                    "row {id} contains placeholder text '{pattern}' in cell: {cell}"
                );
            }
        }

        // Check at least one FR/API/file-format requirement
        let row_text = row.to_lowercase();
        let has_requirement = REQUIREMENT_PATTERNS
            .iter()
            .any(|pat| row_text.contains(&pat.to_lowercase()));
        assert!(
            has_requirement,
            "row {id} does not name any FR/API/file-format requirement"
        );

        // Check at least one executable/proof/TLA artifact
        let has_artifact = ARTIFACT_PATTERNS
            .iter()
            .any(|pat| row_text.contains(&pat.to_lowercase()));
        assert!(
            has_artifact,
            "row {id} does not name any existing executable/proof/TLA artifact"
        );
    }
}

fn collect_identifiers(
    root: &Path,
) -> (
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
    std::collections::BTreeSet<String>,
) {
    fn walk_rs(dir: &Path, out: &mut std::collections::BTreeSet<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk_rs(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                if let Ok(text) = fs::read_to_string(&path) {
                    for line in text.lines() {
                        let mut rest = line.trim_start();
                        if rest.starts_with("pub(crate) ") {
                            rest = &rest[11..];
                        }
                        if rest.starts_with("pub ") {
                            rest = &rest[4..];
                        }
                        if rest.starts_with("async ") {
                            rest = &rest[6..];
                        }
                        if let Some(after) = rest.strip_prefix("fn ") {
                            let name: String = after
                                .chars()
                                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                                .collect();
                            if !name.is_empty() {
                                out.insert(name);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut fns = std::collections::BTreeSet::new();
    walk_rs(&root.join("tests"), &mut fns);
    walk_rs(&root.join("src"), &mut fns);
    let mut tla = std::collections::BTreeSet::new();
    if let Ok(entries) = fs::read_dir(root.join("verify/specs")) {
        for entry in entries.flatten() {
            let path = entry.path();
            if path.extension().and_then(|e| e.to_str()) == Some("tla") {
                if let Ok(text) = fs::read_to_string(&path) {
                    for line in text.lines() {
                        let line = line.trim();
                        if line.starts_with("----")
                            || line.starts_with("====")
                            || line.starts_with("\\*")
                        {
                            continue;
                        }
                        if let Some(head) = line.split("==").next() {
                            let name: String = head
                                .trim()
                                .chars()
                                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                                .collect();
                            if !name.is_empty() && !name.contains(' ') {
                                tla.insert(name);
                            }
                        }
                    }
                }
            }
        }
    }
    let mut kani = std::collections::BTreeSet::new();
    if let Ok(text) = fs::read_to_string(root.join("verify/formal/kani/harnesses.json")) {
        if let Ok(value) = serde_json::from_str::<serde_json::Value>(&text) {
            if let Some(rows) = value.get("harnesses").and_then(|v| v.as_array()) {
                for row in rows {
                    if let Some(proofs) = row.get("proofs").and_then(|v| v.as_array()) {
                        for proof in proofs {
                            if let Some(name) = proof.as_str() {
                                kani.insert(name.to_string());
                            }
                        }
                    }
                }
            }
        }
    }
    (fns, tla, kani)
}

fn resolve_verification_citations(root: &Path, content: &str) {
    let (fns, tla, kani) = collect_identifiers(root);
    let generic = [
        "NodeId",
        "RawBucket",
        "TxClosed",
        "Error",
        "Invalid",
        "FR",
        "SC",
        "TLA",
        "Kani",
        "Verus",
        "Bolt",
        "Node",
        "Meta",
        "Freelist",
        "RawTx",
        "RawDB",
        "MappingSnapshot",
        "TxPending",
        "FreelistSnapshot",
        "Inode",
        "InBucket",
        "OwnedPage",
        "PageBuf",
        "SharedBytes",
    ];
    for (row_idx, row) in extract_table_rows(content).iter().enumerate() {
        let cells = parse_table_row(row);
        if cells.len() < 9 {
            continue;
        }
        let field = cells[7];
        let mut parts = field.split('`');
        while let Some(_) = parts.next() {
            let Some(span) = parts.next() else {
                break;
            };
            let span = span.trim();
            if span.is_empty() {
                continue;
            }
            if let Some((left, right)) = span.split_once(':') {
                if left.contains('/') {
                    assert!(
                        root.join(left).is_file(),
                        "row {row_idx} cites missing artifact file {left}"
                    );
                    let ident = right
                        .trim()
                        .trim_end_matches("()")
                        .split('(')
                        .next()
                        .unwrap_or("")
                        .trim();
                    if !ident.is_empty() && !generic.contains(&ident) {
                        assert!(
                            fns.contains(ident) || tla.contains(ident) || kani.contains(ident),
                            "row {row_idx} cites unresolved symbol {ident} from {span}"
                        );
                    }
                    continue;
                }
            }
            if span.contains('/') && !span.contains(' ') {
                let path = span.trim_end_matches("()");
                if path.ends_with(".rs") || path.ends_with(".tla") || path.ends_with(".cfg") {
                    assert!(
                        root.join(path).is_file(),
                        "row {row_idx} cites missing file {path}"
                    );
                }
                continue;
            }
            if span.contains("::") && !span.contains('{') {
                let ident = span
                    .rsplit("::")
                    .next()
                    .unwrap_or("")
                    .trim_end_matches("()")
                    .trim();
                if !ident.is_empty() && !generic.contains(&ident) {
                    assert!(
                        fns.contains(ident) || tla.contains(ident) || kani.contains(ident),
                        "row {row_idx} cites unresolved symbol {span}"
                    );
                }
                continue;
            }
            if span.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
                let ident = span.trim_end_matches("()");
                if ident.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && ident.len() > 3
                    && !generic.contains(&ident)
                {
                    assert!(
                        tla.contains(ident) || kani.contains(ident) || fns.contains(ident),
                        "row {row_idx} cites unresolved identifier {ident}"
                    );
                }
            }
        }
    }
    for stale in [
        "MetaParity",
        "CurIsMax",
        "NodeArena::adopt",
        "live_handle_adopt_releases_child",
        "TxState",
    ] {
        assert!(
            !content.contains(stale),
            "hidden-state inventory cites stale symbol {stale}"
        );
    }
}

fn collect_source_names(root: &Path) -> std::collections::BTreeSet<String> {
    fn walk(dir: &Path, out: &mut std::collections::BTreeSet<String>) {
        let Ok(entries) = fs::read_dir(dir) else {
            return;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                walk(&path, out);
            } else if path.extension().and_then(|e| e.to_str()) == Some("rs") {
                let Ok(text) = fs::read_to_string(&path) else {
                    continue;
                };
                for line in text.lines() {
                    let trimmed = line.trim_start();
                    let rest = trimmed
                        .strip_prefix("pub(crate) ")
                        .or_else(|| trimmed.strip_prefix("pub "))
                        .unwrap_or(trimmed);
                    let rest = rest.strip_prefix("async ").unwrap_or(rest);
                    for keyword in [
                        "fn ", "struct ", "enum ", "trait ", "type ", "const ", "static ", "mod ",
                        "union ",
                    ] {
                        if let Some(after) = rest.strip_prefix(keyword) {
                            let name: String = after
                                .chars()
                                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                                .collect();
                            if !name.is_empty() {
                                out.insert(name);
                            }
                        }
                    }
                    let field = trimmed
                        .strip_prefix("pub(crate) ")
                        .or_else(|| trimmed.strip_prefix("pub "))
                        .unwrap_or(trimmed);
                    if let Some(colon) = field.find(':') {
                        let head = field[..colon].trim();
                        if !head.is_empty()
                            && head.chars().all(|c| c.is_ascii_alphanumeric() || c == '_')
                            && !head.chars().next().is_some_and(|c| c.is_ascii_digit())
                        {
                            out.insert(head.to_string());
                        }
                    }
                }
            }
        }
    }
    let mut names = std::collections::BTreeSet::new();
    walk(&root.join("src"), &mut names);
    names
}

fn backtick_spans(text: &str) -> Vec<&str> {
    let mut spans = Vec::new();
    let mut parts = text.split('`');
    let _ = parts.next();
    while let Some(span) = parts.next() {
        spans.push(span.trim());
        let _ = parts.next();
    }
    spans
}

fn identifier_tokens(text: &str) -> Vec<&str> {
    text.split(|c: char| !(c.is_ascii_alphanumeric() || c == '_'))
        .filter(|token| !token.is_empty())
        .collect()
}

fn resolve_owner_and_source_citations(root: &Path, content: &str) {
    let source_names = collect_source_names(root);
    for row in extract_table_rows(content).iter() {
        let cells = parse_table_row(row);
        if cells.len() < 9 {
            continue;
        }
        let id = cells[0].trim();
        for span in backtick_spans(cells[2]) {
            if span.is_empty() {
                continue;
            }
            if span.starts_with("src/") {
                assert!(
                    root.join(span).is_file(),
                    "row {id} owner cites missing source path {span}"
                );
                continue;
            }
            for token in identifier_tokens(span) {
                assert!(
                    source_names.contains(token),
                    "row {id} owner cites nonexistent source symbol {token} from `{span}`"
                );
            }
        }
        for span in backtick_spans(cells[8]) {
            if span.is_empty() || !span.starts_with("src/") {
                continue;
            }
            if let Some((path, symbols)) = span.split_once(':') {
                assert!(
                    root.join(path).is_file(),
                    "row {id} source ref cites missing file {path}"
                );
                for token in identifier_tokens(symbols) {
                    assert!(
                        source_names.contains(token),
                        "row {id} source ref cites nonexistent source symbol {token} from `{span}`"
                    );
                }
            } else {
                assert!(
                    root.join(span).is_file(),
                    "row {id} source ref cites missing file {span}"
                );
            }
        }
    }
}

/// Extract table rows from markdown content (lines starting with `|`).
fn extract_table_rows(content: &str) -> Vec<&str> {
    content
        .lines()
        .filter(|line| {
            let trimmed = line.trim();
            trimmed.starts_with('|')
                && !trimmed.contains("---")
                && !trimmed.contains("ID")
                && !trimmed.contains("Domain")
        })
        .collect()
}

/// Parse a markdown table row into cells.
fn parse_table_row(row: &str) -> Vec<&str> {
    row.split('|')
        .map(|s| s.trim())
        .filter(|s| !s.is_empty())
        .collect()
}
