use boltdb::{DB, Options};

#[test]
fn page_boundary_lookup_and_seek() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("page_boundaries.db");
    let db = DB::open_with(&path, Options::default().page_size(1024)).unwrap();
    db.update(|tx| {
        let bucket = tx.create_bucket(b"pages")?;
        for index in 0..120u32 {
            let key = format!("k{index:04}");
            bucket.put(key.as_bytes(), &[index as u8; 40][..])?;
        }
        Ok(())
    })
    .unwrap();

    let assert_boundaries = |tx: &boltdb::Tx<'_>| {
        let bucket = tx.bucket(b"pages").unwrap();
        for index in 0..120u32 {
            let key = format!("k{index:04}");
            assert_eq!(bucket.get(key.as_bytes()), Some(&[index as u8; 40][..]));
        }
        assert_eq!(bucket.get(b"k0000a"), None);
        assert_eq!(bucket.get(b"k0050a"), None);
        assert_eq!(bucket.get(b"z"), None);
        let cursor = bucket.cursor();
        for index in 0..120u32 {
            let seek = format!("k{index:04}a");
            if index == 119 {
                assert!(cursor.seek(seek.as_bytes()).is_none());
            } else {
                assert_eq!(
                    cursor.seek(seek.as_bytes()).unwrap().key(),
                    format!("k{:04}", index + 1).as_bytes()
                );
            }
        }
        Ok(())
    };

    db.view(|tx| assert_boundaries(tx)).unwrap();
    db.update(|tx| assert_boundaries(tx)).unwrap();
}
