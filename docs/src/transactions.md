# Transactions

Every read and write goes through a transaction. `boltdb-rs` allows many
concurrent read-only transactions and one serialized writable transaction. Each
transaction sees a consistent snapshot as of the moment it began.

The two managed helpers cover almost every case:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    db.update(|tx| {
        tx.create_bucket_if_not_exists(b"settings")?
            .put(b"theme", b"dark")?;
        Ok(())
    })?;

    db.view(|tx| {
        let settings = tx.bucket(b"settings").expect("settings bucket");
        assert_eq!(settings.get(b"theme"), Some(b"dark".as_slice()));
        Ok(())
    })?;

    db.close()
}
```

## Read-write transactions: `update`

`db.update(|tx| ...)`:

- acquires the writer lock,
- starts a writable transaction,
- runs the closure,
- commits when the closure returns `Ok(())`,
- rolls back when the closure returns `Err`.

```rust,no_run
db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;
    users.put(b"alice", b"1")?;
    users.put(b"bob", b"2")?;
    Ok(())
})?;
```

Return an error to choose rollback explicitly:

```rust,no_run
let result = db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;
    users.put(b"alice", b"1")?;
    if reject() {
        return Err(boltdb::Error::Invalid);
    }
    Ok(())
});
# fn reject() -> bool { false }
```

If the closure returns `Err`, no staged change is published.

## Read-only transactions: `view`

`db.view(|tx| ...)` starts a read-only transaction and always rolls it back
after the closure returns. Reads are zero-copy views into the transaction's
mapping snapshot.

```rust,no_run
db.view(|tx| {
    let users = tx.bucket(b"users").expect("users bucket");
    if let Some(value) = users.get(b"alice") {
        println!("alice = {}", String::from_utf8_lossy(value));
    }
    Ok(())
})?;
```

`view` can run concurrently with other readers. A reader keeps its snapshot
alive until the closure returns, so keep long-running reads rare.

## Manual transactions

Use the manual API when you need to hold a transaction across helper functions
or choose commit/rollback at a later point.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    let tx = db.begin_writable()?;
    tx.create_bucket_if_not_exists(b"counters")?
        .put(b"runs", b"1")?;
    tx.commit()?; // consumes tx; or tx.rollback()?

    db.close()
}
```

Read-only manual transaction:

```rust,no_run
let tx = db.begin()?;
let bucket = tx.bucket(b"counters").expect("counters bucket");
println!("{:?}", bucket.get(b"runs"));
tx.rollback()?;
```

`commit` and `rollback` consume the `Tx`. Dropping a still-open transaction also
rolls it back. Live `Bucket` and `Cursor` handles become stale after the
transaction closes and return `TxClosed` when used.

## Batch writes

`db.batch(|tx| ...)` coalesces concurrent callers into one writable
transaction. This is useful for high-concurrency counters, queues, and event
ingestion.

```rust,no_run
use std::time::Duration;
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;
    db.update(|tx| {
        tx.create_bucket_if_not_exists(b"events")?;
        Ok(())
    })?;

    db.set_max_batch_size(100)?;
    db.set_max_batch_delay(Duration::from_millis(10))?;

    db.batch(|tx| {
        tx.bucket(b"events")
            .expect("events bucket")
            .put(b"batch", b"1")?;
        Ok(())
    })?;

    db.close()
}
```

**The batch closure may run more than once.** It must be idempotent: do not
append to an external `Vec` or increment an external counter without accounting
for retries.

## Isolation and deadlocks

The rules are the same as bbolt:

- One writable transaction at a time.
- Many read-only transactions at a time.
- A transaction is not a thread-safety boundary. Use one transaction per thread,
  or protect it with your own lock.
- Do not open a read transaction while a writable transaction is open in the
  same thread. The reader can pin the mapping that the writer needs to replace.
- Do not nest transactions. Use one transaction and pass `&Tx` or `&Bucket` to
  helper functions.

If you need to do slow work, read the bytes you need, close the transaction,
then write in a new transaction.

## Transaction statistics

`tx.stats()` returns a `TxStats` snapshot. Use it for profiling and tests; see
[Statistics](statistics.md).

## Commit callbacks

`tx.on_commit(callback)` registers a callback that runs only after a successful
commit. It is useful for cache invalidation or metrics, but the callback should
be fast and must not assume the transaction is still usable.

Next: [Buckets and records](buckets.md).
