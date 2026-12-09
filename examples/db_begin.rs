//! bbolt v1.4.0 reference: `ExampleDB_Begin`
//! Conversion ledger ID: bbolt-example-db-begin
//! Workflow: begin an explicit writable transaction and commit it manually.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("db_begin.db");
    let db = DB::open_with(&path, Options::default().page_size(4096))?;

    {
        let tx = db.begin_writable()?;
        let counters = tx.create_bucket(b"counters")?;
        counters.put(b"runs", b"1")?;
        tx.commit()?;
    }

    db.view(|tx| {
        let runs = tx
            .bucket(b"counters")
            .expect("counters bucket")
            .get(b"runs");
        assert_eq!(runs, Some(b"1".as_slice()));
        println!("counters/runs = 1");
        Ok(())
    })?;
    db.close()
}
