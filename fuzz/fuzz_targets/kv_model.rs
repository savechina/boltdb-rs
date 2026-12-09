#![no_main]

use arbitrary::Arbitrary;
use boltdb_fuzz::{KvOp, KvSession};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input(Vec<KvOp>);

fuzz_target!(|input: Input| {
    let mut session = KvSession::new();
    input.0.into_iter().for_each(|op| session.apply(op));
});
