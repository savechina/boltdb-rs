//! bbolt v1.4.0 references: `ExampleBucket_Put`, `ExampleBucket_Delete`, `ExampleBucket_ForEach`
//! Conversion ledger ID: grouped-bucket-workflow
//! Grouped workflow: seed ordered records, iterate them, delete one, and read the final state.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let path = dir.path().join("grouped_bucket_workflow.db");

    {
        let db = DB::open_with(&path, Options::default().page_size(4096))?;
        db.update(|tx| {
            let fruits = tx.create_bucket(b"fruits")?;
            fruits.put(b"cherry", b"red")?;
            fruits.put(b"apple", b"green")?;
            fruits.put(b"banana", b"yellow")?;
            Ok(())
        })?;
        db.close()?;
    }

    let db = DB::open_with(&path, Options::default().page_size(4096))?;
    db.update(|tx| {
        let fruits = tx.bucket(b"fruits").expect("fruits bucket");
        println!("-- ordered seed --");
        fruits.for_each(|key, value| {
            println!(
                "{} = {}",
                String::from_utf8_lossy(key),
                String::from_utf8_lossy(value.expect("record"))
            );
            Ok(())
        })?;
        fruits.delete(b"banana")?;
        Ok(())
    })?;

    db.view(|tx| {
        let fruits = tx.bucket(b"fruits").expect("fruits bucket");
        assert!(fruits.get(b"banana").is_none());
        println!("-- final state --");
        fruits.for_each(|key, value| {
            println!(
                "{} = {}",
                String::from_utf8_lossy(key),
                String::from_utf8_lossy(value.expect("record"))
            );
            Ok(())
        })?;
        Ok(())
    })?;
    db.close()
}
