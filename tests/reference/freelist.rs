//! Test-only replay of the internal bbolt freelist cases.
use super::*;
use crate::common::page::decode_freelist_page;
use serde_json::{Value, json};
use std::{
    env, fs,
    panic::{AssertUnwindSafe, catch_unwind},
};

fn encode(f: &Freelist) -> Vec<u8> {
    let mut data = vec![0; f.estimated_write_page_size().div_ceil(4096) * 4096];
    f.write_to_buffer(&mut data, 7, 4096).unwrap();
    data
}

fn dump(path: &str, f: &Freelist, mut data: Vec<u8>) -> Value {
    let ids = f.free_page_ids();
    data.reserve(8 + ids.len() * 8);
    data.extend_from_slice(&(ids.len() as u64).to_le_bytes());
    for id in &ids {
        data.extend_from_slice(&id.to_le_bytes());
    }
    fs::write(path, &data).unwrap();
    json!({"length":data.len(),"count":ids.len(),"pending":f.pending_count()})
}

fn bulk_release(n: usize) -> Freelist {
    let mut f = Freelist::new_array();
    let generate = |i: usize| ((i as u64).wrapping_mul(6364136223846793005) & (u64::MAX >> 1)) + 2;
    let mut pending: Vec<_> = (n..n + n / 400).map(generate).collect();
    pending.sort_unstable();
    f.pending.insert(
        1,
        TxPending {
            ids: pending,
            ..Default::default()
        },
    );
    f.init((0..n).map(generate).collect());
    f.release(1);
    f
}

fn rejected(action: impl FnOnce(), expected: &str) -> Value {
    let err = catch_unwind(AssertUnwindSafe(action)).unwrap_err();
    assert_eq!(err.downcast_ref::<String>().unwrap(), expected);
    json!({"rejected":true})
}

fn invalid<T>(result: Result<T>) -> Value {
    assert!(matches!(result, Err(Error::Invalid)));
    json!({"rejected":true})
}

fn step(f: &mut Freelist, saved: &mut [Vec<u8>; 2], command: &str, path: &str) -> Value {
    let mut fields = command.split_whitespace();
    let op = fields.next().unwrap();
    let a: Vec<u64> = fields.map(|s| s.parse().unwrap()).collect();
    let mut out = json!({});
    match op {
        "array" => *f = Freelist::new_array(),
        "hash" => *f = Freelist::new_hashmap(),
        "init" => f.init(a),
        "alloc" | "allocCount" => {
            let id = f.allocate(a[0], a[1] as usize);
            if op == "allocCount" {
                return json!({"allocated":id!=0,"count":f.free_count()});
            }
            out["allocated"] = id.into();
        }
        "drain" => {
            let mut ids = Vec::new();
            for _ in 0..a[1] {
                let id = f.allocate(a[0], 1);
                assert!(id != 0 && !f.freed(id));
                ids.push(id);
            }
            ids.sort_unstable();
            out["allocated"] = json!(ids);
        }
        "free" | "freeList" => f.free(a[0], a[1], a[2] as u32).unwrap(),
        "rollback" => f.rollback(a[0]),
        "release" => f.release(a[0]),
        "reader" => f.add_readonly_txid(a[0]),
        "releaseAll" => f.release_pending_pages(),
        "range" => f.release_range(a[0], a[1]),
        "sort" => {
            let mut readers = Freelist::new_array();
            for id in a {
                readers.add_readonly_txid(id);
            }
            return json!({"sorted":readers.sorted_readers()});
        }
        "save" => {
            let data = encode(f);
            let bytes = &data[..f.estimated_write_page_size()];
            out["data"] = bytes
                .iter()
                .map(|b| format!("{b:02x}"))
                .collect::<String>()
                .into();
            saved[a[0] as usize] = data;
        }
        "read" | "reload" => f.read_ids(decode_freelist_page(&saved[a[0] as usize], 7).unwrap()),
        "raw" => {
            let mut buf = [0; 4096];
            for (index, value) in [(0, 7), (8, 16), (10, 2), (16, 23), (24, 50)] {
                buf[index] = value;
            }
            f.read_ids(decode_freelist_page(&buf, 7).unwrap());
        }
        "branch" => {
            let mut buf = [0; 4096];
            buf[8] = 1;
            return invalid(decode_freelist_page(&buf, 0));
        }
        "invalidAlloc" => {
            return rejected(
                || {
                    f.allocate(1, 1);
                },
                "invalid page allocation: 1",
            );
        }
        "unsorted" => return invalid(f.init_checked(vec![25, 5])),
        "meta" => return invalid(f.free(100, a[0], 0)),
        "doubleFree" => return invalid(f.free(100, 12, 3)),
        "sameTx" => {
            return rejected(
                || {
                    f.free(5, 5, 0).unwrap();
                    f.rollback(5);
                },
                "rollback: freed page (5) allocated by same tx (5)",
            );
        }
        "merge" => {
            f.merge_spans(vec![a[0]]);
            let Backend::HashMap {
                forward, backward, ..
            } = &f.backend
            else {
                unreachable!()
            };
            out["forward"] = json!(forward);
            out["backward"] = json!(backward);
        }
        "spans" => {
            let Backend::HashMap {
                forward,
                free_pages_count,
                ..
            } = &mut f.backend
            else {
                unreachable!()
            };
            let mut start = 0;
            while start < 100000 {
                let n = 1 + (start * 7919 + 37) % 999;
                forward.insert(start, n);
                if a[0] == 1 {
                    *free_pages_count += n;
                }
                start += n;
            }
            return dump(path, f, vec![]);
        }
        "bulk" => return dump(path, &bulk_release(a[0] as usize), vec![]),
        "cross" => {
            let mut writer = if a[1] == 1 {
                Freelist::new_hashmap()
            } else {
                Freelist::new_array()
            };
            for i in 0..a[0] {
                writer.free(1, i + 2, 0).unwrap();
            }
            writer.release_pending_pages();
            let data = encode(&writer);
            let mut reader = if a[1] == 1 {
                Freelist::new_array()
            } else {
                Freelist::new_hashmap()
            };
            reader.read_ids(decode_freelist_page(&data, 7).unwrap());
            return dump(path, &reader, data);
        }
        _ => panic!("unknown command {command}"),
    }
    let pending: HashMap<_, _> = f
        .pending
        .iter()
        .map(|(tid, p)| (tid, (&p.ids, &p.alloctx)))
        .collect();
    out["pending"] = json!(pending);
    out["allocs"] = json!(f.allocs);
    out["free"] = json!(f.free_page_ids());
    out["count"] = f.count().into();
    if op != "merge" {
        let cached: Vec<_> = (0..64).filter(|&id| f.freed(id)).collect();
        out["cached"] = json!(cached);
    }
    out
}

#[test]
fn paired() {
    let mut saved = Default::default();
    let mut sample = Freelist::new_array();
    step(&mut sample, &mut saved, "free 5 12 1", "");
    assert_eq!(
        step(&mut sample, &mut saved, "release 5", "")["free"],
        json!([12, 13])
    );
    let Some(input) = env::var_os("BOLTDB_FREELIST_INPUT") else {
        return;
    };
    let output = env::var("BOLTDB_FREELIST_OUTPUT").unwrap();
    let cases: HashMap<String, Vec<String>> =
        serde_json::from_slice(&fs::read(input).unwrap()).unwrap();
    let mut results = HashMap::new();
    for (key, commands) in cases {
        let mut f = Freelist::new_array();
        let mut pages = Default::default();
        let trace: Vec<_> = commands
            .iter()
            .enumerate()
            .map(|(i, command)| step(&mut f, &mut pages, command, &format!("{output}.{key}.{i}")))
            .collect();
        results.insert(key, trace);
    }
    fs::write(output, serde_json::to_vec(&results).unwrap()).unwrap();
}

#[test]
fn mutation_guard_freelist_skips_pinned_extent_then_releases_next() {
    for mut list in [Freelist::new_array(), Freelist::new_hashmap()] {
        list.init(vec![10, 11]);
        assert_eq!(list.allocate(1, 1), 10);
        assert_eq!(list.allocate(3, 1), 11);
        list.free(5, 10, 0).unwrap();
        list.free(5, 11, 0).unwrap();
        list.release_range(2, 5);
        assert_eq!(list.free_page_ids(), vec![11]);
        assert_eq!(list.pending_count(), 1);
        list.release_range(1, 5);
        assert_eq!(list.free_page_ids(), vec![10, 11]);
        assert_eq!(list.pending_count(), 0);
    }
}
