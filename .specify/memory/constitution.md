<!--
Sync Impact Report:
- Version: 1.2.0 → 1.3.0 (MINOR — added a narrow reference-parity
  compatibility exception to Principle VI for direct-call logger panic and
  process-exit methods; no principle was removed or weakened)
- Modified principles: VI. Rust Engineering Quality
- Added principles: None
- Removed principles: None
- Added sections: None
- Removed sections: None
- Templates requiring updates: None
- Deferred items: None
- Amendment (2026-12-19): Motivation — FR-067a/CD-13 requires the public
  `DefaultLogger::panic`/`panicf` methods to panic with the supplied message
  and `DefaultLogger::fatal`/`fatalf` to exit with status 1 for pinned bbolt
  v1.4.0 parity. Compatibility impact — additive public logger methods only;
  engine, transaction, recovery, and default-silent paths remain panic-free.
  Migration/rollback — remove this exception and change FR-067a/these methods
  only through a MAJOR governance or API decision with migration notes.
  Affected principle: VI. Rust Engineering Quality.
- Previous amendment: 1.1.0 → 1.2.0 (MINOR — materially expanded Principle I with
  Occam's Razor: entities are not multiplied unnecessarily; reviewed Jento
  crates constitution and adopted only its core simplicity rule)
- Modified principles (1.2.0): I. Code Simplicity First → I. First-Principles Simplicity
- Added principles:
  - II. Library API Compatibility
  - III. bbolt File Format Compatibility
  - IV. Architecture Quality
  - V. Test-First and Compatibility Verification (NON-NEGOTIABLE)
  - VI. Rust Engineering Quality
  - VII. Documentation and Interface Examples
- Added sections: Additional Constraints, Development Workflow, Governance
- Removed sections: None
- Provenance: ZenSpace Rust engineering constitution and AGENTS.md guidance were reviewed;
  principles were adapted to boltdb-rs as an etcd-io/bbolt-compatible Rust library.
  First-principles refinement incorporates the core model of state, transition,
  boundary, and verification; domain-specific performance, AI collaboration, and
  open-crate heuristics remain in AGENTS.md.
  Jento constitution review contributed the core Occam's Razor rule; its
  Jento-specific layer matrix, trait taxonomy, and workflow gates were not copied.
-->

# boltdb-rs Constitution

## Core Principles

### I. First-Principles Simplicity

Implementation MUST prefer the smallest design that satisfies the required bbolt behavior.
Every change MUST first be reasoned about as four essentials: state, transition, boundary,
and verification. Contributors MUST identify the affected durable/in-memory state, the
transition or transaction path, the public API and file-format boundary, and the automated
verification that proves the change before adding structure. Complexity MUST be admitted only
when it protects one of those essentials.

Occam's Razor is mandatory: unnecessary entities MUST NOT be created. A new module,
type, trait, state field, page representation, dependency, configuration option, or
public export MUST map to a verified state, transition, boundary, or verification
need. When alternatives satisfy the same contract, contributors MUST choose fewer
entities, less coupling, and a smaller blast radius.

Contributors MUST reuse existing modules, data structures, and project patterns before adding
new abstractions. A new abstraction, dependency, configuration option, or public type MUST
have a concrete current use case, a documented ownership or lifetime rationale, and a simpler
alternatives assessment in the relevant spec or pull request. Dead code, speculative
compatibility layers, premature tuning, and clever implementations that obscure correctness
MUST be removed or rejected.

Rationale: A storage engine is audited for correctness and recovery under failure. Simplicity
reduces the surface where data corruption, lifetime bugs, and format drift can enter.

### II. Library API Compatibility

`boltdb-rs` is the library product. Every change to an exported type, function, method,
trait, trait method, error variant, generic bound, lifetime bound, or public constant MUST be
reviewed as a SemVer compatibility decision. Within a release line, existing supported usage
MUST compile and retain its behavior unless the change is accompanied by an explicit MAJOR
release plan and migration notes. Additive API MUST be documented before stabilization.
Internal page, transaction, node, cursor, and freelist details MUST remain `pub(crate)` unless
the API is intentionally stabilized. Breaking changes MUST use deprecation and a documented
replacement whenever a non-breaking transition is possible.

Rationale: Downstream crates embed the database and depend on source-level stability;
invisible exports or accidental trait changes can break consumers without a behavioral test.

### III. bbolt File Format Compatibility

On-disk data written by etcd-io/bbolt MUST remain readable, and files written by
`boltdb-rs` MUST conform to the corresponding bbolt format unless a user explicitly opts into
a documented experimental mode. The meta magic `0xED0CDAED`, format version, page size
semantics, page flags, page IDs, leaf/branch element layout, bucket root pages, key/value
ordering, freelist encodings, transaction IDs, and checksum rules MUST not drift. Writes and
commits MUST preserve copy-on-write page semantics and the ability to recover from the valid
meta copy. A format-affecting change MUST include byte-level fixtures or a cross-check against
the Go bbolt reference and MUST state its compatibility result.

Rationale: Data compatibility outlives source compatibility. Users must be able to migrate
between implementations and recover files created by an older release.

### IV. Architecture Quality

The library MUST preserve the bbolt architecture: file locking, memory mapping, meta pages,
page allocation, freelist management, copy-on-write transactions, a sorted B+tree, nested
buckets, cursors, and atomic commit/recovery boundaries. Each module MUST have one dominant
responsibility: `db` owns lifecycle and mapping, `tx` owns transaction and commit boundaries,
`bucket` owns tree and bucket operations, `cursor` owns traversal, `node` owns in-memory tree
changes, `freelist` owns page reuse, and `common` owns stable on-disk representations.
Higher-level modules MUST depend on explicit internal contracts rather than reaching into
unstable details. No component MAY bypass transaction boundaries to mutate pages or bucket
state.

Rationale: Storage correctness depends on clear ownership and separation between durable
layout, in-memory mutation, and transaction commit sequencing.

### V. Test-First and Compatibility Verification (NON-NEGOTIABLE)

A behavior change MUST begin with a failing unit, integration, compatibility, or regression
test before implementation. Tests MUST derive expected behavior from `tests/go/main.go`, bbolt
fixtures, or an explicitly documented Rust-specific contract. New public API MUST have usage
tests. Format, transaction, recovery, page allocation, cursor lifecycle, nested bucket,
locking, concurrency, and error-path changes MUST have integration coverage in addition to
unit tests. Bug fixes MUST add a test that reproduces the original failure. Test fixes MUST
not weaken assertions to make implementation pass. Every change MUST pass `cargo fmt --check`,
`cargo clippy -- -D warnings`, and the full test suite through `cargo nextest run` before
merge.

Rationale: The Go implementation is the behavioral oracle; tests are the executable contract
for Rust ergonomics, file compatibility, and crash recovery.

### VI. Rust Engineering Quality

Rust code MUST be formatted with the project `rustfmt` configuration and MUST produce no
compiler or Clippy warnings. `unsafe` MUST be avoided unless memory mapping, page casting, or
platform I/O requires it; each unsafe block or function MUST have a safety comment identifying
the invariants that make it sound. Errors MUST be represented in `src/errors.rs` with
`thiserror`, propagated through `Result<T, Error>`, and mapped to bbolt-equivalent failure
semantics. Panics are prohibited in public API paths for invalid input or expected I/O
failure; panics are limited to unreachable internal invariants and tests. The sole
public-API exception is the pinned bbolt v1.4.0 logger parity contract: direct calls
to `DefaultLogger::panic`/`panicf` MUST panic with the supplied message, and direct
calls to `DefaultLogger::fatal`/`fatalf` MUST exit with status 1 after writing the
line. Those methods MUST document `# Panics` or `# Process exit`, the panic MUST be
covered by one audited allowlist entry, and no engine, transaction, recovery, or
default-silent path may call them. Hot paths MUST
minimize allocation and copying after correctness is established, and measured optimizations
MUST include a benchmark or test scenario. New dependencies MUST be minimal, actively
maintained, and justified in the pull request.

Rationale: Rust ownership, explicit errors, and automated lint gates prevent common storage
engine defects while keeping the pure-Rust dependency surface manageable.

### VII. Documentation and Interface Examples

Every exported item MUST have rustdoc explaining purpose, observable behavior, errors,
transaction requirements, and ownership or lifetime constraints. Every major user workflow
(opening a database, read/write transactions, buckets, cursor iteration, batch operations,
and database options) MUST have at least one compiling example or doctest. Example code MUST
use supported public API only, show expected results, and run in the normal test suite when it
is a doctest. Public API changes and new workflows MUST update rustdoc, `README.md`,
`docs/getting-started.md`, or `examples/` in the same change. Documentation MUST distinguish
bbolt-compatible behavior from Rust-specific API behavior.

Rationale: An embedded database API is usable only when transaction lifetime and durability
contracts are demonstrated by runnable examples, not inferred from implementation.

## Additional Constraints

- **Compatibility gates**: A pull request MUST declare whether it changes the public Rust API,
  the on-disk format, transaction semantics, or none of these. API and format-affecting
  changes MUST receive explicit compatibility review.
- **Data safety**: Normal commits MUST preserve atomicity and durability according to the
  selected options. No refactor MAY weaken write ordering, checksum validation, meta-page
  selection, file locking, or recovery behavior without a reviewed compatibility exception.
- **Platform behavior**: File mapping, locking, synchronization, and page-size behavior MUST
  be tested or explicitly documented where supported platforms differ.
- **Performance**: Optimization MUST not precede a failing test or benchmark that establishes
  the need. Optimizations MUST preserve the sorted key contract, page layout, and transaction
  invariants.
- **Documentation artifacts**: Specifications live under `docs/specs/`. Public API and file
  format compatibility decisions MUST be recoverable from specs, rustdoc, or review records.

## Development Workflow

1. Derive the requested behavior from the Go reference, a bbolt file fixture, or a documented
   Rust library requirement.
2. Write the failing behavior, compatibility, or regression test.
3. Implement the simplest architecture-compliant change.
4. Run `cargo fmt`, `cargo clippy`, `cargo test --doc`, and `cargo nextest run`.
5. Review exported items, errors, unsafe invariants, documentation, examples, and SemVer
   impact.
6. Record any API or file-format compatibility conclusion in the pull request.

No merge MAY proceed with failing quality gates, undocumented exported API, missing interface
examples for a new major workflow, or unresolved compatibility findings.

## Governance

This constitution supersedes conflicting local practices. Amendments MUST document the
motivation, compatibility impact, migration or rollback plan, and affected principles. A
governance change MUST be reviewed in a pull request and reflected in the footer version and
amendment date.

Constitution versions follow Semantic Versioning:

- **MAJOR**: remove or redefine an incompatibility guarantee, weaken a non-negotiable
  principle, or change governance authority.
- **MINOR**: add a principle, materially expand an existing principle, or add a mandatory
  workflow gate.
- **PATCH**: clarify wording, correct non-normative text, or make formatting-only changes.

All pull requests MUST verify simplicity, API compatibility, file-format compatibility,
architecture, testing, Rust quality, and documentation requirements. Unavoidable complexity or
a compatibility exception MUST be justified in the change and reviewed explicitly.

**Version**: 1.3.0 | **Ratified**: 2026-11-23 | **Last Amended**: 2026-12-19
