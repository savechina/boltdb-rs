use super::*;
use boltdb::{DB, Options};
use serde_json::json;

pub fn run(row: &Value, dataset: &Value, dir: &Path) -> (Vec<Value>, Vec<Value>) {
    let name = row["reference"]["entry"].as_str().unwrap();
    let (kind, params) = name.split_once('_').unwrap();
    let no_freelist = match kind {
        "TestSimulateNoFreeListSync" => true,
        "TestSimulate" => false,
        _ => panic!("{name}"),
    };
    let (n, p) = params.split_once("op_").unwrap();
    let ops = n.parse::<usize>().unwrap();
    let workers = p.strip_suffix('p').unwrap().parse::<usize>().unwrap();
    let rounds = dataset["inputs"]["source_inputs"][0]
        .as_str()
        .unwrap()
        .parse::<usize>()
        .unwrap();
    let size = dataset["options"]["page_size"].as_u64().unwrap() as usize;
    assert_eq!(dataset["inputs"]["operations"][0]["call"], "testSimulate");
    assert!(workers > 0 && ops >= workers && rounds > 0);
    let output = Command::new(common::interop_bin())
        .arg("simulate")
        .arg(dir.join("go.db"))
        .args([
            rounds.to_string(),
            ops.to_string(),
            workers.to_string(),
            no_freelist.to_string(),
            size.to_string(),
        ])
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{name}: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    let go: Vec<Value> = serde_json::from_slice(&output.stdout).unwrap();
    let path = dir.join("rust.db");
    let open = || {
        DB::open_with(
            &path,
            Options::default()
                .page_size(size)
                .no_sync(true)
                .no_freelist_sync(no_freelist),
        )
        .unwrap()
    };
    let mut rust = Vec::new();
    for round in 1..=rounds {
        let db = open();
        db.update(|tx| {
            tx.create_bucket_if_not_exists(b"simulation")?;
            Ok(())
        })
        .unwrap();
        std::thread::scope(|s| {
            let db = &db;
            for worker in 0..workers {
                std::thread::Builder::new()
                    .stack_size(512 * 1024)
                    .spawn_scoped(s, move || {
                        for i in (worker..ops).step_by(workers) {
                            let key = (i / 10).to_string();
                            let tx = if i % 5 == 0 {
                                db.begin_writable()
                            } else {
                                db.begin()
                            }
                            .unwrap();
                            {
                                let bucket = tx.bucket(b"simulation").unwrap();
                                if i % 10 == 0 {
                                    bucket
                                        .put(key.as_bytes(), round.to_string().as_bytes())
                                        .unwrap();
                                } else {
                                    let v = bucket.get(key.as_bytes());
                                    assert!(
                                        (round == 1 && v.is_none())
                                            || v == Some((round - 1).to_string().as_bytes())
                                            || v == Some(round.to_string().as_bytes())
                                    );
                                }
                            }
                            if i % 5 == 0 {
                                tx.commit().unwrap()
                            } else {
                                tx.rollback().unwrap()
                            }
                        }
                    })
                    .unwrap();
            }
        });
        db.close().unwrap();
        let db = open();
        let mut state = json!({});
        db.view(|tx| {
            assert!(tx.check(Default::default()).is_empty());
            tx.bucket(b"simulation").unwrap().for_each(|k, v| {
                state[std::str::from_utf8(k).unwrap()] =
                    json!(std::str::from_utf8(v.unwrap()).unwrap());
                Ok(())
            })
        })
        .unwrap();
        assert_eq!(state.as_object().unwrap().len(), ops.div_ceil(10));
        rust.push(state);
        db.close().unwrap();
    }
    let events = |states: Vec<Value>| {
        states
            .into_iter()
            .map(|state| json!({"kind":"reopen","outcome":{"status":"ok","state":state}}))
            .collect()
    };
    (events(go), events(rust))
}
