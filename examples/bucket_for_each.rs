//! bbolt v1.4.0 reference: `ExampleBucket_ForEach`
//! Conversion ledger ID: bbolt-example-bucket-for-each
//! Workflow: insert unordered keys and observe byte-ordered iteration.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("bucket_for_each.db"),
        Options::default().page_size(4096),
    )?;

    db.update(|tx| {
        let fruits = tx.create_bucket(b"fruits")?;
        fruits.put(b"cherry", b"red")?;
        fruits.put(b"apple", b"green")?;
        fruits.put(b"banana", b"yellow")?;
        fruits.for_each(|key, value| {
            let value = value.expect("fruit record");
            println!(
                "{} = {}",
                String::from_utf8_lossy(key),
                String::from_utf8_lossy(value)
            );
            Ok(())
        })?;
        Ok(())
    })?;
    db.close()
}
