# boltdb-rs — optional ergonomic task runner (justfile).
#
# The Makefile is the single source of truth for the task facade; every
# recipe here delegates to the matching make target, so the two can never
# drift apart. Install just with `cargo install just` or `brew install just`,
# then run `just --list` (or bare `just`) to see every task.
#
# Short aliases for the daily loop:
#   just t | just n | just c | just f | just l | just b | just v <bbolt-dir>

alias b := build
alias t := test
alias n := test-nextest
alias c := clippy
alias f := fmt
alias l := gates-lint
alias v := verify-bbolt

_default:
    @just --list

# Show every task with its description
help:
    @just --list

# Release build (cargo build --release; minutes cold)
[group('Build')]
build:
    make build

# Quick local tests (cargo test; no external tools; minutes)
[group('Test')]
test:
    make test

# Full CI gate (nextest + --features surgery; needs cargo-nextest)
[group('Test')]
test-nextest:
    make test-nextest

# Documentation tests (cargo test --doc; CI gate)
[group('Test')]
test-doc:
    make test-doc

# Surgery-feature doctests (CI/release gate)
[group('Test')]
test-doc-surgery:
    make test-doc-surgery

# Run all 14 catalog examples (minutes)
[group('Test')]
examples:
    make examples

# Run the whole Lint group (fmt-check + clippy + static audits)
[group('Lint')]
lint:
    make lint

# Format all Rust sources (cargo fmt)
[group('Lint')]
fmt:
    make fmt

# CI format gate (cargo fmt --check)
[group('Lint')]
fmt-check:
    make fmt-check

# CI lint gate (cargo clippy --all-targets -- -D warnings)
[group('Lint')]
clippy:
    make clippy

# All-features (surgery) Clippy gate
[group('Lint')]
clippy-surgery:
    make clippy-surgery

# CI rustdoc gate (RUSTDOCFLAGS='-D warnings' cargo doc --no-deps)
[group('Lint')]
doc:
    make doc

# All-features (surgery) rustdoc gate
[group('Lint')]
doc-surgery:
    make doc-surgery

# Unused-dependency check (needs cargo-machete; CI lint gate)
[group('Lint')]
machete:
    make machete

# Static audits: unsafe + panic allowlists + doc comments (seconds)
[group('Lint')]
gates-lint:
    make gates-lint

# Full local battery per the verification ladder (lint + tests + formal)
[group('Formal verification')]
verify:
    make verify

# Verus proofs (pinned Verus under ~/.verus or VERUS_HOME; minutes)
[group('Formal verification')]
verify-verus:
    make verify-verus

# TLA+ model check (needs Java; downloads pinned jar first run; minutes)
[group('Formal verification')]
verify-tla:
    make verify-tla

# Kani bounded proofs (needs Kani; BOLTDB_KANI_ALLOW_SKIP=1 local skip only)
[group('Formal verification')]
verify-kani:
    make verify-kani

# One-gate chain: formal + property/DST + fuzz + TLA + Kani (hours)
[group('Formal verification')]
verify-integrated:
    make verify-integrated

# Equivalence vs pinned bbolt (just verify-bbolt <dir>; rewrites evidence)
[group('External equivalence')]
verify-bbolt dir:
    make verify-bbolt BBOLT_DIR="{{dir}}"

# Check bbolt reference-surface ledger (just ledger-check <dir>)
[group('External equivalence')]
ledger-check dir:
    make ledger-check BBOLT_DIR="{{dir}}"

# Validate the verify/evidence bundle (python3 + git; seconds; read-only)
[group('External equivalence')]
evidence-validate:
    make evidence-validate

# Refresh evidence revisions/hashes after gates rerun (fails on dirty/stale tree)
[group('External equivalence')]
evidence-refresh:
    make evidence-refresh

# 10 structured fuzz targets (FUZZ_RUNS/FUZZ_SEED; writes tracked evidence)
[group('Stress')]
fuzz:
    make fuzz

# Mutation budget (needs cargo-mutants 27.1.0; hours; writes tracked evidence)
[group('Stress')]
mutation:
    make mutation

# Read the current cargo-mutants results without publishing a score
[group('Stress')]
mutation-status:
    make mutation-status

# Focused storage mutations by tool and module
[group('Stress')]
mutation-module tool="gamma" module="all":
    python3 scripts/mutation-modules.py {{quote(tool)}} {{quote(module)}}

# Run fast Gamma regression sites (all, cursor, db, logger or tx)
[group('Stress')]
mutation-fast module="all":
    scripts/run-gamma.sh --module {{quote(module)}}

# Run checkout contracts before cargo-gamma instruments the source
[group('Stress')]
mutation-gamma:
    make mutation-gamma

# Record the Criterion baseline (minutes; writes target/criterion)
[group('Performance')]
bench:
    make bench

# Check Criterion 5% budget vs zero-copy-v1 (needs prior make bench)
[group('Performance')]
perf-budget:
    make perf-budget

# Perf evidence: alloc probes + quick bench (writes tracked evidence)
[group('Performance')]
perf-record:
    make perf-record

# Release: changelog, bump, evidence, tag, push, publish crates.io/GitHub (version|patch|minor|major)
[group('Release')]
release version="":
    @if [ -n "{{version}}" ]; then make release VERSION="{{version}}"; elif [ -n "${BUMP:-}" ]; then make release BUMP="${BUMP}"; else echo "usage: just release <version|patch|minor|major> | BUMP=patch just release | just release-bump patch" >&2; exit 2; fi

# Release using the Makefile BUMP path (make release BUMP=<major|minor|patch>)
[group('Release')]
release-bump bump:
    make release BUMP="{{bump}}"
