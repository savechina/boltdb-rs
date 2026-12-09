#![no_main]

use boltdb_fuzz::{KvOp, KvSession, assert_model};
libfuzzer_sys::fuzz_target!(|data: &[u8]| {
    let mut u = arbitrary::Unstructured::new(data);
    let ops: Vec<KvOp> = u.arbitrary().expect("structured operations");
    let mut session = KvSession::new();
    for op in ops {
        session.apply(op);
    }
    session.reopen();
    assert_model(&session.db, &session.model);
    session.db.close().expect("close durable session");
});
