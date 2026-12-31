//! Entry points for the ten public-API fuzz targets (FR-052).
//!
//! Each `run_*` function is the target body, shared by the libFuzzer harness
//! in `fuzz_targets/`, the deterministic replay binary, the minimization
//! runner, and the persisted-regression tests. Typed inputs decode exactly the
//! way `libfuzzer-sys` decodes them: `Arbitrary::arbitrary_take_rest` over the
//! raw input bytes.

use arbitrary::{Arbitrary, Unstructured};
use boltdb::{DB, Options};
use crate::harness::{
    apply_structured_mutations, assert_model, assert_probe_deterministic,
    assert_structural_invariants, build_reference_image, fuzz_options, probe_database, KvOp,
    KvSession, RegimeOp, StructuredMutation,
};
use std::collections::BTreeMap;
use std::sync::Arc;
use tempfile::TempDir;

/// Decode a typed input the same way `fuzz_target!(|input: Input|)` does.
fn decode<T: for<'a> Arbitrary<'a>>(data: &[u8]) -> Option<T> {
    T::arbitrary_take_rest(Unstructured::new(data)).ok()
}

// A bbolt page-zero header also decodes as an empty Arbitrary mutation
// list. Prefer the supplied file whenever its metadata signature survives.
fn is_database_image(data: &[u8]) -> bool {
    const MAGIC: [u8; 4] = 0xED0C_DAED_u32.to_le_bytes();
    data.get(16..20) == Some(MAGIC.as_slice())
}

/// Decodes `data` as the target's structured input and returns its `Debug`
/// rendering, or `None` when the bytes do not decode. The seed generator uses
/// this to verify seed bytes actually decode to intended operation mixes.
pub fn input_debug(target: &str, data: &[u8]) -> Option<String> {
    if let ("nested_bucket_model", [b'D', depth, selector]) = (target, data) {
        return Some(format!("NestedPath({depth}, {selector}, cycle=false)"));
    }
    if let ("malformed_file_recovery", [b'C', depth, selector]) = (target, data) {
        return Some(format!("NestedPath({depth}, {selector}, cycle=true)"));
    }
    if target == "malformed_file_recovery" && is_database_image(data) {
        return Some("RawDatabase".into());
    }
    let debug = match target {
        "kv_model" | "transaction_export" => {
            decode::<KvModelInput>(data).map(|input| format!("{input:?}"))
        }
        "nested_bucket_model" => {
            decode::<NestedBucketInput>(data).map(|input| format!("{input:?}"))
        }
        "cursor_order" => decode::<CursorOrderInput>(data).map(|input| format!("{input:?}")),
        "freelist_churn" => decode::<FreelistChurnInput>(data).map(|input| format!("{input:?}")),
        "writer_serialization" => {
            decode::<WriterSerializationInput>(data).map(|input| format!("{input:?}"))
        }
        "malformed_file_recovery" => {
            decode::<MalformedCase>(data).map(|input| format!("{input:?}"))
        }
        "meta_semantic_constraints" => {
            decode::<MetaMutation>(data).map(|input| format!("{input:?}"))
        }
        "regime_model" => decode::<RegimeInput>(data).map(|input| format!("{input:?}")),
        "durable_reopen" => {
            let mut u = Unstructured::new(data);
            <Vec<KvOp> as Arbitrary>::arbitrary(&mut u)
                .ok()
                .map(|input| format!("{input:?}"))
        }
        _ => None,
    };
    debug
}

pub fn run_kv_model(data: &[u8]) {
    let Some(input) = decode::<KvModelInput>(data) else {
        return;
    };
    let mut session = KvSession::new();
    input.0.into_iter().for_each(|op| session.apply(op));
}

#[derive(Debug, Arbitrary)]
pub struct KvModelInput(pub Vec<KvOp>);

// Short inputs exercise whole paths instead of decoding an empty operation
// list. Bound depth per fuzz iteration. The separate process test goes deeper.
fn nested_path(depth_byte: u8, selector: u8, cycle: bool) {
    let depth = 2 + usize::from(depth_byte % 63);
    let dir = TempDir::new().unwrap();
    let path = dir.path().join("chain.db");
    let options = || crate::regime_options(crate::harness::MUTATOR_PAGE_SIZE);
    let db = DB::open_with(&path, options()).unwrap();
    db.update(|tx| {
        let mut bucket = tx.create_bucket(b"root")?;
        for _ in 1..depth {
            bucket = bucket.create_bucket(b"child")?;
        }
        bucket.put(b"k", b"old")
    }).unwrap();
    assert_structural_invariants(&db);
    let mut roots = Vec::new();
    let reader = db.begin().unwrap();
    let mut bucket = reader.bucket(b"root").unwrap();
    for _ in 1..depth {
        roots.push(bucket.root());
        bucket = bucket.bucket(b"child").unwrap();
    }
    assert_eq!(bucket.get(b"k"), Some(b"old".as_slice()));
    if cycle {
        drop((bucket, reader));
        db.close().unwrap();
        let mut image = std::fs::read(&path).unwrap();
        let page = u16::try_from(*roots.last().unwrap()).unwrap();
        let ancestor = roots[usize::from(selector) % roots.len()];
        assert!(ancestor > 1 && page > 1);
        apply_structured_mutations(&mut image, &[StructuredMutation::BucketHeader {
            page, element: 0, field: crate::BucketField::RootPgid, value: ancestor,
        }]);
        std::fs::write(&path, image).unwrap();
        let first = probe_database(&path);
        let second = probe_database(&path);
        assert_probe_deterministic(&first, &second);
        assert!(!first.opened || first.findings.is_none_or(|errors| !errors.is_empty()));
        return;
    }
    let payload = vec![selector; 1 << (selector % 15)];
    db.update(|tx| {
        let mut leaf = tx.bucket(b"root").unwrap();
        for _ in 1..depth {
            leaf = leaf.bucket(b"child").unwrap();
        }
        leaf.put(b"k", &payload)
    }).unwrap();
    assert_eq!(bucket.get(b"k"), Some(b"old".as_slice()));
    drop((bucket, reader));
    assert_structural_invariants(&db);
    db.close().unwrap();
    let reopened = DB::open_with(path, options()).unwrap();
    reopened.view(|tx| {
        let mut leaf = tx.bucket(b"root").unwrap();
        for _ in 1..depth {
            leaf = leaf.bucket(b"child").unwrap();
        }
        assert_eq!(leaf.get(b"k"), Some(payload.as_slice()));
        Ok(())
    }).unwrap();
    assert_structural_invariants(&reopened);
}

pub fn run_nested_bucket_model(data: &[u8]) {
    if let [b'D', depth, selector] = data {
        return nested_path(*depth, *selector, false);
    }
    let Some(input) = decode::<NestedBucketInput>(data) else {
        return;
    };
    run_nested_bucket(input.0);
}

#[derive(Debug, Arbitrary)]
pub struct NestedBucketInput(pub Vec<NestedOp>);

#[derive(Debug, Arbitrary, Clone, Copy)]
pub enum NestedOp {
    Create([u8; 2]),
    DeleteBucket([u8; 2]),
    Put([u8; 2], [u8; 1], [u8; 3]),
    Delete([u8; 2], [u8; 1]),
    Get([u8; 2], [u8; 1]),
    NextSequence([u8; 2]),
    SetSequence([u8; 2], u64),
    Reopen,
}

type NestedModel = BTreeMap<Vec<u8>, (BTreeMap<Vec<u8>, Vec<u8>>, u64)>;

pub fn run_nested_bucket(ops: Vec<NestedOp>) {
    let dir = TempDir::new().expect("temporary directory");
    let mut db = DB::open_with(dir.path().join("fuzz.db"), fuzz_options()).expect("open database");
    db.update(|tx| {
        tx.create_bucket(b"root")?;
        Ok(())
    })
    .expect("create root");
    let mut model = NestedModel::new();

    for op in ops {
        match op {
            NestedOp::Create(name) => {
                if name == [0, 0] || model.contains_key(name.as_slice()) {
                    continue;
                }
                db.update(|tx| {
                    tx.bucket(b"root").expect("root").create_bucket(&name)?;
                    Ok(())
                })
                .expect("create nested bucket");
                model.insert(name.to_vec(), (BTreeMap::new(), 0));
            }
            NestedOp::DeleteBucket(name) => {
                if model.remove(name.as_slice()).is_none() {
                    continue;
                }
                db.update(|tx| {
                    tx.bucket(b"root").expect("root").delete_bucket(&name)?;
                    Ok(())
                })
                .expect("delete existing nested bucket");
            }
            NestedOp::Put(name, key, value) => {
                let bucket = name.to_vec();
                let key = key.to_vec();
                let value = value.to_vec();
                let children = match model.get_mut(&bucket) {
                    Some((children, _)) => children,
                    None => continue,
                };
                db.update(|tx| {
                    tx.bucket(b"root")
                        .expect("root")
                        .bucket(&bucket)
                        .expect("nested bucket")
                        .put(&key, &value)?;
                    Ok(())
                })
                .expect("nested put");
                children.insert(key, value);
            }
            NestedOp::Delete(name, key) => {
                let bucket = name.to_vec();
                let key = key.to_vec();
                let children = match model.get_mut(&bucket) {
                    Some((children, _)) => children,
                    None => continue,
                };
                db.update(|tx| {
                    tx.bucket(b"root")
                        .expect("root")
                        .bucket(&bucket)
                        .expect("nested bucket")
                        .delete(&key)?;
                    Ok(())
                })
                .expect("nested delete");
                children.remove(&key);
            }
            NestedOp::Get(name, key) => {
                let expected = model
                    .get(name.as_slice())
                    .and_then(|(children, _)| children.get(&key.to_vec()))
                    .map(Vec::as_slice);
                db.view(|tx| {
                    assert_eq!(
                        tx.bucket(b"root")
                            .expect("root")
                            .bucket(&name)
                            .as_ref()
                            .and_then(|bucket| bucket.get(&key)),
                        expected
                    );
                    Ok(())
                })
                .expect("nested view");
            }
            NestedOp::NextSequence(name) => {
                let expected = match model.get_mut(name.as_slice()) {
                    Some((_, sequence)) => {
                        *sequence = sequence.wrapping_add(1);
                        Some(*sequence)
                    }
                    None => None,
                };
                let Some(expected) = expected else {
                    continue;
                };
                let observed = std::cell::Cell::new(0_u64);
                db.update(|tx| {
                    observed.set(
                        tx.bucket(b"root")
                            .expect("root")
                            .bucket(&name)
                            .expect("nested bucket")
                            .next_sequence()?,
                    );
                    Ok(())
                })
                .expect("nested next sequence update");
                assert_eq!(
                    observed.get(),
                    expected,
                    "nested next_sequence diverged from model"
                );
            }
            NestedOp::SetSequence(name, value) => {
                if !model.contains_key(name.as_slice()) {
                    continue;
                }
                db.update(|tx| {
                    tx.bucket(b"root")
                        .expect("root")
                        .bucket(&name)
                        .expect("nested bucket")
                        .set_sequence(value)?;
                    Ok(())
                })
                .expect("nested set sequence");
                model.get_mut(name.as_slice()).expect("modeled bucket").1 = value;
            }
            NestedOp::Reopen => {
                let path = dir.path().join("fuzz.db");
                db.clone().close().expect("close before reopen");
                db = DB::open_with(path, fuzz_options()).expect("reopen");
            }
        }
        assert_nested_model(&db, &model);
        assert_structural_invariants(&db);
    }

    assert_nested_model(&db, &model);
    assert_structural_invariants(&db);
    db.clone().close().expect("close");
}

fn assert_nested_model(db: &DB, model: &NestedModel) {
    crate::harness::mark_model_compared();
    crate::harness::mark_oracle_checked();
    db.view(|tx| {
        let root = tx.bucket(b"root").expect("root");
        let mut buckets = Vec::new();
        root.for_each(|name, value| {
            assert!(value.is_none(), "root contains a record");
            buckets.push(name.to_vec());
            Ok(())
        })
        .expect("iterate root");
        assert_eq!(buckets, model.keys().cloned().collect::<Vec<_>>());

        for (name, (children, sequence)) in model {
            let bucket = root.bucket(name).expect("nested bucket");
            assert_eq!(
                bucket.sequence().expect("nested sequence"),
                *sequence,
                "nested sequence diverged from model for {name:?}"
            );
            let mut actual = Vec::new();
            bucket.for_each(|key, value| {
                actual.push((key.to_vec(), value.expect("record").to_vec()));
                Ok(())
            })
            .expect("iterate nested bucket");
            let expected: Vec<_> = children
                .iter()
                .map(|(key, value)| (key.clone(), value.clone()))
                .collect();
            assert_eq!(actual, expected);
        }
        Ok(())
    })
    .expect("final nested verification");
}

pub fn run_cursor_order(data: &[u8]) {
    let Some(input) = decode::<CursorOrderInput>(data) else {
        return;
    };
    let mut session = KvSession::new();
    input.seed_ops.into_iter().for_each(|op| session.apply(op));

    let boundary = [input.boundary, u8::MAX];
    session
        .db
        .view(|tx| {
            let cursor = tx.bucket(b"kv").expect("kv bucket").cursor();
            let mut forward = Vec::new();
            let mut entry = cursor.seek(&boundary);
            while let Some(item) = entry {
                forward.push((item.key().to_vec(), item.value().expect("record").to_vec()));
                entry = cursor.next();
            }
            let mut reverse = Vec::new();
            let mut entry = if forward.is_empty() {
                cursor.last()
            } else {
                let key = forward.last().expect("cursor point").0.clone();
                cursor.seek(&key)
            };
            while let Some(item) = entry {
                if item.key() < boundary.as_slice() {
                    break;
                }
                reverse.push((item.key().to_vec(), item.value().expect("record").to_vec()));
                entry = cursor.prev();
            }
            reverse.reverse();
            assert_eq!(forward, reverse);
            Ok(())
        })
        .expect("cursor direction view");
}

#[derive(Debug, Arbitrary)]
pub struct CursorOrderInput {
    pub seed_ops: Vec<KvOp>,
    pub boundary: u8,
}

pub fn run_transaction_export(data: &[u8]) {
    let Some(input) = decode::<KvModelInput>(data) else {
        return;
    };
    let mut session = KvSession::new();
    input.0.into_iter().for_each(|op| session.apply(op));
    assert_structural_invariants(&session.db);

    let mut snapshot = Vec::new();
    let tx = session.db.begin().expect("begin export transaction");
    tx.write_to(&mut snapshot).expect("export generation");
    tx.rollback().expect("discard export reader");

    let dir = tempfile::tempdir().expect("snapshot directory");
    std::fs::write(dir.path().join("snapshot.db"), &snapshot).expect("write snapshot");
    let exported =
        DB::open_with(dir.path().join("snapshot.db"), fuzz_options()).expect("open export");
    assert_model(&exported, &session.model);
    assert_structural_invariants(&exported);
    exported.clone().close().expect("close exported snapshot");
    session.db.close().expect("close source session");
}

#[derive(Debug, Arbitrary)]
pub enum FreelistChurnOp {
    Put([u8; 2], [u8; 3], bool),
    Delete([u8; 2]),
    Reopen,
}

pub fn run_freelist_churn(data: &[u8]) {
    let Some(input) = decode::<FreelistChurnInput>(data) else {
        return;
    };
    let mut session = KvSession::new();
    for op in input.0 {
        match op {
            FreelistChurnOp::Put(key, tail, large) => {
                let key = key.to_vec();
                let mut value = vec![tail[0], tail[1], tail[2]];
                if large {
                    value.resize(64 * 1024, tail[0]);
                }
                session
                    .db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").put(&key, &value)?;
                        Ok(())
                    })
                    .expect("churn put");
                session.model.insert(key, value);
            }
            FreelistChurnOp::Delete(key) => {
                let key = key.to_vec();
                session
                    .db
                    .update(|tx| {
                        tx.bucket(b"kv").expect("kv bucket").delete(&key)?;
                        Ok(())
                    })
                    .expect("churn delete");
                session.model.remove(&key);
            }
            FreelistChurnOp::Reopen => session.reopen(),
        }
        assert_model(&session.db, &session.model);
        assert_structural_invariants(&session.db);
    }
}

#[derive(Debug, Arbitrary)]
pub struct FreelistChurnInput(pub Vec<FreelistChurnOp>);

#[derive(Debug, Arbitrary)]
pub struct WriterSerializationInput {
    pub writers: u8,
    pub updates: u8,
}

pub fn run_writer_serialization(writers: u8, updates: u8) {
    let dir = tempfile::tempdir().expect("serialization directory");
    let db = Arc::new(
        DB::open_with(dir.path().join("fuzz.db"), fuzz_options().no_sync(true))
            .expect("open serialization database"),
    );
    db.update(|tx| {
        tx.create_bucket(b"counter")?.put(b"n", b"0")?;
        Ok(())
    })
    .expect("create counter");

    let writer_count = usize::from(writers % 4) + 1;
    let update_count = usize::from(updates % 4) + 1;
    let mut handles = Vec::with_capacity(writer_count);
    for _ in 0..writer_count {
        let db = Arc::clone(&db);
        handles.push(std::thread::spawn(move || {
            for _ in 0..update_count {
                db.update(|tx| {
                    let bucket = tx.bucket(b"counter").expect("counter bucket");
                    let current = bucket.get(b"n").expect("counter").to_vec();
                    let next: u64 = std::str::from_utf8(&current)
                        .expect("utf8 counter")
                        .parse()
                        .expect("counter number");
                    bucket.put(b"n", next.wrapping_add(1).to_string().as_bytes())?;
                    Ok(())
                })
                .expect("serialized update");
            }
        }));
    }
    for handle in handles {
        handle.join().expect("writer");
    }
    // `Tx::check` combines the transaction's page snapshot with the live
    // freelist, so it can report false findings while writers are still
    // committing (the same benign race documented for Go bbolt's `Tx.Check`);
    // full structural invariants run here, at quiescence.
    assert_structural_invariants(&db);

    let expected = u64::try_from(writer_count * update_count).expect("small count");
    db.view(|tx| {
        let n: u64 = std::str::from_utf8(
            tx.bucket(b"counter")
                .expect("counter")
                .get(b"n")
                .expect("counter value"),
        )
        .expect("utf8 final")
        .parse()
        .expect("final number");
        assert_eq!(n, expected);
        Ok(())
    })
    .expect("final view");
    assert_structural_invariants(&db);
    (*db).clone().close().expect("close DB");
}

pub fn run_writer_serialization_bytes(data: &[u8]) {
    let Some(input) = decode::<WriterSerializationInput>(data) else {
        return;
    };
    run_writer_serialization(input.writers, input.updates);
}

pub fn run_malformed_file_recovery_raw(data: &[u8]) {
    if let [b'C', depth, selector] = data {
        return nested_path(*depth, *selector, true);
    }
    if is_database_image(data) {
        return run_raw_recovery_candidate(data);
    }
    match decode::<MalformedCase>(data) {
        Some(case) => run_malformed_file_recovery(case),
        None => run_raw_recovery_candidate(data),
    }
}

/// Fallback kept for raw replay inputs (historical corpus/regression files):
/// treat the bytes directly as a candidate image under the same bounded,
/// deterministic contract.
fn run_raw_recovery_candidate(bytes: &[u8]) {
    let dir = tempfile::tempdir().expect("malformed directory");
    let path = dir.path().join("candidate.db");
    std::fs::write(&path, bytes).expect("write candidate");
    let first = probe_database(&path);
    std::fs::write(&path, bytes).expect("restore original candidate");
    let second = probe_database(&path);
    assert_probe_deterministic(&first, &second);
    if !first.opened {
        return;
    }
    if let Some(findings) = &first.findings {
        assert!(findings.len() < 4096, "unbounded recovery findings");
    }

    std::fs::write(&path, bytes).expect("restore original before write");
    let db = DB::open_with(&path, fuzz_options()).expect("repeat accepted open");
    db.set_strict_mode(true);
    let result = db.update(|tx| {
        tx.create_bucket(b"recovery-probe")?;
        Ok(())
    });
    if result.is_ok() {
        db.sync().expect("sync recovery commit");
    }
    db.close().expect("close write probe");
    let reopened = probe_database(&path);
    match result {
        Err(error) => assert_eq!(reopened, first, "rejected update changed state: {error}"),
        Ok(()) => {
            let id = first.txid.expect("read original snapshot");
            // The on-disk counter is untrusted and wraps like Go's `txid += 1`.
            // bbolt reopens the highest valid txid, so a wrapped publication
            // may lose the reopen vote to the retained slot.
            let next = id.wrapping_add(1);
            let db = DB::open_with(&path, fuzz_options()).expect("reopen recovery commit");
            // bbolt `writeMeta` rewrites exactly one slot: the other stays
            // byte-identical whatever its header says.
            let size = db.info().page_size;
            let committed = std::fs::read(&path).expect("read committed image");
            let mut retained = Vec::new();
            for slot in 0..2_u64 {
                let start = slot as usize * size;
                if committed[start..start + size] == bytes[start..start + size] {
                    retained.push(slot);
                }
            }
            assert_eq!(
                retained.len(),
                1,
                "a recovery commit must rewrite exactly one meta slot"
            );
            let retained = retained[0];
            let retained_txid = slot_txid(&committed, size, retained);
            assert_eq!(reopened.visible, first.visible, "existing records changed");
            if next > id {
                assert_eq!(reopened.txid, Some(next), "publication must survive");
            } else {
                assert!(
                    reopened.txid == Some(next) || reopened.txid == Some(retained_txid),
                    "reopen must select the published or the retained txid"
                );
            }
            let published_survives = reopened.txid == Some(next);
            crate::harness::check_structure(&db, Some(retained));
            db.view(|tx| {
                // When the publication loses the reopen vote, readers see the
                // retained snapshot exactly as bbolt would.
                assert_eq!(tx.bucket(b"recovery-probe").is_some(), published_survives);
                Ok(())
            }).expect("read recovery commit");
            db.close().expect("close recovery commit");
        }
    }
}

/// Read the txid field of one meta slot straight from an image (bbolt meta
/// body: 16-byte page header, then `txid` at body offset 48).
fn slot_txid(image: &[u8], page_size: usize, slot: u64) -> u64 {
    let start = slot as usize * page_size + crate::harness::MUTATOR_PAGE_HEADER_SIZE + 48;
    let mut word = [0u8; 8];
    word.copy_from_slice(&image[start..start + 8]);
    u64::from_le_bytes(word)
}

pub fn run_meta_semantic_constraints_bytes(data: &[u8]) {
    match decode::<MetaMutation>(data) {
        Some(mutation) => run_meta_semantic_constraints(mutation),
        None => run_raw_recovery_candidate(data),
    }
}

#[derive(Debug, Arbitrary)]
pub struct MalformedCase {
    pub workload: u8,
    pub mutations: Vec<StructuredMutation>,
}

/// Malformed-file recovery: mutate a real database image with
/// structure-aware mutators, then require bounded, deterministic recovery.
/// Either the open rejects the file, or the exposed state is identical across
/// two independent opens and the write probe is bounded. Neither path may
/// panic or invoke UB.
pub fn run_malformed_file_recovery(case: MalformedCase) {
    let ps = crate::harness::MUTATOR_PAGE_SIZE;
    let mut image = build_reference_image(case.workload);
    apply_structured_mutations(&mut image, &case.mutations);
    let bounded = image.len() - image.len() % ps;
    image.truncate(bounded);

    run_raw_recovery_candidate(&image);
}

#[derive(Debug, Arbitrary)]
pub struct MetaMutation {
    pub root: u64,
    pub freelist: u64,
    pub pgid: u64,
    pub txid: u64,
    pub page_size: u32,
}

fn fnv1a64(bytes: &[u8]) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325_u64;
    for byte in bytes {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    hash
}

/// Mutate one 64-byte bbolt metadata body (excluding the page header).
pub fn mutate_meta(buf: &mut [u8], mutation: &MetaMutation) {
    buf[8..12].copy_from_slice(&mutation.page_size.to_le_bytes());
    buf[16..24].copy_from_slice(&mutation.root.to_le_bytes());
    buf[32..40].copy_from_slice(&mutation.freelist.to_le_bytes());
    buf[40..48].copy_from_slice(&mutation.pgid.to_le_bytes());
    buf[48..56].copy_from_slice(&mutation.txid.to_le_bytes());
    let checksum = fnv1a64(&buf[..56]);
    buf[56..64].copy_from_slice(&checksum.to_le_bytes());
}

/// Meta semantic constraints: rewrite both metas with checksum-valid fields,
/// then require deterministic, bounded recovery. The mutation is
/// structure-aware (named meta fields at their pinned offsets), and the
/// results (`Tx::check` findings and page classification) are asserted
/// identical across two opens of the same bytes.
pub fn run_meta_semantic_constraints(mutation: MetaMutation) {
    const PAGE_SIZE: usize = 4096;
    const META_BODY_OFFSET: usize = 16;
    let dir = tempfile::tempdir().expect("meta fuzz directory");
    let path = dir.path().join("meta.db");
    {
        let db = DB::open_with(&path, Options::default().page_size(PAGE_SIZE))
            .expect("create meta fuzz database");
        db.update(|tx| {
            tx.create_bucket(b"probe")?.put(b"k", b"v")?;
            Ok(())
        })
        .expect("seed meta fuzz database");
    }

    let mut buf = std::fs::read(&path).expect("read meta fuzz database");
    for slot in 0..2 {
        let base = slot * PAGE_SIZE + META_BODY_OFFSET;
        mutate_meta(&mut buf[base..base + 64], &mutation);
    }
    run_raw_recovery_candidate(&buf);
}

pub fn run_durable_reopen(data: &[u8]) {
    let mut u = Unstructured::new(data);
    let Ok(ops) = <Vec<KvOp> as Arbitrary>::arbitrary(&mut u) else {
        return;
    };
    let mut session = KvSession::new();
    for op in ops {
        session.apply(op);
    }
    session.reopen();
    assert_model(&session.db, &session.model);
    assert_structural_invariants(&session.db);
    session.db.close().expect("close durable session");
}

#[derive(Debug, Arbitrary)]
pub struct RegimeInput {
    pub regime: u8,
    pub seed: u8,
    pub operations: Vec<RegimeOp>,
}

pub fn run_regime_model(data: &[u8]) {
    let Some(input) = decode::<RegimeInput>(data) else {
        return;
    };
    crate::harness::run_regime_fuzz(input.regime, input.seed, input.operations);
}
