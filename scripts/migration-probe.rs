//! Executed in the private directory created by check-migration.py.
mod replay;

use boltdb::DB;
use std::time::Instant;

fn main() -> boltdb::Result<()> {
    let expected: serde_json::Value =
        serde_json::from_slice(&std::fs::read("expected.json")?).expect("Go snapshot");
    let db = DB::open("working.db")?;
    assert!(
        replay::snapshot(&db)? == expected,
        "initial snapshot differs"
    );
    let probe = b"__boltdb_migration_probe";
    // Creation fails on collision. Never modify an existing bucket.
    db.update(|tx| tx.create_bucket(probe)?.put(b"write", b"round trip"))?;
    db.update(|tx| tx.delete_bucket(probe))?;
    db.view(|tx| {
        assert!(tx.check(Default::default()).is_empty());
        tx.copy_file("backup.db")
    })?;
    db.close()?;
    let timer = Instant::now();
    let restored = DB::open("backup.db")?;
    let elapsed = timer.elapsed();
    assert!(
        replay::snapshot(&restored)? == expected,
        "backup snapshot differs"
    );
    restored.close()?;
    println!("Backup reopen took {elapsed:?}");
    Ok(())
}
