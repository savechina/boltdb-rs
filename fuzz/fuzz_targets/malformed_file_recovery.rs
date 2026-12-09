#![no_main]

use boltdb::{DB, Options};
use libfuzzer_sys::fuzz_target;

fuzz_target!(|bytes: &[u8]| {
    let dir = tempfile::tempdir().expect("malformed directory");
    let path = dir.path().join("candidate.db");
    std::fs::write(&path, bytes).expect("write candidate");

    // Recovery is a safety boundary: either reject the file with an error or
    // expose only bounded, valid state. Neither path may panic or invoke UB.
    if let Ok(db) = DB::open_with(&path, Options::default()) {
        let _ = db.view(|tx| {
            tx.for_each(|_, _| Ok(()))?;
            Ok(())
        });
        let _ = db.update(|tx| {
            tx.create_bucket(b"recovery-probe")?;
            Ok(())
        });
        db.close().ok();
    }
});
