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
    "Bolt.tla",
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
