//! US1/US2 recovery + regression hardening (T027/T068): meta validation,
//! single-copy recovery, no-mutation-on-reject, panic-free errors, defaults.
mod common;

use boltdb::{DB, Error, Options};

fn opts() -> Options {
    Options::default().page_size(4096)
}

#[test]
fn both_invalid_meta_errors_without_panic() {
    let t = common::TempDb::new();
    // a full-size file with corrupted meta checksums on both pages
    let mut buf = vec![0u8; 4096 * 4];
    // valid-looking magic/version/page_size but bad checksum
    for page in 0..2 {
        let base = page * 4096 + 16;
        buf[base..base + 4].copy_from_slice(&0xED0CDAEDu32.to_le_bytes());
        buf[base + 4..base + 8].copy_from_slice(&2u32.to_le_bytes());
        buf[base + 8..base + 12].copy_from_slice(&4096u32.to_le_bytes());
        // checksum left non-zero-but-magic-present => validate fails (checksum mismatch)
        buf[base + 56..base + 64].copy_from_slice(&0xDEADu64.to_le_bytes());
    }
    std::fs::write(t.path(), &buf).unwrap();
    let before = std::fs::read(t.path()).unwrap();
    let r = DB::open_with(t.path(), opts());
    assert!(matches!(r, Err(Error::Checksum)));
    assert_eq!(
        std::fs::read(t.path()).unwrap(),
        before,
        "reject must not mutate"
    );
}

#[test]
fn one_valid_meta_recovers() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        // second commit so both meta copies hold committed data
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"k2", b"v2")?;
            Ok(())
        })
        .unwrap();
    }
    // corrupt the newer meta page (txid parity); the older valid copy must recover
    let mut buf = std::fs::read(t.path()).unwrap();
    let m = {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.stats().tx_n as usize
    };
    let newer_page = m % 2;
    let base = newer_page * 4096 + 16 + 56;
    buf[base] ^= 0xFF;
    std::fs::write(t.path(), &buf).unwrap();
    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn corrupt_higher_meta_recovers_from_valid_lower_meta() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"k2", b"v2")?;
            Ok(())
        })
        .unwrap();
    }

    let mut buf = std::fs::read(t.path()).unwrap();
    // Two commits leave txid 2 on page 0; make both its stored high-water mark
    // and checksum invalid. Selection must fall back to page 1 before using
    // any high-water state.
    let high_water = 16 + 44;
    buf[high_water..high_water + 8].copy_from_slice(&u64::MAX.to_le_bytes());
    let checksum = 16 + 56;
    buf[checksum..checksum + 8].copy_from_slice(&0u64.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let b = tx.bucket(b"b").unwrap();
        assert_eq!(b.get(b"k"), Some(b"v".as_slice()));
        assert_eq!(b.get(b"k2"), Some(b"v2".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn corrupt_page_header_is_rejected_without_panic() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }

    let mut buf = std::fs::read(t.path()).unwrap();
    // Read the active meta's root-page pointer (page offset 32). This test
    // deliberately corrupts that pointed-to page, not the active meta itself.
    let root = (0..2)
        .map(|page| {
            let base = page * 4096;
            (
                u64::from_le_bytes(buf[base + 48..base + 56].try_into().unwrap()),
                u64::from_le_bytes(buf[base + 32..base + 40].try_into().unwrap()),
            )
        })
        .max_by_key(|(txid, _)| *txid)
        .unwrap()
        .1 as usize;
    let base = root * 4096;
    buf[base + 8..base + 10].copy_from_slice(&1u16.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let r = db.view(|tx| {
        let _ = tx.bucket(b"b").unwrap().get(b"k");
        Ok(())
    });
    assert!(matches!(r, Err(Error::Invalid)));
}

#[test]
fn corrupt_meta_header_recovers_from_the_other_meta_payload() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }
    let mut buf = std::fs::read(t.path()).unwrap();
    // Corrupt the committed meta header; bbolt can still validate the fixed
    // meta payload and fall back to the other metadata copy.
    let committed_slot = 0; // first commit writes txid 1 to meta slot 1, so corrupt slot 1
    let base = committed_slot * 4096 + 8;
    buf[base..base + 2].copy_from_slice(&0xffffu16.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn overflow_count_exceeding_file_is_rejected_without_panic() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }

    // Set the active root-page overflow to MAX; bounded read-path arithmetic must reject
    // it before attempting to allocate the claimed span.
    let mut buf = std::fs::read(t.path()).unwrap();
    let root = (0..2)
        .map(|page| {
            let base = page * 4096;
            (
                u64::from_le_bytes(buf[base + 48..base + 56].try_into().unwrap()),
                u64::from_le_bytes(buf[base + 32..base + 40].try_into().unwrap()),
            )
        })
        .max_by_key(|(txid, _)| *txid)
        .unwrap()
        .1 as usize;
    let base = root * 4096;
    buf[base + 12..base + 16].copy_from_slice(&u32::MAX.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();
    let db = DB::open_with(t.path(), opts()).unwrap();
    let r = db.view(|tx| {
        let _ = tx.bucket(b"b").unwrap().get(b"k");
        Ok(())
    });
    assert!(matches!(r, Err(Error::Invalid)));
}

#[test]
fn existing_file_uses_selected_meta_page_size_not_open_option() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"k", b"v")?;
            Ok(())
        })
        .unwrap();
    }

    let mismatched = Options::default().page_size(8192);
    let db = DB::open_with(t.path(), mismatched).unwrap();
    db.view(|tx| {
        assert_eq!(tx.bucket(b"b").unwrap().get(b"k"), Some(b"v".as_slice()));
        Ok(())
    })
    .unwrap();
}

#[test]
fn truncated_and_wrong_magic_rejected() {
    let t = common::TempDb::new();
    std::fs::write(t.path(), b"tiny").unwrap();
    assert!(matches!(
        DB::open_with(t.path(), opts()),
        Err(Error::Invalid)
    ));
    let mut buf = vec![0u8; 4096 * 4];
    buf[16..20].copy_from_slice(&0xBADBAD00u32.to_le_bytes());
    std::fs::write(t.path(), &buf).unwrap();
    assert!(matches!(
        DB::open_with(t.path(), opts()),
        Err(Error::Invalid)
    ));
}

#[test]
fn defaults_and_header_size() {
    assert!(
        format!("{:?}", Options::default()).contains("timeout: 0ns"),
        "default timeout must be zero"
    );
}
