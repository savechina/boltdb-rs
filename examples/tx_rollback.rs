//! bbolt v1.4.0 reference: `ExampleTx_Rollback`
//! Conversion ledger ID: bbolt-example-tx-rollback
//! Workflow: explicit rollback discards all staged changes.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("tx_rollback.db"),
        Options::default().page_size(4096),
    )?;

    {
        let tx = db.begin_writable()?;
        let temporary = tx.create_bucket(b"temporary")?;
        temporary.put(b"discarded", b"yes")?;
        tx.rollback()?;
    }

    db.view(|tx| {
        assert!(tx.bucket(b"temporary").is_none());
        println!("temporary bucket was discarded");
        Ok(())
    })?;
    db.close()
}
