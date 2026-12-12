#![no_main]

use arbitrary::Arbitrary;
use boltdb::{DB, Options};
use libfuzzer_sys::fuzz_target;

const PAGE_SIZE: usize = 4096;
const META_BODY_OFFSET: usize = 16;
const META_ROOT_OFFSET: usize = 16;
const META_FREELIST_OFFSET: usize = 32;
const META_PGID_OFFSET: usize = 40;
const META_TXID_OFFSET: usize = 48;
const META_CHECKSUM_OFFSET: usize = 56;
const META_HASH_LEN: usize = 56;

#[derive(Debug, Arbitrary)]
struct MetaMutation {
    root: u64,
    freelist: u64,
    pgid: u64,
    txid: u64,
    page_size: u32,
}

fn refresh_checksums(buf: &mut [u8]) {
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        let mut hash = 0xcbf2_9ce4_8422_2325_u64;
        for byte in &buf[base..base + META_HASH_LEN] {
            hash ^= u64::from(*byte);
            hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
        }
        buf[base + META_CHECKSUM_OFFSET..base + META_CHECKSUM_OFFSET + 8]
            .copy_from_slice(&hash.to_le_bytes());
    }
}

fuzz_target!(|mutation: MetaMutation| {
    let dir = tempfile::tempdir().expect("meta fuzz directory");
    let path = dir.path().join("meta.db");
    {
        let db = DB::open_with(&path, Options::default().page_size(PAGE_SIZE as usize))
            .expect("create meta fuzz database");
        db.update(|tx| {
            tx.create_bucket(b"probe")?.put(b"k", b"v")?;
            Ok(())
        })
        .expect("seed meta fuzz database");
    }

    let mut buf = std::fs::read(&path).expect("read meta fuzz database");
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        buf[base + META_ROOT_OFFSET..base + META_ROOT_OFFSET + 8]
            .copy_from_slice(&mutation.root.to_le_bytes());
        buf[base + META_FREELIST_OFFSET..base + META_FREELIST_OFFSET + 8]
            .copy_from_slice(&mutation.freelist.to_le_bytes());
        buf[base + META_PGID_OFFSET..base + META_PGID_OFFSET + 8]
            .copy_from_slice(&mutation.pgid.to_le_bytes());
        buf[base + META_TXID_OFFSET..base + META_TXID_OFFSET + 8]
            .copy_from_slice(&mutation.txid.to_le_bytes());
        let page_size_offset = base + 8;
        buf[page_size_offset..page_size_offset + 4]
            .copy_from_slice(&mutation.page_size.to_le_bytes());
    }
    refresh_checksums(&mut buf);
    std::fs::write(&path, &buf).expect("write mutated meta fuzz database");

    if let Ok(db) = DB::open_with(&path, Options::default().page_size(PAGE_SIZE)) {
        let _ = db.view(|tx| {
            let _ = tx.stats();
            tx.for_each(|_, _| Ok(()))?;
            Ok(())
        });
        let _ = db.update(|tx| {
            let _ = tx.stats();
            tx.create_bucket(b"post-open")?;
            Ok(())
        });
        let _ = db.stats();
        let _ = db.sync();
        db.close().ok();
    }
});
