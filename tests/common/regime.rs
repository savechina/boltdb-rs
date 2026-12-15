//! Small-page workload regimes (T303 / ERF-014).
//!
//! Fixed, seed-driven shapes that keep the B+tree deeper than one leaf at a
//! 1 KiB page size, so a randomized gate cannot silently fall back to a
//! single-leaf tree. T315 expands these parameters into seeded model checks.
#![allow(dead_code)]

use boltdb::{BucketStats, DB, Options};
use std::path::Path;

/// Bucket that every regime fills.
pub const BUCKET: &[u8] = b"regime";

/// Fixed parameters of one small-page shape.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RegimeParams {
    pub page_size: usize,
    pub key_size: usize,
    pub value_size: usize,
    pub min_keys: usize,
    pub max_keys: usize,
    /// Extra keys written in a second transaction (prepend regime).
    pub follow_up_keys: usize,
    /// Value size for the follow-up transaction.
    pub follow_up_value_size: usize,
}

/// The three ED6 small-page shapes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Regime {
    /// Range deletes and re-inserts over 60–240 narrow records.
    Merge,
    /// 120–600 large records that force branch splits.
    Deep,
    /// 200 wide records, then 500 smaller keys prepended in a second transaction.
    Prepend,
}

impl Regime {
    /// Fixed shape parameters exactly as recorded in `tasks.md` T303.
    pub fn params(self) -> RegimeParams {
        match self {
            Regime::Merge => RegimeParams {
                page_size: 1024,
                key_size: 5,
                value_size: 47,
                min_keys: 60,
                max_keys: 240,
                follow_up_keys: 0,
                follow_up_value_size: 0,
            },
            Regime::Deep => RegimeParams {
                page_size: 1024,
                key_size: 5,
                value_size: 200,
                min_keys: 120,
                max_keys: 600,
                follow_up_keys: 0,
                follow_up_value_size: 0,
            },
            Regime::Prepend => RegimeParams {
                page_size: 1024,
                key_size: 5,
                value_size: 70,
                min_keys: 200,
                max_keys: 200,
                follow_up_keys: 500,
                follow_up_value_size: 16,
            },
        }
    }

    /// Seed-driven primary key count inside the regime's fixed range.
    pub fn record_count(self, seed: u64) -> usize {
        let params = self.params();
        let span = params.max_keys - params.min_keys + 1;
        params.min_keys + (mix(seed, 0x9E37_79B9_7F4A_7C15) as usize % span)
    }

    /// Open options for creating and reopening a regime database.
    pub fn options(self) -> Options {
        Options::default()
            .page_size(self.params().page_size)
            .no_sync(true)
    }
}

/// Open a regime database with its fixed page size.
pub fn open(path: &Path, regime: Regime) -> boltdb::Result<DB> {
    DB::open_with(path, regime.options())
}

/// Fill `BUCKET` with the regime's seeded shape.
pub fn fill(db: &DB, regime: Regime, seed: u64) -> boltdb::Result<()> {
    match regime {
        Regime::Merge => fill_merge(db, regime, seed),
        Regime::Deep => fill_deep(db, regime, seed),
        Regime::Prepend => fill_prepend(db, regime, seed),
    }
}

fn fill_merge(db: &DB, regime: Regime, seed: u64) -> boltdb::Result<()> {
    let params = regime.params();
    let count = regime.record_count(seed);
    let delete_start = count / 4;
    let delete_end = (delete_start + count / 5).min(count);
    db.update(|tx| {
        let bucket = tx.create_bucket(BUCKET)?;
        for index in 0..count {
            bucket.put(
                &key(index as u64),
                &value(seed, index as u64, params.value_size),
            )?;
        }
        for index in delete_start..delete_end {
            bucket.delete(&key(index as u64))?;
        }
        for index in (delete_start..delete_end).step_by(2) {
            bucket.put(
                &key(index as u64),
                &value(seed, index as u64 + count as u64, params.value_size),
            )?;
        }
        Ok(())
    })
}

fn fill_deep(db: &DB, regime: Regime, seed: u64) -> boltdb::Result<()> {
    let params = regime.params();
    let count = regime.record_count(seed);
    db.update(|tx| {
        let bucket = tx.create_bucket(BUCKET)?;
        for index in 0..count {
            bucket.put(
                &key(index as u64),
                &value(seed, index as u64, params.value_size),
            )?;
        }
        Ok(())
    })
}

fn fill_prepend(db: &DB, regime: Regime, seed: u64) -> boltdb::Result<()> {
    let params = regime.params();
    let count = regime.record_count(seed);
    let base = params.follow_up_keys as u64;
    db.update(|tx| {
        let bucket = tx.create_bucket(BUCKET)?;
        for index in 0..count {
            bucket.put(
                &key(base + index as u64),
                &value(seed, index as u64, params.value_size),
            )?;
        }
        Ok(())
    })?;
    db.update(|tx| {
        let bucket = tx.bucket(BUCKET).expect("regime bucket");
        for index in 0..params.follow_up_keys {
            bucket.put(
                &key(index as u64),
                &value(seed, base + index as u64, params.follow_up_value_size),
            )?;
        }
        Ok(())
    })
}

/// Assert that a reopened regime tree is genuinely multi-page.
pub fn check_effective(stats: &BucketStats) -> Result<(), String> {
    if stats.depth < 2 {
        return Err(format!("expected depth >= 2, got {}", stats.depth));
    }
    if stats.leaf_page_n < 3 {
        return Err(format!(
            "expected leaf_page_n >= 3, got {}",
            stats.leaf_page_n
        ));
    }
    Ok(())
}

/// Ordered big-endian key for a positive index.
pub fn key(index: u64) -> Vec<u8> {
    let bytes = index.to_be_bytes();
    bytes[3..].to_vec()
}

pub fn value(seed: u64, index: u64, size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    let mut state = mix(seed, index);
    for byte in &mut out {
        state = state.wrapping_mul(6364136223846793005).wrapping_add(1);
        *byte = (state >> 33) as u8;
    }
    out
}

fn mix(seed: u64, salt: u64) -> u64 {
    let mut value = seed.wrapping_add(salt);
    value = (value ^ (value >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    value = (value ^ (value >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    value ^ (value >> 31)
}
