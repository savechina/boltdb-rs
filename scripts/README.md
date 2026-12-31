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
| `run-gamma.sh --module` | `just mutation-fast [module]` selects focused library regressions. | cargo-gamma 0.4.0, Python 3 | seconds | no |
| `run-gamma.sh` | `just mutation-gamma` runs checkout contracts before Gamma rewrites Cargo.toml and source positions. Additional Gamma options can be passed directly to the script. | cargo-gamma 0.4.0, cargo-nextest | varies | no |
| `run-mutation-budget.sh` | Weekly digest rejection in a full Git checkout, then cargo-mutants over `node`/`cursor`/`freelist` + mutation budget; `--shard I/N --no-budget` runs one CI shard | cargo-mutants 27.1.0, cargo-nextest, python3 | hours (one shard: tens of minutes) | **yes** — `verify/evidence/mutation/last-run.json` (not in `--shard --no-budget` mode) |
| `run-performance-profile.sh` | Allocation probes + quick Criterion run; records measured Criterion values bound to the revision and performance guard-tree digest and refuses a dirty guarded tree | cargo, python3, git | minutes | **yes** — `verify/evidence/performance/last-run.json` |
| `run-verification.sh` | External equivalence verification against a pinned bbolt checkout | Go 1.25+, python3, cargo-nextest, bbolt checkout at the pinned revision | tens of minutes | **yes** — rewrites the tracked evidence bundle |
| `release.sh` | Semver bump (major/minor/patch) or explicit version release: changelog roll, evidence refresh, tag, push, crates.io publish, GitHub release; `--finish vX.Y.Z` resumes a tagged release after a post-tag failure, `--local` publishes from the local gates without the CI dispatch receipt, and a failed remote-tag preflight exits before any write | git, cargo, python3, gh (authed), crates.io token | minutes | **yes** — version files, CHANGELOG, docs, evidence |
| `verify.sh` | Formal gates: `verus`, `tla`, `kani`, or `all` | per subcommand: Verus (`VERUS_HOME`), Java (`TLA2TOOLS_JAR`), Kani | minutes–hours | no (downloads pinned tla2tools jar into `target/`) |
| `ci-install-verification-tools.sh` | Install the pinned verification toolchain (nextest, fuzz, Verus, Kani) | network; **Linux x86_64 only** (CI-oriented) | minutes | no (installs into `~/.verus`, cargo bin, rustup) |
| `make-verification-datasets.py` | Regenerate deterministic datasets + evidence manifest | python3 | seconds | **yes** — rewrites `verify/evidence/datasets/*` + `manifest.json` |
| `build-conversion-ledger.py` | Rebuild the conversion ledger from the parity matrix | python3 | seconds | **yes** — rewrites `conversion-ledger.json` |
| `validate-verification.py` | Validate the evidence bundle (schemas, hashes, per-artifact tree-digest freshness) | python3, git | seconds | no (read-only) |
| `refresh-verification-evidence.py` | Refresh revision and cross-file hash metadata after artifacts match the clean guarded tree; fails closed on dirty trees or stale digests (used by `release.sh` and the integrated gate) | python3, git | seconds | **yes** — `verify/evidence/{manifest.json,verification-report.json.gz,fuzz/last-run.json,kani/last-run.json,performance/last-run.json}` |
| `check-scan-guards.py` | Check three scan omissions, the bbolt rebalance threshold and every BoltBranch defect in a disposable copy of HEAD. Require the intended Rust assertion and passing controls before and after the edits. | python3, git, cargo | minutes | no |
| `evidence_guard.py` | Single source of truth for per-artifact guard path sets and guarded git-tree SHA-256 digests (`paths`, `digest`, `check-clean`) | python3, git | seconds | no |
| `verification_report.py` | Stream original report JSON from the tracked gzip archive | python3 | seconds | no |
| `build-verification-report.py` | Build the release verification report + update ledger statuses | Go, cargo-nextest, bbolt checkout | tens of minutes | **yes** — overwrites `verification-report.json.gz` + `conversion-ledger.json` |
| `build-reference-symbol-ledger.py` | Regenerate (or `--check`) the bbolt public-surface ledger | python3; bbolt checkout at the pinned revision | seconds–minutes | **yes** — `contracts/reference-symbols.md` (unless `--check`) |
| `mutation-budget.py` | Enforce the mutation budget from cargo-mutants output (called by `run-mutation-budget.sh`) | python3 | seconds | **yes** — `verify/evidence/mutation/last-run.json` |
| `merge-mutation-shards.py` | Merge downloaded cargo-mutants shard `mutants.out` directories; `--expected-shards` fails closed on a missing shard | python3 | seconds | no |

Scripts marked *writes tracked files* dirty the working tree by design — they
record the latest run's evidence. Review the diff before committing.

## Evidence landing sequence

Use `make perf-record` with the prior same-host Criterion baseline.
A new worktree needs the original `target/criterion/host-zero-copy-v1.txt`
and the corresponding `zero-copy-v1` measurement directories from that
host. The preflight rejects missing or ambiguous estimates before writing
evidence. Preserve the prior baseline when measuring a candidate.

The weekly workload job repeats nested reopen and concurrency tests for
30 minutes and retains its output even on failure. Site soak and canary
evidence remain separate. Candidate checks exit 1 for a failed job and 2
for missing, stale, skipped or cancelled required results.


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
tree digest. Use a full checkout (CI uses `fetch-depth: 0`). If a shallow
clone lacks the recorded weekly commit, fetch the history before validating.
A missing historical object blocks validation. Legacy weekly results keep
their original digest algorithm. Current fuzz markers require version 2.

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
| `FUZZ_REQUIRE_ASAN` | `run-fuzz.sh` | Set to `1` to require nightly and cargo-fuzz. Both hosted fuzz jobs use this setting. |
| `FUZZ_RUNS` | `run-fuzz.sh`, `run-integrated-verification.sh` | Runs per fuzz target (default 256) |
| `FUZZ_MAX_TOTAL_TIME` | `run-fuzz.sh` | Optional per-target wall-clock cap in seconds (libFuzzer `-max_total_time`, recorded as `budget.max_total_time`); both hosted fuzz jobs set 900 so the dispatch stays inside the job timeout as corpora grow |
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

## Local release diagnostics

Load the local bbolt checkout with `source .env.local` when configured. Check
the reference revision with `git -C "$BBOLT_ROOT" rev-parse HEAD`. The v1.4.0
pin is `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`.

```bash
mkdir -p target/verification
python3 scripts/build-verification-report.py --pairs-only \
  --bbolt-dir "$BBOLT_ROOT" --output-dir target/verification
python3 scripts/test_paired_outputs.py
scripts/check-file-upgrade.sh
cargo test --test transaction_safety
scripts/verify.sh tla
```

The upgrade check needs the local `v0.0.1` tag. It builds two isolated
clients and runs Go checks on a disposable file after each write.

The local `--pairs-only` command writes `paired-outputs.json` and
`coverage.json` to the output directory. It exits nonzero on any missing
or divergent pair or failed capture. It leaves the committed ledger and
release report untouched. Use the release profile for the full gates.

The capture checks the 282 numbered entries against the pinned Git tree
by source path and function name. See `compatibility.csv` for per-row status.
`functional-adaptations.json` records the supplementary metadata initialization
and portable write-fault probes separately. It never fills a missing original
dataset. Set `BOLTDB_LINUX_GATES=1` for the two Linux TestMain probes or
`BOLTDB_NATIVE_VM=1` for those probes and the [diskless native Linux tests](../tests/reference/native/README.md).

The full local capture runs large fixtures sequentially. The ten-million-key
database alone can exceed 1.5 GB. Allow space for temporary files, build
artifacts and the report. Full volume uses an optimized test build of the
crate. The regular suite keeps a smaller split and deletion regression.
The seeded replay reads the eight dataset operation budgets, runs 118,000
steps per engine and compares SHA-256 digests of ordered checkpoint traces.
Metadata recovery runs 20,000 mutations separately. The concurrency replay
uses fixed operation counts at each worker count to compare observed values.

The fault adapter instruments a temporary git archive with pinned gofail.
The issue 72 hook changes the caller's key synchronously at beforeBucketPut.
Rust mutates the buffer after the put borrow ends. The remap probe measures
whether the writer commits within two seconds while the reader stays pinned.
Both implementations must finish after release. A difference remains visible.
No privileged device or power-failure work is performed by these captures.

The report builder recreates paired outputs for concrete examples, bucket,
cursor, transaction and handle lifecycle cases, CLI invocations, the simulation
matrix, freelists and statistics. Go overlays load the tests in
`tests/reference` into the pinned packages without modifying the checkout.
Test-only Rust adapters inspect private state. The runner compares free
pages, pending owners, allocation results, cache membership, serialized
page images and statistics. Large samples use SHA-256 over the entire
little-endian output stream, including the ID count. The zero-count
hashmap benchmark first verifies the Go consistency assertion, then checks
the default enumeration behavior for that deliberately inconsistent input.
The statistics cases compare counter values and do not establish atomicity.
It retains both replay traces, error kinds or complete hexadecimal CopyFile
bytes. Simulation uses the pinned operation and worker counts, deterministic
slots, and the same NoSync setting as replay on both engines. It checks
concurrent reads, commits, consistency and clean reopen for each round.
Power loss and sync failures need separate fault tests. Other rows remain blocked until they have executable inputs and both
outputs. A row containing Go source locations alone cannot be replayed.

A live release checks the guarded bundle before creating a version commit,
then rechecks the refreshed bundle after the bump. A version-only refresh
reuses the validated datasets without downloading the Go source. Changes to
guarded inputs require a fresh verification run before the bump. Stale input leaves the
original HEAD intact. Check stderr before assuming the injected push ran. A live `--finish` compares annotated tag object IDs and queries
the crates.io sparse index with curl. For an existing version it runs
`cargo package --locked --no-verify` and checks the archive with `shasum`.
Registry errors, yanked versions and conflicting digests stop the resume.

### Local verification records

The Kani runner invalidates old status before discovery. Only a full run
with clean inputs records success, the Git revision and the guarded digest
in `target/verification/kani.status`. The writer checks all three. Local
dirty runs and skipped runs cannot supply a marker. Normal fuzz runs check
the fuzz guard before starting and again before writing their report.
The integrated runner refreshes metadata after writing both markers.
Run `python3 scripts/test_guarded_runs.py` for isolated provenance tests.

### Paired acceptance

In coverage.json, matched means equal outputs and per_engine identifies
only the two Phase 86 workloads with explicit engine-specific behavior.
Each rule is pinned to the workload digest. Every other difference and
every missing output fails. The report includes both observations and its
acceptance rule. For row 111 the OpenFile workload has its own dataset.
functional-adaptations.json retains the upstream pending skip.

### Gamma feedback loop

Use `just mutation-fast` or `make mutation-fast MODULE=tx`. Choose cursor,
db, logger, tx or all (default). Read the [site review](../docs/specs/001-bolt-foundation/mutation-review.md)
and `target/gamma-modules/latest-<module>/gamma-report.json`. Each run
gets its own directory. Only a checked run advances the latest link.
Run one campaign at a time because Gamma shares its workspace cache.

Both wrappers use three jobs. Set `GAMMA_JOBS=4` for four. A successful
default-cache campaign merges scheduling history into the local ignored
`gamma-hints.yaml`. Gamma reads it on the next run even after cargo clean.
It orders tests without exempting mutants. Preserve the file when cleaning
artifacts. For custom caches use `cargo gamma hints --cache-dir PATH`
after a successful run. Keep `just mutation-gamma` for the full checkout
preflight and campaign, and `just mutation` for the cargo-mutants budget.

The 57-site runner saves raw output in `gamma.log` and prints the reason for each reviewed survivor. Failed checks print the raw output. Each successful focused run writes `equivalence-review.json` beside the raw
report. The summary separates killed mutants from reviewed equivalents.
A changed operation, source fingerprint, missing transaction control or
unexplained survivor fails the check before hint promotion. See the
[coverage gaps](../docs/specs/001-bolt-foundation/mutation-review.md#coverage-gaps-in-the-fast-campaign)
before deciding which wider tests to run.

### Storage mutation checks by module

Run `just mutation-module gamma freelist` or
`make mutation-module TOOL=mutants MODULE=freelist`. Tool defaults to
`gamma`, module to `all`. Modules are `cursor`, `freelist`, `node`, `page`,
`meta`, `tx` and `check`. The combined campaigns select 30 Gamma sites or
36 cargo-mutants operators. For the three core storage files, use
`just mutation-module mutants storage` to run 28 operators against one
library binary. The corresponding Gamma command runs 12 operators.
Module runs use three workers by default. Set `CARGO_MUTANTS_JOBS` to
1 through 4 for cargo-mutants or `GAMMA_JOBS` to 3 or 4 for Gamma.
The tools have different operators and cannot share a numerical score.

The runner limits compilation to the library and/or transaction and commit
order tests. It keeps a baseline, writes separate directories under
`target/mutation-modules`, and fails on missing detections. For cargo-mutants
27.1.0, the generated `sites.diff` only specifies line ranges. Regex filters
alone also selected unrelated struct field deletions. The runner checks
the list before starting and compares it with completed results. Neither
tool publishes a module run as full mutation evidence.

`just mutation` retains the full three-file cargo-mutants scope. Each
worker builds its own scratch copy. Multiple workers trade disk, RAM and
cold-start time for parallel throughput. Local runs default to three workers. CI and shards default to one worker.
Choose `CARGO_MUTANTS_JOBS=1` through `4` before starting a new process.
The shared compiler jobserver remains enabled. Test debug symbols default
to zero without changing debug assertions. Do not run two full campaigns
against the same output directory.

Use `just mutation-status` during a full cargo-mutants run after the
baseline is recorded. It reads the last saved assignment and outcomes,
lists misses, timeouts and non-compiling mutations, and never publishes a
score. A successful status command means the snapshot could be read.
The full budget still requires all assigned outcomes and matching text logs.

Run `just mutation-module mutants constructors` to replay the two
non-compiling Freelist Default replacements separately. Each temporary
library test build defines Default as the opposite backend. The command
requires both baselines to pass and both mutations to fail the specific
backend assertion. Results stay under `target/mutation-modules` and
do not change the full campaign's unviable count.

### Library crate check

Install `cargo-audit` 0.23.0 and run `scripts/check-crate.sh` from the checkout.
The script checks the locked library and verifies the Cargo archive.
A separate consumer resolves and audits its own lockfile before running
against the extracted package with default and surgery features. The consumer creates, commits,
closes, reopens and reads a temporary database. It does not publish.
Run `cargo +1.85 check --locked --lib` with and without `--all-features`
to reproduce the MSRV job. API migration checks remain separate.

### GitHub release notes

Preview the proposed GitHub body locally before the version bump.

```sh
python3 scripts/release_notes.py 0.0.2 --unreleased
```

After the bump, omit `--unreleased` to read the matching version section.
The release script uses the tag as the title and includes installation,
changes and version-specific links. The dated heading stays in CHANGELOG.md.
Both first publication and `--finish` use the same renderer. Resuming skips
an existing GitHub release.

### Candidate qualification

Use the pinned bbolt checkout for both reference audits.

```sh
python3 scripts/build-reference-symbol-ledger.py --check --bbolt-dir "$BBOLT_ROOT"
python3 scripts/qualification.py --reference "$BBOLT_ROOT"
rustup toolchain install nightly-2026-08-21 --profile minimal
python3 scripts/check-rust-surface.py
python3 scripts/check-api.py
python3 scripts/check-migration.py
python3 scripts/check-recovery-traces.py
python3 scripts/check-invariants.py target/verification
```

The rustdoc audit checks documented public names, associated items and
feature boundaries against the Go ledger and contracts/rust-surface.csv.
Trait implementations, hidden test hooks, signatures and lifetime changes
need separate checks. Run cargo-semver-checks 0.52.0 with full tag history
and read [migration notes](../docs/migration.md) for known source breaks.
The API policy fails on unrecognized diagnostics. The migration smoke test
uses generated nested buckets. Pass an approved offline snapshot as the
optional argument to check-migration.py for a private-copy rehearsal.
Allow space for several copies and memory for the full logical dump.

The recovery trace runner needs the pinned TLC jar from scripts/verify.sh
tla or TLA2TOOLS_JAR. It replays the two cloned-handle finish attempts.
The invariant audit requires default.log, surgery.log and tla.log from the
same completed release run. It verifies named witnesses and declared model
violations. It does not prove arbitrary implementation traces.

The PR job runs the seven focused modules. Scheduled recovery runs every
day. Monday also runs the full mutation shards and extended fuzz. For a
manual candidate run, configure BOLTDB_NATIVE_RUNNER with a dedicated,
ephemeral Apple Silicon runner label. Restrict the native-release environment
to trusted revisions and protected tags. Follow the [guest prerequisites](../tests/reference/native/README.md).
An unsupported host fails preflight. The separate Linux job runs the proof
toolchain. A manual dispatch also needs Miri, ASan, extended fuzz and all
eight mutation shards. Run `python3 scripts/qualification.py --mutations
target/shards` against the original downloaded shard directories. Only
observed kills receive credit. A focused run cannot authorize publication.

Use `python3 scripts/qualification.py --candidate "$(git rev-parse HEAD)"`
to query the most recent dispatch for the exact pre-bump revision. This
needs authenticated read access via gh. The release script checks again
on resume. It invokes Cargo dry-run before tagging.

### Local publication

`scripts/release.sh --version <x.y.z> --local` (or `--finish vX.Y.Z --local`)
is an explicit operator decision for a host without a qualified dispatch
runner. It skips only the workflow_dispatch receipt: the tag and diff
verification (`qualification.py --release --local`), the strict evidence
validation before and after the bump, every local gate, the publish dry
run and the release-note rendering still run, and the skipped check is
announced on stderr. Without `--local` the script fails closed on a
missing, failed or stale dispatch. A local pass never becomes a hosted
approval; record the decision in the release notes.

### Deployment evidence

Run `python3 scripts/production_gate.py POLICY DIRECTORY` in a clean
checkout. Keep site evidence outside the repository. Supply trusted JSON
policy fields revision, site, declared_at (Unix seconds), max_age_seconds,
representative_bytes and limits (latency_ms, rss_bytes, file_bytes,
reopen_ms). DIRECTORY/report.json carries revision, site and sha256 keyed
by soak and canary. Hash each raw phase.jsonl file, including newlines.
Each line carries revision, site, phase, timestamp, positive reads and writes,
maxima with the same keys as limits, and a checks object of boolean results.
Each phase must cover all CHECKS in production_gate.py. Record actual
measurements at intervals up to five minutes for at least 24 hours per
phase, with canary limited to 72 hours. Exit 1 signals an observed failure
and 2 a blocked decision. Keep the original logs and policy under separate
site controls. Checksums detect altered files but do not authenticate the
operator. Synthetic test measurements never qualify a site.

Run `just mutation-module mutants compiler` to reproduce the storage
compiler review with cargo-mutants 27.1.0. Each reviewed replacement
must fail in the build phase at the recorded source line with the expected
missing Default diagnostic. The command checks the baseline, exact
assignment and raw logs. It does not publish a mutation score.
