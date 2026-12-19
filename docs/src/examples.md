# Runnable examples

Every example is a real Cargo target inside the cloned repository. If you have
not checked out the source yet:

```sh
git clone https://github.com/savechina/boltdb-rs.git
cd boltdb-rs
```

All commands below are run from the repository root.

**New here?** Start with `foundation`, then `bucket_put`, then `cursor`. Those
three cover opening a database, writing and reading a key, and walking keys in
order. After that, the catalog below fills in the rest.

Run one:

```sh
cargo run --example foundation
cargo run --example bucket_put
cargo run --example cursor
```

Run every direct and grouped target:

```sh
scripts/run-examples.sh
```

## Direct bbolt mappings

These ten targets map one-to-one to the in-scope bbolt v1.4.0 `Example...`
functions.

| bbolt reference | Rust target | Demonstrates | Expected output |
|---|---|---|---|
| `ExampleBucket_Put` | `bucket_put` | put, overwrite, reopen, read back | `users/alice = one` |
| `ExampleBucket_Delete` | `bucket_delete` | delete and observe the absent key | `users/temporary deleted` |
| `ExampleBucket_ForEach` | `bucket_for_each` | byte-ordered callback iteration | `apple = green`<br>`banana = yellow`<br>`cherry = red` |
| `ExampleCursor` | `cursor` | `first` / `next` traversal | `black -> 000`<br>`blue -> 00f`<br>`green -> 0f0` |
| `ExampleCursor_reverse` | `cursor_reverse` | `last` / `prev` traversal | `green -> 0f0`<br>`blue -> 00f`<br>`black -> 000` |
| `ExampleDB_Update` | `db_update` | managed write commits before a fresh read | `settings/theme = dark` |
| `ExampleDB_View` | `db_view` | managed read observes committed state | `posts/first = hello` |
| `ExampleDB_Begin` | `db_begin` | explicit writable transaction and commit | `counters/runs = 1` |
| `ExampleTx_Rollback` | `tx_rollback` | explicit rollback discards staged changes | `temporary bucket was discarded` |
| `ExampleTx_CopyFile` | `tx_copy_file` | atomic snapshot copy and reopen | `backup/created = yes` |

## Grouped workflows

The grouped targets combine related examples into complete flows.

| Rust target | Combines | Demonstrates | Expected output |
|---|---|---|---|
| `grouped_bucket_workflow` | Put, Delete, ForEach | create, iterate, delete, and reopen | `-- ordered seed --` then `apple = green`, `banana = yellow`, `cherry = red`, then `-- final state --` then `apple = green`, `cherry = red` |
| `grouped_cursor_workflow` | Cursor, Cursor_reverse | forward and reverse traversal | `-- forward --` then `amazon -> south`, `nile -> africa`, `yangtze -> asia`, then `-- reverse --` then `yangtze -> asia`, `nile -> africa`, `amazon -> south` |
| `grouped_db_transaction_workflow` | DB_Update, DB_View, DB_Begin | managed and manual transactions | `managed read: mode = managed` then `explicit read: mode = explicit, committed = true` |
| `grouped_tx_durability_workflow` | Tx_Rollback, Tx_CopyFile | rollback versus durable snapshot | `backup kept committed=true and omitted rejected bucket` |

## Reference CLI: `examples/bbolt.rs`

`examples/bbolt.rs` ports the bbolt inspection CLI as a runnable example
binary. It is a reference you run with `cargo run`, not a shipped CLI product;
nothing installs it on your `PATH`.

```sh
cargo run --example bbolt -- help        # prints the command list
cargo run --example bbolt -- info path/to/db
cargo run --example bbolt -- check --from-page 2 path/to/db
```

Each command prints its own usage with `-h` (for example
`cargo run --example bbolt -- info -h`). The command list from the binary:
`version`, `bench`, `buckets`, `check`, `compact`, `dump`, `get`, `info`,
`keys`, `help`, `page`, `pages`, `page-item`, `stats`, `inspect`, and
`surgery`.

The `surgery` group is gated behind the `surgery` Cargo feature; without it
the binary answers `Error: unknown command "surgery" for "bbolt"`:

```sh
cargo run --example bbolt --features surgery -- surgery --help
```

Its subcommands are `clear-page`, `clear-page-elements`, `copy-page`,
`freelist` (`abandon`, `rebuild`), `meta` (`validate`, `update`), and
`revert-meta-page`. The mutating ones copy the source database to a required
`--output` path and repair the copy; `meta validate` only reads the source.
Surgery stays outside the default library surface. See
[Diagnostics: the surgery feature](diagnostics.md#the-surgery-feature) for the
full function reference and safety notes.

## Foundation: open, update, reopen, view

`examples/foundation.rs` is the shortest complete workflow:

```rust
{{#include ../../examples/foundation.rs}}
```

Run it:

```sh
cargo run --example foundation
```

## Put, overwrite, and reopen

```rust
{{#include ../../examples/bucket_put.rs}}
```

Run it:

```sh
cargo run --example bucket_put
```

Expected output:

```text
users/alice = one
```

## Ordered cursor traversal

```rust
{{#include ../../examples/cursor.rs}}
```

Run it:

```sh
cargo run --example cursor
```

Expected output:

```text
black -> 000
blue -> 00f
green -> 0f0
```

## Rollback and durable backup

```rust
{{#include ../../examples/grouped_tx_durability_workflow.rs}}
```

Run it:

```sh
cargo run --example grouped_tx_durability_workflow
```

Expected output:

```text
backup kept committed=true and omitted rejected bucket
```

## Write your own example

The smallest template for a new example:

```rust,no_run
use boltdb::{DB, Options};

fn main() -> boltdb::Result<()> {
    let db = DB::open_with("example.db", Options::default())?;

    db.update(|tx| {
        let bucket = tx.create_bucket_if_not_exists(b"example")?;
        bucket.put(b"key", b"value")?;
        Ok(())
    })?;

    db.view(|tx| {
        let bucket = tx.bucket(b"example").expect("example bucket");
        assert_eq!(bucket.get(b"key"), Some(b"value".as_slice()));
        Ok(())
    })?;

    db.close()
}
```

Add the file under `examples/`; Cargo discovers it automatically.

Next: [bbolt compatibility and migration](compatibility.md).
