//! bbolt v1.4.0 reference: `ExampleBucket_Put`
//! Conversion ledger ID: bbolt-example-bucket-put
//! Workflow: create a bucket, replace a value, reopen, and read it back.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("bucket_put.db");

    {
        let db = DB::open_with(&path, Options::default().page_size(4096))?;
        db.update(|tx| {
            let users = tx.create_bucket(b"users")?;
            users.put(b"alice", b"1")?;
            users.put(b"alice", b"one")?;
            Ok(())
        })?;
        db.close()?;
    }

    let db = DB::open_with(&path, Options::default().page_size(4096))?;
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        assert_eq!(users.get(b"alice"), Some(b"one".as_slice()));
        println!("users/alice = one");
        Ok(())
    })?;
    db.close()
}
