mod common;

use common::assert_external_compile_fails;
use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

const LEDGER: &str =
    include_str!("../docs/specs/001-bolt-foundation/contracts/reference-symbols.md");
const CONTRACT: &str = include_str!("../docs/specs/001-bolt-foundation/api-contract.md");
const PINNED_REVISION: &str = "0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb";
const EXPECTED_ROWS: usize = 241;
const EXPECTED_PROVIDED: usize = 209;
const EXPECTED_EXCLUDED: usize = 32;

#[derive(Debug, Clone)]
struct LedgerRow {
    symbol: String,
    kind: String,
    class: String,
    form: String,
}

fn parse_rows(text: &str) -> Result<Vec<LedgerRow>, String> {
    let mut rows = Vec::new();
    let mut seen = BTreeSet::new();
    for line in text.lines() {
        if !line.starts_with("| ") {
            continue;
        }
        let columns: Vec<&str> = line.trim_matches('|').split('|').map(str::trim).collect();
        if columns.len() != 7 || !columns[0].chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let symbol = columns[1]
            .strip_prefix('`')
            .and_then(|value| value.strip_suffix('`'))
            .ok_or_else(|| format!("malformed symbol cell: {}", columns[1]))?
            .to_owned();
        if !seen.insert(symbol.clone()) {
            return Err(format!("duplicate ledger symbol: {symbol}"));
        }
        if !matches!(columns[4], "Provided" | "Excluded") {
            return Err(format!("invalid class for {symbol}: {}", columns[4]));
        }
        rows.push(LedgerRow {
            symbol,
            kind: columns[2].to_owned(),
            class: columns[4].to_owned(),
            form: columns[5].to_owned(),
        });
    }
    Ok(rows)
}

fn contract_sections(contract: &str) -> BTreeMap<u32, &str> {
    let mut sections = BTreeMap::new();
    for chunk in contract.split("\n## ").skip(1) {
        let Some((heading, body)) = chunk.split_once('\n') else {
            continue;
        };
        let number = heading
            .split('.')
            .next()
            .and_then(|value| value.trim().parse::<u32>().ok());
        if let Some(number) = number {
            sections.insert(number, body);
        }
    }
    sections
}

fn backticked_tokens(text: &str) -> Vec<&str> {
    let mut tokens = Vec::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        rest = &rest[start + 1..];
        let Some(end) = rest.find('`') else {
            break;
        };
        tokens.push(&rest[..end]);
        rest = &rest[end + 1..];
    }
    tokens
}

fn validate_ledger(text: &str, contract: &str) -> Result<(), String> {
    if !text.contains("etcd-io/bbolt") || !text.contains("v1.4.0") {
        return Err("ledger header does not name the pinned bbolt v1.4.0 reference".to_owned());
    }
    if !text.contains(PINNED_REVISION) {
        return Err(format!(
            "ledger header does not name the pinned revision {PINNED_REVISION}"
        ));
    }
    let rows = parse_rows(text)?;
    if rows.len() != EXPECTED_ROWS {
        return Err(format!(
            "ledger has {} rows, expected {EXPECTED_ROWS}",
            rows.len()
        ));
    }
    let provided = rows.iter().filter(|row| row.class == "Provided").count();
    let excluded = rows.len() - provided;
    if provided != EXPECTED_PROVIDED || excluded != EXPECTED_EXCLUDED {
        return Err(format!(
            "ledger classification is {provided} provided / {excluded} excluded, expected {EXPECTED_PROVIDED} / {EXPECTED_EXCLUDED}"
        ));
    }
    let sections = contract_sections(contract);
    let provided_contract = (1..=9)
        .filter_map(|number| sections.get(&number).copied())
        .collect::<Vec<_>>()
        .join("\n");
    let section10 = sections
        .get(&10)
        .ok_or_else(|| "api-contract.md lacks section 10".to_owned())?;
    for row in &rows {
        if row.form.trim().is_empty() {
            return Err(format!(
                "ledger row {} has no classification detail",
                row.symbol
            ));
        }
        match row.class.as_str() {
            "Provided" => {
                let tokens = backticked_tokens(&row.form);
                if tokens.is_empty() {
                    return Err(format!(
                        "provided row {} has no backticked Rust form",
                        row.symbol
                    ));
                }
                let present = tokens.iter().any(|token| {
                    let token = token.trim_end_matches("()");
                    let base = token.split('(').next().unwrap_or(token).trim();
                    let identifier = base.rsplit("::").next().unwrap_or(base);
                    provided_contract.contains(token)
                        || provided_contract.contains(base)
                        || provided_contract.contains(identifier)
                });
                if !present {
                    return Err(format!(
                        "provided symbol {} form {:?} is absent from api-contract.md §§1–9",
                        row.symbol, row.form
                    ));
                }
            }
            "Excluded" => {
                let go_name = row
                    .symbol
                    .split_once(':')
                    .map(|(_, name)| name)
                    .unwrap_or(&row.symbol);
                if !section10.contains(go_name) {
                    return Err(format!(
                        "excluded symbol {go_name} is absent from api-contract.md §10"
                    ));
                }
            }
            _ => return Err(format!("invalid class for {}: {}", row.symbol, row.class)),
        }
        if row.kind.is_empty() {
            return Err(format!("ledger row {} has no kind", row.symbol));
        }
    }
    Ok(())
}

#[test]
fn reference_symbol_ledger_is_complete_and_bidirectional() {
    validate_ledger(LEDGER, CONTRACT).expect("checked-in ledger is valid");

    let without_close = LEDGER
        .lines()
        .filter(|line| !line.contains("`DB.Close`"))
        .collect::<Vec<_>>()
        .join("\n");
    assert!(
        validate_ledger(&without_close, CONTRACT).is_err(),
        "removing a ledger symbol must fail the contract"
    );

    let added = format!(
        "{LEDGER}\n| 242 | `pkg:Surgery` | type | `internal/surgeon/surgeon.go:1` | Excluded | surgery | FR-010, §10 |\n"
    );
    assert!(
        validate_ledger(&added, CONTRACT).is_err(),
        "adding an unclassified ledger symbol must fail the contract"
    );

    let missing_section10_name = CONTRACT.replace("`Tx.WriteFlag`", "`Tx.Flag`");
    assert!(
        validate_ledger(LEDGER, &missing_section10_name).is_err(),
        "removing an excluded symbol from §10 must fail the contract"
    );

    let missing_provided_form = LEDGER.replace("`Options::timeout`", "`NoSuchRustIdentifier`");
    assert!(
        validate_ledger(&missing_provided_form, CONTRACT).is_err(),
        "a provided form absent from api-contract.md §§1–9 must fail the contract"
    );
}

#[test]
fn excluded_receivers_are_unreachable_from_external_crates() {
    for (receiver, method) in [
        ("tx", "write_flag"),
        ("options", "open_file"),
        ("options", "logger"),
        ("db", "logger"),
    ] {
        let ty = match receiver {
            "db" => "boltdb::DB",
            "tx" => "boltdb::Tx<'static>",
            "bucket" => "boltdb::Bucket<'static>",
            "options" => "boltdb::Options",
            _ => unreachable!(),
        };
        let snippet = format!(
            "extern crate boltdb;\nfn probe({receiver}: {ty}) {{ let _ = {receiver}.{method}(); }}\nfn main() {{}}\n"
        );
        assert_external_compile_fails(&snippet, "error[E0599]");
    }
    for path in [
        "boltdb::Page",
        "boltdb::Logger",
        "boltdb::Surgery",
        "boltdb::Repair",
        "boltdb::Command",
    ] {
        let snippet = format!("extern crate boltdb;\nuse {path};\nfn main() {{}}\n");
        assert_external_compile_fails(&snippet, "error[E0432]");
    }
}

#[test]
fn ledger_check_runs_against_oracle_when_configured() {
    let Ok(oracle) = std::env::var("BBOLT_ROOT") else {
        eprintln!("BBOLT_ROOT is unset; skipping live ledger --check");
        return;
    };
    if oracle.trim().is_empty() {
        eprintln!("BBOLT_ROOT is empty; skipping live ledger --check");
        return;
    }
    let status = Command::new("python3")
        .args([
            "scripts/build-reference-symbol-ledger.py",
            "--check",
            "--oracle",
            &oracle,
        ])
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .status()
        .expect("run build-reference-symbol-ledger.py --check");
    assert!(status.success(), "live reference ledger check failed");
}
