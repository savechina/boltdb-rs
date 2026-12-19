# Cursors, prefix scans, and ranges

Keys in a bucket are stored in byte order. A cursor gives you a position in
that order and cheap movement to the next or previous entry.

## Forward and backward traversal

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("app.db", Options::default())?;

    db.update(|tx| {
        let colors = tx.create_bucket_if_not_exists(b"colors")?;
        for (key, value) in [("black", "000"), ("blue", "00f"), ("green", "0f0")] {
            colors.put(key.as_bytes(), value.as_bytes())?;
        }
        Ok(())
    })?;

    db.view(|tx| {
        let colors = tx.bucket(b"colors").expect("colors");

        let cursor = colors.cursor();
        let mut entry = cursor.first();
        while let Some(item) = entry {
            println!(
                "{} -> {}",
                String::from_utf8_lossy(item.key()),
                String::from_utf8_lossy(item.value().expect("record"))
            );
            entry = cursor.next();
        }

        let mut entry = cursor.last();
        while let Some(item) = entry {
            println!(
                "{} <- {}",
                String::from_utf8_lossy(item.key()),
                String::from_utf8_lossy(item.value().expect("record"))
            );
            entry = cursor.prev();
        }
        Ok(())
    })?;

    db.close()
}
```

`first`, `last`, and `seek` position the cursor. `next` returns `None` when
the cursor is on the last key (the cursor stays there). `prev` returns `None`
when the cursor is on the first key (the cursor stays there).

## Prefix scans

Combine `seek(prefix)` with `starts_with` to visit every key that shares a
prefix. This works because all keys sharing a prefix sort together in byte
order:

```rust,no_run
fn scan_prefix(db: &boltdb::DB, prefix: &[u8]) -> boltdb::Result<()> {
    db.view(|tx| {
        let events = tx.bucket(b"events").expect("events");
        let cursor = events.cursor();
        let mut entry = cursor.seek(prefix);
        while let Some(item) = entry {
            if !item.key().starts_with(prefix) {
                break;
            }
            println!(
                "{} = {}",
                String::from_utf8_lossy(item.key()),
                String::from_utf8_lossy(item.value().unwrap_or_default())
            );
            entry = cursor.next();
        }
        Ok(())
    })
}
```

## Range scans

For a half-open range `[min, max)`, stop when the key reaches `max`:

```rust,no_run
fn scan_range(db: &boltdb::DB, min: &[u8], max: &[u8]) -> boltdb::Result<()> {
    db.view(|tx| {
        let events = tx.bucket(b"events").expect("events");
        let cursor = events.cursor();
        let mut entry = cursor.seek(min);
        while let Some(item) = entry {
            if item.key() >= max {
                break;
            }
            println!(
                "{} = {}",
                String::from_utf8_lossy(item.key()),
                String::from_utf8_lossy(item.value().unwrap_or_default())
            );
            entry = cursor.next();
        }
        Ok(())
    })
}
```

For an inclusive upper bound `[min, max]`, use `if item.key() > max { break; }`.

A time-range query can use RFC 3339 UTC keys:

```rust,no_run
let min = b"1990-01-01T00:00:00Z";
let max = b"2000-01-01T00:00:00Z";
scan_range(&db, min, max)?;
```

RFC 3339 UTC with a fixed precision sorts chronologically. Variable-precision
fractional seconds do not.

## Nested buckets in a cursor

`Entry::value()` returns `None` when the key is a child bucket:

```rust,no_run
db.view(|tx| {
    let accounts = tx.bucket(b"accounts").expect("accounts");
    let cursor = accounts.cursor();
    let mut entry = cursor.first();
    while let Some(item) = entry {
        match item.value() {
            Some(value) => println!("record {:?} = {:?}", item.key(), value),
            None => {
                let child = accounts.bucket(item.key()).expect("child bucket");
                println!("child bucket {:?}", child.name());
            }
        }
        entry = cursor.next();
    }
    Ok(())
})?;
```

## `seek` semantics

`seek(key)` returns the first entry whose key is greater than or equal to
`key`. If no such entry exists, it returns `None`. This is the building block
for prefix and range scans.

```rust,no_run
let cursor = bucket.cursor();
if let Some(entry) = cursor.seek(b"user:1000") {
    println!("first key >= user:1000 is {:?}", entry.key());
}
```

## Deleting while iterating

In boltdb-rs, `Cursor::delete()` removes the record the cursor is positioned
on and keeps the cursor at that slot. The next call to `next()` returns the
successor (the entry that was after the deleted one), and `prev()` returns the
predecessor. No entries are skipped. This is a tested contract.

```rust,no_run
db.update(|tx| {
    let b = tx.bucket(b"events").expect("events");
    let cursor = b.cursor();
    let mut entry = cursor.seek(b"old:");
    while let Some(item) = entry {
        if !item.key().starts_with(b"old:") {
            break;
        }
        cursor.delete()?;
        entry = cursor.next();
    }
    Ok(())
})?;
```

Collecting keys first and deleting in a separate pass is still a useful
pattern when you want to keep the write transaction short. See
[Workload fit](limits.md#cursor-deletion-caveat) for that approach.

`Cursor::delete()` rejects nested-bucket entries (returns `IncompatibleValue`)
and read-only transactions (returns `TxNotWritable`).

## Copy before the transaction ends

Cursor keys and values borrow the transaction:

```rust,no_run
let mut keys = Vec::new();
db.view(|tx| {
    let events = tx.bucket(b"events").expect("events");
    let cursor = events.cursor();
    let mut entry = cursor.first();
    while let Some(item) = entry {
        keys.push(item.key().to_vec()); // owned copy
        entry = cursor.next();
    }
    Ok(())
})?;
```

## See also

- [Diagnostics](diagnostics.md) for `tx.check`, `tx.page`, and `tx.inspect`
  when a scan misbehaves.

Next: [Backups, durability, and read-only mode](durability.md).
