//! Exercises the independent ordered model and fixture-manifest helpers so the
//! shared test infrastructure (T003–T005) is itself verified.
mod common;

use common::PINNED_REVISION;
use common::fixture_manifest::{self, FixtureManifest};
use common::ordered_model::OrderedModel;

#[test]
fn ordered_model_put_get_delete_order() {
    let mut m = OrderedModel::new();
    assert!(m.put(b"b", b"2").is_none());
    m.put(b"a", b"1");
    m.put(b"c", b"3");
    assert_eq!(m.get(b"a"), Some(b"1".as_slice()));
    assert_eq!(m.len(), 3);
    // replace
    assert_eq!(m.put(b"a", b"9"), Some(b"1".to_vec()));
    assert_eq!(m.get(b"a"), Some(b"9".as_slice()));
    // ordered traversal
    let entries = m.entries();
    let keys: Vec<&[u8]> = entries.iter().map(|(k, _)| k.as_slice()).collect();
    assert_eq!(
        keys,
        vec![b"a".as_slice(), b"b".as_slice(), b"c".as_slice()]
    );
    assert_eq!(m.first().unwrap().0, b"a");
    assert_eq!(m.last().unwrap().0, b"c");
    // seek nearest >=
    assert_eq!(m.seek(b"bb").unwrap().0, b"c");
    // delete absent is no-op; present removes
    assert!(m.delete(b"zz").is_none());
    assert_eq!(m.delete(b"b"), Some(b"2".to_vec()));
    assert_eq!(m.len(), 2);
}

#[test]
fn ordered_model_snapshot_compare() {
    let mut a = OrderedModel::new();
    a.put(b"k", b"v");
    let b = a.clone();
    assert!(a.same_as(&b));
    a.put(b"k", b"changed");
    assert!(!a.same_as(&b));
}

#[test]
fn fixture_manifest_pinned_revision() {
    let text = format!(
        "# fixture\nrevision = \"{PINNED_REVISION}\"\npage_size = 4096\nrecord_count = 10\nnested_buckets = true\nfreelist_type = \"array\"\n"
    );
    let m = fixture_manifest::parse(&text);
    assert_eq!(m.page_size, 4096);
    assert_eq!(m.record_count, 10);
    assert!(m.nested_buckets);
    assert!(fixture_manifest::validate(&m).is_ok());

    let bad = FixtureManifest {
        revision: "deadbeef".into(),
        page_size: 4096,
        ..Default::default()
    };
    assert!(fixture_manifest::validate(&bad).is_err());
}
