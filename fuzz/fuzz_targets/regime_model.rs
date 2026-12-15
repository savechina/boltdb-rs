#![no_main]

use arbitrary::Arbitrary;
use boltdb_fuzz::{RegimeOp, run_regime_fuzz};
use libfuzzer_sys::fuzz_target;

#[derive(Debug, Arbitrary)]
struct Input {
    regime: u8,
    seed: u8,
    operations: Vec<RegimeOp>,
}

fuzz_target!(|input: Input| {
    run_regime_fuzz(input.regime, input.seed, input.operations);
});
