//! Compare owned Rust snapshots with bbolt statistics in nanoseconds.
use crate::{Stats, TxStats};
use std::{env, fs};

fn snapshot(v: [i64; 12]) -> TxStats {
    TxStats {
        page_count: v[0],
        page_alloc: v[1],
        cursor_count: v[2],
        node_count: v[3],
        node_deref: v[4],
        rebalance: v[5],
        rebalance_time_ns: v[6],
        split: v[7],
        spill: v[8],
        spill_time_ns: v[9],
        write: v[10],
        write_time_ns: v[11],
    }
}

fn values(s: &TxStats) -> [i64; 12] {
    [
        s.page_count,
        s.page_alloc,
        s.cursor_count,
        s.node_count,
        s.node_deref,
        s.rebalance,
        s.rebalance_time_ns,
        s.split,
        s.spill,
        s.spill_time_ns,
        s.write,
        s.write_time_ns,
    ]
}

#[test]
fn paired() {
    let stats = |page_count, free_page_n| Stats {
        tx_stats: TxStats {
            page_count,
            ..Default::default()
        },
        free_page_n,
        ..Default::default()
    };
    let delta = stats(10, 14).difference(&stats(3, 4));
    let gauges = [delta.tx_stats.page_count, delta.free_page_n];
    assert_eq!(gauges, [7, 14]);
    let Ok(input) = env::var("BOLTDB_STATS_INPUT") else {
        return;
    };
    let [a, mut b] = serde_json::from_str::<[[i64; 12]; 2]>(&input)
        .unwrap()
        .map(snapshot);
    let diff = b.difference(&a);
    b.add(&a);
    let mut accumulated = TxStats::default();
    accumulated.add(&a);
    let observed = serde_json::json!({
        "TestDBStats_Sub":gauges,
        "TestTxStats_add":values(&b),
        "TestTxStats_GetAndIncAtomically":values(&accumulated),
        "TestTxStats_Sub":values(&diff)
    });
    fs::write(
        env::var("BOLTDB_STATS_OUTPUT").unwrap(),
        serde_json::to_vec(&observed).unwrap(),
    )
    .unwrap();
}
