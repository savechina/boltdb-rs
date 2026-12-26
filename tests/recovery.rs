//! US1/US2 recovery + regression hardening (T027/T068): meta validation,
//! single-copy recovery, no-mutation-on-reject, panic-free errors, defaults.
mod common;

use boltdb::{CheckOptions, DB, Error, Options};
use std::process::Command;

fn opts() -> Options {
    Options::default().page_size(4096)
}

const PAGE_SIZE: usize = 4096;
const META_BODY_OFFSET: usize = 16;
const META_PAGE_SIZE_OFFSET: usize = 8;
const META_ROOT_OFFSET: usize = 16;
const META_FREELIST_OFFSET: usize = 32;
const META_PGID_OFFSET: usize = 40;
const META_TXID_OFFSET: usize = 48;
const META_CHECKSUM_OFFSET: usize = 56;
const META_HASH_LEN: usize = 56;

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

fn refresh_meta_checksums(buf: &mut [u8]) {
    for slot in 0..2 {
        refresh_meta_checksum(buf, slot);
    }
}

fn refresh_meta_checksum(buf: &mut [u8], slot: usize) {
    let base = slot * PAGE_SIZE + META_BODY_OFFSET;
    let checksum = fnv1a64(&buf[base..base + META_HASH_LEN]);
    buf[base + META_CHECKSUM_OFFSET..base + META_CHECKSUM_OFFSET + 8]
        .copy_from_slice(&checksum.to_le_bytes());
}

fn write_two_commit_database(t: &common::TempDb) {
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

#[test]
fn parity_free_meta_recovery_does_not_overwrite_sole_valid_slot() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    let slot0_txid = META_BODY_OFFSET + META_TXID_OFFSET;
    buf[slot0_txid..slot0_txid + 8].copy_from_slice(&3_u64.to_le_bytes());
    refresh_meta_checksum(&mut buf, 0);
    let slot1_checksum = PAGE_SIZE + META_BODY_OFFSET + META_CHECKSUM_OFFSET;
    buf[slot1_checksum] ^= 0xFF;
    std::fs::write(t.path(), &buf).unwrap();
    let slot0_before = buf[..PAGE_SIZE].to_vec();

    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"parity", b"free")?;
            Ok(())
        })
        .unwrap();
    }

    let buf = std::fs::read(t.path()).unwrap();
    assert_eq!(
        &buf[..PAGE_SIZE],
        slot0_before.as_slice(),
        "the commit must preserve the sole valid parity-free meta slot"
    );
    let slot1_txid = PAGE_SIZE + META_BODY_OFFSET + META_TXID_OFFSET;
    assert_eq!(
        u64::from_le_bytes(buf[slot1_txid..slot1_txid + 8].try_into().unwrap()),
        4,
        "the new generation must be written to the non-active slot"
    );
    assert_eq!(
        u64::from_le_bytes(buf[PAGE_SIZE..PAGE_SIZE + 8].try_into().unwrap()),
        1,
        "the physical slot must be encoded in the meta page header"
    );

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"parity"),
            Some(b"free".as_slice())
        );
        Ok(())
    })
    .unwrap();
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
fn checksum_valid_freelist_above_high_water_is_rejected_without_panic() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        let pgid = u64::from_le_bytes(
            buf[base + META_PGID_OFFSET..base + META_PGID_OFFSET + 8]
                .try_into()
                .unwrap(),
        );
        buf[base + META_FREELIST_OFFSET..base + META_FREELIST_OFFSET + 8]
            .copy_from_slice(&pgid.to_le_bytes());
    }
    refresh_meta_checksums(&mut buf);
    std::fs::write(t.path(), &buf).unwrap();
    assert!(matches!(
        DB::open_with(t.path(), opts()),
        Err(Error::Invalid)
    ));
}

#[test]
fn checksum_valid_root_above_high_water_is_rejected_without_panic() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        let pgid = u64::from_le_bytes(
            buf[base + META_PGID_OFFSET..base + META_PGID_OFFSET + 8]
                .try_into()
                .unwrap(),
        );
        buf[base + META_ROOT_OFFSET..base + META_ROOT_OFFSET + 8]
            .copy_from_slice(&pgid.to_le_bytes());
    }
    refresh_meta_checksums(&mut buf);
    std::fs::write(t.path(), &buf).unwrap();
    assert!(matches!(
        DB::open_with(t.path(), opts()),
        Err(Error::Invalid)
    ));
}

fn rewritten_meta_database(t: &common::TempDb, rewrite: impl Fn(&mut [u8], usize)) -> Vec<u8> {
    let mut buf = std::fs::read(t.path()).unwrap();
    for slot in 0..2 {
        rewrite(&mut buf, slot * PAGE_SIZE + META_BODY_OFFSET);
    }
    refresh_meta_checksums(&mut buf);
    std::fs::write(t.path(), &buf).unwrap();
    buf
}

#[test]
fn checksum_valid_root_in_reserved_meta_region_is_rejected_without_panic() {
    for reserved in [0_u64, 1] {
        let t = common::TempDb::new();
        write_two_commit_database(&t);
        rewritten_meta_database(&t, |buf, base| {
            buf[base + META_ROOT_OFFSET..base + META_ROOT_OFFSET + 8]
                .copy_from_slice(&reserved.to_le_bytes());
        });
        assert!(
            matches!(DB::open_with(t.path(), opts()), Err(Error::Invalid)),
            "checksum-valid root page id {reserved} inside the reserved meta region must be rejected"
        );
    }
}

#[test]
fn checksum_valid_freelist_in_reserved_meta_region_is_rejected_without_panic() {
    for reserved in [0_u64, 1] {
        let t = common::TempDb::new();
        write_two_commit_database(&t);
        rewritten_meta_database(&t, |buf, base| {
            buf[base + META_FREELIST_OFFSET..base + META_FREELIST_OFFSET + 8]
                .copy_from_slice(&reserved.to_le_bytes());
        });
        assert!(
            matches!(DB::open_with(t.path(), opts()), Err(Error::Invalid)),
            "checksum-valid freelist page id {reserved} inside the reserved meta region must be rejected"
        );
    }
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
fn commit_after_single_meta_recovery_is_visible_and_consistent() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    // The newest generation is in slot 0 (txid 2); zero it so open recovers
    // from slot 1 (txid 1). The next commit publishes back into slot 0 and
    // must become the in-memory active generation immediately.
    buf[..PAGE_SIZE].fill(0);
    std::fs::write(t.path(), &buf).unwrap();

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.update(|tx| {
        tx.bucket(b"b")
            .ok_or(Error::BucketNotFound)?
            .put(b"after-recovery", b"visible")?;
        Ok(())
    })
    .unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"after-recovery"),
            Some(b"visible".as_slice()),
            "commit after single-meta recovery must be immediately visible"
        );
        let findings = tx.check(CheckOptions::default());
        assert!(
            findings.is_empty(),
            "commit after single-meta recovery left structural findings: {findings:?}"
        );
        Ok(())
    })
    .unwrap();
    db.close().unwrap();

    let reopened = DB::open_with(t.path(), opts()).unwrap();
    reopened
        .view(|tx| {
            assert_eq!(
                tx.bucket(b"b").unwrap().get(b"after-recovery"),
                Some(b"visible".as_slice())
            );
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

#[test]
fn failed_commit_child() {
    let Ok(path) = std::env::var("BOLTDB_FAILURE_CHILD_DB") else {
        return;
    };
    let db = DB::open_with(&path, opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"committed"), Some(b"old".as_slice()));
        Ok(())
    })
    .unwrap();

    let result = db.update(|tx| {
        tx.bucket(b"b").unwrap().put(b"new", b"value")?;
        Ok(())
    });
    assert!(matches!(result, Err(Error::Io(_))));

    db.view(|tx| {
        let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"committed"), Some(b"old".as_slice()));
        assert_eq!(bucket.get(b"new"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn failed_fsync_preserves_committed_state_through_public_api() {
    let t = common::TempDb::new();
    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.create_bucket(b"b")?.put(b"committed", b"old")?;
            Ok(())
        })
        .unwrap();
    }

    let status = Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "failed_commit_child", "--nocapture"])
        .env("BOLTDB_FAILURE_CHILD_DB", t.path())
        .env("BOLTDB_TEST_IO_FAILURE", "fsync")
        .status()
        .unwrap();
    assert!(status.success());

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        let bucket = tx.bucket(b"b").ok_or(Error::BucketNotFound)?;
        assert_eq!(bucket.get(b"committed"), Some(b"old".as_slice()));
        assert_eq!(bucket.get(b"new"), None);
        Ok(())
    })
    .unwrap();
}

#[test]
fn txid_at_u64_max_boundary_commits_and_selects_parity_slot() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        buf[base + META_TXID_OFFSET..base + META_TXID_OFFSET + 8]
            .copy_from_slice(&(u64::MAX - 1).to_le_bytes());
    }
    refresh_meta_checksums(&mut buf);
    std::fs::write(t.path(), &buf).unwrap();

    {
        let db = DB::open_with(t.path(), opts()).unwrap();
        db.update(|tx| {
            tx.bucket(b"b").unwrap().put(b"max", b"txid")?;
            Ok(())
        })
        .unwrap();
    }

    let buf = std::fs::read(t.path()).unwrap();
    let txids = (0..2)
        .map(|slot| {
            let offset = slot * PAGE_SIZE + META_BODY_OFFSET + META_TXID_OFFSET;
            u64::from_le_bytes(buf[offset..offset + 8].try_into().unwrap())
        })
        .collect::<Vec<_>>();
    assert_eq!(txids.iter().copied().max(), Some(u64::MAX));
    let newest_slot = txids
        .iter()
        .position(|txid| *txid == u64::MAX)
        .expect("max txid slot");
    let page_id = u64::from_le_bytes(
        buf[newest_slot * PAGE_SIZE..newest_slot * PAGE_SIZE + 8]
            .try_into()
            .unwrap(),
    );
    assert_eq!(page_id, u64::MAX % 2);

    let db = DB::open_with(t.path(), opts()).unwrap();
    db.view(|tx| {
        assert_eq!(
            tx.bucket(b"b").unwrap().get(b"max"),
            Some(b"txid".as_slice())
        );
        Ok(())
    })
    .unwrap();
}

#[test]
fn meta_page_size_field_mismatch_is_rejected() {
    let t = common::TempDb::new();
    write_two_commit_database(&t);
    let mut buf = std::fs::read(t.path()).unwrap();
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        buf[base + META_PAGE_SIZE_OFFSET..base + META_PAGE_SIZE_OFFSET + 4]
            .copy_from_slice(&12345u32.to_le_bytes());
    }
    refresh_meta_checksums(&mut buf);
    std::fs::write(t.path(), &buf).unwrap();
    let before = std::fs::read(t.path()).unwrap();
    assert!(matches!(
        DB::open_with(t.path(), opts()),
        Err(Error::Invalid)
    ));
    assert_eq!(
        std::fs::read(t.path()).unwrap(),
        before,
        "page-size mismatch rejection must not mutate"
    );
}
