//! Property-based integration gate for the public key/value contract.
//!
//! Unlike the separate `fuzz/` workspace, this test is part of ordinary
//! `cargo test`: Proptest explores random operation sequences with shrinking,
//! while the `BTreeMap`-backed ordered model provides the independent oracle.

mod common;

use boltdb::{DB, Options};
use common::ordered_model::OrderedModel;
use proptest::prelude::*;

#[derive(Debug, Clone)]
enum Operation {
    Put([u8; 3], Vec<u8>),
    Delete([u8; 3]),
}

fn operations() -> impl Strategy<Value = Vec<Operation>> {
    let op = prop_oneof![
        (
            any::<[u8; 3]>(),
            proptest::collection::vec(any::<u8>(), 12..=40)
        )
            .prop_map(|(key, value)| Operation::Put(key, value)),
        any::<[u8; 3]>().prop_map(Operation::Delete),
    ];
    proptest::collection::vec(op, 64..=256)
}

fn assert_model(db: &DB, model: &OrderedModel) {
    db.view(|tx| {
        let cursor = tx.bucket(b"property").expect("property bucket").cursor();
        let mut actual = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            actual.push((
                item.key().to_vec(),
                item.value().expect("record value").to_vec(),
            ));
            entry = cursor.next();
        }
        assert_eq!(actual, model.entries(), "committed state diverged");
        Ok(())
    })
    .expect("property view succeeds");
}

fn apply_operations(operations: &[Operation]) {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("property.db");
    let options = Options::default().page_size(1024).no_sync(true);
    let db = DB::open_with(&path, options.clone()).expect("open database");

    db.update(|tx| {
        tx.create_bucket(b"property")?;
        Ok(())
    })
    .expect("create bucket");

    let mut model = OrderedModel::new();
    for chunk in operations.chunks(8) {
        db.update(|tx| {
            let bucket = tx.bucket(b"property").expect("property bucket");
            for operation in chunk {
                match operation {
                    Operation::Put(key, value) => bucket.put(key, value)?,
                    Operation::Delete(key) => bucket.delete(key)?,
                }
            }
            Ok(())
        })
        .expect("transaction succeeds");
        for operation in chunk {
            match operation {
                Operation::Put(key, value) => {
                    model.put(key, value);
                }
                Operation::Delete(key) => {
                    model.delete(key);
                }
            }
        }
        assert_model(&db, &model);
    }

    db.clone().close().expect("close database");
    let reopened = DB::open_with(path, options).expect("reopen database");
    assert_model(&reopened, &model);
    reopened.close().expect("close reopened database");
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(
        std::env::var("PROPERTY_CASES")
            .ok()
            .and_then(|value| value.parse().ok())
            .unwrap_or(48),
    ))]

    #[test]
    fn put_delete_operations_match_btree_map_across_reopen(operations in operations()) {
        apply_operations(&operations);
    }
}
