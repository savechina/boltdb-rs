# Workload fit and platform limits

`boltdb-rs` is an embedded key/value store built on a B+tree (a tree structure
that keeps keys sorted and groups them into fixed-size pages on disk). It is a
good fit for read-heavy services, ordered scans, and embedded state. It is a
poor fit for write-heavy random ingestion without batching.

This page collects the practical limits that change how you design an
application.

## Choose it when

- Reads dominate writes.
- You need ordered keys, prefix scans, or range scans.
- You want one file, no server, and ACID transactions.
- You can serialize writes through one process.
- Your working set fits in memory, or you accept the OS page cache doing the
  work.

## Think twice when

- You need more than roughly 10,000 random writes per second. A B+tree has
  random page access; an LSM-based store may fit better.
- You need multiple processes to write the same file. boltdb-rs takes an
  exclusive write lock per file.
- You need the file to shrink after deleting a large subtree. boltdb-rs reuses
  free pages inside the file; it does not return them to the OS.
- You need cross-endian file portability. The page format is endian-specific;
  this crate targets little-endian hosts.

## Write workload guidance

Sequential writes are fast. Random writes are slower because each commit
rewrites the affected B+tree pages. Use `DB::batch` to coalesce concurrent
writers into one transaction:

```rust,no_run
db.batch(|tx| {
    let events = tx.bucket(b"events").expect("events");
    events.put(b"event:1", b"processed")?;
    Ok(())
})?;
```

For bulk loading, commit in chunks. A single transaction that randomly inserts
more than about 100,000 keys into one new bucket is not advised because the
tree only splits pages when the transaction commits:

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

**Prefer fewer, larger buckets over many tiny buckets.** A bucket that fits on
one page is stored inline inside its parent. Once a bucket grows past one page
it needs its own pages, which costs at least one page of space. Many tiny
buckets that each outgrow inline storage waste space.

The fill percent controls how full a page may get before the tree splits it.
See [Fill percent](buckets.md#fill-percent) for the full explanation.

## Read workload guidance

- Keep read transactions short. A reader pins its snapshot of the memory
  mapping, and old pages cannot be reclaimed while it is alive.
- Copy keys and values out before the transaction closes.
- Use cursors for ordered scans; they avoid materializing the whole bucket.
- Do not open a read transaction inside a writable transaction in the same
  thread.

## Memory and mapping

The database file is memory-mapped (the OS maps the file into the process
address space so reads go through the page cache). The OS caches pages and
releases them under memory pressure. High reported memory use is expected for
large databases.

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
consistency issues with databases like this one. Use kernel 5.17 or newer, or
disable ext4 fast commit, if you need durable commits on ext4.

`mlock` is Unix-only. Unsupported platforms return `UnsupportedPlatform`.

## Cursor deletion caveat

In boltdb-rs, `Cursor::delete()` keeps the cursor at the deleted slot. The
following `next()` returns the successor and `prev()` returns the predecessor,
so no entries are skipped. This is a tested contract. See
[Deleting while iterating](cursors.md#deleting-while-iterating) for the full
explanation and examples.

Collecting keys first and deleting in a separate writable transaction is still
a useful pattern when you want to keep the write transaction short:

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
