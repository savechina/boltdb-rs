use crate::{DB, Options};
use serde_json::json;
use std::{env, fs, path::Path, sync::mpsc, thread, time::Duration};

fn open(path: &Path) -> DB {
    DB::open_with(path, Options::default().page_size(4096)).unwrap()
}

fn remap(path: &Path) -> (bool, String, usize) {
    let db = open(path);
    db.update(|tx| tx.create_bucket(b"data")?.put(b"k", b"old"))
        .unwrap();
    let old = db.begin().unwrap();
    let (early, value) = thread::scope(|scope| {
        let (ready, start) = mpsc::channel();
        let (done, finished) = mpsc::channel();
        let writer = &db;
        let handle = scope.spawn(move || {
            let tx = writer.begin_writable().unwrap();
            tx.bucket(b"data")
                .unwrap()
                .put(b"k", &vec![0; 1 << 20])
                .unwrap();
            ready.send(()).unwrap();
            tx.commit().unwrap();
            done.send(()).unwrap();
        });
        start.recv_timeout(Duration::from_secs(10)).unwrap();
        let early = finished.recv_timeout(Duration::from_secs(2)).is_ok();
        let value =
            String::from_utf8(old.bucket(b"data").unwrap().get(b"k").unwrap().to_vec()).unwrap();
        old.rollback().unwrap();
        if !early {
            finished.recv_timeout(Duration::from_secs(10)).unwrap();
        }
        handle.join().unwrap();
        (early, value)
    });
    let size = db
        .begin()
        .unwrap()
        .bucket(b"data")
        .unwrap()
        .get(b"k")
        .unwrap()
        .len();
    db.close().unwrap();
    (early, value, size)
}

fn decode(s: &str) -> Vec<u8> {
    assert!(s.len().is_multiple_of(2));
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}
fn encode(data: &[u8]) -> String {
    use std::fmt::Write;
    let mut text = String::with_capacity(data.len() * 2);
    for b in data {
        write!(text, "{b:02x}").unwrap();
    }
    text
}

#[test]
fn paired() {
    let temp = tempfile::tempdir().unwrap();
    let result = remap(&temp.path().join("remap"));
    assert_eq!(result, (true, "old".to_string(), 1 << 20));
    let Some(base) = env::var_os("BOLTDB_HARNESS_DIR") else {
        return;
    };
    let dir = Path::new(&base);
    fs::write(dir.join("remap.rust"), serde_json::to_vec(&result).unwrap()).unwrap();
    let [count, seed, max_items, max_key, max_value]: [usize; 5] =
        serde_json::from_str(&env::var("BOLTDB_QUICK_CONFIG").unwrap()).unwrap();
    let inputs: Vec<Vec<[String; 2]>> =
        serde_json::from_slice(&fs::read(dir.join("quick.input")).unwrap()).unwrap();
    assert_eq!(inputs.len(), count);
    let mut results = vec![];
    for (i, items) in inputs.into_iter().enumerate() {
        assert!(!items.is_empty() && items.len() < max_items);
        let db = open(&temp.path().join(i.to_string()));
        db.update(|tx| {
            let b = tx.create_bucket(b"quick")?;
            for [key, value] in items {
                let k = decode(&key);
                let v = decode(&value);
                assert!(!k.is_empty() && k.len() < max_key && v.len() < max_value);
                b.put(&k, &v)?;
            }
            Ok(())
        })
        .unwrap();
        let mut actual = vec![];
        db.view(|tx| {
            tx.bucket(b"quick").unwrap().for_each(|k, v| {
                actual.push([encode(k), encode(v.unwrap())]);
                Ok(())
            })
        })
        .unwrap();
        db.close().unwrap();
        results.push(actual);
    }
    fs::write(
        dir.join("quick.rust"),
        json!([[count, seed, max_items, max_key, max_value], results]).to_string(),
    )
    .unwrap();
}
