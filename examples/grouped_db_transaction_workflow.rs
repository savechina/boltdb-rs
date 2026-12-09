//! bbolt v1.4.0 references: `ExampleDB_Update`, `ExampleDB_View`, `ExampleDB_Begin`
//! Conversion ledger ID: grouped-db-transaction-workflow
//! Grouped workflow: managed write, managed read, then an explicit transaction commit.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("grouped_db_transaction_workflow.db");
    let db = DB::open_with(&path, Options::default().page_size(4096))?;

    db.update(|tx| {
        tx.create_bucket(b"settings")?.put(b"mode", b"managed")?;
        Ok(())
    })?;
    db.view(|tx| {
        let mode = tx
            .bucket(b"settings")
            .expect("settings bucket")
            .get(b"mode");
        assert_eq!(mode, Some(b"managed".as_slice()));
        println!("managed read: mode = managed");
        Ok(())
    })?;

    {
        let tx = db.begin_writable()?;
        let settings = tx.create_bucket_if_not_exists(b"settings")?;
        settings.put(b"mode", b"explicit")?;
        settings.put(b"committed", b"true")?;
        tx.commit()?;
    }

    db.view(|tx| {
        let settings = tx.bucket(b"settings").expect("settings bucket");
        assert_eq!(settings.get(b"mode"), Some(b"explicit".as_slice()));
        println!("explicit read: mode = explicit, committed = true");
        Ok(())
    })?;
    db.close()
}
