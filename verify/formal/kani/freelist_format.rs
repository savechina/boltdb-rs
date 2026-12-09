use crate::common::page::{
    PAGE_HEADER_SIZE, PGID_SIZE, decode_freelist_page, encode_freelist_page, freelist_header_count,
    freelist_ids_start,
};

#[kani::proof]
#[kani::unwind(6)]
fn array_freelist_page_roundtrip() {
    let count: u8 = kani::any();
    kani::assume(count <= 4);
    let mut ids = Vec::new();
    let mut index = 0_u8;
    while index < count {
        ids.push(10 + index as u64);
        index += 1;
    }

    let mut buffer = [0_u8; 128];
    encode_freelist_page(&mut buffer, 7, 0, &ids).expect("bounded freelist encodes");
    let decoded = decode_freelist_page(&buffer, 7).expect("bounded freelist decodes");
    assert_eq!(decoded.len(), ids.len());
    let mut index = 0_u8;
    while index < count {
        assert!(decoded[index as usize] == ids[index as usize]);
        index += 1;
    }
}

#[kani::proof]
fn freelist_decode_is_panic_free() {
    let buffer = [0_u8; 128];
    let page_id: u64 = kani::any();
    let _ = decode_freelist_page(&buffer, page_id);
}

#[kani::proof]
fn freelist_overflow_marker_boundary() {
    let count: usize = kani::any();
    kani::assume(count <= 0xFFFF);
    let expected_header = if count < 0xFFFF {
        count as u16
    } else {
        u16::MAX
    };
    let expected_start = if count < 0xFFFF {
        PAGE_HEADER_SIZE
    } else {
        PAGE_HEADER_SIZE + PGID_SIZE
    };
    assert_eq!(freelist_header_count(count), expected_header);
    assert_eq!(freelist_ids_start(count), expected_start);
}
