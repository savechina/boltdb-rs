//! bbolt v1.4.0 reference: `ExampleDB_View`
//! Conversion ledger ID: bbolt-example-db-view
//! Workflow: managed read transaction observes only the committed snapshot.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("db_view.db"),
        Options::default().page_size(4096),
    )?;
    db.update(|tx| {
        tx.create_bucket(b"posts")?.put(b"first", b"hello")?;
        Ok(())
    })?;

    db.view(|tx| {
        let posts = tx.bucket(b"posts").expect("posts bucket");
        let value = posts.get(b"first").expect("first post");
        println!("posts/first = {}", String::from_utf8_lossy(value));
        assert_eq!(value, b"hello");
        Ok(())
    })?;
    db.close()
}
