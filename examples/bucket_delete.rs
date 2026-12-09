//! bbolt v1.4.0 reference: `ExampleBucket_Delete`
//! Conversion ledger ID: bbolt-example-bucket-delete
//! Workflow: put, delete, and observe the absent key in the same transaction.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("bucket_delete.db"),
        Options::default().page_size(4096),
    )?;

    db.update(|tx| {
        let users = tx.create_bucket(b"users")?;
        users.put(b"temporary", b"value")?;
        users.delete(b"temporary")?;
        assert_eq!(users.get(b"temporary"), None);
        println!("users/temporary deleted");
        Ok(())
    })?;
    db.close()
}
