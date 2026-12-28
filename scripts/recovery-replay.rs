//! Replay the attempted transition, then check that only the manager can finish.
use boltdb::{DB, Error};

fn main() -> boltdb::Result<()> {
    for op in std::env::args().skip(1) {
        let db = DB::open(&op)?;
        let result = db.update(|tx| {
            tx.create_bucket(b"staged")?;
            let attempt = match op.as_str() {
                "commit" => tx.clone().commit(),
                "rollback" => tx.clone().rollback(),
                _ => panic!("unknown transition"),
            };
            assert!(matches!(attempt, Err(Error::TxManaged)));
            assert!(tx.bucket(b"staged").is_some());
            Err(Error::Invalid)
        });
        assert!(matches!(result, Err(Error::Invalid)));
        db.close()?;
        let db = DB::open(&op)?;
        db.view(|tx| {
            assert!(tx.bucket(b"staged").is_none());
            Ok(())
        })?;
        db.close()?;
        println!("Rejected clone {op} and recovered manager rollback");
    }
    Ok(())
}
