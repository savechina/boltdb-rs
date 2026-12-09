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
    let len: u8 = kani::any();
    let buffer = [0_u8; 1024];
    assert!(select_meta(&buffer[..len as usize], 512).is_err());
}

#[kani::proof]
#[kani::unwind(64)]
fn meta_select_highest_valid_slot() {
    let lower = Meta::new_init(512, 0);
    let upper = Meta::new_init(512, 1);
    assert_eq!(
        select_highest_valid_slot(Some(lower), Some(upper), crate::errors::Error::Invalid)
            .expect("upper wins")
            .txid(),
        1
    );
    assert_eq!(
        select_highest_valid_slot(Some(lower), None, crate::errors::Error::Invalid)
            .expect("lower survives")
            .txid(),
        0
    );
    assert_eq!(
        select_highest_valid_slot(None, Some(upper), crate::errors::Error::Invalid)
            .expect("upper survives")
            .txid(),
        1
    );
    assert!(select_highest_valid_slot(None, None, crate::errors::Error::Invalid).is_err());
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
