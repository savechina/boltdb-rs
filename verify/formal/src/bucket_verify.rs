//! Verus-verified mirror of the bbolt bucket-header codec
//! (`src/common/bucket.rs::InBucket`).
//!
//! Layout, little-endian: `root pgid u64 | sequence u64` (16 bytes). The proof
//! establishes that decoding an encoded header returns the encoded fields, and
//! that a short value decodes to `None`. The executable mirror is mounted by
//! `src/formal_pin.rs` and pinned to the production `InBucket`.

#![allow(unused_imports)]
use vstd::assert_seqs_equal;
use vstd::bytes::*;
use vstd::prelude::*;

verus! {

pub const BUCKET_HEADER_SIZE: usize = 16;

/// The 16-byte bucket-header image for the given fields.
pub open spec fn bucket_bytes(root: u64, sequence: u64) -> Seq<u8> {
    spec_u64_to_le_bytes(root).add(spec_u64_to_le_bytes(sequence))
}

/// Decode a bucket-header value: `(root, sequence)` when long enough, else `None`.
pub open spec fn decode_bucket(value: Seq<u8>) -> Option<(u64, u64)> {
    if value.len() < BUCKET_HEADER_SIZE {
        None
    } else {
        Some(
            (
                spec_u64_from_le_bytes(value.subrange(0, 8)),
                spec_u64_from_le_bytes(value.subrange(8, 16)),
            ),
        )
    }
}

proof fn lemma_bucket_windows(root: u64, sequence: u64)
    ensures
        bucket_bytes(root, sequence).len() == BUCKET_HEADER_SIZE,
        bucket_bytes(root, sequence).subrange(0, 8) == spec_u64_to_le_bytes(root),
        bucket_bytes(root, sequence).subrange(8, 16) == spec_u64_to_le_bytes(sequence),
{
    vstd::bytes::lemma_auto_spec_u64_to_from_le_bytes();
    let value = bucket_bytes(root, sequence);
    assert_seqs_equal!(value.subrange(0, 8) == spec_u64_to_le_bytes(root));
    assert_seqs_equal!(value.subrange(8, 16) == spec_u64_to_le_bytes(sequence));
}

/// Round-trip: decoding an encoded bucket header yields the encoded fields.
pub proof fn lemma_bucket_roundtrip(root: u64, sequence: u64)
    ensures
        decode_bucket(bucket_bytes(root, sequence)) == Some((root, sequence)),
{
    vstd::bytes::lemma_auto_spec_u64_to_from_le_bytes();
    lemma_bucket_windows(root, sequence);
}

/// Encode a bucket header. Post-condition ties the executable bytes to the spec.
pub exec fn encode_bucket_exec(root: u64, sequence: u64) -> (value: Vec<u8>)
    ensures
        value@ == bucket_bytes(root, sequence),
        value@.len() == BUCKET_HEADER_SIZE,
{
    let mut value = u64_to_le_bytes(root);
    let mut seq = u64_to_le_bytes(sequence);
    value.append(&mut seq);
    value
}

/// Decode a bucket header. The result equals the spec decode of the same bytes.
pub exec fn decode_bucket_exec(value: &[u8]) -> (decoded: Option<(u64, u64)>)
    ensures
        decoded == decode_bucket(value@),
{
    if value.len() < BUCKET_HEADER_SIZE {
        None
    } else {
        Some((u64_from_le_bytes(&value[0..8]), u64_from_le_bytes(&value[8..16])))
    }
}

} // verus!
