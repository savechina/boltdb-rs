#![no_main]

use libfuzzer_sys::fuzz_target;

fuzz_target!(|data: &[u8]| {
    boltdb_fuzz::targets::run_meta_semantic_constraints_bytes(data);
});
