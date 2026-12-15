# Workload fit and platform limits

`boltdb-rs` is a B+tree key/value store. It is a good fit for read-heavy
services, ordered scans, and embedded state. It is a poor fit for write-heavy
random ingestion without batching.

This page collects the bbolt caveats that change how you design an application.

## Choose it when

- Reads dominate writes.
- You need ordered keys, prefix scans, or range scans.
- You want one file, no server, and ACID transactions.
- You can serialize writes through one process.
- Your values fit in memory-mapped pages, or you accept the OS page cache doing
  the work.

## Think twice when

- You need more than roughly 10,000 random writes per second. A B+tree has
  random page access; an LSM store may fit better.
- You need multiple processes to write the same file. Bolt takes an exclusive
  write lock per file.
- You need the file to shrink after deleting a large subtree. Bolt reuses free
  pages inside the file; it does not return them to the OS.
- You need cross-endian file portability. The page format is endian-specific;
  this crate targets little-endian hosts.

## Write workload guidance

Sequential writes are fast. Random writes are slower because each commit
rewrites affected B+tree pages. Use `DB::batch` to coalesce concurrent writers:

```rust,no_run
db.batch(|tx| {
    let events = tx.bucket(b"events").expect("events");
    events.put(b"event:1", b"processed")?;
    Ok(())
})?;
```

For bulk loading, commit in chunks. A single transaction that randomly inserts
more than about 100,000 keys into one new bucket is not advised because pages
do not split until the transaction commits:

```rust,no_run
for chunk in rows.chunks(1_000) {
    db.update(|tx| {
        let bucket = tx.create_bucket_if_not_exists(b"rows")?;
        for (key, value) in chunk {
            bucket.put(key, value)?;
        }
        Ok(())
    })?;
}
```

Prefer fewer, larger buckets over many tiny buckets. Small buckets waste page
space once they grow past a page.

The port does not expose bbolt's `Bucket.FillPercent`. Splitting uses the
engine's built-in fill policy; you cannot tune it per bucket through this API.

## Read workload guidance

- Keep read transactions short. A reader pins its mapping snapshot, and old
  pages cannot be reclaimed while it is alive.
- Copy keys and values out before the transaction closes.
- Use cursors for ordered scans; they avoid materializing the whole bucket.
- Do not open a read transaction inside a writable transaction in the same
  thread.

## Memory and mapping

The file is memory-mapped. The OS caches pages and releases them under memory
pressure. High reported memory use is expected for large databases.

The mapping must fit in the process virtual address space. Large databases on
32-bit systems are problematic even when the file is larger than RAM.

`Options::initial_mmap_size` can reduce remap interference between readers and
writers, at the cost of reserving address space up front.

## File format limits

- The database is one file.
- The page format is little-endian.
- Deleting data does not truncate the file.
- Free pages are reused by later transactions.
- The maximum key is 32 KiB.
- The maximum value is 2 GiB - 2 bytes.
- Zero-length values are valid and read back as `Some(&[])`.

## Durability and filesystem notes

`Options::no_sync(true)` removes the commit `fsync`. It is suitable for bulk
loading or disposable data, not for normal durable workloads.

On Linux, ext4 fast commit in kernels 5.10 through 5.16 has known crash
consistency issues with this class of file. Use kernel 5.17 or newer, or disable
ext4 fast commit, if you need durable commits on ext4.

`mlock` is Unix-only. Unsupported platforms return `UnsupportedPlatform`.

## Cursor deletion caveat

Deleting while iterating can skip entries because the cursor may advance after
the delete. Collect keys first, then delete in a separate writable transaction:

```rust,no_run
let mut doomed = Vec::new();
db.view(|tx| {
    let bucket = tx.bucket(b"events").expect("events");
    let cursor = bucket.cursor();
    let mut entry = cursor.seek(b"old:");
    while let Some(item) = entry {
        if !item.key().starts_with(b"old:") {
            break;
        }
        doomed.push(item.key().to_vec());
        entry = cursor.next();
    }
    Ok(())
})?;

db.update(|tx| {
    let bucket = tx.bucket(b"events").expect("events");
    for key in &doomed {
        bucket.delete(key)?;
    }
    Ok(())
})?;
```

## Related

- [Transactions](transactions.md) for batch and isolation rules.
- [Durability](durability.md) for `no_sync`, locks, and backups.
- [Cursors](cursors.md) for prefix/range scans and deletion behavior.
- [Troubleshooting](troubleshooting.md) for error-to-fix mappings.
