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
        "free(after)={} pending(after)={} open_tx(after)={} writes(delta)={} pages(delta)={}",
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
| `tx_stats` | Cumulative transaction counters (see below). |
| `free_page_n` | Number of free pages on the freelist. These pages can be reused by future writes. |
| `pending_page_n` | Pages waiting for open read transactions to release them. |
| `free_alloc` | Total bytes in free and pending pages that future writes can reuse. |
| `freelist_inuse` | Bytes used by the freelist structure itself. |
| `tx_n` | Total number of read transactions started since the database was opened. This counts only read transactions, not writes. |
| `open_tx_n` | Number of currently open read transactions. Long-lived readers here can block the writer from refreshing the memory map (remap pressure). |

`Stats::difference(previous)` subtracts counters and copies gauge fields.
Counters are signed; an out-of-order snapshot can produce a negative
difference. `TxStats::difference(previous)` works the same way for
transaction counters. `BucketStats::add(&mut self, other)` accumulates another
bucket snapshot's counts into the receiver (the other snapshot is taken by
value).

## Transaction statistics

`Tx::stats()` returns counters for one transaction:

```rust,no_run
db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;
    users.put(b"alice", b"1")?;

    let stats = tx.stats();
    println!(
        "pages={} splits={} spills={} rebalances={} writes={}",
        stats.page_count, stats.split, stats.spill, stats.rebalance, stats.write
    );
    Ok(())
})?;
```

`TxStats` includes `page_count`, `page_alloc`, `cursor_count`, `node_count`,
`node_deref`, `split`, `rebalance`, `rebalance_time_ns`, `spill`, `write`, and
timing fields.

**What the tree-maintenance counters mean:**

- `split` counts how many nodes were split because they grew too large to fit
  in one page.
- `spill` counts how many in-memory nodes were flushed (spilled) to on-disk
  pages during commit.
- `rebalance` and `rebalance_time_ns` count the nodes the engine rebalanced and
  the time spent doing it during commit. Rebalancing merges underfull nodes
  after deletes.

All three are internal tree maintenance that happens during commit. You usually
only need them when profiling write-heavy workloads.

## Bucket statistics

`Bucket::stats()` reports the durable subtree: everything stored under this
bucket, including nested buckets.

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

If you wrote to the bucket in the current transaction, the pages may not be
flushed to disk yet. Page counts can be zero or conservative until the
transaction commits. Take statistics after commit when you need the durable
shape.

## What to measure

- `tx_stats.write`, `page_count`, and `spill` for write amplification.
- `free_page_n`, `pending_page_n`, and file growth for space reuse.
- `bucket.stats().depth` and page counts for tree shape.
- `open_tx_n` and long-lived read transactions for remap pressure. When a read
  transaction stays open, the writer cannot reclaim or remap the pages that
  reader pinned.

Statistics are diagnostic. Do not gate correctness on timing fields; they are
wall-clock measurements and vary by machine. For consistency checks, page
inspection, and compaction, see [Diagnostics](diagnostics.md).

Next: [Runnable examples](examples.md).
