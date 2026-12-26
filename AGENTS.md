# Repository Guidelines

## Project Overview

**boltdb-rs** is a pure Rust implementation of BoltDB (etcd-io/bbolt), an embedded key-value store. It uses page-based storage (meta, leaf, branch, freelist), ACID transactions with copy-on-write semantics, and a B+tree supporting nested buckets and sorted range queries.

## First-Principles Engineering Guidance

These heuristics interpret, but never weaken, `.specify/memory/constitution.md`.

- Model work as state, transitions, boundaries, and verification. Identify the affected durable state, transaction path, public API/file-format boundary, and automated proof before adding structure.
- For storage, maintain consistency under concurrency and unreliable media; keep I/O, allocation, locks, and recovery paths simple. Preserve the bbolt format, transaction boundary, and public API contract.
- For B+tree-like structures, prefer locality, fewer heap allocations, fewer pointer jumps, and small critical sections. Introduce specialized layout only after identifying a real hotspot and its governing invariant.
- For AI-assisted work, define invariants, prohibited changes, and compatibility boundaries first; treat generated code as a candidate implementation. Enforce it with tests, lint, format, compatibility checks, and focused benchmarks rather than trusting prose output.
- For an open crate, keep the API restrained, errors actionable, and expected failure paths panic-free. Prefer additive feature gates and compatibility-first evolution; keep dependency choices and MSRV deliberate and documented.

## Development Process Principles

Adapted from the Jento process model; apply it as working guidance without weakening the constitution.

- **Decision before implementation.** For architectural or contract changes, record the problem, selected design, alternatives, affected invariants, API/file-format impact, and verification plan before coding.
- **Work in small slices.** Split refactors and features into independently compilable, testable, and revertible slices. Do not mix unrelated behavior, formatting, cleanup, and migration work in one change.
- **Migrate compatibly.** Prefer additive API and storage evolution; use deprecation and explicit migration notes for breaking changes. Every migration path needs a test that proves old data and existing supported callers continue to work.
- **Keep one source of truth.** Each format constant, transaction invariant, error contract, and behavioral rule has one owning module or reference test. Do not duplicate magic values or copy the same assertion into disconnected tests.
- **Compile early, compile often.** After changing types, traits, lifetimes, or page layouts, run a targeted build immediately. Fix the root cause at the boundary rather than scattering call-site workarounds.
- **Use explicit exit gates.** A slice is complete only after `cargo fmt`, `cargo clippy`, relevant tests, documentation, examples, and compatibility checks pass. If a gate fails, stop and repair or roll back that slice before continuing.
- **Coordinate parallel work.** Work may proceed in parallel only when write sets, invariants, and test ownership are disjoint. Shared modules such as page, transaction, freelist, and public API serialization require a single owner.

## Project Structure & Module Organization

- `src/lib.rs` — library entry point; `src/db.rs` (core DB operations), `src/tx.rs` (transactions), `src/bucket.rs`, `src/cursor.rs`, `src/node.rs`, `src/freelist.rs`, `src/errors.rs`, `src/os.rs`, `src/testing.rs` (test helpers)
- `src/common/` — shared utilities: `types.rs`, `meta.rs`, `page.rs`, `inode.rs`, `bucket.rs`
- `tests/` — `go/main.go` (Go reference tests), Rust integration tests such as `page_test.rs`, shared setup in `common/mod.rs`, fixtures in `data/`
- `docs/` — getting-started and architecture notes

## Build, Test, and Development Commands

```bash
make help                                    # developer task facade over scripts/ (see scripts/README.md)
just --list                                  # same facade via just (optional alias layer)
cargo build --release                        # optimized build
cargo nextest run                            # full test suite
cargo test --test page_test                  # run a single test target
cargo fmt                                    # format code
cargo clippy --all-targets -- -D warnings    # lint (CI gate)
cargo doc --open                             # view API docs
```

`cargo nextest run` requires cargo-nextest (`cargo install cargo-nextest`), and
the full suite needs Go 1.25+ for the interop tests (`tests/interop.rs` builds
the Go binary on demand). Formal tools (Verus, Java, Kani) are only required
behind the `make verify-*` targets.

## Coding Style & Naming Conventions

- Format with `cargo fmt`; keep `cargo clippy` clean.
- snake_case for functions/variables, PascalCase for types; use `Result<T, Error>`, `Option<T>`, and `?` propagation.
- Define custom errors in `src/errors.rs` with `thiserror`.
- Use RAII; document and justify any `unsafe` code.
- In hot paths, minimize allocations and use `Vec::with_capacity` when sizes are known.

## Testing Guidelines

- Go tests in `tests/go/main.go` are the behavioral reference; Rust tests must match their behavior exactly.
- Unit tests live in source modules via `#[cfg(test)]`; integration tests live in `tests/`; use `src/testing.rs` and `tests/common/mod.rs` for shared setup.
- Write tests first based on Go behavior, then implement to match.
- Preserve transaction boundaries, page allocation correctness, cursor lifecycles, and file-locking semantics.

## Commit & Pull Request Guidelines

- History follows Conventional Commits: `feat: summary` or `feat(scope): summary`, e.g. `feat(cursor): add bucket method to CursorApi`. Common types: `feat`, `fix`, `refactor`, `test`; optional scopes: `bucket`, `tx`, `cursor`, `node`.
- Keep one commit focused on one functional intent. The subject MUST state the user- or API-visible capability; the body MAY add at most five short bullets explaining what changed and why.
- Keep mechanical detail out of commit history. Prohibited commit content includes file inventories, diffstats, test counts, gate output, repeated source paths, and unrelated cleanup notes. Put durable design rationale in the feature spec, architecture documentation, or PR description.
- Ship only through green gates. `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, `cargo nextest run`, and relevant documentation or compatibility checks MUST pass before landing. A failing gate blocks the commit; do not delete or weaken a test to make it pass.
- Pull requests need a clear description of the change and motivation, links to related issues, and green `cargo fmt --check`, `cargo clippy --all-targets -- -D warnings`, and `cargo nextest run` before merge.
- Update documentation for public API changes; optimize only after correctness is established.
