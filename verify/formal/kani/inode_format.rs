use crate::common::inode::Inode;
use crate::common::page::{PAGE_HEADER_SIZE, PageFlags, PageHeader};
use crate::node::NodeData;

const LEAF_BODY_SIZE: usize = PAGE_HEADER_SIZE + 16 + 1 + 1;
const BRANCH_BODY_SIZE: usize = PAGE_HEADER_SIZE + 16 + 1;

#[kani::proof]
#[kani::unwind(8)]
fn leaf_node_data_encode_one() {
    let key: u8 = kani::any();
    let value: u8 = kani::any();
    let data = NodeData {
        is_leaf: true,
        pgid: 3,
        inodes: vec![Inode::new(0, 0, vec![key], vec![value])],
    };
    let mut buffer = [0_u8; 64];

    data.write_to_buffer(&mut buffer, 3, 0)
        .expect("single leaf element encodes");
    let header = PageHeader::from_bytes(&buffer).expect("leaf header decodes");
    assert_eq!(header.flags(), PageFlags::LEAF_PAGE);
    assert_eq!(header.count(), 1);
    assert_eq!(data.serialized_size(), LEAF_BODY_SIZE);
}

#[kani::proof]
#[kani::unwind(8)]
fn leaf_node_data_decode_one() {
    let key: u8 = kani::any();
    let value: u8 = kani::any();
    let mut buffer = [0_u8; LEAF_BODY_SIZE];

    PageHeader::write_to_buffer(&mut buffer, 3, PageFlags::LEAF_PAGE, 1, 0)
        .expect("leaf header encodes");
    buffer[16..20].copy_from_slice(&0_u32.to_le_bytes());
    buffer[20..24].copy_from_slice(&16_u32.to_le_bytes());
    buffer[24..28].copy_from_slice(&1_u32.to_le_bytes());
    buffer[28..32].copy_from_slice(&1_u32.to_le_bytes());
    buffer[32] = key;
    buffer[33] = value;

    let decoded = NodeData::from_page_bytes(&buffer, Some(3)).expect("leaf element decodes");
    assert!(decoded.is_leaf);
    assert_eq!(decoded.pgid, 3);
    assert_eq!(decoded.inodes.len(), 1);
    assert_eq!(decoded.inodes[0].key().as_slice(), &[key]);
    assert_eq!(decoded.inodes[0].value().as_slice(), &[value]);
}

#[kani::proof]
#[kani::unwind(8)]
fn branch_node_data_encode_one() {
    let key: u8 = kani::any();
    let data = NodeData {
        is_leaf: false,
        pgid: 5,
        inodes: vec![Inode::new(0, 10, vec![key], Vec::new())],
    };
    let mut buffer = [0_u8; 64];

    data.write_to_buffer(&mut buffer, 5, 0)
        .expect("single branch element encodes");
    let header = PageHeader::from_bytes(&buffer).expect("branch header decodes");
    assert_eq!(header.flags(), PageFlags::BRANCH_PAGE);
    assert_eq!(header.count(), 1);
    assert_eq!(data.serialized_size(), BRANCH_BODY_SIZE);
}

#[kani::proof]
#[kani::unwind(8)]
fn branch_node_data_decode_one() {
    let key: u8 = kani::any();
    let mut buffer = [0_u8; BRANCH_BODY_SIZE];

    PageHeader::write_to_buffer(&mut buffer, 5, PageFlags::BRANCH_PAGE, 1, 0)
        .expect("branch header encodes");
    buffer[16..20].copy_from_slice(&16_u32.to_le_bytes());
    buffer[20..24].copy_from_slice(&1_u32.to_le_bytes());
    buffer[24..32].copy_from_slice(&10_u64.to_le_bytes());
    buffer[32] = key;

    let decoded = NodeData::from_page_bytes(&buffer, Some(5)).expect("branch element decodes");
    assert!(!decoded.is_leaf);
    assert_eq!(decoded.pgid, 5);
    assert_eq!(decoded.inodes.len(), 1);
    assert_eq!(decoded.inodes[0].key().as_slice(), &[key]);
    assert_eq!(decoded.inodes[0].pgid(), 10);
}

#[kani::proof]
#[kani::unwind(8)]
fn branch_node_data_decode_rejects_zero_pgid() {
    let mut buffer = [0_u8; BRANCH_BODY_SIZE];
    PageHeader::write_to_buffer(&mut buffer, 5, PageFlags::BRANCH_PAGE, 1, 0)
        .expect("branch header encodes");
    buffer[16..20].copy_from_slice(&16_u32.to_le_bytes());
    buffer[20..24].copy_from_slice(&1_u32.to_le_bytes());
    buffer[32] = b'k';
    assert!(NodeData::from_page_bytes(&buffer, Some(5)).is_err());
}

#[kani::proof]
#[kani::unwind(8)]
fn leaf_node_data_decode_rejects_truncated() {
    let mut buffer = [0_u8; LEAF_BODY_SIZE];
    PageHeader::write_to_buffer(&mut buffer, 3, PageFlags::LEAF_PAGE, 1, 0)
        .expect("leaf header encodes");
    buffer[20..24].copy_from_slice(&16_u32.to_le_bytes());
    buffer[24..28].copy_from_slice(&1_u32.to_le_bytes());
    buffer[28..32].copy_from_slice(&1_u32.to_le_bytes());
    buffer[32] = b'k';
    assert!(NodeData::from_page_bytes(&buffer[..LEAF_BODY_SIZE - 1], Some(3)).is_err());
}

#[kani::proof]
#[kani::unwind(8)]
fn branch_node_data_decode_rejects_truncated() {
    let mut buffer = [0_u8; BRANCH_BODY_SIZE];
    PageHeader::write_to_buffer(&mut buffer, 5, PageFlags::BRANCH_PAGE, 1, 0)
        .expect("branch header encodes");
    buffer[16..20].copy_from_slice(&16_u32.to_le_bytes());
    buffer[20..24].copy_from_slice(&1_u32.to_le_bytes());
    buffer[24..32].copy_from_slice(&10_u64.to_le_bytes());
    buffer[32] = b'k';
    assert!(NodeData::from_page_bytes(&buffer[..BRANCH_BODY_SIZE - 1], Some(5)).is_err());
}
