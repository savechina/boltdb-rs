//! Kani-only bounded proofs for the durable format boundary.

use crate::common::page::{
    MappedBranchElement, MappedLeafElement, MappedPage, PAGE_HEADER_SIZE, PageFlags, PageHeader,
};

#[kani::proof]
fn page_header_round_trips_every_bounded_value() {
    let id: u64 = kani::any();
    let count: u16 = kani::any();
    let overflow: u32 = kani::any();
    let selector: u8 = kani::any();
    let flags = match selector % 4 {
        0 => PageFlags::BRANCH_PAGE,
        1 => PageFlags::LEAF_PAGE,
        2 => PageFlags::META_PAGE,
        _ => PageFlags::FREELIST_PAGE,
    };

    let mut buffer = [0_u8; PAGE_HEADER_SIZE];
    PageHeader::write_to_buffer(&mut buffer, id, flags, count, overflow)
        .expect("a full page header always encodes");
    let decoded = PageHeader::from_bytes(&buffer).expect("valid page types always decode");

    assert_eq!(decoded.id(), id);
    assert_eq!(decoded.count(), count);
    assert_eq!(decoded.overflow(), overflow);
    assert_eq!(decoded.flags(), flags);
}

#[kani::proof]
fn truncated_page_header_is_rejected_without_out_of_bounds_access() {
    let mut buffer = [0_u8; PAGE_HEADER_SIZE];
    PageHeader::write_to_buffer(
        &mut buffer,
        0x0102_0304_0506_0708,
        PageFlags::LEAF_PAGE,
        0x0a0b,
        0x0c0d_0e0f,
    )
    .expect("full header encodes");

    let truncated = &buffer[..PAGE_HEADER_SIZE - 1];
    assert!(PageHeader::from_bytes(truncated).is_err());
}

#[kani::proof]
#[kani::unwind(4)]
fn leaf_element_spans_are_bounded() {
    let pos: u32 = kani::any();
    let key_size: u32 = kani::any();
    let value_size: u32 = kani::any();
    let mut buffer = [0_u8; 128];
    PageHeader::write_to_buffer(&mut buffer, 9, PageFlags::LEAF_PAGE, 1, 0)
        .expect("leaf header encodes");
    buffer[PAGE_HEADER_SIZE + 4..PAGE_HEADER_SIZE + 8].copy_from_slice(&pos.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 8..PAGE_HEADER_SIZE + 12].copy_from_slice(&key_size.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 12..PAGE_HEADER_SIZE + 16].copy_from_slice(&value_size.to_le_bytes());

    let element = MappedLeafElement::from_page_bytes(&buffer, 0).expect("element header decodes");
    let page = MappedPage::from_node_bytes(&buffer, 9).expect("validated leaf");
    let cached = page.leaf_element(0).expect("slot zero exists");
    assert!(page.leaf_element(1).is_err());
    // Both paths must reject the same invalid spans and return views into
    // exactly the same bytes for all bounded offsets, including zero length.
    let span = |v: &[u8]| (v.as_ptr() as usize, v.len());
    assert!(element.key().ok().map(span) == cached.key().ok().map(span));
    assert!(element.value().ok().map(span) == cached.value().ok().map(span));
    if let Ok(key) = element.key() {
        assert!(key.len() == key_size as usize);
        assert!(key.as_ptr() as usize >= buffer.as_ptr() as usize);
    }
    if let Ok(value) = element.value() {
        assert!(value.len() == value_size as usize);
        assert!(value.as_ptr() as usize >= buffer.as_ptr() as usize);
    }
}

#[kani::proof]
#[kani::unwind(4)]
fn branch_element_spans_are_bounded() {
    let pos: u32 = kani::any();
    let key_size: u32 = kani::any();
    let mut buffer = [0_u8; 128];
    PageHeader::write_to_buffer(&mut buffer, 3, PageFlags::BRANCH_PAGE, 1, 0)
        .expect("branch header encodes");
    buffer[PAGE_HEADER_SIZE..PAGE_HEADER_SIZE + 4].copy_from_slice(&pos.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 4..PAGE_HEADER_SIZE + 8].copy_from_slice(&key_size.to_le_bytes());
    buffer[PAGE_HEADER_SIZE + 8..PAGE_HEADER_SIZE + 16].copy_from_slice(&10u64.to_le_bytes());

    let element =
        MappedBranchElement::from_page_bytes(&buffer, 0).expect("branch element header decodes");
    if let Ok(key) = element.key() {
        assert!(key.len() == key_size as usize);
        assert!(key.as_ptr() as usize >= buffer.as_ptr() as usize);
    }
}
