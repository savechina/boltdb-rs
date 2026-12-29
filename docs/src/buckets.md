# Buckets and records

A bucket is a named, byte-ordered map. Buckets can contain records and nested
buckets. Every database has a root namespace; `Tx` operates on top-level
buckets, and `Bucket` operates on children.

A key/value pair stored in a bucket is a **record**. When a cursor walks a
bucket, each position it visits is an **entry**: a key plus an optional value.
The value is `None` when the entry is a nested bucket rather than a record.

## Create, open, and delete buckets

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    db.update(|tx| {
        // Fails with BucketExists if the bucket is already present.
        let users = tx.create_bucket(b"users")?;
        users.put(b"alice", b"1")?;

        // Idempotent form: safe on every startup.
        tx.create_bucket_if_not_exists(b"settings")?;

        Ok(())
    })?;

    db.view(|tx| {
        let users = tx.bucket(b"users").expect("users bucket");
        assert_eq!(users.get(b"alice"), Some(b"1".as_slice()));

        tx.for_each(|name, bucket| {
            println!("bucket {:?} has {} record(s)", name, bucket.stats().key_n);
            Ok(())
        })?;
        Ok(())
    })?;

    db.close()
}
```

`Tx::bucket(name)` returns `Option<Bucket>`. A missing bucket is `None`, not an
error. `Tx::delete_bucket(name)` removes the bucket and its entire subtree.

`Bucket::delete_bucket(name)` does the same for a nested bucket. Deleting a
missing bucket returns `BucketNotFound`.

## Write and read records

```rust,no_run
db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;

    users.put(b"alice", b"1")?;
    users.put(b"alice", b"one")?; // replace
    users.put(b"empty", b"")?;

    assert_eq!(users.get(b"alice"), Some(b"one".as_slice()));
    assert_eq!(users.get(b"empty"), Some(b"".as_slice()));
    assert_eq!(users.get(b"missing"), None);

    users.delete(b"alice")?;
    assert_eq!(users.get(b"alice"), None);
    Ok(())
})?;
```

The distinction between `None` and `Some(&[])` matters:

- `None`: the key does not exist, or it names a nested bucket.
- `Some(&[])`: the key exists with a zero-length value.

`get` never opens a nested bucket. Look one up with `bucket(name)` (or walk
with a cursor), because a child bucket has no value of its own.

`put` requires a non-empty key. The maximum key size is `MAX_KEY_SIZE`
(32 KiB); the maximum value size is `MAX_VALUE_SIZE` (2 GiB - 2 bytes).

## Nested buckets

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    db.update(|tx| {
        let accounts = tx.create_bucket_if_not_exists(b"accounts")?;
        let alice = accounts.create_bucket_if_not_exists(b"alice")?;
        alice.put(b"email", b"alice@example.com")?;

        let notes = alice.create_bucket_if_not_exists(b"notes")?;
        notes.put(b"2026-01-01", b"created")?;
        Ok(())
    })?;

    db.view(|tx| {
        let alice = tx
            .bucket(b"accounts")
            .and_then(|accounts| accounts.bucket(b"alice"))
            .expect("alice account");
        assert_eq!(alice.get(b"email"), Some(b"alice@example.com".as_slice()));
        Ok(())
    })?;

    db.close()
}
```

Use `parent.bucket(name)` to open an existing child and
`parent.create_bucket_if_not_exists(name)` when provisioning.

### Nested buckets or key prefixes?

Nested buckets give you separate namespaces with their own B+trees, cursors,
and statistics. Key prefixes keep everything in one bucket and use byte-order
scans to group records.

- **Use nested buckets** when you need per-group statistics, independent
  cursors, or the ability to move or delete an entire group at once.
- **Use key prefixes** when the groups are small, the total key count is
  moderate, and you want to avoid the per-bucket page overhead. See
  [Workload fit](limits.md#write-workload-guidance) for the space trade-off.

## Move a bucket

`Tx::move_bucket(child, source, dest)` moves a nested bucket between
namespaces; `None` means the root namespace. `Bucket::move_bucket(key, dst)`
is the receiver form: move the child `key` of this bucket into `dst`.

```rust,no_run
db.update(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    let archive = tx.create_bucket_if_not_exists(b"archive")?;
    tx.move_bucket(b"alice", Some(&accounts), Some(&archive))?;
    Ok(())
})?;
```

The same move from the source bucket's side:

```rust,no_run
db.update(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    let archive = tx.bucket(b"archive").expect("archive");
    accounts.move_bucket(b"bob", &archive)?;
    Ok(())
})?;
```

**Errors are checked in this order:** `TxClosed`, `TxNotWritable`,
`DifferentDB`, then source-side checks (`BucketNotFound` when the child does
not exist, `IncompatibleValue` when the child key is a record rather than a
bucket), then `SameBuckets` (also when the destination is inside the moved
bucket's subtree), then destination conflicts (`IncompatibleValue` when a
record already occupies the key, `BucketExists` when a bucket already
occupies the key).

**Treat any move error as transaction-fatal.** Validation failures and
destination conflicts leave the source unchanged. Roll back the transaction or
rely on `db.update` auto-rollback when a move fails.

## Iterate records and child buckets

`Bucket::for_each` visits records and child buckets in byte-key order. The
second argument is `None` when the key is a nested bucket.

```rust,no_run
db.view(|tx| {
    let users = tx.bucket(b"users").expect("users bucket");
    users.for_each(|key, value| {
        match value {
            Some(value) => println!(
                "record {} = {}",
                String::from_utf8_lossy(key),
                String::from_utf8_lossy(value)
            ),
            None => println!("child bucket {}", String::from_utf8_lossy(key)),
        }
        Ok(())
    })?;
    Ok(())
})?;
```

`Bucket::for_each_bucket` visits only child buckets:

```rust,no_run
db.view(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    accounts.for_each_bucket(|name, bucket| {
        println!(
            "account {} has {} record(s)",
            String::from_utf8_lossy(name),
            bucket.stats().key_n
        );
        Ok(())
    })?;
    Ok(())
})?;
```

## Sequences

A bucket has a persisted `u64` sequence. `next_sequence` increments and returns
the new value; the first call returns `1`.

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    db.update(|tx| {
        let users = tx.create_bucket_if_not_exists(b"users")?;
        let id = users.next_sequence()?;
        assert_eq!(id, 1);

        // Big-endian keys sort in numeric order.
        users.put(&id.to_be_bytes(), b"alice")?;

        let id = users.next_sequence()?;
        users.put(&id.to_be_bytes(), b"bob")?;
        Ok(())
    })?;

    db.close()
}
```

Sequences are stored in the bucket metadata and survive reopen. `set_sequence`
is available when importing data; do not lower it below existing keys unless
you intend to reuse identifiers.

## Delete a subtree

```rust,no_run
db.update(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    accounts.delete_bucket(b"alice")?;
    Ok(())
})?;
```

Deleting a bucket removes its records and all nested buckets. The pages become
free space inside the database file; the file does not shrink automatically.

## Fill percent

The fill percent controls how full a page may get before the B+tree splits it
into two pages or merges it with a neighbor. It affects page layout and the
number of pages a workload produces.

- **Default**: `0.5` (pages may fill to about 50% before splitting).
- **Range**. Splits clamp the setting to `[0.1, 1.0]`. Deletion uses
  the original setting to decide when to merge siblings.
- **Transaction-local**: the setting is not persisted to disk. It resets when
  the database is reopened.
- **Writable only**: calling `set_fill_percent` in a read-only transaction
  does nothing.
- **Shared per path**: all handles for the same bucket path inside one
  transaction share the value.

```rust,no_run
db.update(|tx| {
    let users = tx.create_bucket_if_not_exists(b"users")?;
    assert_eq!(users.fill_percent(), 0.5);
    users.set_fill_percent(0.9);
    Ok(())
})?;
```

A higher fill percent (for example `0.9`) packs more data into each page,
which saves space for append-heavy workloads but leaves less room for
insertions between existing keys. The default `0.5` balances read and write
performance for mixed workloads.

## Root page and structure

`bucket.root()` returns the bucket's root page id: `0` for an inline bucket
(one that fits inside its parent's leaf page) or a bucket that was created in
this transaction and has no durable root page yet, otherwise the spilled root
page id.

`bucket.inspect()` returns a `BucketStructure`, a recursive snapshot that names
this bucket `"root"`, counts only non-bucket records in `key_n`, and lists
child buckets in key order. `tx.inspect()` is the same snapshot for the
transaction's root namespace.

These are most useful when you are debugging page layout, checking whether a
bucket is inline or spilled, or building tooling that walks the tree structure.
See [Diagnostics](diagnostics.md) for consistency checks and page
classification.

```rust,no_run
db.view(|tx| {
    let structure = tx.inspect();
    println!("{} top-level bucket(s)", structure.children.len());
    Ok(())
})?;
```

## Key encoding strategy

Keys are compared as raw bytes. Encode values so that byte order matches the
order you want to query:

| Use case | Encoding |
|---|---|
| Unsigned integers | big-endian (`u64::to_be_bytes`) |
| Time ranges | RFC 3339 UTC strings, or fixed-width big-endian timestamps |
| Multi-tenant prefixes | `tenant_id || 0x00 || key` |
| Compound keys | fixed-width or length-prefixed fields |

If you use a delimiter, make sure it cannot appear in a field, or use
length-prefixed encoding.

Next: [Cursors, prefix scans, and ranges](cursors.md).
