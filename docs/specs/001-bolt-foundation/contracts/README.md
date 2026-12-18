# Contracts

- [file-format.md](file-format.md) defines the pinned durable byte layout, limits, validation, and commit ordering.
- [../api-contract.md](../api-contract.md) is the normative public API compatibility contract referenced by the specification.
- [documentation-coverage.md](documentation-coverage.md) defines the documentation-comment scope, required item classes, audit behavior, and CI gate for FR-063/SC-033.
- [industrial-verification.md](industrial-verification.md) defines package/library identity, conversion-equivalence rows, the external verification bundle, direct/grouped examples, and LLM provenance.
- [kani-coverage.md](kani-coverage.md) defines the Kani-eligible feature inventory, canonical `verify/formal/kani/` layout, harness manifest, toolchain pin, and release gate for FR-062/SC-032.
- [main-scope-gap-analysis.md](main-scope-gap-analysis.md) records the bbolt `main`-only API, behavior, and concurrency changes that are explicitly not claimed by this v1.4.0 foundation.
- [engine-feature-map.md](engine-feature-map.md) maps every bbolt v1.4.0 engine feature to its Rust surface, FR/SC, evidence, status, and TLA+ coverage gap.
- [engine-log-catalog.md](engine-log-catalog.md) catalogs every reference log site (file:line, level, format string) with its Rust owner and evidence column for FR-067c/CD-14.

Contracts are acceptance sources of truth. Implementation notes and task status belong in `plan.md` or `tasks.md`, not in these files.
