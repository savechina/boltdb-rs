use crate::common::bucket::InBucket;

#[kani::proof]
fn bucket_header_roundtrip() {
    let root: u64 = kani::any();
    let sequence: u64 = kani::any();
    let value = InBucket::new(root, sequence).to_value();
    let decoded = InBucket::from_value(&value).expect("16-byte bucket header decodes");

    assert_eq!(decoded.root_page(), root);
    assert_eq!(decoded.in_sequence(), sequence);
}

#[kani::proof]
fn short_bucket_header_rejected() {
    let len: u8 = kani::any();
    kani::assume(len < 16);
    let buffer = [0_u8; 16];
    assert!(InBucket::from_value(&buffer[..len as usize]).is_err());
}
