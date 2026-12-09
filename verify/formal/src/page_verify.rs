//! Verus-verified mirror of the bbolt page-header codec
//! (`src/common/page.rs::PageHeader`).
//!
//! Layout, little-endian: `pgid u64 | flags u16 | count u16 | overflow u32`.
//! The proof establishes, for every field value and every valid page flag, that
//! decoding the 16-byte image written by the encoder returns exactly the encoded
//! fields, and that a short image decodes to `None`. The executable mirror is
//! the same physical file mounted by `src/formal_pin.rs` (plain cargo) and pinned
//! byte-for-byte to the production `PageHeader`.

#![allow(unused_imports)]
use vstd::assert_seqs_equal;
use vstd::bytes::*;
use vstd::prelude::*;

verus! {

pub const PAGE_HEADER_SIZE: usize = 16;

/// The four page flags bbolt accepts, as raw little-endian bits
/// (`BRANCH=0x01, LEAF=0x02, META=0x04, FREELIST=0x10`).
pub open spec fn valid_flag(raw: u16) -> bool {
    raw == 0x01u16 || raw == 0x02u16 || raw == 0x04u16 || raw == 0x10u16
}

/// The 16-byte page-header image for the given fields.
pub open spec fn header_bytes(id: u64, flags_raw: u16, count: u16, overflow: u32) -> Seq<u8> {
    spec_u64_to_le_bytes(id)
        .add(spec_u16_to_le_bytes(flags_raw))
        .add(spec_u16_to_le_bytes(count))
        .add(spec_u32_to_le_bytes(overflow))
}

/// Decode a page-header image: the four fields when long enough and the flag is
/// one of the four valid page types, else `None`.
pub open spec fn decode_header(bytes: Seq<u8>) -> Option<(u64, u16, u16, u32)> {
    if bytes.len() < PAGE_HEADER_SIZE {
        None
    } else {
        let id = spec_u64_from_le_bytes(bytes.subrange(0, 8));
        let flags_raw = spec_u16_from_le_bytes(bytes.subrange(8, 10));
        let count = spec_u16_from_le_bytes(bytes.subrange(10, 12));
        let overflow = spec_u32_from_le_bytes(bytes.subrange(12, 16));
        if valid_flag(flags_raw) {
            Some((id, flags_raw, count, overflow))
        } else {
            None
        }
    }
}

/// A 16-byte image is always long enough, and its four field windows are the
/// field encodings.
proof fn lemma_header_windows(id: u64, flags_raw: u16, count: u16, overflow: u32)
    ensures
        header_bytes(id, flags_raw, count, overflow).len() == PAGE_HEADER_SIZE,
        header_bytes(id, flags_raw, count, overflow).subrange(0, 8) == spec_u64_to_le_bytes(id),
        header_bytes(id, flags_raw, count, overflow).subrange(8, 10) == spec_u16_to_le_bytes(
            flags_raw,
        ),
        header_bytes(id, flags_raw, count, overflow).subrange(10, 12) == spec_u16_to_le_bytes(
            count,
        ),
        header_bytes(id, flags_raw, count, overflow).subrange(12, 16) == spec_u32_to_le_bytes(
            overflow,
        ),
{
    vstd::bytes::lemma_auto_spec_u16_to_from_le_bytes();
    vstd::bytes::lemma_auto_spec_u32_to_from_le_bytes();
    vstd::bytes::lemma_auto_spec_u64_to_from_le_bytes();
    let bytes = header_bytes(id, flags_raw, count, overflow);
    assert_seqs_equal!(bytes.subrange(0, 8) == spec_u64_to_le_bytes(id));
    assert_seqs_equal!(bytes.subrange(8, 10) == spec_u16_to_le_bytes(flags_raw));
    assert_seqs_equal!(bytes.subrange(10, 12) == spec_u16_to_le_bytes(count));
    assert_seqs_equal!(bytes.subrange(12, 16) == spec_u32_to_le_bytes(overflow));
}

/// Round-trip: decoding an encoded header yields the encoded fields, for every
/// field value and every valid page flag.
pub proof fn lemma_header_roundtrip(id: u64, flags_raw: u16, count: u16, overflow: u32)
    requires
        valid_flag(flags_raw),
    ensures
        decode_header(header_bytes(id, flags_raw, count, overflow)) == Some(
            (id, flags_raw, count, overflow),
        ),
{
    vstd::bytes::lemma_auto_spec_u16_to_from_le_bytes();
    vstd::bytes::lemma_auto_spec_u32_to_from_le_bytes();
    vstd::bytes::lemma_auto_spec_u64_to_from_le_bytes();
    lemma_header_windows(id, flags_raw, count, overflow);
}

/// Encode a page header. Post-condition ties the executable bytes to the spec.
pub exec fn encode_header_exec(
    id: u64,
    flags_raw: u16,
    count: u16,
    overflow: u32,
) -> (bytes: Vec<u8>)
    ensures
        bytes@ == header_bytes(id, flags_raw, count, overflow),
        bytes@.len() == PAGE_HEADER_SIZE,
{
    let mut bytes = u64_to_le_bytes(id);
    let mut flags = u16_to_le_bytes(flags_raw);
    bytes.append(&mut flags);
    let mut cnt = u16_to_le_bytes(count);
    bytes.append(&mut cnt);
    let mut over = u32_to_le_bytes(overflow);
    bytes.append(&mut over);
    bytes
}

/// Decode a page header. The result equals the spec decode of the same bytes.
pub exec fn decode_header_exec(bytes: &[u8]) -> (decoded: Option<(u64, u16, u16, u32)>)
    ensures
        decoded == decode_header(bytes@),
{
    if bytes.len() < PAGE_HEADER_SIZE {
        return None;
    }
    let id = u64_from_le_bytes(&bytes[0..8]);
    let flags_raw = u16_from_le_bytes(&bytes[8..10]);
    let count = u16_from_le_bytes(&bytes[10..12]);
    let overflow = u32_from_le_bytes(&bytes[12..16]);
    if flags_raw == 0x01u16 || flags_raw == 0x02u16 || flags_raw == 0x04u16 || flags_raw == 0x10u16 {
        Some((id, flags_raw, count, overflow))
    } else {
        None
    }
}

} // verus!
