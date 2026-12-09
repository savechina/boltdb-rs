//! bbolt v1.4.0 reference: `ExampleCursor`
//! Conversion ledger ID: bbolt-example-cursor
//! Workflow: traverse a bucket from first to last with next().
use boltdb::{DB, Options, Result};

fn main() -> Result<()> {
    let dir = tempfile::tempdir().expect("temporary directory");
    let db = DB::open_with(
        dir.path().join("cursor.db"),
        Options::default().page_size(4096),
    )?;

    db.update(|tx| {
        let colors = tx.create_bucket(b"colors")?;
        for (key, value) in [("black", "000"), ("blue", "00f"), ("green", "0f0")] {
            colors.put(key.as_bytes(), value.as_bytes())?;
        }
        let cursor = colors.cursor();
        let mut visited = Vec::new();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            visited.push(item.key().to_vec());
            println!(
                "{} -> {}",
                String::from_utf8_lossy(item.key()),
                String::from_utf8_lossy(item.value().expect("record"))
            );
            entry = cursor.next();
        }
        assert_eq!(
            visited,
            [b"black".to_vec(), b"blue".to_vec(), b"green".to_vec()]
        );
        Ok(())
    })?;
    db.close()
}
