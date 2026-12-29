# Migrating from Go bbolt

This crate targets the public engine surface of etcd-io/bbolt v1.4.0 (commit
`0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`). Files are byte-compatible; most
migration work is API spelling and durability vocabulary.

## API differences

| Go bbolt | Rust `boltdb` | Notes |
|---|---|---|
| `db.View(func(tx *bolt.Tx) error)` | `db.view(\|tx\| { ... })` | Closure returns `boltdb::Result<()>`; no error ignored. |
| `db.Update(func(tx *bolt.Tx) error)` | `db.update(\|tx\| { ... })` | Commits on `Ok`, rolls back on `Err`. |
| `tx.CreateBucket` / `CreateBucketIfNotExists` | `tx.create_bucket` / `tx.create_bucket_if_not_exists` | Snake-case methods return `Result<Bucket>`. |
| `bucket.Get(key)` | `bucket.get(key)` | Returns `Option<&[u8]>`; `None` means missing. A present empty value is `Some(&[])`. |
| `bucket.Put(key, value)` | `bucket.put(key, value)` | Borrowed slices; the crate owns staged bytes. |
| `bucket.Delete(key)` | `bucket.delete(key)` | Deleting an absent record is a no-op. |
| `tx.WriteTo(w)` | `tx.write_to(w)` | Returns `Result<()>`; I/O errors are not discarded. |
| `tx.CopyFile(path, mode)` | `tx.copy_file(path)` | Takes only the destination path: preserves the source file's Unix mode, writes a complete snapshot through a temp file, and atomically replaces the destination. |
| `tx.MoveBucket(child, src, dst)` / `bucket.MoveBucket(child, dst)` | `tx.move_bucket(child, src, dst)` / `bucket.move_bucket(key, dst)` | Both forms are provided and share one implementation with the Go error precedence. `None` addresses the root; both `None` returns `Error::SameBuckets`. |
| `tx.ForEach` / `bucket.ForEach` | `tx.for_each` / `bucket.for_each` | Callback receives a borrowed key and optional value. |
| `bolt.Options{...}` | `Options::default().page_size(...)` | Builder methods return `Options`. |
| `bucket.FillPercent` / `bucket.SetFillPercent` | `bucket.fill_percent()` / `bucket.set_fill_percent(value)` | Defaults to `0.5`. Splits clamp to `[0.1, 1.0]`. Rebalancing uses the original value. |
| `DB.Info` / `DB.String` / `DB.GoString` | `db.info()` / `Display` / `Debug` | `Info` reports page size and mapped byte length; `Debug` mirrors `Display` (`DB<"<path>">`) as a Rust-specific adaptation of Go `GoString`. |
| `Tx.Inspect` / `Bucket.Inspect` / `Tx.Page` / `Tx.Check` | `tx.inspect()` / `bucket.inspect()` / `tx.page(id)` / `tx.check(CheckOptions)` | Inspection returns `BucketStructure`; page information returns `Option<PageInfo>`; check returns `Vec<CheckError>` with Go-equal messages. |
| `DB.StrictMode` | `db.strict_mode()` / `db.set_strict_mode(bool)` | A failed consistency check returns `Error::CheckFailed` and rolls back instead of panicking. |
| `Compact(dst, src, txMaxSize)` | `boltdb::compact(&dst, &src, tx_max_size)` | Recreates buckets and records with sequences preserved and `fill_percent = 1.0`; rolls back the open destination transaction on error. |
| `Tx.Copy` (deprecated) | `tx.copy(w)` | Deprecated alias of `tx.write_to(w)`. |
| `Logger` / `DefaultLogger` / `Options.Logger` / `DB.Logger` | `Logger` / `DefaultLogger` / `Options::logger` / `DB::logger` | An unset logger routes diagnostics to the `log` facade at target `boltdb`; direct `DefaultLogger` timestamps use UTC, and its `fatal`/`panic` methods follow the reference exit/panic contract. |
| `Tx.WriteFlag` / `Options.OpenFile` | `tx.write_flag`/`set_write_flag` / `Options::open_file` | A non-zero flag re-opens the path read-only through `open_file`; the hook receives Go-style flags and the creation mode. |

All **241** exported bbolt v1.4.0 library symbols are provided (241 provided / 0 excluded). Inspection, consistency check, strict mode, page information, fill percent, compaction, logging, `Tx::write_flag`, and `Options::open_file` are part of the library surface. The reference CLI commands are available through the `examples/bbolt.rs` example binary, and raw-page repair/xray is available through the opt-in `surgery` Cargo feature (`boltdb::surgery`); neither ships a CLI product or repair tool. The 282-entry-point parity matrix is **282 mapped / 0 excluded**. The claim is limited to pinned bbolt v1.4.0; bbolt `main`-only APIs and behaviors are not claimed (see `specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md`). The architecture and decision record is [`arch.md`](arch.md).

### Borrowing changes after v0.0.1

A value from `Bucket::get` borrows the bucket handle. Cursor entries also
borrow their cursor. Keep the relevant handle alive through the last use
and copy bytes with `.to_vec()` before dropping it. A helper returning
transaction-lifetime bytes from a shorter bucket borrow can fail with
E0621. Tie the output to the receiver borrow instead.

```rust
fn read<'b>(bucket: &'b boltdb::Bucket<'_>) -> Option<&'b [u8]> {
    bucket.get(b"alice")
}
```

Rebuild downstream callers and test the migration before upgrading.
Existing database files require no conversion for this change.

```rust
db.view(|tx| {
    let bucket = tx.bucket(b"users").ok_or(boltdb::Error::BucketNotFound)?;
    if let Some(value) = bucket.get(b"alice") {
        // `value` borrows the bucket; copy it to outlive this closure.
        let owned = value.to_vec();
        let _ = owned;
    }
    Ok(())
})?;
```

## Durability options

| Option | Behavior |
|---|---|
| `Options::no_sync(true)` | Skips per-commit fsyncs for data, freelist, and metadata. Close still performs a final fsync as a safety net, so the last commit may become durable on close rather than at commit return. |
| `Options::no_grow_sync(true)` | Skips fsync when the file grows. Existing-page commits still use the normal fsync path. |
| `Options::no_freelist_sync(true)` | Omits the freelist page; open reconstructs free pages by reachability. The meta carries `PgidNoFreelist`. |
| `Options::read_only(true)` | Read transactions only; writable begin/update returns `Error::DatabaseReadOnly`. |

These options change when bytes reach stable media, not the logical transaction
result. Error returns still roll back uncommitted state.

## Errors and messages

Every fallible operation returns `boltdb::Result<T>`. Errors are actionable and
include the operation context in their `Display` text, for example:

```text
invalid database
database not open
bucket not found
tx not writable
timeout
```

`Error` is not `PartialEq`; match variants with `matches!` or pattern matching.
Missing keys use `Option`, not an error. Wrong-kind access (record versus nested
bucket) returns `Error::IncompatibleValue`.

## Minimal port

Go:

```go
db.Update(func(tx *bolt.Tx) error {
    b, err := tx.CreateBucketIfNotExists([]byte("users"))
    if err != nil {
        return err
    }
    return b.Put([]byte("alice"), []byte("1"))
})
```

Rust:

```rust
db.update(|tx| {
    tx.create_bucket_if_not_exists(b"users")?
        .put(b"alice", b"1")?;
    Ok(())
})?;
```

See [Getting started](getting-started.md) for the complete API walkthrough and
[Verification ladder](verification.md) for the proof and test gates.

### Additional source changes since v0.0.1

* Exhaustive matches on `boltdb::Error` must handle `Error::TxManaged`.
  A managed callback cannot finish its transaction through a clone.
  Return the callback result and let the transaction manager finish.
* `DefaultLogger::with_writer` now accepts any owned
  `Write + Send + 'static` sink. Existing boxed writer arguments remain
  valid. Give function pointers an explicit sink type or use a closure
  when inference needs the concrete writer type.

Treat this release as a source migration even though both versions have
a zero major and minor number. Use the pinned baseline for comparisons.
