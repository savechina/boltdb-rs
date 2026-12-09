//! bbolt v1.4.0 references: `ExampleTx_Rollback`, `ExampleTx_CopyFile`
//! Conversion ledger ID: grouped-tx-durability-workflow
//! Grouped workflow: reject one transaction with rollback, then copy committed state.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let source_path = dir.path().join("grouped_tx_durability.db");
    let backup_path = dir.path().join("grouped_tx_durability.backup.db");
    let db = DB::open_with(&source_path, Options::default().page_size(4096))?;

    {
        let tx = db.begin_writable()?;
        let rejected = tx.create_bucket(b"rejected")?;
        rejected.put(b"must_not_commit", b"true")?;
        tx.rollback()?;
    }

    db.update(|tx| {
        let durable = tx.create_bucket(b"durable")?;
        durable.put(b"committed", b"true")?;
        Ok(())
    })?;

    {
        let tx = db.begin()?;
        tx.copy_file(&backup_path)?;
        tx.rollback()?;
    }

    let backup = DB::open_with(&backup_path, Options::default().page_size(4096))?;
    backup.view(|tx| {
        assert!(tx.bucket(b"rejected").is_none());
        let committed = tx
            .bucket(b"durable")
            .expect("durable bucket")
            .get(b"committed");
        assert_eq!(committed, Some(b"true".as_slice()));
        println!("backup kept committed=true and omitted rejected bucket");
        Ok(())
    })?;
    db.close()?;
    backup.close()
}
