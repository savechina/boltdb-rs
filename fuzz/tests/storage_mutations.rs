use boltdb_fuzz::{BucketField, InodeField, StructuredMutation, apply_structured_mutations};

fn leaf() -> Vec<u8> {
    // Two elements. The second bucket's value follows a three-byte key
    // and is not adjacent to the element table.
    let mut buf = vec![0; 4096];
    buf[8] = 2;
    buf[10] = 2;
    buf[20] = 32;
    buf[24] = 1;
    buf[28] = 15;
    buf[32] = 1;
    buf[36] = 32;
    buf[40] = 3;
    buf[44] = 16;
    buf[64..67].copy_from_slice(b"key");
    buf
}

#[test]
fn leaf_mutations_change_only_the_named_word() {
    for (field, offset) in [(InodeField::Flags, 32), (InodeField::Pos, 36)] {
        let mut actual = leaf();
        let mut expected = actual.clone();
        expected[offset..offset + 4].fill(0xff);
        apply_structured_mutations(
            &mut actual,
            &[StructuredMutation::LeafInode {
                page: 0,
                element: 1,
                field,
                value: u64::MAX,
            }],
        );
        assert!(actual == expected, "{field:?} offset");
    }
}

#[test]
fn bucket_mutations_follow_relative_positions_and_skip_invalid_spans() {
    for (field, offset) in [(BucketField::RootPgid, 67), (BucketField::Sequence, 75)] {
        let mutation = StructuredMutation::BucketHeader {
            page: 0,
            element: 0,
            field,
            value: u64::MAX,
        };
        let mut actual = leaf();
        let mut expected = actual.clone();
        expected[offset..offset + 8].fill(0xff);
        apply_structured_mutations(&mut actual, std::slice::from_ref(&mutation));
        assert!(actual == expected, "{field:?} offset");
        for (at, value) in [
            (36, 0),
            (36, u32::MAX),
            (40, u32::MAX),
            (44, u32::MAX),
            (44, 15),
        ] {
            let mut damaged = leaf();
            damaged[at..at + 4].copy_from_slice(&value.to_le_bytes());
            let before = damaged.clone();
            apply_structured_mutations(&mut damaged, std::slice::from_ref(&mutation));
            assert!(damaged == before, "{field:?} wrote through a bad span");
        }
    }
}

#[test]
fn metadata_identity_mutation_preserves_a_valid_bbolt_page() {
    use boltdb_fuzz::targets::{MetaMutation, mutate_meta};
    let image = boltdb_fuzz::build_reference_image(0);
    for offset in [16, 4096 + 16] {
        let original = &image[offset..offset + 64];
        let word = |i| u64::from_le_bytes(original[i..i + 8].try_into().unwrap());
        let mut actual = original.to_vec();
        mutate_meta(
            &mut actual,
            &MetaMutation {
                root: word(16),
                freelist: word(32),
                pgid: word(40),
                txid: word(48),
                page_size: 4096,
            },
        );
        assert_eq!(actual, original);
    }
}

#[test]
fn nested_remap_and_bucket_cycles_are_replayable() {
    for (target, tag) in [
        ("nested_bucket_model", b'D'),
        ("malformed_file_recovery", b'C'),
    ] {
        for depth in [0, 1, 62] {
            for selector in [0, 14] {
                let bytes = [tag, depth, selector];
                assert!(
                    boltdb_fuzz::targets::input_debug(target, &bytes)
                        .unwrap()
                        .contains("NestedPath")
                );
                assert!(boltdb_fuzz::replay(target, &bytes));
            }
        }
    }
}

#[test]
fn reference_images_are_replayed_as_files() {
    let image = boltdb_fuzz::build_reference_image(1);
    for data in [image.as_slice(), &image[..image.len() / 2]] {
        assert_eq!(
            boltdb_fuzz::targets::input_debug("malformed_file_recovery", data).as_deref(),
            Some("RawDatabase")
        );
        assert!(boltdb_fuzz::replay("malformed_file_recovery", data));
    }
}

#[test]
fn replay_recovery_seed_02() {
    let image = include_bytes!("../corpus/malformed_file_recovery/seed-02");
    assert!(boltdb_fuzz::replay("malformed_file_recovery", image));
}

#[test]
fn retained_meta_header_may_stay_misflagged_like_bbolt() {
    use boltdb_fuzz::probe_database;

    // bbolt validates the meta body and never the inactive page header: a
    // branch flag on page 0 opens, commits and reopens identically in Go
    // v1.4.0 while the header stays untouched.
    let mut image = boltdb_fuzz::build_reference_image(0);
    image[8..10].copy_from_slice(&1u16.to_le_bytes());
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("misflagged.db");
    std::fs::write(&path, &image).unwrap();
    let probe = probe_database(&path);
    assert!(probe.opened);
    assert_eq!(probe.page_classes[0].as_deref(), Some("branch"));
    assert!(probe.retained_invalid.is_none());
    assert!(boltdb_fuzz::replay("malformed_file_recovery", &image));
    let regression =
        include_bytes!("../regressions/malformed_file_recovery/branch-flagged-retained-meta");
    assert!(boltdb_fuzz::replay("malformed_file_recovery", regression));
}

#[test]
fn oversized_overflow_spans_and_wrapped_txids_recover_like_bbolt() {
    // A strict-mode check derives its read span from the overflow field; the
    // file path must reject it as invalid before allocating.
    let oversized =
        include_bytes!("../regressions/malformed_file_recovery/overflow-span-beyond-file");
    assert!(boltdb_fuzz::replay("malformed_file_recovery", oversized));

    // Go's `txid += 1` wraps silently; the writable path must not panic and
    // the reopen vote must resolve to a published or retained meta.
    let mut image = boltdb_fuzz::build_reference_image(0);
    let ps = boltdb_fuzz::harness::MUTATOR_PAGE_SIZE;
    for slot in 0..2 {
        let base = slot * ps + 16;
        let original = image[base..base + 64].to_vec();
        let word = |i| u64::from_le_bytes(original[i..i + 8].try_into().unwrap());
        boltdb_fuzz::targets::mutate_meta(
            &mut image[base..base + 64],
            &boltdb_fuzz::targets::MetaMutation {
                root: word(16),
                freelist: word(32),
                pgid: word(40),
                txid: u64::MAX,
                page_size: ps as u32,
            },
        );
    }
    assert!(boltdb_fuzz::replay("malformed_file_recovery", &image));
    let wrapped = include_bytes!("../regressions/meta_semantic_constraints/txid-wrap");
    assert!(boltdb_fuzz::replay("meta_semantic_constraints", wrapped));
}

#[test]
fn slots_respect_counts_and_declared_overflow_pages() {
    use StructuredMutation::*;
    for (flag, edit, at, width) in [
        (
            2,
            LeafInode {
                page: 0,
                element: 255,
                field: InodeField::KeySize,
                value: 99,
            },
            4104,
            4,
        ),
        (
            1,
            BranchChild {
                page: 0,
                element: 255,
                value: 99,
            },
            4104,
            8,
        ),
        (
            16,
            FreelistSlot {
                page: 0,
                slot: 255,
                value: 99,
            },
            2056,
            8,
        ),
    ] {
        for (count, overflow, len, valid) in [
            (255u16, 0u32, 8192, false),
            (if flag == 16 { 511 } else { 256 }, 0, 8192, false),
            (256, 1, 8191, false),
            (256, u32::MAX, 8192, false),
            (256, 1, 12288, true),
        ] {
            let mut image = vec![0xa5; len];
            image[8..10].copy_from_slice(&u16::to_le_bytes(flag));
            image[10..12].copy_from_slice(&count.to_le_bytes());
            image[12..16].copy_from_slice(&overflow.to_le_bytes());
            let mut expected = image.clone();
            if valid {
                expected[at..at + width].copy_from_slice(&99u64.to_le_bytes()[..width]);
            }
            apply_structured_mutations(&mut image, std::slice::from_ref(&edit));
            assert!(
                image == expected,
                "{edit:?} count={count} overflow={overflow} len={len}"
            );
        }
    }
}

#[test]
fn recovery_controls_distinguish_root_and_child_damage() {
    use boltdb::{DB, Error};
    use boltdb_fuzz::{fuzz_options, probe_database};

    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("probe.db");
    let root = include_bytes!("../corpus/malformed_file_recovery/seed-02");
    let child = include_bytes!("../corpus/malformed_file_recovery/seed-05");
    let healthy = include_bytes!("../corpus/malformed_file_recovery/seed-00");
    // Retain only the six pages below the active high-water mark.
    let reduced = &root[..6 * 16384];
    assert!(boltdb_fuzz::replay("malformed_file_recovery", reduced));
    for strict in [false, true] {
        for image in [healthy.as_slice(), reduced, child.as_slice()] {
            std::fs::write(&path, image).unwrap();
            let before = probe_database(&path);
            assert!(before.opened);
            let db = DB::open_with(&path, fuzz_options()).unwrap();
            db.set_strict_mode(strict);
            let result = db.update(|tx| {
                tx.create_bucket(b"recovery-probe")?;
                Ok(())
            });
            if result.is_ok() {
                db.sync().unwrap();
            }
            db.close().unwrap();
            let after = probe_database(&path);
            if image == reduced {
                assert_eq!(
                    before.view_error,
                    Some(std::mem::discriminant(&Error::Invalid))
                );
                assert!(matches!(result, Err(Error::Invalid)));
                assert_eq!(before, after);
            } else if image == child && strict {
                assert!(matches!(result, Err(Error::CheckFailed(_))));
                assert_eq!(before, after);
            } else {
                result.unwrap();
                assert_eq!(after.txid, Some(before.txid.unwrap() + 1));
                assert_eq!(after.visible, before.visible);
                assert_eq!(after.findings, before.findings);
                assert_eq!(after.findings.unwrap().is_empty(), image == healthy);
            }
        }
    }
}

#[test]
fn extended_freelist_slot_skips_count_word() {
    let mut image = vec![0; 129 * 4096];
    image[8] = 16;
    image[10..12].copy_from_slice(&u16::MAX.to_le_bytes());
    image[12] = 128;
    let edit = StructuredMutation::FreelistSlot {
        page: 0,
        slot: 0,
        value: 123,
    };
    for count in [u64::MAX, 1, 65535] {
        image[16..24].copy_from_slice(&count.to_le_bytes());
        let mut expected = image.clone();
        if count == 65535 {
            expected[24] = 123;
        }
        apply_structured_mutations(&mut image, std::slice::from_ref(&edit));
        assert!(image == expected);
    }
}

#[test]
fn sequence_models_wrap_at_u64_max_and_survive_reopen() {
    use boltdb_fuzz::harness::run_regime_fuzz;
    use boltdb_fuzz::targets::{NestedOp, run_nested_bucket};
    use boltdb_fuzz::{KvOp, KvSession, RegimeOp};

    let mut kv = KvSession::new();
    kv.apply(KvOp::SetSequence(u64::MAX));
    kv.apply(KvOp::NextSequence);
    kv.apply(KvOp::Reopen);
    assert_eq!(kv.sequence, 0);
    let name = *b"db";
    run_nested_bucket(vec![
        NestedOp::Create(name),
        NestedOp::SetSequence(name, u64::MAX),
        NestedOp::NextSequence(name),
        NestedOp::Reopen,
    ]);
    run_regime_fuzz(
        0,
        1,
        vec![
            RegimeOp::SetSequence(u64::MAX),
            RegimeOp::NextSequence,
            RegimeOp::Reopen,
        ],
    );
}
