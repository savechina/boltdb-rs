# boltdb-rs — developer task facade.
#
# `make help` is the human entry point for common development tasks. The
# scripts under scripts/ remain the implementation layer and are invoked
# directly by CI (.github/workflows/ci.yml); every recipe here only
# delegates. Interface conventions for the scripts are documented in
# scripts/README.md.

.DEFAULT_GOAL := help

.PHONY: help build test test-nextest test-doc test-doc-surgery fmt fmt-check clippy clippy-surgery lint doc doc-surgery \
	machete gates-lint verify verify-verus verify-tla verify-kani \
	verify-integrated verify-bbolt fuzz mutation mutation-status mutation-fast mutation-module mutation-gamma bench perf-budget \
	perf-record examples evidence-validate evidence-refresh ledger-check release

help: ## Show this help
	@awk -F'## ' '/^##@/ {print ""; print substr($$0, 5); next} /^[a-zA-Z_-]+:.*##/ {split($$1,h,":"); printf "  %-20s %s\n", h[1], $$2}' $(MAKEFILE_LIST)

##@ Build
build: ## Release build (cargo build --release; minutes cold)
	cargo build --release

##@ Test
test: ## Quick local tests (cargo test; no external tools; minutes)
	cargo test
test-nextest: ## Full CI gate (nextest + --features surgery; needs cargo-nextest)
	cargo nextest run && cargo nextest run --features surgery
test-doc: ## Documentation tests (default + surgery feature; CI gate)
	cargo test --doc && cargo test --doc --features surgery
test-doc-surgery: ## Surgery-feature doctests (CI/release gate)
	cargo test --doc --features surgery
examples: ## Run all 14 catalog examples (minutes)
	scripts/run-examples.sh

##@ Lint
lint: fmt-check clippy gates-lint ## Run the whole Lint group (fmt-check + clippy + static audits)

fmt: ## Format all Rust sources (cargo fmt)
	cargo fmt
fmt-check: ## CI format gate (cargo fmt --check)
	cargo fmt --check
clippy: ## CI lint gate (default + all features)
	cargo clippy --all-targets -- -D warnings && cargo clippy --all-targets --all-features -- -D warnings
clippy-surgery: ## All-features (surgery) Clippy gate
	cargo clippy --all-targets --all-features -- -D warnings
doc: ## CI rustdoc gate (default + all features)
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps && RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
doc-surgery: ## All-features (surgery) rustdoc gate
	RUSTDOCFLAGS="-D warnings" cargo doc --no-deps --all-features
machete: ## Unused-dependency check (needs cargo-machete; CI lint gate)
	cargo machete
gates-lint: ## Static audits: unsafe + panic allowlists + doc comments (seconds)
	scripts/check-allowlist.sh && scripts/check-panic-allowlist.sh && scripts/check-doc-comments.sh

##@ Formal verification
verify: lint test-nextest test-doc verify-verus verify-tla verify-kani ## Full local battery per the verification ladder (lint + tests + formal)

verify-verus: ## Verus proofs (pinned Verus under ~/.verus or VERUS_HOME; minutes)
	scripts/verify.sh verus
verify-tla: ## TLA+ model check (needs Java; downloads pinned jar first run; minutes)
	scripts/verify.sh tla
verify-kani: ## Kani bounded proofs (needs Kani; BOLTDB_KANI_ALLOW_SKIP=1 local skip only)
	scripts/verify.sh kani
verify-integrated: ## One-gate chain: formal + property/DST + fuzz + TLA + Kani (hours)
	scripts/run-integrated-verification.sh

##@ External equivalence
verify-bbolt: ## Equivalence vs pinned bbolt (make verify-bbolt BBOLT_DIR=<dir>; rewrites evidence)
	@test -n "$(BBOLT_DIR)" || { echo 'usage: make verify-bbolt BBOLT_DIR=/path/to/bbolt-v1.4.0' >&2; exit 2; }
	scripts/run-verification.sh --bbolt-dir="$(BBOLT_DIR)" --profile release
ledger-check: ## Check bbolt reference-surface ledger (make ledger-check BBOLT_DIR=<dir>)
	@test -n "$(BBOLT_DIR)" || { echo 'usage: make ledger-check BBOLT_DIR=/path/to/bbolt-v1.4.0' >&2; exit 2; }
	python3 scripts/build-reference-symbol-ledger.py --check --bbolt-dir="$(BBOLT_DIR)"
evidence-validate: ## Validate the verify/evidence bundle (python3 + git; seconds; read-only)
	python3 scripts/validate-verification.py --strict
evidence-refresh: ## Refresh evidence revisions/hashes after gates rerun (fails on dirty/stale tree; writes evidence)
	python3 scripts/refresh-verification-evidence.py

##@ Stress
fuzz: ## 10 structured fuzz targets (FUZZ_RUNS/FUZZ_SEED; writes tracked evidence)
	scripts/run-fuzz.sh
mutation-status: ## Read current cargo-mutants outcomes without writing evidence
	python3 scripts/mutation-budget.py --status

mutation: ## Mutation budget (needs cargo-mutants 27.1.0; hours; writes tracked evidence)
	scripts/run-mutation-budget.sh

MODULE ?= all
TOOL ?= gamma
mutation-module: ## Focused storage mutants (TOOL=gamma|mutants MODULE=all|storage|compiler|constructors|tx|check|freelist|node|page|meta|cursor)
	python3 scripts/mutation-modules.py "$(TOOL)" "$(MODULE)"

mutation-fast: ## Run focused Gamma regression sites (MODULE=cursor|db|logger|tx|all)
	scripts/run-gamma.sh --module "$(MODULE)"

mutation-gamma: ## Run checkout contracts then cargo-gamma 0.4 mutation tests
	scripts/run-gamma.sh

##@ Performance
bench: ## Record the Criterion baseline (minutes; writes target/criterion)
	scripts/run-bench.sh
perf-budget: ## Check Criterion 5% budget vs zero-copy-v1 (needs prior make bench)
	scripts/check-performance-budget.sh --baseline zero-copy-v1
perf-record: ## Perf evidence: alloc probes + quick bench (writes tracked evidence)
	scripts/run-performance-profile.sh
	scripts/check-performance-budget.sh

##@ Release
release: ## Release: changelog, bump, evidence, tag, push, publish crates.io/GitHub (VERSION=x.y.z|patch|minor|major)
	scripts/release.sh $(if $(VERSION),--version "$(VERSION)",$(if $(BUMP),--bump "$(BUMP)"))
