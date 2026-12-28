use super::*;
use serde_json::{Value, json};
use std::{
    fs,
    io::{BufWriter, Write},
    path::Path,
};

#[derive(Default, Clone)]
struct Model {
    seq: u64,
    records: BTreeMap<u8, Vec<u8>>,
}

fn open(path: &Path) -> DB {
    DB::open_with(
        path,
        Options::default()
            .page_size(4096)
            .initial_mmap_size(1 << 20)
            .no_sync(true),
    )
    .unwrap()
}

fn number(v: &[u8]) -> u64 {
    u32::from_be_bytes(v[..4].try_into().unwrap()).into()
}

fn image(tx: &Tx<'_>, models: &[Model]) -> Vec<u64> {
    let errors = tx.check(Default::default());
    assert!(errors.is_empty(), "{errors:?}");
    let root = tx.bucket(b"root").unwrap();
    let mut state = vec![];
    for (i, model) in models.iter().enumerate() {
        let b = root.bucket(&[i as u8]).unwrap();
        let seq = b.sequence().unwrap();
        assert_eq!(seq, model.seq);
        let mut iter = model.records.iter();
        let start = state.len();
        state.extend([seq, 0]);
        b.for_each(|key, val| {
            let (k, v) = iter.next().unwrap();
            assert_eq!(key, [*k]);
            assert_eq!(val, Some(v.as_slice()));
            state[start + 1] += 1;
            state.extend([key[0] as u64, number(val.unwrap())]);
            Ok(())
        })
        .unwrap();
        assert!(iter.next().is_none());
    }
    state
}

fn query(b: &Bucket<'_>, op: &str, key: u8, model: &Model) -> Vec<u64> {
    let c = b.cursor();
    let mut actual = vec![];
    let k = &[key];
    let mut add =
        |key: &[u8], val: Option<&[u8]>| actual.extend([key[0] as u64, val.map_or(0, number)]);
    let mut next = match op {
        "cursor" => c.first(),
        "get" => {
            if let Some(v) = b.get(k) {
                add(k, Some(v));
            }
            None
        }
        "next" => c.seek(k).and_then(|_| c.next()),
        "prev" => {
            if c.seek(k).is_some() {
                c.prev()
            } else {
                c.last()
            }
        }
        "bucket" | "seek" | "range" => c.seek(k),
        _ => panic!("{op}"),
    };
    while let Some(e) = next {
        if op == "bucket" {
            assert!(e.value().is_none());
        }
        add(e.key(), e.value());
        if !matches!(op, "cursor" | "range") {
            break;
        }
        next = c.next();
    }
    let map = &model.records;
    let mut expected = vec![];
    let mut record = |(&k, v): (&u8, &Vec<u8>)| expected.extend([k as u64, number(v)]);
    match op {
        "bucket" => expected.extend([key as u64, 0]),
        "cursor" => map.iter().for_each(record),
        "get" => {
            if let Some(pair) = map.get_key_value(&key) {
                record(pair)
            }
        }
        "range" => map.range(key..).for_each(record),
        "seek" => {
            if let Some(pair) = map.range(key..).next() {
                record(pair)
            }
        }
        "next" => {
            if let Some(pair) = map.range(key..).nth(1) {
                record(pair)
            }
        }
        "prev" => {
            if let Some(pair) = map.range(..key).next_back() {
                record(pair)
            }
        }
        _ => unreachable!(),
    }
    assert_eq!(actual, expected, "{op} {key}");
    actual
}

fn run(dir: &Path, n: usize, steps: &[Value]) {
    let path = dir.join("rust.db");
    let dest = dir.join("rust.copy");
    let mut out = BufWriter::new(fs::File::create(dir.join("rust")).unwrap());
    let mut db = open(&path);
    let mut models = vec![Model::default(); n];
    db.update(|tx| {
        let root = tx.create_bucket(b"root")?;
        for i in 0..n {
            root.create_bucket(&[i as u8])?;
        }
        Ok(())
    })
    .unwrap();
    for (index, s) in steps.iter().enumerate() {
        let op = s["Kind"].as_str().unwrap();
        let ns = s["Namespace"].as_u64().unwrap() as u8;
        let key = s["Key"].as_u64().unwrap() as u8;
        let mut value = vec![0; s["Width"].as_u64().unwrap() as usize];
        value[..4].copy_from_slice(&(s["Value"].as_u64().unwrap() as u32).to_be_bytes());
        let mut answer = vec![];
        match op {
            "put" | "delete" | "next_sequence" | "create_bucket" | "reader-pin" => {
                let reader = (op == "reader-pin").then(|| db.begin().unwrap());
                let previous = reader.as_ref().map(|tx| image(tx, &models));
                if reader.is_some() {
                    let w = db.begin_writable().unwrap();
                    w.bucket(b"root")
                        .unwrap()
                        .bucket(&[ns])
                        .unwrap()
                        .put(&[key], b"undo")
                        .unwrap();
                    w.rollback().unwrap();
                    db.view(|tx| {
                        image(tx, &models);
                        Ok(())
                    })
                    .unwrap();
                }
                let model = &mut models[ns as usize];
                db.update(|tx| {
                    let root = tx.bucket(b"root").unwrap();
                    let b = root.bucket(&[ns]).unwrap();
                    match op {
                        "delete" => {
                            b.delete(&[key])?;
                            model.records.remove(&key);
                        }
                        "next_sequence" => {
                            model.seq += 1;
                            assert_eq!(b.next_sequence()?, model.seq);
                        }
                        "create_bucket" => {
                            root.create_bucket_if_not_exists(&[ns])?;
                        }
                        _ => {
                            b.put(&[key], &value)?;
                            model.records.insert(key, value);
                        }
                    }
                    Ok(())
                })
                .unwrap();
                if let Some(tx) = reader {
                    let b = tx.bucket(b"root").unwrap().bucket(&[ns]).unwrap();
                    let mut after = vec![b.sequence().unwrap(), 0];
                    b.for_each(|k, v| {
                        after[1] += 1;
                        after.extend([k[0] as u64, number(v.unwrap())]);
                        Ok(())
                    })
                    .unwrap();
                    assert_eq!(after, previous.unwrap());
                    tx.rollback().unwrap();
                }
            }
            "reopen" => {}
            "write_to" | "copy_file" => db
                .view(|tx| {
                    if op == "write_to" {
                        tx.write_to(fs::File::create(&dest).unwrap())?;
                    } else {
                        assert!(tx.copy_file(dir).is_err());
                        tx.copy_file(&dest)?;
                    }
                    Ok(())
                })
                .unwrap(),
            _ => db
                .view(|tx| {
                    let root = tx.bucket(b"root").unwrap();
                    let model = &models[ns as usize];
                    answer = if op == "bucket" {
                        query(&root, op, ns, model)
                    } else {
                        query(&root.bucket(&[ns]).unwrap(), op, key, model)
                    };
                    Ok(())
                })
                .unwrap(),
        }
        if s["Checkpoint"] == true || op == "reopen" {
            db.close().unwrap();
            db = open(&path);
        }
        let copy = matches!(op, "write_to" | "copy_file").then(|| open(&dest));
        copy.as_ref()
            .unwrap_or(&db)
            .view(|tx| {
                let mut event = vec![index as u64, (answer.len() / 2) as u64];
                event.extend(answer);
                event.extend(image(tx, &models));
                serde_json::to_writer(&mut out, &event).unwrap();
                writeln!(out).unwrap();
                Ok(())
            })
            .unwrap();
        if let Some(copy) = copy {
            copy.close().unwrap();
            fs::remove_file(&dest).unwrap();
        }
    }
    db.close().unwrap();
    out.flush().unwrap();
}

#[test]
fn module_replay() {
    let temp = tempfile::tempdir().unwrap();
    let base = std::env::var_os("BOLTDB_REPLAY_DIR").map(std::path::PathBuf::from);
    for case in [
        "ordered-model-10k",
        "fuzz-key-order",
        "fuzz-nested-buckets",
        "fuzz-records-cursors",
        "fuzz-sequences",
        "fuzz-split-rebalance-spill",
        "fuzz-freelist-reopen",
        "fuzz-transaction-export",
    ] {
        let dir = base.as_deref().unwrap_or(temp.path()).join(case);
        fs::create_dir(&dir).unwrap();
        let dataset: Value = serde_json::from_slice(
            &fs::read(format!("verify/evidence/datasets/{case}.json")).unwrap(),
        )
        .unwrap();
        let op = &dataset["inputs"]["operations"][0];
        let domains = op["domains"].as_array().unwrap();
        let mut seed = op["seed"]
            .as_str()
            .unwrap()
            .bytes()
            .fold(0u64, |s, b| s.wrapping_mul(257).wrapping_add(b.into()));
        let mut random = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        let count = if base.is_some() {
            op["count"].as_u64().unwrap()
        } else {
            64
        };
        let interval = op["checkpoint_after"].as_u64().unwrap();
        let n = if matches!(case, "fuzz-nested-buckets" | "fuzz-sequences") {
            3
        } else {
            1
        };
        let width = if case == "fuzz-split-rebalance-spill" {
            512
        } else {
            4
        };
        let steps: Vec<_> = (1..=count)
            .map(|i| {
                json!({
                "Kind":domains[random() as usize%domains.len()],
                "Namespace":random() as usize%n,"Key":(random()%32)*8,
                "Value":random() as u32,"Width":width,"Checkpoint":i%interval==0||i==count
                })
            })
            .collect();
        fs::write(
            dir.join("input"),
            serde_json::to_vec(&json!({"Names":n,"Steps":steps})).unwrap(),
        )
        .unwrap();
        assert!(
            Command::new(interop_bin())
                .arg("seeded")
                .arg(&dir)
                .status()
                .unwrap()
                .success(),
            "{case}"
        );
        run(&dir, n, &steps);
        if base.is_none() {
            assert_eq!(
                fs::read(dir.join("go")).unwrap(),
                fs::read(dir.join("rust")).unwrap(),
                "{case}"
            );
        }
    }
}
