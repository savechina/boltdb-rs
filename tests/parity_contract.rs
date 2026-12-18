use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

const MATRIX: &str = include_str!("../docs/specs/001-bolt-foundation/parity-matrix.md");
const LEDGER: &str = include_str!("../verify/evidence/conversion-ledger.json");

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
}

fn internal_path(file: &str) -> String {
    match file {
        "bucket.rs" => "src/bucket.rs".to_string(),
        "db.rs" => "src/db.rs".to_string(),
        "tx.rs" => "src/tx.rs".to_string(),
        "cursor.rs" => "src/cursor.rs".to_string(),
        "freelist.rs" => "src/freelist.rs".to_string(),
        "node.rs" => "src/node.rs".to_string(),
        "meta.rs" => "src/common/meta.rs".to_string(),
        "page.rs" => "src/common/page.rs".to_string(),
        other => format!("tests/{other}"),
    }
}

fn parse_target(token: &str) -> Option<(String, String)> {
    let (path, symbol) = token.split_once(':')?;
    if symbol.is_empty() || symbol.contains(char::is_whitespace) {
        return None;
    }
    if path.starts_with("src/")
        || path.starts_with("tests/")
        || path.starts_with("examples/")
        || path.starts_with("benches/")
    {
        return Some((path.to_string(), symbol.to_string()));
    }
    if !path.contains('/') && path.ends_with(".rs") {
        return Some((internal_path(path), symbol.to_string()));
    }
    None
}

fn validate_mapping(row: usize, mapping: &str) -> Result<(), String> {
    let mut targets = 0usize;
    for raw in mapping.split(';') {
        let token = raw.trim();
        let Some((path, symbol)) = parse_target(token) else {
            continue;
        };
        targets += 1;
        let full = root().join(&path);
        if !full.is_file() {
            return Err(format!(
                "row {row} target {token} names missing file {path}"
            ));
        }
        let source = std::fs::read_to_string(&full)
            .map_err(|error| format!("row {row} read {path}: {error}"))?;
        let present = source.contains(&format!("fn {symbol}"))
            || source.contains(&format!("\"{symbol}\""))
            || source.contains(&format!("::{symbol}"));
        if !present {
            return Err(format!(
                "row {row} target {token} symbol {symbol} is missing in {path}"
            ));
        }
    }
    if targets == 0 {
        return Err(format!(
            "row {row} mapping cites no path:symbol artifact: {mapping}"
        ));
    }
    Ok(())
}

fn parse_matrix() -> Result<Vec<(usize, String, String, String)>, String> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for line in MATRIX.lines() {
        if !line.starts_with("| ") {
            continue;
        }
        let cells: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if cells.len() != 6 || !cells[0].chars().all(|character| character.is_ascii_digit()) {
            continue;
        }
        let number: usize = cells[0]
            .parse()
            .map_err(|error| format!("invalid row number {}: {error}", cells[0]))?;
        if !seen.insert(number) {
            return Err(format!("duplicate parity row {number}"));
        }
        rows.push((
            number,
            cells[1].to_string(),
            cells[4].to_string(),
            cells[5].to_string(),
        ));
    }
    Ok(rows)
}

#[test]
fn parity_matrix_has_282_mapped_rows_and_zero_excluded() {
    let rows = parse_matrix().expect("parse parity matrix");
    assert_eq!(rows.len(), 282);
    assert_eq!(rows.first().map(|row| row.0), Some(1));
    assert_eq!(rows.last().map(|row| row.0), Some(282));
    for (number, entry, decision, mapping) in &rows {
        assert!(
            !decision.starts_with("Excluded"),
            "row {number} {entry} remains excluded: {decision}"
        );
        assert!(
            !decision.contains("Port planned"),
            "row {number} {entry} is still planned: {decision}"
        );
        validate_mapping(*number, mapping).unwrap_or_else(|error| panic!("{error}"));
    }
    assert!(MATRIX.contains("**282** unique entry points"));
    assert!(MATRIX.contains("282 mapped / 0 excluded"));
    assert!(!MATRIX.contains("Port planned — Phase 44"));
    assert!(MATRIX.contains("all **282** rows cite existing executable evidence"));
}

#[test]
fn parity_matrix_contract_rejects_bad_rows() {
    let rows = parse_matrix().expect("parse parity matrix");
    let bad = rows.iter().find(|row| row.0 == 54).expect("row 54 exists");
    assert!(
        validate_mapping(bad.0, "examples/bbolt.rs:no_such_symbol").is_err(),
        "missing symbol must fail"
    );
    assert!(
        validate_mapping(bad.0, "prose only without a mapping").is_err(),
        "missing artifact must fail"
    );
}

#[test]
fn conversion_ledger_has_282_reference_rows_and_no_excluded() {
    let ledger: serde_json::Value = serde_json::from_str(LEDGER).expect("parse conversion ledger");
    let rows = ledger
        .get("rows")
        .and_then(serde_json::Value::as_array)
        .expect("ledger rows");
    assert_eq!(rows.len(), 299);
    let mut reference = 0usize;
    let mut kinds: BTreeMap<String, usize> = BTreeMap::new();
    for row in rows {
        let coverage = row
            .get("coverage")
            .and_then(serde_json::Value::as_str)
            .unwrap_or("");
        assert_ne!(coverage, "excluded");
        if row
            .get("reference")
            .and_then(|reference| reference.get("parity_row"))
            .is_some_and(|row_number| !row_number.is_null())
        {
            reference += 1;
        }
        if let Some(kind) = row.get("kind").and_then(serde_json::Value::as_str) {
            if kind != "workflow" && kind != "module-boundary" {
                *kinds.entry(kind.to_string()).or_default() += 1;
            }
        }
    }
    assert_eq!(reference, 282);
    assert!(!rows.iter().any(|row| {
        row.get("verification")
            .and_then(|verification| verification.get("latest"))
            .and_then(serde_json::Value::as_str)
            == Some("excluded")
    }));
    assert_eq!(kinds.values().sum::<usize>(), 282);
}
