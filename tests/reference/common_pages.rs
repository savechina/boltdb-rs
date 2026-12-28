use super::{PageFlags, PageHeader};
use std::{env, fs};

#[test]
fn paired() {
    let labels = [1, 2, 4, 16, 20000].map(|bits| {
        PageHeader {
            id: 0,
            flags: PageFlags::from_bits_retain(bits),
            count: 0,
            overflow: 0,
        }
        .type_label()
    });
    assert_eq!(
        labels,
        ["branch", "leaf", "meta", "freelist", "unknown<4e20>"]
    );
    let mut image = [0; 16];
    PageHeader::write_to_buffer(&mut image, 256, PageFlags::empty(), 0, 0).unwrap();
    let dump = crate::surgery::xray::dump_page(&image, 4096, 0);
    let mut result = vec![1, 2];
    crate::freelist::merge_page_ids(&mut result, vec![2, 3]);
    assert_eq!(result, [1, 2, 2, 3]);
    let Ok(input) = env::var("BOLTDB_COMMON_INPUT") else {
        return;
    };
    let cases: Vec<[Vec<u64>; 2]> = serde_json::from_slice(&fs::read(input).unwrap()).unwrap();
    let mut merged = vec![];
    for [mut a, b] in cases {
        crate::freelist::merge_page_ids(&mut a, b);
        merged.push(a);
    }
    let out = serde_json::json!({"TestPage_typ":labels,"TestPage_dump":[dump],
 "TestPgids_merge":&merged[..2],"TestPgids_merge_quick":&merged[2..]});
    fs::write(
        env::var("BOLTDB_COMMON_OUTPUT").unwrap(),
        serde_json::to_vec(&out).unwrap(),
    )
    .unwrap();
}
