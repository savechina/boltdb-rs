//! SC-003: a representative nested-bucket workload with reopen verification.

use boltdb::{DB, Options};

fn opts() -> Options {
    Options::default().page_size(4096)
}

fn verify_nested_workload(db: &DB) {
    db.view(|tx| {
        let mut total = 0usize;
        for top in 0..10u32 {
            let top_name = format!("top-{top:02}");
            let top_bucket = tx.bucket(top_name.as_bytes()).expect("top bucket");
            for child in 0..10u32 {
                let child_name = format!("child-{child:02}");
                let child_bucket = top_bucket
                    .bucket(child_name.as_bytes())
                    .expect("nested bucket");
                let cursor = child_bucket.cursor();
                let mut previous: Option<Vec<u8>> = None;
                let mut count = 0usize;
                let mut entry = cursor.first();
                while let Some(current) = entry {
                    let key = current.key().to_vec();
                    if let Some(previous) = &previous {
                        assert!(
                            previous.as_slice() < key.as_slice(),
                            "keys must be strictly ordered: {previous:?} then {key:?}"
                        );
                    }
                    let expected = format!("v-{top:02}-{child:02}-{count:04}");
                    assert_eq!(
                        current.value(),
                        Some(expected.as_bytes()),
                        "value mismatch for {top_name}/{child_name}/{}",
                        String::from_utf8_lossy(&key)
                    );
                    previous = Some(key);
                    count += 1;
                    entry = cursor.next();
                }
                assert_eq!(count, 100, "record count in {top_name}/{child_name}");
                total += count;
            }
        }
        assert_eq!(total, 10_000, "SC-003 record total");
        Ok(())
    })
    .unwrap();
}

#[test]
fn ten_thousand_records_across_nested_buckets_survive_reopen() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("nested-workload.db");
    {
        let db = DB::open_with(&path, opts()).unwrap();
        db.update(|tx| {
            for top in 0..10u32 {
                let top_bucket = tx.create_bucket(format!("top-{top:02}").as_bytes())?;
                for child in 0..10u32 {
                    let child_bucket =
                        top_bucket.create_bucket(format!("child-{child:02}").as_bytes())?;
                    for record in 0..100u32 {
                        child_bucket.put(
                            format!("k{record:04}").as_bytes(),
                            format!("v-{top:02}-{child:02}-{record:04}").as_bytes(),
                        )?;
                    }
                }
            }
            Ok(())
        })
        .unwrap();
        verify_nested_workload(&db);
    }

    let reopened = DB::open_with(&path, opts()).unwrap();
    verify_nested_workload(&reopened);
}
