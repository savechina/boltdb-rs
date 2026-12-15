# Runnable examples

Every example is a real Cargo target. Run one from the repository root:

```sh
cargo run --example foundation
cargo run --example bucket_put
cargo run --example cursor
```

Run the complete catalog:

```sh
scripts/run-examples.sh
```

## Direct bbolt mappings

These ten targets map one-to-one to the in-scope bbolt v1.4.0 `Example...`
functions.

| bbolt reference | Rust target | Demonstrates | Stable output |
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

| Rust target | Combines | Demonstrates | Stable output |
|---|---|---|---|
| `grouped_bucket_workflow` | Put, Delete, ForEach | create, iterate, delete, and reopen | ordered seed then final state |
| `grouped_cursor_workflow` | Cursor, Cursor_reverse | forward and reverse traversal | `-- forward --` then `-- reverse --` |
| `grouped_db_transaction_workflow` | DB_Update, DB_View, DB_Begin | managed and manual transactions | managed read then explicit read |
| `grouped_tx_durability_workflow` | Tx_Rollback, Tx_CopyFile | rollback versus durable snapshot | `backup kept committed=true and omitted rejected bucket` |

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
