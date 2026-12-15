# Buckets and records

A bucket is a named, byte-ordered map. Buckets can contain records and nested
buckets. Every database has a root namespace; `Tx` operates on top-level
buckets, and `Bucket` operates on children.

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
            println!("bucket {:?} has {} key(s)", name, bucket.stats().key_n);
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

- `None` — the key does not exist.
- `Some(&[])` — the key exists with a zero-length value.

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

`Tx::move_bucket(child, source, dest)` moves a nested bucket between
namespaces; `None` means the root namespace. Moving within the same namespace is
rejected with `SameBuckets`, and moving across databases with `DifferentDB`.

```rust,no_run
db.update(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    let archive = tx.create_bucket_if_not_exists(b"archive")?;
    tx.move_bucket(b"alice", Some(&accounts), Some(&archive))?;
    Ok(())
})?;
```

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
