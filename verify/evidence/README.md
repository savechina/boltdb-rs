# External bbolt equivalence bundle

This directory is the consumer-runnable evidence bundle for the pinned Go
reference and this Rust port. It does not replace the repository's normal
correctness tests; it packages their traceability, inputs, commands, and
machine-readable results.

## Pinned reference

- Product: etcd-io/bbolt
- Version: v1.4.0
- Revision: `0d516858c4bad9ad7c7ccb637adc32bcd78ca8cb`

The Rust dependency remains `boltdb-rs`; its public library/import path is
`boltdb`. The manifest records the Cargo revision and tool versions.

## Files

| Path | Purpose |
|---|---|
| `manifest.json` | Pinned revisions, implementation tree digest, tool versions, dataset inventory, comparator profiles, commands, and report location. |
| `conversion-ledger.json` | Authoritative mapping from Go tests, examples, benchmarks, workflows, and module boundaries to Rust artifacts and evidence. |
| `datasets/*.json` | Deterministic operation sequences, seeds, options, expected outcomes/errors, invariants, and SHA-256 hashes. |
| `schemas/*.json` | Versioned dataset, result, error, comparator, manifest, ledger, provenance, and report contracts. |
| `verification-report.json.gz` | Lossless gzip archive of the original UTF-8 JSON produced by the runner. |
| `fuzz/last-run.json` | Latest machine-readable pre-release fuzz evidence: targets, seeds, run limits, sanitizer mode, runtime-derived instrumentation, status, and minimized failures. |
| `fuzz/weekly-last-run.json` | Latest scheduled weekly extended fuzz evidence: 200,000 runs per target, workflow-run provenance, runtime-derived instrumentation, and pass status. |
| `kani/last-run.json` | Latest skip-free Kani bounded-harness gate marker: pinned Kani/CBMC/Rust toolchain, implementation revision and guard-tree digest, harness count, PASS verdict, no-skip flag, reproducible configuration digest, and freshness-checked provenance. |
| `performance/last-run.json` | Revision- and guard-tree-digest-bound host fingerprint, allocation probes, lock-hold probes, measured Criterion means/baselines/ratios for all six required cases, and the same-host 5% budget command. |

## Run the bundle

Use a clean checkout of bbolt at the exact revision above:

```sh
./scripts/make-verification-datasets.py
./scripts/validate-verification.py
scripts/run-verification.sh \
  --bbolt-dir /absolute/path/to/bbolt-v1.4.0 \
  --output-dir target/verification \
  --profile smoke
```

The runner validates Cargo identity, runs all direct/grouped examples, executes
the pinned bbolt root/internal suite, builds a report, updates latest evidence
in the ledger, re-runs verification contract tests, and performs a strict
artifact audit. Use `--profile release` for the full Rust `cargo nextest run`.

## Revision freshness

`manifest.json` and `verification-report.json.gz` record the Rust package revision
and the `implementation_tree_digest` (SHA-256 over the git tree entries of the
manifest guard paths in `scripts/evidence_guard.py`) that produced the evidence.
The fuzz, Kani, and performance markers record their own revision and guard-tree
digest; the weekly extended fuzz marker records the digest of its recorded
revision. `tests/verification_contract.rs` and `scripts/validate-verification.py`
fail when a recorded digest differs from the checked-out HEAD tree digest for
its guard set, and reject a dirty guard tree regardless of the recorded
revision; commits that leave a guard set's tree entries unchanged (docs, CI,
developer tooling, rebases, or an evidence-only commit) keep that evidence
fresh. Only the guard paths in `scripts/evidence_guard.py` are evidence inputs;
for example developer facades and `scripts/release.sh` are not.
`scripts/refresh-verification-evidence.py` aligns revisions and cross-file
hashes after the gates have actually been rerun; it refuses dirty guard trees
and stale artifact digests instead of masking them.

Evidence-bearing landings MUST follow the two-commit sequence (FR-069/SC-039):

1. Land the guarded implementation and documentation changes first as an
   implementation commit containing no `verify/evidence/*` files.
2. On the clean tree at that revision, regenerate `manifest.json`,
   `verification-report.json.gz`, the `fuzz`/`kani`/`performance` markers, and the
   requirements traceability appendix, then commit only `verify/evidence/*` as
   the evidence commit.

`scripts/write-kani-evidence.py` refuses to write the Kani marker while any Kani
guard path (the `kani` set in `scripts/evidence_guard.py`: `src`,
`verify/formal/kani`, `scripts/verify.sh`, `scripts/write-kani-evidence.py`,
`scripts/evidence_guard.py`, `Cargo.toml`, `Cargo.lock`) is dirty.
`scripts/validate-verification.py` rejects a digest mismatch or a Kani, fuzz, or
performance marker recorded at HEAD when its guard tree is dirty; the negative
probes in `tests/verification_contract.rs` pin both refusals. A marker must
never name a revision at which its harness set does not compile.

## Comparator rules

Comparators are explicit, never inferred:

- `file-bytes` requires exact file bytes (or a canonical durable inventory when
  declared by the dataset) for compatibility fixtures and copies.
- `semantic-event` compares ordered workflow events and final visible state.
- `error-kind` compares the pinned public Rust error variant with the declared
  Go observable failure class.

Benchmark wall-clock values are not transferred between Go and Rust. They are
workload/data-shape inputs here; performance acceptance remains the separate
same-host Criterion baseline governed by FR-044.

## Ledger and provenance

A ledger row records the source entry/anchor, extracted contracts, dataset or
fixture, executable Rust artifact(s), named test targets, coverage class,
comparator, latest status, and provenance. `direct`, `represented`, and
`benchmark-derived` rows must have executable evidence; `excluded` rows must
cite FR-010. Broad Rust artifacts may cover related Go cases, but every covered
contract is listed. The report builder executes the named targets (and public
examples) and rejects rows whose evidence is only a global pass flag.

Rebuilding the ledger from the parity matrix preserves each row's prior
`latest` status, so a matrix regeneration never resets a real run to `pending`.
To reconcile statuses against an already-published report without a pinned
checkout, run:

```sh
python3 scripts/build-verification-report.py \
  --sync-ledger-from verify/evidence/verification-report.json.gz
```

Any materially LLM-assisted artifact records model/tool/version, task or prompt
digest, human reviewer/date, and evidence links. Generation alone is never
accepted as correctness, format compatibility, memory safety, or Go equivalence.

## Failure policy

A missing pinned revision, invalid dataset hash, schema violation, unnamed
comparator, stale/pending release row, incomplete provenance, missing, stale,
non-PASS, or skipped Kani gate marker, or failed command blocks release.
Failure rows retain expected/actual evidence, logs, hashes, and a reproduction
command.


### Read the raw report

The repository tracks only the gzip archive. Read the original JSON
without creating a cache or requiring Git LFS.

```sh
python3 scripts/verification_report.py | jq '.verdict, (.rows | length)'
```

To export a plain copy for another tool, run the following from the repository root.

```sh
mkdir -p target/verification
python3 scripts/verification_report.py > target/verification/verification-report.json
```

The verification runner also writes that plain file in its selected output
directory. The archive is the only published input for strict validation,
release resume and metadata refresh. A local export is never a fallback.
Reconciliation with `--sync-ledger-from` accepts either plain JSON or gzip.
