# boltdb-rs — developer task facade.
#
# `make help` is the human entry point for common development tasks. The
# scripts under scripts/ remain the implementation layer and are invoked
# directly by CI (.github/workflows/ci.yml); every recipe here only
# delegates. Interface conventions for the scripts are documented in
# scripts/README.md.

.DEFAULT_GOAL := help

.PHONY: help build test test-nextest test-doc fmt fmt-check clippy doc \
	machete gates-lint verify-verus verify-tla verify-kani \
	verify-integrated verify-bbolt fuzz mutation bench perf-record \
	examples evidence-validate

help: ## Show this help
	@grep -E '^[a-zA-Z_-]+:.*##' $(MAKEFILE_LIST) | sort | awk -F'## ' '{split($$1,h,":"); printf "%-20s %s\n", h[1], $$2}'

build: ## Release build (cargo build --release; minutes when cold)
	cargo build --release

test: ## Quick local tests (cargo test; no external tools; minutes)
	cargo test

test-nextest: ## Full CI test gate (cargo nextest run + --features surgery; needs cargo-nextest; minutes)
	cargo nextest run && cargo nextest run --features surgery

test-doc: ## Documentation tests (cargo test --doc; CI gate)
	cargo test --doc

fmt: ## Format all Rust sources (cargo fmt)
	cargo fmt

fmt-check: ## CI format gate (cargo fmt --check)
	cargo fmt --check

clippy: ## CI lint gate (cargo clippy --all-targets -- -D warnings)
	cargo clippy --all-targets -- -D warnings

doc: ## CI rustdoc gate (RUSTDOCFLAGS='-D warnings' cargo doc --no-deps)
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps

machete: ## Unused-dependency check (needs cargo-machete; CI lint gate)
	cargo machete

gates-lint: ## Static audit gates (unsafe allowlist + panic allowlist + doc comments; seconds)
	scripts/check-allowlist.sh && scripts/check-panic-allowlist.sh && scripts/check-doc-comments.sh

verify-verus: ## Verus proofs (needs pinned Verus under ~/.verus or VERUS_HOME; minutes)
	scripts/verify.sh verus

verify-tla: ## TLA+ commit-protocol model check (needs Java; downloads pinned tla2tools on first run; minutes)
	scripts/verify.sh tla

verify-kani: ## Kani bounded model checking (needs Kani; BOLTDB_KANI_ALLOW_SKIP=1 skips locally only)
	scripts/verify.sh kani

verify-integrated: ## One-gate chain: Verus + property/DST + fuzz + contract + TLA + Kani (formal tools + Go; hours)
	scripts/run-integrated-verification.sh

verify-bbolt: ## External equivalence vs pinned bbolt (make verify-bbolt BBOLT_DIR=/path/to/bbolt-v1.4.0; needs Go + cargo-nextest; tens of minutes; rewrites tracked evidence)
	test -n "$(BBOLT_DIR)" || { echo 'usage: make verify-bbolt BBOLT_DIR=/path/to/bbolt-v1.4.0' >&2; exit 2; }
	scripts/run-verification.sh --bbolt-dir="$(BBOLT_DIR)" --profile release

fuzz: ## 10 structured fuzz targets (FUZZ_RUNS, FUZZ_SEED; minutes to hours; writes tracked fuzz evidence)
	scripts/run-fuzz.sh

mutation: ## Mutation budget over node/cursor/freelist (needs cargo-mutants 27.1.0; hours; writes tracked mutation evidence)
	scripts/run-mutation-budget.sh

bench: ## Record the Criterion baseline (minutes; writes target/criterion)
	scripts/run-bench.sh

perf-record: ## Perf evidence: alloc probes + quick bench (minutes; writes tracked performance evidence)
	scripts/run-performance-profile.sh

examples: ## Run all 14 catalog examples (minutes)
	scripts/run-examples.sh

evidence-validate: ## Validate the verify/evidence bundle (python3 + git; seconds; read-only)
	python3 scripts/validate-verification.py --strict
