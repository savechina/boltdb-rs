//! bbolt v1.4.0 reference: `ExampleDB_Update`
//! Conversion ledger ID: bbolt-example-db-update
//! Workflow: managed write transaction commits before a fresh read.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("db_update.db");
    {
        let db = DB::open_with(&path, Options::default().page_size(4096))?;
        db.update(|tx| {
            let settings = tx.create_bucket(b"settings")?;
            settings.put(b"theme", b"dark")?;
            Ok(())
        })?;
        db.close()?;
    }

    let db = DB::open_with(&path, Options::default().page_size(4096))?;
    db.view(|tx| {
        let theme = tx
            .bucket(b"settings")
            .expect("settings bucket")
            .get(b"theme");
        assert_eq!(theme, Some(b"dark".as_slice()));
        println!("settings/theme = dark");
        Ok(())
    })?;
    db.close()
}
