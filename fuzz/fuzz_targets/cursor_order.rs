#![no_main]

use arbitrary::Arbitrary;
use boltdb_fuzz::{KvOp, KvSession};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input {
    seed_ops: Vec<KvOp>,
    boundary: u8,
}

fuzz_target!(|input: Input| {
    let mut session = KvSession::new();
    input.seed_ops.into_iter().for_each(|op| session.apply(op));

    let boundary = [input.boundary, u8::MAX];
    session
        .db
        .view(|tx| {
            let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
            let mut forward = Vec::new();
            let mut entry = cursor.seek(&boundary);
            while let Some(item) = entry {
                forward.push((item.key().to_vec(), item.value().expect("record").to_vec()));
                entry = cursor.next();
            }
            let mut reverse = Vec::new();
            let mut entry = if forward.is_empty() {
                cursor.last()
            } else {
                let key = forward.last().expect("cursor point").0.clone();
                cursor.seek(&key)
            };
            while let Some(item) = entry {
                if item.key() < boundary.as_slice() {
                    break;
                }
                reverse.push((item.key().to_vec(), item.value().expect("record").to_vec()));
                entry = cursor.prev();
            }
            reverse.reverse();
            assert_eq!(forward, reverse);
            Ok(())
        })
        .expect("cursor direction view");
});
