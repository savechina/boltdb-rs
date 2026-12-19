# bbolt compatibility and migration

`boltdb-rs` implements bbolt v1.4.0's public library API and file format:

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

Coming from Go bbolt? Here is the name-by-name translation. If you only use
Rust, skip to the [Migration checklist](#migration-checklist).

| bbolt | boltdb-rs |
|---|---|
| `bolt.Open(path, mode, options)` | `DB::open(path)` or `DB::open_with(path, options)`; creation mode via `Options::mode` |
| `db.Close()` | `db.close()` |
| `db.Update(fn)` | `db.update(\|tx\| ...)` |
| `db.View(fn)` | `db.view(\|tx\| ...)` |
| `db.Batch(fn)` | `db.batch(\|tx\| ...)` |
| `db.Begin(true)` | `db.begin_writable()` |
| `db.Begin(false)` | `db.begin()` |
| `tx.Commit()` | `tx.commit()` |
| `tx.Rollback()` | `tx.rollback()` |
| `tx.OnCommit(fn)` | `tx.on_commit(fn)` |
| `tx.CreateBucket(name)` | `tx.create_bucket(name)` |
| `tx.CreateBucketIfNotExists(name)` | `tx.create_bucket_if_not_exists(name)` |
| `tx.Bucket(name)` | `tx.bucket(name)` |
| `tx.DeleteBucket(name)` | `tx.delete_bucket(name)` |
| `tx.ForEach(fn)` | `tx.for_each(\|name, bucket\| ...)` |
| `bucket.Put(k, v)` | `bucket.put(k, v)` |
| `bucket.Get(k)` | `bucket.get(k)` |
| `bucket.Delete(k)` | `bucket.delete(k)` |
| `bucket.Cursor()` | `bucket.cursor()` |
| `cursor.Delete()` | `cursor.delete()` |
| `bucket.ForEach(fn)` | `bucket.for_each(\|k, v\| ...)` |
| `bucket.ForEachBucket(fn)` | `bucket.for_each_bucket(\|name, bucket\| ...)` |
| `bucket.NextSequence()` | `bucket.next_sequence()` |
| `bucket.SetSequence(v)` | `bucket.set_sequence(v)` |
| `bucket.FillPercent` / `bucket.SetFillPercent(v)` | `bucket.fill_percent()` / `bucket.set_fill_percent(v)` |
| `bucket.Root()` | `bucket.root()` |
| `bucket.MoveBucket(key, dst)` | `bucket.move_bucket(key, dst)` or `tx.move_bucket(child, src, dst)` |
| `cursor.First/Last/Next/Prev/Seek` | `cursor.first/last/next/prev/seek` |
| `tx.WriteTo(w)` | `tx.write_to(w)` |
| `tx.Copy(w)` (deprecated) | `tx.copy(w)` |
| `tx.CopyFile(path, mode)` | `tx.copy_file(path)` |
| `Tx.Inspect` / `Bucket.Inspect` | `tx.inspect()` / `bucket.inspect()` |
| `Tx.Check` | `tx.check(CheckOptions::default())` |
| `Tx.Page(id)` | `tx.page(id)` |
| `DB.StrictMode` | `db.strict_mode()` / `db.set_strict_mode(bool)` |
| `DB.Info` | `db.info()` |
| `Compact(dst, src, txMaxSize)` | `boltdb::compact(&dst, &src, tx_max_size)` |
| `Logger` / `DefaultLogger` / `Options.Logger` / `DB.Logger` | `Logger` / `DefaultLogger` / `Options::logger` / `DB::logger` |
| `Tx.WriteFlag` | `tx.write_flag()` / `tx.set_write_flag(flag)` |
| `Options.OpenFile` | `Options::open_file(hook)` and `boltdb::open_flags` |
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
| Caveats, workload fit, platform limits | [Workload fit and platform limits](limits.md) |
| Known issues | [Limits](limits.md), [Troubleshooting](troubleshooting.md) |
| The ten `Example...` functions | [Runnable examples](examples.md) |
| Mobile/gomobile bindings | Out of scope; no Go binding layer |
| Comparison with SQL/LSM/LMDB | Out of scope; see workload fit |
| Reading the bbolt source | Out of scope; this is a user guide |

## What the claim covers

The compatibility claim covers the bbolt v1.4.0 public library API that
applications use:

- opening and closing a database;
- managed and manual transactions;
- buckets, nested buckets, records, and sequences;
- cursors, prefix scans, and range scans;
- hot backups and statistics;
- read-only mode and file locking;
- bbolt v1.4.0 page and meta formats.

## What the claim does not cover

The claim is limited to the pinned bbolt v1.4.0 release. It does not cover:

- bbolt `main` branch development;
- bbolt releases after v1.4.0;
- unreleased or proposed bbolt API.

## What else is provided

Beyond the core API above, boltdb-rs also provides the following features from
the bbolt v1.4.0 library surface. All of these are described in
[Diagnostics, logging, and repair](diagnostics.md):

- inspection (`Tx::inspect` / `Bucket::inspect`);
- consistency check (`Tx::check`);
- strict mode;
- page information (`Tx::page`);
- per-bucket fill percent;
- `DB::info`;
- `Bucket::root` and `move_bucket`;
- deprecated `Tx::copy`;
- `boltdb::compact`;
- pluggable logging (`Logger`, `DefaultLogger`, `Options::logger`,
  `DB::logger`);
- `Tx::write_flag` / `set_write_flag`;
- `Options::open_file`.

The reference CLI is ported as the example binary `examples/bbolt.rs`, and
raw-page surgery ships as the opt-in `surgery` Cargo feature
(`boltdb::surgery`). Neither one is a shipped CLI product or repair tool, and
repair tooling stays outside the default library surface.

`TxStats::rebalance` and `rebalance_time_ns` are counted like bbolt when the
engine rebalances nodes during commit; `split` and `spill` carry the
corresponding work counters. Bounded workload deviations are documented in the
[parity matrix](https://github.com/savechina/boltdb-rs/blob/master/docs/specs/001-bolt-foundation/parity-matrix.md).

## How compatibility is tested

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
