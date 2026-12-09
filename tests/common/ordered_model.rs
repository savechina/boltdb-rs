//! Independent ordered key/value model (T004) used as the correctness oracle
//! for B+tree behavior tests (FR-026 / SC-012). Backed by `std::BTreeMap` so it
//! shares no code with the engine under test.
#![allow(dead_code)]

use std::collections::BTreeMap;

/// A single ordered namespace of non-empty byte keys to byte values.
#[derive(Default, Clone, Debug)]
pub struct OrderedModel {
    map: BTreeMap<Vec<u8>, Vec<u8>>,
}

impl OrderedModel {
    pub fn new() -> Self {
        Self::default()
    }

    /// Insert or replace; returns the previous value if any. Keys must be non-empty.
    pub fn put(&mut self, key: &[u8], value: &[u8]) -> Option<Vec<u8>> {
        assert!(!key.is_empty(), "model: empty key");
        self.map.insert(key.to_vec(), value.to_vec())
    }

    pub fn get(&self, key: &[u8]) -> Option<&[u8]> {
        self.map.get(key).map(|v| v.as_slice())
    }

    /// Delete; returns the removed value if present (absent delete is a no-op).
    pub fn delete(&mut self, key: &[u8]) -> Option<Vec<u8>> {
        self.map.remove(key)
    }

    pub fn len(&self) -> usize {
        self.map.len()
    }
    pub fn is_empty(&self) -> bool {
        self.map.is_empty()
    }

    pub fn first(&self) -> Option<(&[u8], &[u8])> {
        self.map
            .iter()
            .next()
            .map(|(k, v)| (k.as_slice(), v.as_slice()))
    }
    pub fn last(&self) -> Option<(&[u8], &[u8])> {
        self.map
            .iter()
            .next_back()
            .map(|(k, v)| (k.as_slice(), v.as_slice()))
    }

    /// Nearest key >= `key` (cursor seek semantics).
    pub fn seek(&self, key: &[u8]) -> Option<(&[u8], &[u8])> {
        self.map
            .range(key.to_vec()..)
            .next()
            .map(|(k, v)| (k.as_slice(), v.as_slice()))
    }

    /// All entries in ascending key order.
    pub fn entries(&self) -> Vec<(Vec<u8>, Vec<u8>)> {
        self.map
            .iter()
            .map(|(k, v)| (k.clone(), v.clone()))
            .collect()
    }

    /// Snapshot equality: same keys, values, and order.
    pub fn same_as(&self, other: &OrderedModel) -> bool {
        self.map == other.map
    }
}
