mod common;

use common::ordered_model::OrderedModel;
use common::{page_graph, regime};

fn expected_model(kind: regime::Regime, seed: u64) -> OrderedModel {
    let params = kind.params();
    let count = kind.record_count(seed);
    let mut model = OrderedModel::new();
    match kind {
        regime::Regime::Merge => {
            let delete_start = count / 4;
            let delete_end = (delete_start + count / 5).min(count);
            for index in 0..count {
                model.put(
                    &regime::key(index as u64),
                    &regime::value(seed, index as u64, params.value_size),
                );
            }
            for index in delete_start..delete_end {
                model.delete(&regime::key(index as u64));
            }
            for index in (delete_start..delete_end).step_by(2) {
                model.put(
                    &regime::key(index as u64),
                    &regime::value(seed, index as u64 + count as u64, params.value_size),
                );
            }
        }
        regime::Regime::Deep => {
            for index in 0..count {
                model.put(
                    &regime::key(index as u64),
                    &regime::value(seed, index as u64, params.value_size),
                );
            }
        }
        regime::Regime::Prepend => {
            let base = params.follow_up_keys as u64;
            for index in 0..count {
                model.put(
                    &regime::key(base + index as u64),
                    &regime::value(seed, index as u64, params.value_size),
                );
            }
            for index in 0..params.follow_up_keys {
                model.put(
                    &regime::key(index as u64),
                    &regime::value(seed, base + index as u64, params.follow_up_value_size),
                );
            }
        }
    }
    model
}

fn exercise(kind: regime::Regime, seed: u64) {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("btree_regime.db");
    {
        let db = regime::open(&path, kind).unwrap();
        regime::fill(&db, kind, seed).unwrap();
    }
    let model = expected_model(kind, seed);
    let expected = model.entries();
    let db = regime::open(&path, kind).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(regime::BUCKET).expect("regime bucket");
        let stats = bucket.stats();
        regime::check_effective(&stats).expect("regime shape reaches depth >= 2");
        let cursor = bucket.cursor();
        let mut forward = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            forward.push((
                item.key().to_vec(),
                item.value().expect("record value").to_vec(),
            ));
            entry = cursor.next();
        }
        assert_eq!(forward, expected, "{kind:?} seed {seed} forward mismatch");
        let mut reverse = Vec::new();
        let mut entry = cursor.last();
        while let Some(item) = entry {
            reverse.push((
                item.key().to_vec(),
                item.value().expect("record value").to_vec(),
            ));
            entry = cursor.prev();
        }
        reverse.reverse();
        assert_eq!(reverse, expected, "{kind:?} seed {seed} reverse mismatch");
        Ok(())
    })
    .unwrap();
    drop(db);
    common::go_check(&path);
    let image = std::fs::read(&path).unwrap();
    page_graph::check_image(&image, page_graph::Mode::Strict)
        .unwrap_or_else(|violations| panic!("{kind:?} seed {seed}: {violations:?}"));
}

#[test]
fn merge_regime_matches_model_and_page_graph() {
    exercise(regime::Regime::Merge, 7);
}

#[test]
fn deep_regime_matches_model_and_page_graph() {
    exercise(regime::Regime::Deep, 7);
}

#[test]
fn prepend_regime_matches_model_and_page_graph() {
    exercise(regime::Regime::Prepend, 7);
}
