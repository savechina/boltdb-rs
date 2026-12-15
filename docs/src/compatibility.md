# bbolt compatibility and migration

`boltdb-rs` is pinned to the **bbolt v1.4.0** standard-engine surface:

```text
etcd-io/bbolt v1.4.0
commit 0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb
```

The file format is byte-compatible in both directions:

- a Go bbolt v1.4.0 file opens in `boltdb-rs`;
- a `boltdb-rs` file opens in Go bbolt v1.4.0;
- the repository includes Go-generated fixtures and a bidirectional interop
  harness under `tests/fixtures/bbolt/v1.4.0/` and `tests/go/interop/`.

## bbolt to Rust mapping

| bbolt | boltdb-rs |
|---|---|
| `bolt.Open(path, mode, options)` | `DB::open(path)` or `DB::open_with(path, options)` |
| `db.Close()` | `db.close()` |
| `db.Update(fn)` | `db.update(\|tx\| ...)` |
| `db.View(fn)` | `db.view(\|tx\| ...)` |
| `db.Batch(fn)` | `db.batch(\|tx\| ...)` |
| `db.Begin(true)` | `db.begin_writable()` |
| `db.Begin(false)` | `db.begin()` |
| `tx.Commit()` | `tx.commit()` |
| `tx.Rollback()` | `tx.rollback()` |
| `tx.CreateBucket(name)` | `tx.create_bucket(name)` |
| `tx.CreateBucketIfNotExists(name)` | `tx.create_bucket_if_not_exists(name)` |
| `tx.Bucket(name)` | `tx.bucket(name)` |
| `tx.DeleteBucket(name)` | `tx.delete_bucket(name)` |
| `tx.ForEach(fn)` | `tx.for_each(\|name, bucket\| ...)` |
| `bucket.Put(k, v)` | `bucket.put(k, v)` |
| `bucket.Get(k)` | `bucket.get(k)` |
| `bucket.Delete(k)` | `bucket.delete(k)` |
| `bucket.Cursor()` | `bucket.cursor()` |
| `bucket.ForEach(fn)` | `bucket.for_each(\|k, v\| ...)` |
| `bucket.NextSequence()` | `bucket.next_sequence()` |
| `cursor.First/Last/Next/Prev/Seek` | `cursor.first/last/next/prev/seek` |
| `tx.WriteTo(w)` | `tx.write_to(w)` |
| `tx.CopyFile(path, mode)` | `tx.copy_file(path)` |
| `db.Stats()` | `db.stats()` |
| `tx.Stats()` | `tx.stats()` |
| `bucket.Stats()` | `bucket.stats()` |

The main spelling difference is Go's `error` return versus Rust's
`Result<T, Error>`, and Go's `nil` versus Rust's `None` for missing keys and
buckets.

## Behavior mapping

| bbolt behavior | boltdb-rs |
|---|---|
| `Get` returns `nil` for a missing key | `get` returns `None` |
| `Get` returns a zero-length slice for an empty value | `get` returns `Some(&[])` |
| One read-write transaction, many read-only | Same |
| Writers serialize through a file lock | Same |
| Keys are byte-sorted | Same |
| Nested bucket entries have a nil value | `Entry::value()` is `None` |
| `NextSequence` starts at 1 | Same |
| `Tx.WriteTo` produces a consistent snapshot | Same |
| `Tx.CopyFile` atomically replaces a file | Same |
| `NoSync` is opt-in | Same; not for normal durable workloads |

## bbolt README coverage

| bbolt README topic | boltdb-rs guide |
|---|---|
| Installing and importing | [Getting started](getting-started.md) |
| Opening a database | [Getting started](getting-started.md) |
| Transactions and batch | [Transactions](transactions.md) |
| Buckets and key/value pairs | [Buckets and records](buckets.md) |
| Autoincrementing sequence | [Buckets and records](buckets.md) |
| Iteration, prefix scans, range scans, `ForEach` | [Cursors](cursors.md), [Buckets](buckets.md) |
| Nested buckets | [Buckets and records](buckets.md) |
| Database backups | [Durability](durability.md) |
| Statistics | [Statistics](statistics.md) |
| Read-only mode | [Durability](durability.md) |
| Caveats, workload fit, platform limits | [Workload fit and limits](limits.md) |
| Known issues | [Limits](limits.md), [Troubleshooting](troubleshooting.md) |
| The ten `Example...` functions | [Runnable examples](examples.md) |
| Mobile/gomobile bindings | Out of scope; no Go binding layer |
| Comparison with SQL/LSM/LMDB | Out of scope; see workload fit |
| Reading the bbolt source | Out of scope; this is a user guide |

## What is in scope

The compatibility claim covers the standard engine API used by applications:

- opening and closing a database;
- managed and manual transactions;
- buckets, nested buckets, records, and sequences;
- cursors, prefix scans, and range scans;
- hot backups and statistics;
- read-only mode and file locking;
- bbolt v1.4.0 page and meta formats.

## What is out of scope

The claim does not include bbolt `main`, later releases, or unreleased API. The
following are excluded by design:

- administrative and diagnostic commands;
- surgery, repair, compaction, and deep page inspection;
- the bbolt CLI;
- pluggable logging;
- page-level mutation APIs.

`TxStats::rebalance` and `rebalance_time_ns` remain zero. This engine rebalances
implicitly by re-spilling the ordered tree at commit; `split` and `spill` carry
the equivalent work counters. The 100% statistics claim excludes those two
fields.

## Verification

The repository keeps the evidence and the gates in-tree:

```sh
cargo test                         # unit, integration, fixtures, Go interop
scripts/run-integrated-verification.sh
scripts/verify.sh verus
scripts/verify.sh tla
scripts/verify.sh kani
scripts/run-fuzz.sh
```

Go/Rust differential tests compare ordered semantic outcomes, not arbitrary
byte layouts. File bytes are compared only where the format contract declares
them stable. See `verify/evidence/README.md` for the evidence layout and
`tests/verification_contract.rs` for the pinned gate wiring.

## Migration checklist

1. Replace `bolt.Open` with `DB::open` or `DB::open_with`.
2. Map `nil` checks to `Option`.
3. Replace `Update`/`View` callbacks with `update`/`view` closures returning
   `boltdb::Result<()>`.
4. Keep one transaction per thread; do not share a `Tx` across threads.
5. Copy borrowed keys/values if they must outlive the transaction.
6. Use `tx.copy_file` or `tx.write_to` for backups, not a live `cp`.
7. Run a Go bbolt v1.4.0 open check against a copy before switching production
   files.

Next: [Troubleshooting](troubleshooting.md).
