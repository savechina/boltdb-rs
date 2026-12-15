# Statistics

Statistics are snapshots, not live counters. Taking two snapshots and calling
`difference` gives you the work done in an interval.

## Database statistics

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    let before = db.stats();

    db.update(|tx| {
        let users = tx.create_bucket_if_not_exists(b"users")?;
        for i in 0..1000u64 {
            users.put(&i.to_be_bytes(), b"value")?;
        }
        Ok(())
    })?;

    let after = db.stats();
    let delta = after.difference(&before);

    println!(
        "free={} pending={} open_tx={} writes={} pages={}",
        after.free_page_n,
        after.pending_page_n,
        after.open_tx_n,
        delta.tx_stats.write,
        delta.tx_stats.page_count
    );

    db.close()
}
```

`Stats` fields:

| Field | Meaning |
|---|---|
| `tx_stats` | Cumulative transaction counters. |
| `free_page_n` | Free pages on the freelist. |
| `pending_page_n` | Pages waiting for readers to release them. |
| `free_alloc` | Bytes allocated in free pages. |
| `freelist_inuse` | Bytes used by the freelist itself. |
| `tx_n` | Started read transactions. |
| `open_tx_n` | Currently open read transactions. |

`Stats::difference` subtracts counters and copies gauge fields. Counters are
signed; an out-of-order snapshot can produce a negative difference.

## Transaction statistics

`Tx::stats()` returns counters for one transaction:

```rust,no_run
db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;
    users.put(b"alice", b"1")?;

    let stats = tx.stats();
    println!(
        "pages={} splits={} spills={} writes={}",
        stats.page_count, stats.split, stats.spill, stats.write
    );
    Ok(())
})?;
```

`TxStats` includes `page_count`, `page_alloc`, `cursor_count`, `node_count`,
`node_deref`, `split`, `spill`, `write`, and timing fields.

`rebalance` and `rebalance_time_ns` are always zero in this engine. It rebalances
implicitly by re-spilling the ordered tree at commit; `split` and `spill` carry
the equivalent work counters.

## Bucket statistics

`Bucket::stats()` reports the durable subtree:

```rust,no_run
db.view(|tx| {
    let users = tx.bucket(b"users").expect("users");
    let stats = users.stats();

    println!(
        "keys={} depth={} branch_pages={} leaf_pages={}",
        stats.key_n, stats.depth, stats.branch_page_n, stats.leaf_page_n
    );
    Ok(())
})?;
```

`BucketStats` also includes allocation and in-use byte counts, child bucket
counts, and inline-bucket counters.

A newly created bucket that has not been spilled may report conservative or
zero page counts. Take statistics after the transaction commits when you need
the durable shape.

## What to measure

- `tx_stats.write`, `page_count`, and `spill` for write amplification.
- `free_page_n`, `pending_page_n`, and file growth for space reuse.
- `bucket.stats().depth` and page counts for tree shape.
- `open_tx_n` and long-lived read transactions for remap pressure.

Statistics are diagnostic. Do not gate correctness on timing fields; they are
wall-clock measurements and vary by machine.

Next: [Runnable examples](examples.md).
