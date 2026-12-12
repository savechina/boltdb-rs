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
| `tx.CopyFile(path, mode)` | `tx.copy_file(path, mode)` | Writes a complete snapshot through a temp file and atomic replace. |
| `bucket.MoveBucket(child, src, dst)` | `tx.move_bucket(child, src, dst)` | `Bucket::move_bucket` is intentionally omitted. `None` addresses the root; both `None` returns `Error::SameBuckets`. |
| `tx.ForEach` / `bucket.ForEach` | `tx.for_each` / `bucket.for_each` | Callback receives a borrowed key and optional value. |
| `bolt.Options{...}` | `Options::default().page_size(...)` | Builder methods return `Options`. |

Administrative, inspection, surgery, page-level, repair, CLI, compaction, and
pluggable-logging surfaces are intentionally excluded. See
`specs/001-bolt-foundation/contracts/main-scope-gap-analysis.md`.

Rust reads are tied to the transaction lifetime:

```rust
db.view(|tx| {
    let bucket = tx.bucket(b"users").ok_or(boltdb::Error::BucketNotFound)?;
    if let Some(value) = bucket.get(b"alice") {
        // `value` borrows the transaction; copy it to outlive this closure.
        let owned = value.to_vec();
        let _ = owned;
    }
    Ok(())
})?;
```

## Durability options

| Option | Behavior |
|---|---|
| `Options::no_sync(true)` | Skips the per-commit data fsync. Close still performs a final fsync as a safety net, so the last commit may become durable on close rather than at commit return. |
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
transaction is not writable
timed out waiting for file lock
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
