//! Runnable foundation workflow (T007): open → update/put → reopen → view/get.
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let dir = tempfile::tempdir().expect("temp dir");
    let path = dir.path().join("foundation.db");

    {
        let db = DB::open_with(&path, Options::default().page_size(4096))?;
        db.update(|tx| {
            let users = tx.create_bucket(b"users")?;
            users.put(b"alice", b"1")?;
            users.put(b"bob", b"2")?;
            users.put(b"foo", b"3")?;
            Ok(())
        })?;
    }

    let db = DB::open_with(&path, Options::default().page_size(4096))?;
    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        println!("alice = {:?}", users.get(b"alice"));
        println!("bob   = {:?}", users.get(b"bob"));
        println!("foo   = {:?}", users.get(b"foo"));
        Ok(())
    })?;
    Ok(())
}
