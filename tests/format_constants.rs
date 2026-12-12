const PAGE_SOURCE: &str = include_str!("../src/common/page.rs");
const META_SOURCE: &str = include_str!("../src/common/meta.rs");
const BUCKET_SOURCE: &str = include_str!("../src/common/bucket.rs");

fn assert_contains(source: &str, needle: &str) {
    assert!(source.contains(needle), "missing contract pin: {needle}");
}

#[test]
fn page_layout_constants_are_named_and_pinned() {
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const PAGE_HEADER_SIZE: usize = 16;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const BRANCH_PAGE_ELEMENT_SIZE: usize = 16;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const LEAF_PAGE_ELEMENT_SIZE: usize = 16;",
    );
    assert_contains(PAGE_SOURCE, "pub(crate) const PAGE_ID_OFFSET: usize = 0;");
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const PAGE_FLAGS_OFFSET: usize = 8;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const PAGE_COUNT_OFFSET: usize = 10;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const PAGE_OVERFLOW_OFFSET: usize = 12;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const LEAF_ELEM_FLAGS_OFFSET: usize = 0;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const LEAF_ELEM_POS_OFFSET: usize = 4;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const LEAF_ELEM_KSIZE_OFFSET: usize = 8;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const LEAF_ELEM_VSIZE_OFFSET: usize = 12;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const BRANCH_ELEM_POS_OFFSET: usize = 0;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const BRANCH_ELEM_KSIZE_OFFSET: usize = 4;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const BRANCH_ELEM_PGID_OFFSET: usize = 8;",
    );
    assert_contains(
        PAGE_SOURCE,
        "pub(crate) const PAGE_COUNT_SENTINEL: u16 = u16::MAX;",
    );
    assert_contains(PAGE_SOURCE, "const _: () = assert!(PAGE_HEADER_SIZE == ");
    assert_contains(
        PAGE_SOURCE,
        "const _: () = assert!(BRANCH_PAGE_ELEMENT_SIZE == ",
    );
    assert_contains(
        PAGE_SOURCE,
        "const _: () = assert!(LEAF_PAGE_ELEMENT_SIZE == ",
    );
}

#[test]
fn meta_layout_constants_are_named_and_pinned() {
    assert_contains(META_SOURCE, "pub(crate) const META_PAGE_SIZE: usize = ");
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_MAGIC_OFFSET: usize = 0;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_VERSION_OFFSET: usize = 4;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_PAGE_SIZE_OFFSET: usize = 8;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_FLAGS_OFFSET: usize = 12;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_ROOT_OFFSET: usize = 16;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_FREELIST_OFFSET: usize = 32;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_PGID_OFFSET: usize = 40;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_TXID_OFFSET: usize = 48;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_CHECKSUM_OFFSET: usize = 56;",
    );
    assert_contains(
        META_SOURCE,
        "pub(crate) const META_CHECKSUM_PAYLOAD_SIZE: usize = META_CHECKSUM_OFFSET;",
    );
    assert_contains(META_SOURCE, "const _: () = assert!(META_PAGE_SIZE == 64);");
    assert_contains(
        META_SOURCE,
        "const _: () = assert!(META_CHECKSUM_PAYLOAD_SIZE == META_CHECKSUM_OFFSET);",
    );
}

#[test]
fn bucket_header_size_is_named_and_pinned() {
    assert_contains(
        BUCKET_SOURCE,
        "pub(crate) const BUCKET_HEADER_SIZE: usize = std::mem::size_of::<InBucket>();",
    );
    assert_contains(
        BUCKET_SOURCE,
        "const _: () = assert!(BUCKET_HEADER_SIZE == 16);",
    );
}
