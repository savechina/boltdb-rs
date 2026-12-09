#![no_main]

use arbitrary::Arbitrary;
use boltdb_fuzz::{KvSession, assert_model};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
enum Op {
    Put([u8; 2], [u8; 3], bool),
    Delete([u8; 2]),
    Reopen,
}

#[derive(Debug, Arbitrary)]
struct Input(Vec<Op>);

fuzz_target!(|input: Input| {
    let mut session = KvSession::new();
    for op in input.0 {
        match op {
            Op::Put(key, tail, large) => {
                let key = key.to_vec();
                let mut value = vec![tail[0], tail[1], tail[2]];
                if large {
                    value.resize(64 * 1024, tail[0]);
                }
                session
                    .db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").put(&key, &value)?;
                        Ok(())
                    })
                    .expect("churn put");
                session.model.insert(key, value);
            }
            Op::Delete(key) => {
                let key = key.to_vec();
                session
                    .db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").delete(&key)?;
                        Ok(())
                    })
                    .expect("churn delete");
                session.model.remove(&key);
            }
            Op::Reopen => session.reopen(),
        }
        assert_model(&session.db, &session.model);
    }
});
