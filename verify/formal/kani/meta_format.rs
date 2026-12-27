use crate::common::bucket::InBucket;
use crate::common::meta::{Meta, select_highest_valid_slot, select_meta};
use crate::common::types::{MAGIC, VERSION};

const BODY_SIZE: usize = 80;

#[kani::proof]
fn meta_body_decode_bounds() {
    let root: u64 = kani::any();
    let sequence: u64 = kani::any();
    let freelist: u64 = kani::any();
    let pgid: u64 = kani::any();
    let txid: u64 = kani::any();
    let mut buffer = [0_u8; BODY_SIZE];

    buffer[16..20].copy_from_slice(&MAGIC.to_le_bytes());
    buffer[20..24].copy_from_slice(&VERSION.to_le_bytes());
    buffer[24..28].copy_from_slice(&512_u32.to_le_bytes());
    buffer[28..32].copy_from_slice(&0_u32.to_le_bytes());
    buffer[32..48].copy_from_slice(&InBucket::new(root, sequence).to_value());
    buffer[48..56].copy_from_slice(&freelist.to_le_bytes());
    buffer[56..64].copy_from_slice(&pgid.to_le_bytes());
    buffer[64..72].copy_from_slice(&txid.to_le_bytes());
    buffer[72..80].copy_from_slice(&0_u64.to_le_bytes());

    let decoded = Meta::from_page_body(&buffer).expect("bounded meta body decodes");
    assert_eq!(decoded.magic(), MAGIC);
    assert_eq!(decoded.version(), VERSION);
    assert_eq!(decoded.page_size(), 512);
    assert_eq!(decoded.root_bucket().root_page(), root);
    assert_eq!(decoded.root_bucket().in_sequence(), sequence);
    assert_eq!(decoded.freelist(), freelist);
    assert_eq!(decoded.pgid(), pgid);
    assert_eq!(decoded.txid(), txid);
}

#[kani::proof]
fn meta_short_body_rejected() {
    let len: u8 = kani::any();
    kani::assume(len < BODY_SIZE as u8);
    let buffer = [0_u8; BODY_SIZE];
    assert!(Meta::from_page_body(&buffer[..len as usize]).is_err());
}

#[kani::proof]
#[kani::unwind(64)]
fn meta_new_init_validates() {
    let meta = Meta::new_init(512, 2);
    assert!(meta.validate().is_ok());
}

#[kani::proof]
#[kani::unwind(64)]
fn meta_checksum_mismatch_rejected() {
    let mut meta = Meta::new_init(512, 7);
    meta.set_checksum(meta.sum64() ^ 1);
    assert!(meta.validate().is_err());
}

#[kani::proof]
fn meta_select_rejects_short_buffer() {
    // Sparse reads need a full second page, even if its header would fit.
    let file_len: usize = kani::any();
    let page_size: usize = kani::any();
    let fits = crate::common::meta::slots_fit(file_len, page_size);
    assert_eq!(
        fits,
        page_size >= BODY_SIZE && page_size.checked_mul(2).is_some_and(|end| end <= file_len)
    );
    if fits {
        assert!(page_size + BODY_SIZE <= file_len);
    }
    let len: u8 = kani::any();
    let buffer = [0_u8; 1024];
    assert!(select_meta(&buffer[..len as usize], 512).is_err());
}

/// Selection receives already validated slots. Vary both transaction IDs
/// independently, including ties, zero, and u64::MAX. Checksum validation
/// belongs to the separate metadata encoding and corruption harnesses.
#[kani::proof]
#[kani::unwind(4)]
fn meta_select_highest_valid_slot() {
    let a: u64 = kani::any();
    let b: u64 = kani::any();
    let mut lower = Meta::default();
    let mut upper = Meta::default();
    lower.set_txid(a);
    upper.set_txid(b);
    let select = |lo, hi| select_highest_valid_slot(lo, hi, crate::errors::Error::Invalid);
    assert!(select(Some(lower), Some(upper)).is_ok_and(|meta| meta.txid() == a.max(b)));
    assert!(select(Some(lower), None).is_ok_and(|meta| meta.txid() == a));
    assert!(select(None, Some(upper)).is_ok_and(|meta| meta.txid() == b));
    assert!(matches!(
        select(None, None),
        Err(crate::errors::Error::Invalid)
    ));
}

/// Concrete encode/decode/validate round-trip for one metadata slot. The
/// checksum is real here; the dual-slot choice is proved separately by
/// `meta_select_highest_valid_slot`.
#[kani::proof]
#[kani::unwind(64)]
fn meta_write_then_decode_concrete() {
    let page_size = 512;
    let mut buffer = [0_u8; 512];
    Meta::new_init(page_size, 0)
        .write_to_buffer(&mut buffer, true)
        .expect("meta writes");
    let decoded = Meta::from_page_body(&buffer).expect("meta decodes");
    assert_eq!(decoded.txid(), 0);
    assert_eq!(decoded.page_size(), page_size as u32);
    assert!(decoded.validate().is_ok());
}
