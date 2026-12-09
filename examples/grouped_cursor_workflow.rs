//! bbolt v1.4.0 references: `ExampleCursor`, `ExampleCursor_reverse`
//! Conversion ledger ID: grouped-cursor-workflow
//! Grouped workflow: traverse the same ordered records forward and backward.
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("grouped_cursor_workflow.db"),
        Options::default().page_size(4096),
    )?;

    db.update(|tx| {
        let rivers = tx.create_bucket(b"rivers")?;
        for (key, value) in [("amazon", "south"), ("nile", "africa"), ("yangtze", "asia")] {
            rivers.put(key.as_bytes(), value.as_bytes())?;
        }
        let cursor = rivers.cursor();
        let mut forward = Vec::new();
        let mut entry = cursor.first();
        println!("-- forward --");
        while let Some(item) = entry {
            let key = item.key().to_vec();
            println!(
                "{} -> {}",
                String::from_utf8_lossy(&key),
                String::from_utf8_lossy(item.value().expect("record"))
            );
            forward.push(key);
            entry = cursor.next();
        }
        let mut backward = Vec::new();
        let mut entry = cursor.last();
        println!("-- reverse --");
        while let Some(item) = entry {
            let key = item.key().to_vec();
            println!(
                "{} -> {}",
                String::from_utf8_lossy(&key),
                String::from_utf8_lossy(item.value().expect("record"))
            );
            backward.push(key);
            entry = cursor.prev();
        }
        backward.reverse();
        assert_eq!(forward, backward);
        Ok(())
    })?;
    db.close()
}
