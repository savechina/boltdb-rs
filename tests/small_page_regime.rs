//! T303: prove each ED6 small-page regime actually produces a multi-page tree
//! on the current engine. T315 expands these shapes into seeded model checks.
//!
//! Red-first gate: `prepend_regime_reaches_two_levels` is exactly the
//! ERF-001/ERF-003 probe shape (200 × 70-byte records, then 500 smaller keys
//! in a second transaction at 1 KiB pages). The unfixed engine loses records
//! or hangs on that split path, so this test stays red until the T310–T312
//! engine lane lands the sibling-selection and page-0-separator fixes; merge
//! and deep must stay green throughout.
mod common;

use common::regime::{self, Regime};

fn exercise(regime: Regime, seed: u64) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("regime.db");
    {
        let db = regime::open(&path, regime).unwrap();
        regime::fill(&db, regime, seed).unwrap();
    }
    let db = regime::open(&path, regime).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(regime::BUCKET).expect("regime bucket after reopen");
        let stats = bucket.stats();
        regime::check_effective(&stats).unwrap_or_else(|error| {
            panic!(
                "{regime:?} seed {seed} did not reach the small-page shape: {error}; stats={stats:?}"
            )
        });
        Ok(())
    })
    .unwrap();
}

#[test]
fn merge_regime_reaches_two_levels() {
    exercise(Regime::Merge, 1);
}

#[test]
fn deep_regime_reaches_two_levels() {
    exercise(Regime::Deep, 1);
}

#[test]
fn prepend_regime_reaches_two_levels() {
    exercise(Regime::Prepend, 1);
}
