# Foundation Requirements-Quality Checklist: Bolt Foundation Port

**Purpose**: Review the written requirements for performance and resource safety, concurrency and recovery, and compatibility/documentation boundaries before release acceptance.
**Created**: 2026-12-06
**Feature**: [spec.md](../spec.md)
**Depth**: Formal release gate
**Audience / Timing**: Release and PR reviewers after implementation convergence

**Review Ownership**: This checklist is a reviewer-owned requirements-quality review artifact. Mark an item `[x]` only when the reviewer determines the requirements-quality criterion is satisfied.
**Marker Semantics**: `[x]` means the criterion has been reviewed and satisfied for requirements quality. It does not mean implementation work is complete.
**Tick Rule**: Tick an item only when its cited test or artifact exists and passes; evidence notes must name the passing test (ERF-013).

## Performance and Resource-Safety Completeness

- [X] CHK001 Are committed-read zero-copy requirements defined across point lookup, ordered range traversal, nested buckets, multipage traversal, and transaction export? [Completeness, Spec FR-033/FR-044]
- [X] CHK002 Is the lifecycle of an immutable mapping snapshot specified from transaction creation through teardown when a writer has replaced the database's current mapping? [Completeness, Spec FR-033/FR-039/FR-043]
- [X] CHK003 Are open-time and commit-time mapping requirements both covered, including mandatory mapping behavior and prohibition of file-read fallback? [Completeness, Spec FR-046/SC-020]
- [X] CHK004 Is the acceptance method for proving the absence of per-record mapping-byte copies specified precisely enough to distinguish structural proof from instrumentation? [Clarity, Spec FR-044/SC-018]
- [X] CHK005 Are all required release-benchmark workload families enumerated: point reads, range scans, writes, remap churn, and concurrent readers/writers? [Completeness, Spec FR-044/SC-018]
- [X] CHK006 Are baseline creation, same-host comparison, and the 5% regression threshold defined with enough precision to determine release acceptance? [Measurability, Spec FR-044/SC-018]
- [X] CHK007 Are performance requirements consistently ordered after correctness, recovery, compatibility, memory-safety, and documentation gates? [Consistency, Spec FR-025/FR-044]
- [X] CHK008 Are teardown requirements defined for every mapping, transaction-derived handle, synchronization resource, and stale handle chain? [Completeness, Spec FR-039]
- [X] CHK009 Is the scope of retained low-level mapping and lifetime-branding boundaries enumerated with required ownership, bounds, alignment, truncation/remap, and aliasing criteria? [Completeness, Spec FR-045]

## Concurrency and Recovery Completeness

- [X] CHK010 Are serialized writable transactions and concurrent read transactions specified consistently across process-level and thread-level access models? [Consistency, Spec FR-006/FR-014/FR-032]
- [X] CHK011 Are incompatible-access requirements explicit about waiting, timeout, actionable failure, and preservation of the database file? [Completeness, Spec FR-014/US4]
- [X] CHK012 Are sharing, moving, mutation synchronization, and lock-ordering requirements defined for transaction-derived handles? [Completeness, Spec FR-032/FR-040]
- [X] CHK013 Are stale transaction, bucket, cursor, and cloned-handle outcomes defined after transaction completion or database close? [Completeness, Spec FR-018/FR-039]
- [x] CHK014 Are old-reader requirements exact across writer growth, replacement mapping, simultaneous reader export, writer progress, and release of the last snapshot reference? [Completeness, Spec FR-043/SC-017] — re-certified: reader_pin_is_atomic_with_snapshot_under_writer_release (passes, T343)
- [X] CHK015 Are failed commit-time mapping requirements complete for committed state, mapping generation, metadata selection, freelist visibility, and existing reader snapshots? [Completeness, Spec FR-046/SC-020]
- [X] CHK016 Are requirements defined for selecting one valid metadata copy without overwriting the only valid durable state during recovery? [Completeness, Spec FR-003/US1]
- [x] CHK017 Are rollback, rejected operation, abandoned transaction, and failed managed-commit outcomes consistently specified as preservation of the last valid committed state? [Consistency, Spec FR-008/FR-019] — re-certified: data_sync_failure_keeps_previous_state (passes, T343)
- [x] CHK018 Are durable-commit-boundary and interrupted-process requirements explicit about what must be present or absent after reopen? [Completeness, Spec US2/FR-008] — re-certified: non_growing_commit_syncs_data_before_meta (passes, T343)
- [X] CHK019 Are close/reopen requirements explicit about idempotent close, resource release, lock release, and reopening while another handle remains alive? [Completeness, Spec FR-017/FR-039]
- [X] CHK020 Are batch coalescing, delay, size limit, idempotent callback, solo retry, atomic group commit, and per-caller result requirements complete? [Completeness, Spec FR-037]

## Documentation and Compatibility Boundaries

- [X] CHK021 Does the architecture-documentation requirement cover every foundational durable state, transition, allocation/free-space model, transaction flow, ownership model, concurrency boundary, and low-level safety boundary? [Completeness, Spec FR-022/SC-009]
- [X] CHK022 Is ownership between internal architecture documentation and durable byte-layout documentation defined without allowing contradictory format definitions? [Clarity, Spec FR-022/FR-016]
- [X] CHK023 Does the API compatibility requirement define every standard export, signature, ownership rule, lifetime rule, error mapping, missing-result mapping, unsupported alias, and runnable sample shape? [Completeness, Spec FR-028/SC-014]
- [X] CHK024 Is the prohibition on exposing durable-layout and raw-transaction representations complete across page, inode, element, bucket, transaction, FFI, and low-level binding categories? [Completeness, Spec FR-030]
- [X] CHK025 Are in-scope statistics and copy/write-to-database workflows explicitly separated from excluded administrative, diagnostic, repair, inspection, and logging capabilities? [Completeness, Spec FR-010/SC-015]
- [X] CHK026 Is the compatibility reference revision pinned, with an explicit review requirement before fixtures or behavior move to another revision? [Completeness, Spec FR-027/SC-013]
- [x] CHK027 Are all upstream test, example, and benchmark entry-point classifications required to be complete, traceable, executable when in scope, and justified when excluded? [Completeness, Spec FR-042/SC-016] — re-certified: differential_replay_matches_go_and_writes_corpus_on_mismatch (passes, T343)
- [X] CHK028 Are bidirectional compatibility requirements complete for all supported format features, inline and overflow records, nested buckets, freelists, and multipage files? [Completeness, Spec FR-016/FR-021/SC-005]
- [X] CHK029 Is the canonical struct and field taxonomy required consistently across source-facing contracts, data-model documentation, and internal state naming? [Consistency, Spec FR-041]
- [X] CHK030 Are dependency acceptance criteria for replacing a low-level boundary complete across maintenance durability, adoption, MSRV policy, platform validation, and dependency-graph auditability? [Completeness, Spec FR-045]
- [X] CHK031 Is the feature-to-dependency support matrix and every public/internal lifecycle model required before foundation completion? [Completeness, Spec FR-039]

## Acceptance Quality and Ambiguity Control

- [X] CHK032 Can zero-copy, non-blocking remap, bounded regression, benchmark baseline, and no-per-record-copy criteria each be objectively accepted without relying on subjective language? [Measurability, Spec FR-043/FR-044/SC-017/SC-018]
- [X] CHK033 Are the terms “actionable,” “sufficiently,” “sound,” and “resource safe” defined by reference-equivalent behavior, explicit criteria, or an owning contract? [Clarity, Spec FR-002/FR-015/FR-032/FR-039]
- [X] CHK034 Is the phrase “mapping resources are absent after all references end” defined with an observable teardown acceptance boundary? [Clarity, Spec FR-043/SC-017]
- [X] CHK035 Are cross-platform lock, page-size, mapping-failure, permissions, symlink, and mlock growth requirements consistently addressed rather than left platform-implicit? [Coverage, Spec FR-014/FR-036/FR-046]
- [X] CHK036 Are the default zero-copy requirement, retained low-level boundary allowance, and long-term zero-low-level-boundary target documented without contradiction? [Consistency, Spec FR-033/FR-045]

## Notes

- Mark items `[x]` only after review confirms the requirement-quality criterion is satisfied.
- Leave items unchecked when they still require clarification, correction, or reviewer evaluation.
- `$speckit-implement` reads checklist checkbox state as a gate and must not modify markers.
- `checklists/requirements.md` has a separate built-in lifecycle maintained by `$speckit-specify` and `$speckit-clarify`.
- This checklist intentionally combines all requested focus areas into one formal release-gate artifact.
