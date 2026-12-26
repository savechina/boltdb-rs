# scripts/

`make help` (repo root) is the developer entry point. The scripts in this
directory are the **implementation layer**: CI calls them directly (see
`.github/workflows/ci.yml`), and the root `Makefile` only delegates to them.
A root `justfile` mirrors the same tasks for `just` users (`just --list`) by
delegating to the Makefile, so the two facades cannot drift.
This index documents what each script does, what it needs, what it costs, and
whether it rewrites tracked files.

## Index

| Script | Purpose | Prerequisites | Typical cost | Writes tracked files |
|---|---|---|---|---|
| `check-allowlist.sh` | Enforce the FR-045 unsafe-code allowlist; ban unsafe-generating derives | bash, grep | seconds | no |
| `check-panic-allowlist.sh` | Require `PANIC-ALLOW` markers on production asserts/panics | bash, python3 | seconds | no |
| `check-doc-comments.sh` | Require doc comments on exported items | bash, python3 | seconds | no |
| `check-performance-budget.sh` | Validate/record the same-host Criterion 5% regression budget | python3; a prior `make bench` baseline | minutes | no (`target/criterion/host-*.txt` is untracked) |
| `run-bench.sh` | Record a Criterion baseline (default `zero-copy-v1`) | cargo | minutes | no (`target/criterion` is untracked) |
| `run-examples.sh` | Run the 10 direct + 4 grouped catalog examples | cargo | minutes | no |
| `run-fuzz.sh` | Run the 10 structured fuzz targets (`cov [targets]` for coverage mode); instrumentation flags come from runtime markers emitted by each target | cargo; cargo-fuzz + nightly optional | minutes–hours (`FUZZ_RUNS`) | **yes** — `verify/evidence/fuzz/last-run.json` (or `FUZZ_EVIDENCE_PATH`) |
| `run-integrated-verification.sh` | One-gate chain: Verus + congruence + property/DST + differential fuzz + evidence contract + TLA+ + Kani | Verus, Java, Kani, Go 1.25+, python3 | hours | **yes** — `verify/evidence/fuzz/last-run.json`, `verify/evidence/kani/last-run.json` |
| `write-kani-evidence.py` | Record the skip-free Kani gate marker after `verify.sh kani` passes; refuses a dirty Kani guard tree (the `kani` set in `evidence_guard.py`) | python3, git | seconds | **yes** — `verify/evidence/kani/last-run.json` |
| `run-mutation-budget.sh` | cargo-mutants over `node`/`cursor`/`freelist` + mutation budget; `--shard I/N --no-budget` runs one CI shard | cargo-mutants 27.1.0, cargo-nextest, python3 | hours (one shard: tens of minutes) | **yes** — `verify/evidence/mutation/last-run.json` (not in `--shard --no-budget` mode) |
| `run-performance-profile.sh` | Allocation probes + quick Criterion run; records measured Criterion values bound to the revision and performance guard-tree digest and refuses a dirty guarded tree | cargo, python3, git | minutes | **yes** — `verify/evidence/performance/last-run.json` |
| `run-verification.sh` | External equivalence verification against a pinned bbolt checkout | Go 1.25+, python3, cargo-nextest, bbolt checkout at the pinned revision | tens of minutes | **yes** — rewrites the tracked evidence bundle |
| `release.sh` | Semver bump (major/minor/patch) or explicit version release: changelog roll, evidence refresh, tag, push, crates.io publish, GitHub release; `--finish vX.Y.Z` resumes a tagged release after a post-tag failure, and a failed remote-tag preflight exits before any write | git, cargo, python3, gh (authed), crates.io token | minutes | **yes** — version files, CHANGELOG, docs, evidence |
| `verify.sh` | Formal gates: `verus`, `tla`, `kani`, or `all` | per subcommand: Verus (`VERUS_HOME`), Java (`TLA2TOOLS_JAR`), Kani | minutes–hours | no (downloads pinned tla2tools jar into `target/`) |
| `ci-install-verification-tools.sh` | Install the pinned verification toolchain (nextest, fuzz, Verus, Kani) | network; **Linux x86_64 only** (CI-oriented) | minutes | no (installs into `~/.verus`, cargo bin, rustup) |
| `make-verification-datasets.py` | Regenerate deterministic datasets + evidence manifest | python3 | seconds | **yes** — rewrites `verify/evidence/datasets/*` + `manifest.json` |
| `build-conversion-ledger.py` | Rebuild the conversion ledger from the parity matrix | python3 | seconds | **yes** — rewrites `conversion-ledger.json` |
| `validate-verification.py` | Validate the evidence bundle (schemas, hashes, per-artifact tree-digest freshness) | python3, git | seconds | no (read-only) |
| `refresh-verification-evidence.py` | Refresh revision and cross-file hash metadata after artifacts match the clean guarded tree; fails closed on dirty trees or stale digests (used by `release.sh` and the integrated gate) | python3, git | seconds | **yes** — `verify/evidence/{manifest.json,verification-report.json,fuzz/last-run.json,kani/last-run.json,performance/last-run.json}` |
| `evidence_guard.py` | Single source of truth for per-artifact guard path sets and guarded git-tree SHA-256 digests (`paths`, `digest`, `check-clean`) | python3, git | seconds | no |
| `build-verification-report.py` | Build the release verification report + update ledger statuses | Go, cargo-nextest, bbolt checkout | tens of minutes | **yes** — overwrites `verification-report.json` + `conversion-ledger.json` |
| `build-reference-symbol-ledger.py` | Regenerate (or `--check`) the bbolt public-surface ledger | python3; bbolt checkout at the pinned revision | seconds–minutes | **yes** — `contracts/reference-symbols.md` (unless `--check`) |
| `mutation-budget.py` | Enforce the mutation budget from cargo-mutants output (called by `run-mutation-budget.sh`) | python3 | seconds | **yes** — `verify/evidence/mutation/last-run.json` |
| `merge-mutation-shards.py` | Merge downloaded cargo-mutants shard `mutants.out` directories; `--expected-shards` fails closed on a missing shard | python3 | seconds | no |

Scripts marked *writes tracked files* dirty the working tree by design — they
record the latest run's evidence. Review the diff before committing.

## Evidence landing sequence

Evidence-bearing landings MUST use the two-commit sequence (FR-069/SC-039):
commit guarded implementation sources first without `verify/evidence/*`, then
regenerate the manifest, report, and fuzz/Kani/performance markers on the clean
tree at that revision, run `python3 scripts/refresh-verification-evidence.py`
to align revisions and cross-file hashes, and commit only the evidence files.
Each artifact records the SHA-256 of the git tree entries for its guard set from
`scripts/evidence_guard.py`; non-guarded commits (docs, CI, developer facades,
rebases, evidence commits) keep the existing evidence fresh, and only a change
to an artifact's guard set invalidates it. The refresh helper refuses dirty
guard trees or stale digests rather than masking them; the Kani marker writer
refuses a dirty Kani guard tree, and `validate-verification.py` rejects digest
mismatches and markers evaluated on a dirty guard tree regardless of recorded
revision. Weekly fuzz evidence also records and validates its recorded-revision
tree digest.

## Conventions

- Every script supports `-h`/`--help` (prints usage to stdout, exit 0).
- Unknown arguments are rejected instead of silently ignored.
- Exit codes: `0` success; `1` check/environment failure; `2` usage error.
- Flag vocabulary:
  - `--bbolt-dir` — path to a pinned bbolt checkout
  - `--output-dir` — output directory
  - `--output` — output file path
  - `--evidence` — evidence JSON path
- Prerequisite failures are reported before any heavy work starts.
- If a task name is unknown, `make help` / `just --list` lists every entry point.

## Environment knobs

| Variable | Used by | Meaning |
|---|---|---|
| `FUZZ_RUNS` | `run-fuzz.sh`, `run-integrated-verification.sh` | Runs per fuzz target (default 256) |
| `FUZZ_SEED` | `run-fuzz.sh`, `run-integrated-verification.sh` | Deterministic fuzz seed (CI pins `20261208`; weekly schedule uses `20261215`) |
| `FUZZ_RUN_KIND` | `run-fuzz.sh` | `ci` (default) or `weekly_extended`; inferred for runs ≥ 200000 |
| `FUZZ_EVIDENCE_PATH` | `run-fuzz.sh` | Evidence output path (default `verify/evidence/fuzz/last-run.json`; weekly schedule writes `weekly-last-run.json`) |
| `FUZZ_WORKFLOW_RUN` | `run-fuzz.sh` | Optional GitHub Actions run URL recorded in evidence |
| `PROPERTY_CASES` | `run-integrated-verification.sh` | Property-test case budget (widened in the integrated gate) |
| `DST_ITERATIONS` | `run-integrated-verification.sh` | Shuttle deterministic-scheduler iteration budget |
| `DIFF_CASES` | `run-integrated-verification.sh` | Differential replay/corpus case budget |
| `VERUS_HOME` | `verify.sh`, `ci-install-verification-tools.sh` | Verus install root (default `~/.verus`) |
| `TLA2TOOLS_JAR` | `verify.sh` | Reuse an existing pinned tla2tools jar instead of downloading |
| `BOLTDB_KANI_ALLOW_SKIP` | `verify.sh` | `1` allows a *local-only* Kani skip; release/integrated gates still fail closed |
| `CARGO_TARGET_DIR` | `check-performance-budget.sh` (and cargo itself) | Shared cargo target directory |
