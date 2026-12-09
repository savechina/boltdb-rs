//! Verus proof for the page-element index/header span checks performed before
//! `MappedLeafElement`/`MappedBranchElement` may read a field.
//!
//! The span proof in `page_element_verify.rs` covers the key/value payload
//! after an element header has been accepted. This module covers the earlier
//! boundary: `index < page.count`, the fixed element-header arithmetic, and the
//! requirement that the header fits inside the supplied page slice.

#![allow(unused_imports)]
#![allow(dead_code)]
use vstd::prelude::*;

verus! {

pub const LEAF_ELEMENT_SIZE: usize = 16;
pub const BRANCH_ELEMENT_SIZE: usize = 16;

/// Checked header span for element `index` of a page with `count` entries.
/// Returns the absolute `[base, base + element_size)` span only when the index
/// is in range and the header fits in `len`.
pub open spec fn element_header_span(
    page_header_size: int,
    index: int,
    count: int,
    element_size: int,
    len: int,
) -> Option<(int, int)> {
    if 0 <= index < count
        && 0 <= element_size
        && 0 <= page_header_size
        && index * element_size <= len
        && page_header_size + index * element_size <= len
        && page_header_size + index * element_size + element_size <= len
    {
        Some((
            page_header_size + index * element_size,
            page_header_size + index * element_size + element_size,
        ))
    } else {
        None
    }
}

/// An accepted element header is an ordered span inside the page.
pub proof fn lemma_element_header_span_sound(
    page_header_size: int,
    index: int,
    count: int,
    element_size: int,
    len: int,
)
    ensures
        match element_header_span(page_header_size, index, count, element_size, len) {
            Some((start, end)) => {
                0 <= start <= end <= len
                    && start == page_header_size + index * element_size
                    && end == start + element_size
            },
            None => true,
        },
{
}

/// An out-of-range index never yields a header span.
pub proof fn lemma_element_header_rejects_oob_index(
    page_header_size: int,
    index: int,
    count: int,
    element_size: int,
    len: int,
)
    requires
        index < 0 || index >= count,
    ensures
        element_header_span(page_header_size, index, count, element_size, len) == None,
{
}

/// A header that would exceed the page never yields a span.
pub proof fn lemma_element_header_rejects_short_page(
    page_header_size: int,
    index: int,
    count: int,
    element_size: int,
    len: int,
)
    requires
        0 <= index < count,
        0 <= element_size,
        0 <= page_header_size,
        page_header_size + index * element_size + element_size > len,
    ensures
        element_header_span(page_header_size, index, count, element_size, len) == None,
{
}

/// Leaf elements use the same 16-byte header rule as branch elements.
pub proof fn lemma_leaf_branch_index_rule_agrees(
    page_header_size: int,
    index: int,
    count: int,
    len: int,
)
    ensures
        element_header_span(
            page_header_size,
            index,
            count,
            LEAF_ELEMENT_SIZE as int,
            len,
        ) == element_header_span(
            page_header_size,
            index,
            count,
            BRANCH_ELEMENT_SIZE as int,
            len,
        ),
{
}

/// Executable mirror used by the production congruence pin.
#[allow(clippy::question_mark)]
pub exec fn element_header_span_exec(
    page_header_size: usize,
    index: usize,
    count: usize,
    element_size: usize,
    len: usize,
) -> (span: Option<(usize, usize)>)
    ensures
        match span {
            Some((start, end)) => element_header_span(
                page_header_size as int,
                index as int,
                count as int,
                element_size as int,
                len as int,
            ) == Some((start as int, end as int)),
            None => element_header_span(
                page_header_size as int,
                index as int,
                count as int,
                element_size as int,
                len as int,
            ) == None,
        },
{
    if index >= count {
        return None;
    }
    let offset = match index.checked_mul(element_size) {
        Some(offset) => offset,
        None => return None,
    };
    let start = match page_header_size.checked_add(offset) {
        Some(start) => start,
        None => return None,
    };
    let end = match start.checked_add(element_size) {
        Some(end) => end,
        None => return None,
    };
    if end <= len { Some((start, end)) } else { None }
}

} // verus!
