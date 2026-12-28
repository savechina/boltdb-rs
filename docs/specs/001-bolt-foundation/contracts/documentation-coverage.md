# Documentation Coverage Contract (FR-063 / SC-033)

**Status**: Normative acceptance contract for documentation comments in the
library crate. It complements Constitution VII and `api-contract.md §12`; it
does not redefine any public signature or behavior.

## 1. Scope

The audit scans the library crate's production Rust source under `src/`.
Tests, examples, benches, fuzz targets, and formal-helper crates are out of
scope. Within `src/`, these test-only sources are also out of scope:

- `src/testing.rs` and `src/formal_pin.rs`;
- modules, items, or fields guarded only by `#[cfg(test)]` (for example
  `Options::mapping_failure` and the test helper structs in `src/node.rs`).

Required item classes:

| Class | What is required |
|---|---|
| Exported public API item | Every definition exported by `src/lib.rs` through `pub use` or by a public module surface: exported types, enum variants, inherent public methods (`pub fn`), free public functions, public constants/statics, public type aliases, and exported traits and trait methods. Public module declarations (`pub mod surgery`, inline `pub mod xray`, re-exported `pub mod open_flags`) and every `pub` member inside them are required; `#[cfg]`-split duplicate declarations are each audited. `pub use` re-export declarations themselves inherit the documentation of the defining item and are not separately required to carry a comment. |
| Struct | Every struct declared in production source under `src/`, regardless of visibility (`pub`, `pub(crate)`, or private), including tuple structs and a source-visible struct declaration inside `bitflags!` (currently `PageFlags`). |
| Struct field | Every named and tuple field of every required struct, regardless of visibility, including `pub(crate)` and private fields. |

Out-of-scope item kinds:

- crate-private functions, constants, statics, type aliases, and enums that are
  not exported public API items (except structs, which are required regardless
  of visibility);
- fields or methods generated entirely by external macros with no
  source-visible declaration; for `bitflags!`, the generated `bits` field and
  flag-associated constants are not struct fields;
- trait implementation methods for standard traits (`Clone::clone`,
  `Display::fmt`, `Default::default`, etc.); they inherit the trait contract.

## 2. Required content

| Item class | Minimum content |
|---|---|
| Exported public API item | Purpose, observable behavior, error conditions where the item can fail, transaction requirements where applicable, lifetime/ownership constraints where applicable, and thread constraints where applicable. |
| Exported enum variant or public constant | Meaning and observable/contractual effect; units or value constraints where applicable. |
| Struct (any visibility) | Role, invariants, ownership/lifetime, and the owning module/lock-order relationship where applicable. |
| Struct field (any visibility) | Meaning/role, units or valid range where applicable, invariants, and ownership/lifetime or locking relationship where applicable. |

Automated enforcement checks comment presence and non-empty content. Semantic
completeness against this table remains a code-review obligation.

## 3. Accepted comment forms

An item is documented when its directly attached attribute block contains at
least one non-empty outer rustdoc form:

- `/// ...` line documentation;
- `/** ... */` block documentation;
- `#[doc = "..."]` with non-whitespace text.

Ordinary comments (`// ...`, `/* ... */`), empty `///` or `#[doc = ""]`, and
`#[doc(hidden)]` do not satisfy the requirement. Other attributes (`#[derive]`,
`#[cfg]`, `#[allow]`, and so on) may appear in the same attached block before
or after the doc attribute. Only attributes/trivia directly attached to the
item count.

## 4. Audit behavior

Command:

```sh
scripts/check-doc-comments.sh [--root <path>]
```

- Default root is the repository root; `--root` exists for synthetic fixture
  tests.
- Scans sorted `src/**/*.rs` files, skips the excluded files and
  `#[cfg(test)]` blocks, and parses comment/string/attribute/brace state so
  that declarations inside comments or strings are not mistaken for items.
- Derives exported public API names from `src/lib.rs` `pub use` statements and
  resolves `pub mod` surfaces (including cfg-gated module files and inline
  public modules such as `xray` and `open_flags`), matching
  `tests/api_surface.rs`; it MUST NOT hardcode an item or file count.
- A public module file is documented by an outer doc on its declaration or by
  the file's inner `//!` doc; every `pub` member inside the module is then
  required, including each side of a cfg-split declaration.
- On success exits `0` and prints a summary naming the number of required
  items audited.
- On failure exits nonzero and prints one diagnostic per missing item in the
  form `src/path.rs:<line>: missing documentation for <kind> <name>`.
- No allowlist, suppression marker, or count baseline may bypass the audit.

## 5. Verification and CI contract

- `scripts/check-doc-comments.sh` runs in the CI `lint` job.
- `tests/documentation_contract.rs` runs the script against the repository and
  proves the scanner behavior with synthetic roots: documented exported items
  pass; missing public module members, module declarations, cfg-split
  re-exported constants, public methods, enum variants, and private struct
  fields fail;
  ordinary comments and empty docs fail; `#[doc = "..."]` passes; `#[cfg(test)]`
  and excluded files are ignored; `bitflags!` handling behaves as specified.
- `tests/verification_contract.rs` pins the script in the CI `lint` job and
  keeps the existing `doc` job (`RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`)
  independently pinned.
- The existing rustdoc warning gate and `cargo test --doc` are not replaced or
  weakened.
- This requirement is documentation-only: it adds no public API, changes no
  signature or behavior, does not change the file format, and introduces no
  dependency.
