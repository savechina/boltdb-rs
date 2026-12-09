//! Verus proof of the page-element span arithmetic used by the mapped leaf and
//! branch element decoders (`src/common/page.rs`).
//!
//! A page element stores a key/value offset relative to its own 16-byte element
//! header. All address arithmetic must be checked: `base + pos`, then
//! `+ key_size`, then `+ value_size`. The executable mirror is mounted by
//! `src/formal_pin.rs` so the proof and production codec share one physical
//! source.

#![allow(unused_imports)]
use vstd::prelude::*;

verus! {

/// Key span for a leaf or branch element. `base` is the element header's byte
/// offset; `pos` is relative to that base.
pub open spec fn key_span(base: int, pos: int, key_size: int, len: int) -> Option<(int, int)> {
    if 0 <= base && 0 <= pos && 0 <= key_size
        && base + pos <= len
        && base + pos + key_size <= len
    {
        Some((base + pos, base + pos + key_size))
    } else {
        None
    }
}

/// Value span for a leaf element: it starts after the key.
pub open spec fn value_span(
    base: int,
    pos: int,
    key_size: int,
    value_size: int,
    len: int,
) -> Option<(int, int)> {
    if 0 <= base && 0 <= pos && 0 <= key_size && 0 <= value_size
        && pos + key_size <= 0xFFFF_FFFF
        && base + pos + key_size <= len
        && base + pos + key_size + value_size <= len
    {
        Some((base + pos + key_size, base + pos + key_size + value_size))
    } else {
        None
    }
}

/// A returned key span is ordered and fully inside the page.
pub proof fn lemma_key_span_sound(base: int, pos: int, key_size: int, len: int)
    ensures
        match key_span(base, pos, key_size, len) {
            Some((start, end)) => 0 <= start <= end <= len,
            None => true,
        },
{
}

/// A returned value span is ordered and fully inside the page.
pub proof fn lemma_value_span_sound(
    base: int,
    pos: int,
    key_size: int,
    value_size: int,
    len: int,
)
    ensures
        match value_span(base, pos, key_size, value_size, len) {
            Some((start, end)) => 0 <= start <= end <= len,
            None => true,
        },
{
}

/// If the checked key arithmetic exceeds the page, the proof returns `None`.
pub proof fn lemma_key_span_rejects_out_of_page(
    base: int,
    pos: int,
    key_size: int,
    len: int,
)
    requires
        base < 0 || pos < 0 || key_size < 0 || base + pos > len || base + pos + key_size > len,
    ensures
        key_span(base, pos, key_size, len) == None,
{
}

/// If the checked value arithmetic exceeds the page, the proof returns `None`.
pub proof fn lemma_value_span_rejects_out_of_page(
    base: int,
    pos: int,
    key_size: int,
    value_size: int,
    len: int,
)
    requires
        base < 0 || pos < 0 || key_size < 0 || value_size < 0
            || pos + key_size > 0xFFFF_FFFF
            || base + pos + key_size > len
            || base + pos + key_size + value_size > len,
    ensures
        value_span(base, pos, key_size, value_size, len) == None,
{
}

/// Executable key-span mirror. Post-condition is the mathematical span.
pub exec fn key_span_exec(
    base: usize,
    pos: u32,
    key_size: u32,
    len: usize,
) -> (span: Option<(usize, usize)>)
    ensures
        match span {
            Some((start, end)) => key_span(base as int, pos as int, key_size as int, len as int)
                == Some((start as int, end as int)),
            None => key_span(base as int, pos as int, key_size as int, len as int) == None,
        },
{
    let pos = pos as usize;
    if base > usize::MAX - pos {
        return None;
    }
    let start = base + pos;
    let key_size = key_size as usize;
    if start > usize::MAX - key_size {
        return None;
    }
    let end = start + key_size;
    if end <= len { Some((start, end)) } else { None }
}

/// Executable value-span mirror. Post-condition is the mathematical span.
pub exec fn value_span_exec(
    base: usize,
    pos: u32,
    key_size: u32,
    value_size: u32,
    len: usize,
) -> (span: Option<(usize, usize)>)
    ensures
        match span {
            Some((start, end)) => value_span(
                base as int,
                pos as int,
                key_size as int,
                value_size as int,
                len as int,
            ) == Some((start as int, end as int)),
            None => value_span(
                base as int,
                pos as int,
                key_size as int,
                value_size as int,
                len as int,
            ) == None,
        },
{
    if pos as u64 + key_size as u64 > u32::MAX as u64 {
        return None;
    }
    let pos = pos as usize;
    if base > usize::MAX - pos {
        return None;
    }
    let start = base + pos;
    let key_size = key_size as usize;
    if start > usize::MAX - key_size {
        return None;
    }
    let key_end = start + key_size;
    let value_size = value_size as usize;
    if key_end > usize::MAX - value_size {
        return None;
    }
    let end = key_end + value_size;
    if end <= len { Some((key_end, end)) } else { None }
}

} // verus!
