//! Fixture-manifest helpers (T005): parse a minimal `key = value` manifest and
//! validate the pinned reference revision (FR-027 / SC-013). Fixtures live under
//! `tests/fixtures/bbolt/v1.4.0/` and are generated from the pinned revision.
#![allow(dead_code)]

use super::PINNED_REVISION;

/// Metadata describing a generated compatibility fixture.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct FixtureManifest {
    pub revision: String,
    pub page_size: usize,
    pub record_count: usize,
    pub nested_buckets: bool,
    pub inline_buckets: bool,
    pub freelist_type: String,
}

/// True when `revision` matches the pinned reference exactly.
pub fn is_pinned(revision: &str) -> bool {
    revision == PINNED_REVISION
}

/// Parse a minimal `key = value` manifest (one pair per line, `#` comments).
pub fn parse(text: &str) -> FixtureManifest {
    let mut m = FixtureManifest::default();
    for line in text.lines() {
        let line = line.trim();
        if line.is_empty() || line.starts_with('#') {
            continue;
        }
        let Some((k, v)) = line.split_once('=') else {
            continue;
        };
        let (k, v) = (k.trim(), v.trim().trim_matches('"'));
        match k {
            "revision" => m.revision = v.to_string(),
            "page_size" => m.page_size = v.parse().unwrap_or(0),
            "record_count" => m.record_count = v.parse().unwrap_or(0),
            "nested_buckets" => m.nested_buckets = v == "true",
            "inline_buckets" => m.inline_buckets = v == "true",
            "freelist_type" => m.freelist_type = v.to_string(),
            _ => {}
        }
    }
    m
}

/// Validate that a manifest is anchored to the pinned revision.
pub fn validate(m: &FixtureManifest) -> Result<(), String> {
    if !is_pinned(&m.revision) {
        return Err(format!(
            "fixture revision {} is not the pinned {PINNED_REVISION}",
            m.revision
        ));
    }
    if m.page_size == 0 {
        return Err("fixture page_size must be non-zero".into());
    }
    Ok(())
}
