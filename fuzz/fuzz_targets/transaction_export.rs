#![no_main]

use arbitrary::Arbitrary;
use boltdb::{DB, Options};
use boltdb_fuzz::{KvOp, KvSession, assert_model};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input(Vec<KvOp>);

fuzz_target!(|input: Input| {
    let mut session = KvSession::new();
    input.0.into_iter().for_each(|op| session.apply(op));

    let mut snapshot = Vec::new();
    let tx = session.db.begin().expect("begin export transaction");
    tx.write_to(&mut snapshot).expect("export generation");
    tx.rollback().expect("discard export reader");

    let dir = tempfile::tempdir().expect("snapshot directory");
    std::fs::write(dir.path().join("snapshot.db"), &snapshot).expect("write snapshot");
    let exported =
        DB::open_with(dir.path().join("snapshot.db"), Options::default()).expect("open export");
    assert_model(&exported, &session.model);
    exported.clone().close().expect("close exported snapshot");
    session.db.close().expect("close source session");
});
