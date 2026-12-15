mod common;

use common::page_graph::{Mode, Violation, ViolationKind, check_image};
use std::path::{Path, PathBuf};

const PAGE_SIZE: usize = 1024;
const FIRST_DATA_PGID: u64 = 2;
const META_CHECKSUM_OFFSET: usize = 56;

fn put_u16(page: &mut [u8], offset: usize, value: u16) {
    page[offset..offset + 2].copy_from_slice(&value.to_le_bytes());
}

fn put_u32(page: &mut [u8], offset: usize, value: u32) {
    page[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
}

fn put_u64(page: &mut [u8], offset: usize, value: u64) {
    page[offset..offset + 8].copy_from_slice(&value.to_le_bytes());
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xCBF2_9CE4_8422_2325u64;
    for &byte in bytes {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01B3);
    }
    hash
}

fn write_meta(page: &mut [u8], slot: u64, root: u64, freelist: u64, high_water: u64, txid: u64) {
    put_u64(page, 0, slot);
    put_u16(page, 8, 0x04);
    put_u32(page, 16, 0xED0C_DAED);
    put_u32(page, 20, 2);
    put_u32(page, 24, PAGE_SIZE as u32);
    put_u64(page, 16 + 16, root);
    put_u64(page, 16 + 32, freelist);
    put_u64(page, 16 + 40, high_water);
    put_u64(page, 16 + 48, txid);
    let checksum = fnv1a64(&page[16..16 + META_CHECKSUM_OFFSET]);
    put_u64(page, 16 + META_CHECKSUM_OFFSET, checksum);
}

fn write_leaf(page: &mut [u8], entries: &[(&[u8], &[u8], u32)]) {
    put_u16(page, 8, 0x02);
    put_u16(page, 10, entries.len() as u16);
    let mut data = 16 + entries.len() * 16;
    for (index, (key, value, flags)) in entries.iter().enumerate() {
        let element = 16 + index * 16;
        put_u32(page, element, *flags);
        put_u32(page, element + 4, (data - element) as u32);
        put_u32(page, element + 8, key.len() as u32);
        put_u32(page, element + 12, value.len() as u32);
        page[data..data + key.len()].copy_from_slice(key);
        data += key.len();
        page[data..data + value.len()].copy_from_slice(value);
        data += value.len();
    }
}

fn write_branch(page: &mut [u8], entries: &[(&[u8], u64)]) {
    put_u16(page, 8, 0x01);
    put_u16(page, 10, entries.len() as u16);
    let mut data = 16 + entries.len() * 16;
    for (index, (key, child)) in entries.iter().enumerate() {
        let element = 16 + index * 16;
        put_u32(page, element, (data - element) as u32);
        put_u32(page, element + 4, key.len() as u32);
        put_u64(page, element + 8, *child);
        page[data..data + key.len()].copy_from_slice(key);
        data += key.len();
    }
}

fn write_freelist(page: &mut [u8], ids: &[u64]) {
    put_u16(page, 8, 0x10);
    put_u16(page, 10, ids.len() as u16);
    for (index, id) in ids.iter().enumerate() {
        put_u64(page, 16 + index * 8, *id);
    }
}

fn image(pages: &[Vec<u8>]) -> Vec<u8> {
    let mut stamped = pages.to_vec();
    for (index, page) in stamped.iter_mut().enumerate() {
        put_u64(page, 0, index as u64);
    }
    stamped.into_iter().flatten().collect()
}

fn blank_pages(count: usize) -> Vec<Vec<u8>> {
    vec![vec![0u8; PAGE_SIZE]; count]
}

fn valid_image() -> Vec<u8> {
    let mut pages = blank_pages(4);
    write_meta(&mut pages[0], 0, 3, 2, 4, 2);
    write_freelist(&mut pages[2], &[]);
    write_leaf(
        &mut pages[3],
        &[(b"a".as_slice(), b"1".as_slice(), 0), (b"c", b"2", 0)],
    );
    image(&pages)
}

fn violations(bytes: &[u8], mode: Mode) -> Vec<Violation> {
    match check_image(bytes, mode) {
        Ok(_) => panic!("expected page-graph violations"),
        Err(violations) => violations,
    }
}

fn has_kind(violations: &[Violation], kind: ViolationKind) -> bool {
    violations.iter().any(|violation| violation.kind == kind)
}

#[test]
fn pure_valid_image_passes_reference_and_strict() {
    let bytes = valid_image();
    let reference = check_image(&bytes, Mode::Reference).expect("reference image is valid");
    assert_eq!(reference.txid, 2);
    assert_eq!(reference.high_water, 4);
    assert_eq!(reference.reachable_pages, 1);
    assert_eq!(reference.free_pages, 0);
    check_image(&bytes, Mode::Strict).expect("strict image is valid");
}

#[test]
fn pure_page_zero_reference_is_reported() {
    let mut pages = blank_pages(4);
    write_meta(&mut pages[0], 0, 0, 2, 4, 2);
    write_freelist(&mut pages[2], &[]);
    write_leaf(&mut pages[3], &[(b"a".as_slice(), b"1".as_slice(), 0)]);
    let found = violations(&image(&pages), Mode::Reference);
    assert!(
        has_kind(&found, ViolationKind::PageZeroReference),
        "expected page-zero violation, got {found:?}"
    );
}

#[test]
fn pure_double_reference_is_reported() {
    let mut pages = blank_pages(5);
    write_meta(&mut pages[0], 0, 3, 2, 5, 2);
    write_freelist(&mut pages[2], &[]);
    write_branch(&mut pages[3], &[(b"a".as_slice(), 4), (b"b", 4)]);
    write_leaf(&mut pages[4], &[(b"aa".as_slice(), b"x".as_slice(), 0)]);
    let found = violations(&image(&pages), Mode::Reference);
    assert!(
        has_kind(&found, ViolationKind::DoubleReference),
        "expected double-reference violation, got {found:?}"
    );
}

#[test]
fn pure_leaked_page_is_reported() {
    let mut pages = blank_pages(5);
    write_meta(&mut pages[0], 0, 3, 2, 5, 2);
    write_freelist(&mut pages[2], &[]);
    write_leaf(&mut pages[3], &[(b"a".as_slice(), b"1".as_slice(), 0)]);
    let found = violations(&image(&pages), Mode::Reference);
    assert!(
        has_kind(&found, ViolationKind::LeakedPage),
        "expected leaked-page violation, got {found:?}"
    );
}

#[test]
fn pure_misordered_leaf_is_reported() {
    let mut pages = blank_pages(4);
    write_meta(&mut pages[0], 0, 3, 2, 4, 2);
    write_freelist(&mut pages[2], &[]);
    write_leaf(
        &mut pages[3],
        &[(b"c".as_slice(), b"1".as_slice(), 0), (b"a", b"2", 0)],
    );
    let found = violations(&image(&pages), Mode::Reference);
    assert!(
        has_kind(&found, ViolationKind::KeysNotIncreasing),
        "expected key-order violation, got {found:?}"
    );
}

#[test]
fn pure_strict_separator_mismatch_is_reported() {
    let mut pages = blank_pages(5);
    write_meta(&mut pages[0], 0, 3, 2, 5, 2);
    write_freelist(&mut pages[2], &[]);
    write_branch(&mut pages[3], &[(b"a".as_slice(), 4)]);
    write_leaf(&mut pages[4], &[(b"b".as_slice(), b"x".as_slice(), 0)]);

    let bytes = image(&pages);
    check_image(&bytes, Mode::Reference).expect("reference mode tolerates a one-sided separator");
    let found = violations(&bytes, Mode::Strict);
    assert!(
        has_kind(&found, ViolationKind::SeparatorMismatch),
        "expected separator-mismatch violation, got {found:?}"
    );
}

fn fixture_dir() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/bbolt/v1.4.0")
}

#[test]
fn reference_fixtures_have_no_page_graph_violations() {
    let dir = fixture_dir();
    let mut checked = 0usize;
    let entries = std::fs::read_dir(&dir)
        .unwrap_or_else(|error| panic!("read fixture dir {}: {error}", dir.display()));
    for entry in entries {
        let path = entry.expect("fixture dir entry").path();
        if path.extension().and_then(|extension| extension.to_str()) != Some("db") {
            continue;
        }
        let bytes = std::fs::read(&path)
            .unwrap_or_else(|error| panic!("read fixture {}: {error}", path.display()));
        let summary = check_image(&bytes, Mode::Reference).unwrap_or_else(|violations| {
            let details = violations
                .iter()
                .map(|violation| format!("  {violation}"))
                .collect::<Vec<_>>()
                .join("\n");
            panic!(
                "page-graph violations in {} (txid check, {} bytes):\n{details}",
                path.display(),
                bytes.len()
            );
        });
        assert!(
            summary.high_water >= FIRST_DATA_PGID,
            "fixture {} has invalid high-water {}",
            path.display(),
            summary.high_water
        );
        checked += 1;
    }
    assert!(
        checked > 0,
        "no .db fixtures found under {}; run tests/fixtures/bbolt/v1.4.0/generate.sh",
        dir.display()
    );
}
