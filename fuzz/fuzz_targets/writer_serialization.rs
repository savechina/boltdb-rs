#![no_main]

use arbitrary::Arbitrary;
use boltdb::{DB, Options};
use libfuzzer_sys::fuzz_target;
use std::sync::Arc;

#[derive(Debug, Arbitrary)]
struct Input {
    writers: u8,
    updates: u8,
}

fuzz_target!(|input: Input| {
    let dir = tempfile::tempdir().expect("serialization directory");
    let db = Arc::new(
        DB::open_with(dir.path().join("fuzz.db"), Options::default().no_sync(true))
            .expect("open serialization database"),
    );
    db.update(|tx| {
        tx.create_bucket(b"counter")?.put(b"n", b"0")?;
        Ok(())
    })
    .expect("create counter");

    let writer_count = usize::from(input.writers % 4) + 1;
    let update_count = usize::from(input.updates % 4) + 1;
    let mut handles = Vec::with_capacity(writer_count);
    for _ in 0..writer_count {
        let db = Arc::clone(&db);
        handles.push(std::thread::spawn(move || {
            for _ in 0..update_count {
                db.update(|tx| {
                    let bucket = tx.bucket(b"counter").expect("counter bucket");
                    let current = bucket.get(b"n").expect("counter").to_vec();
                    let next: u64 = std::str::from_utf8(&current)
                        .expect("utf8 counter")
                        .parse()
                        .expect("counter number");
                    bucket.put(b"n", next.wrapping_add(1).to_string().as_bytes())?;
                    Ok(())
                })
                .expect("serialized update");
            }
        }));
    }
    for handle in handles {
        handle.join().expect("writer");
    }

    let expected = u64::try_from(writer_count * update_count).expect("small count");
    db.view(|tx| {
        let n: u64 = std::str::from_utf8(
            tx.bucket(b"counter")
                .expect("counter")
                .get(b"n")
                .expect("counter value"),
        )
        .expect("utf8 final")
        .parse()
        .expect("final number");
        assert_eq!(n, expected);
        Ok(())
    })
    .expect("final view");
    (*db).clone().close().expect("close DB");
});
