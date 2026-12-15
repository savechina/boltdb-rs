# Differential Replay Corpus

Each `.jsonl` file is a minimal replay-protocol v2 sequence (T318) reduced from
a Go/Rust mismatch by `tests/differential_replay.rs`.

- Line 1 is the header: `{ "page_size", "value_size", "seed" }`.
- Remaining lines are replay operations (hex-encoded paths/keys/values).
- The cursor delete-then-next step (CT-5) and move-into-own-descendant step
  (CT-4) are excluded from step comparison by name.

`tests/differential_corpus.rs` replays every `.jsonl` file against the Rust
engine and, when the Go toolchain is available, against the pinned bbolt
reference. Add reduced corpus files here permanently.
