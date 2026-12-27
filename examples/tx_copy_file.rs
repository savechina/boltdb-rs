//! bbolt v1.4.0 reference: `ExampleTx_CopyFile`
//! Conversion ledger ID: bbolt-example-tx-copy-file
//! Workflow: atomically copy an open database snapshot and reopen the copy.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let source_path = dir.path().join("source.db");
    let destination = dir.path().join("backup.db");

    {
        let db = DB::open_with(&source_path, Options::default().page_size(4096))?;
        db.update(|tx| {
            let backup = tx.create_bucket(b"backup")?;
            backup.put(b"created", b"yes")?;
            Ok(())
        })?;
        let tx = db.begin()?;
        tx.copy_file(&destination)?;
        tx.rollback()?;
        db.close()?;
    }

    let copy = DB::open_with(&destination, Options::default().page_size(4096))?;
    copy.view(|tx| {
        let owner = tx.bucket(b"backup").expect("backup bucket");
        let created = owner.get(b"created");
        assert_eq!(created, Some(b"yes".as_slice()));
        println!("backup/created = yes");
        Ok(())
    })?;
    copy.close()
}
