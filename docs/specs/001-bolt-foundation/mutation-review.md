# Focused Gamma review, 2026-12-27

Candidate 6a48059, cargo-gamma 0.4.0, 64-bit macOS, automated review.
The interrupted run stopped at 313 of 7080. Its 48 survivors and three
timeouts identify sites, not a final score. Site filters include nearby
operators and all three field omissions at the ambiguous struct site.
The nine focused tests ran in one library binary. Two combined runs took
11.1 and 13.5 seconds with 46 successful hints each. A fresh build cache with four jobs also hit 46 hints in 20.6 seconds. The initial two
cursor controls survived before the tests and were killed afterwards.

| Module | Selected | Killed | Survived | Timed out | Isolated elapsed |
| --- | ---: | ---: | ---: | ---: | ---: |
| cursor | 6 | 6 | 0 | 0 | 4.6 s |
| db | 6 | 4 | 2 | 0 | 4.6 s |
| tx | 20 | 16 | 4 | 0 | 6.6 s |
| logger | 25 | 20 | 5 | 0 | 5.8 s |

The raw combined score is 46/57 (80.7%). Keep all survivors in the report.
A full campaign, the independent cargo-mutants budget and release gates
remain separate. No claim about the other mutation sites follows.

## Regression witnesses

- Closed cursors return TxClosed. Duplicate and descending keys reject
  the second item before invoking a callback on it.
- Invalid sizes fail before opening a file. A zero-length file with
  misaligned mapping fails before I/O. A populated file uses its stored
  size. RawDB::new must itself fail even if later freelist initialization
  would reject a default instance.
- A previously deeper subtree keeps its depth. Truncated element tables,
  keys, values and invalid nested buckets return Invalid without panic.
  Empty inline buckets contribute all three statistics. A real branch
  spanning multiple pages has a nonzero overflow count. These tests killed
  all three former timeouts at tx.rs lines 1334, 1335 and 1372.
- Gregorian month edges from year -800 through 2400 exercise negative
  eras and leap corrections independently of the conversion algorithm.

## Review checklist

Reopen the affected row whenever its assumptions change. Check source
locations, IDs and test witnesses against the JSON before updating the
selectors. A new survivor, timeout, missing case or uncovered site blocks
the fast run. An interrupted run cannot refresh its scheduling hints.

| ID | Change | Equivalence argument and reopening condition |
| --- | --- | --- |
| ab6b16cc18f0 | db 603, include lower equality | META_PREFIX is 16 + 64 = 80. The previous power-of-two check rejects 80. Recheck after format or validation changes. |
| 760fcaaa9c06 | db 604, include upper equality | 2^32 − 1 also fails the power-of-two check. Recheck if the upper limit or precedence changes. |
| 950dd4e96601 | tx 1322, include equal depth | Assigning the same integer leaves the maximum unchanged. Recheck if assignment gains side effects. |
| bceeb56c2f1e | tx 1322, test depth + 2 | The sole extra integer case is stored depth = depth + 1, which writes its existing value. Requires reachable tree depths below i64::MAX − 1 and the original assignment. |
| faf98780677a | tx 1352, unwrap suffix | InBucket::from_value already requires a complete bucket header in the same slice. Recheck if it accepts short input or the offset changes. |
| 81a7442bb889 | tx 1370, unconditional branch after leaf | All production stats paths use from_node_bytes, which rejects other flags. Recheck if another constructor can feed the walk. |
| e970501b0845, 9a01736ca66b | logger 333, positive instead of nonnegative | Only z = 0 differs. Rust truncates −146096 / 146097 to zero. Recheck division semantics and era constants. |
| 3b706bba62a5, 318e5420bede, 06df867f4041 | logger 336, decrement one divisor | The final integer year is identical for every day in the 400-year era. Repeat the enumeration below if any date arithmetic changes. |

Reproduce the exhaustive check over the reduced day domain with Python 3.
All intermediate quotients here have nonnegative operands.

```python
def year(d, a=1460, b=36524, c=146096):
    return (d - d // a + d // b - d // c) // 365

for d in range(146097):
    assert year(d) == year(d, a=1459) == year(d, b=36523) == year(d, c=146095)
```

## Coverage gaps in the fast campaign

The 2026-12-27 inventory from `cargo gamma list mutants --color never`
lists 7,097 candidates across 15 files before compiler exclusions. The
57 selected sites span four files. This is a selection count, not a measure
of code coverage. Other suites exercise these behaviors separately.

| Priority | Missing fast mutation scenarios | Required regression observation |
| --- | --- | --- |
| P0 | tx commit, rollback and failed data or metadata sync | Reopen after each fault and compare a complete committed snapshot, transaction ID and callback count. |
| P0 | freelist allocation, release ranges, overflow and rollback | Hold readers across commits. Reject reuse of every pinned page, then verify reclamation after readers close in both backends. |
| P0 | node split, spill, rebalance and nested bucket movement | Cross a separator with insertion and deletion. Check sorted reachability, child ownership and overflow extents after reopen. |
| P0 | page and meta decoding, consistency checks and recovery | Mutate sizes, offsets, IDs and checksums. Check fallback to the valid meta and rejection of conflicting ownership without panic. |
| P1 | cursor seek, next, prev, deletion and bucket boundaries | Check exact hits, gaps, end positions, mutation during iteration and nested bucket values. |
| P1 | database remapping, close, concurrent readers and writer errors | Preserve old-reader bytes and new-reader visibility. Check lock release and bounded completion. |
| P1 | bucket sequence, move and copy semantics | Compare persisted sequence and values with the pinned Go reference, including failed operations. |

Use deterministic in-process witnesses for quick iterations. Keep real
power loss, long concurrent schedules, cross-engine replay and complete
mutation runs as independent gates.

## Checking an equivalence review

The focused runner emits `equivalence-review.json` next to the unmodified
Gamma report. A reviewed ID must match its file, coordinates, operator and
replacement, and the reported file must match the checkout. Fingerprints
cover the reviewed files and supporting decoders listed in INPUTS. Even
unrelated edits in those files require review before updating fingerprints.

The checker evaluates the equality cases for page sizes, the reduced depth
comparisons and the complete Gregorian day domain. The two decoder arguments
remain source-based. Four killed controls exercise short headers, invalid
inline pages, external children and branch overflow. These controls cannot
prove all possible future callers satisfy the same preconditions. Review
the call paths again on changes, then rerun the affected module and all
modules. Never refresh a fingerprint solely to clear a failing check.

## Phase 105 storage samples

The separate module campaign covers selected examples from the gap table.
It does not close whole categories. The initial 28-site experiment detected
25 mutations. Adding explicit sync counts and a failed-sync retry caught
the skipped data sync and swallowed I/O error. The public rollback test
checks the outer closed-handle rejection. It cannot observe the redundant
inner RawTx::rollback error at tx.rs line 2289 because Tx::rollback already
checks the same state. The inner mutation survived the probe and is not
included in the public sample or counted as killed. Revisit with a direct
internal caller test before claiming that defensive path is covered.

The delivered Gamma sample checks the public rollback error propagation
at 2564, the other 27 original sites and two cursor controls also exercised
by the earlier loop. Keep the two campaigns separate when reporting totals.
Neither sample proves a complete storage migration or replaces the original
cargo-mutants budget.

## Freelist constructor controls

The Default replacements of new_array and new_hashmap fail compilation
with E0277 because Freelist requires an explicit backend. Preserve these as
unviable. Two independent local controls ran against passing baselines in a
disposable checkout of 978e4d6. Seeding the array cache with page 10 caused
free_double_free_errors to reject the first free. Starting the hashmap
free_pages_count at 1 caused hashmap_zero_count_skips_seeded_spans to
observe 1 instead of 0. Neither control changes the release mutation totals.

The separate `just mutation-module mutants constructors` replay detected
both wrong-backend replacements. Each baseline passed and each mutation
failed its constructor_backend assertion. These results apply only to
the temporary test implementations of Default. They cannot be added to
the production mutation score.

### Phase 119 reassessment

The Windows lock change occurs after page-size validation. The unchanged
DB guard still rejects non-powers of two before comparing the two bounds.
The focused DB run retained both reviewed boundary equivalents and killed
the remaining four replacements. Only the DB source fingerprint changed.
The production budget checks a fresh assignment and does not count
timeouts. The three storage files are conservatively classified as P0.
The two constructor exclusions require the pinned source, tool version,
replacement site and matching E0277 diagnostic.

### Phase 123 reassessment

The reader-pin test hook in db.rs changes code after page-size validation.
The preceding power-of-two check excludes both equality cases, 80 and
4,294,967,295. The dirty-path traversal in tx.rs changes how ancestors are
collected during commit. It leaves the maximum-depth update, minimum
bucket-header length check and leaf/branch decoder unchanged. The four
named transaction controls still kill the corresponding live mutants.

The new focused run retained the same 11 IDs, operators and positions.
46 of 57 were killed, with no timeouts or uncovered sites. Both affected
source fingerprints were renewed after automated review. This focused
report does not count toward the eight-shard production budget.

### Phase 124 storage replay

The 516-operator run had 446 detections, 24 misses, 37 compiler
rejections and 9 timeouts. Counting actual test failures gives 86/95
named and 446/479 overall. The 9 unresolved timeouts block acceptance.

Of 33 original misses or timeouts, 12 expressions disappeared in the
element-slice, header-decoding and page-count changes. They have no
new detection result. Of the 21 retained operators, 19 were detected
in the focused replay. Two more inline-header controls were detected.
The following two remained observable as misses in the raw report.

* At node.rs:444 the minimum per page is exactly 2 in common/types.rs.
  Multiplying by 2 and adding 2 each yield a split bound of 4.
  Revisit if the minimum changes.
* At node.rs:600 replacing AND with OR adds calls for a branch with
  count other than one or a leaf with count one. In both cases
  collapse_root returns before touching the page source, sink or arena.
  Revisit if its early return or either predicate changes.

Neither case is counted as a kill or whitelisted in production. The
expanded module campaign includes the 21 detected operators alongside
the prior 15. The range-release loop now has a finite iteration count
even if a replacement stops advancing the retained prefix. Its source
fingerprint changed only for that loop and its invariant comment.
The constructor exclusions still require the same two exact sites and
compiler diagnostics. The remaining 35 compiler rejections from the
historical report have no automatic production exemption.

### Phase 125 compiler diagnostics

The [review inventory](../../../scripts/mutation-compiler-review.json)
pins the full replacement text, site, expected type and source digest.
A cargo-mutants 27.1.0 replay on the current sources produced 37
build failures. Each generated expression requires a missing Default
implementation. This is a compile-time property, not behavioral coverage.

| File | Count | Why the generated value does not exist |
| --- | ---: | --- |
| freelist.rs | 3 | The backend constructors choose a concrete representation. A snapshot is built from actual allocator state. |
| node.rs | 12 | An arena creates slot and generation identities. Composite returns still require a NodeId or NodeSlot. |
| cursor.rs | 22 | The proposed return requires a cursor, bucket, mapped entry, mapped page or arena identity. The generic with_root function also has no Default bound on its result. |

Qualification checks the exact compiler diagnostic on the changed line
and requires a build-only Cargo exit 101. Revisit the inventory if an
implementation, source position, generated expression or tool changes.
The replay cannot authorize an equivalent survivor or cover a timeout.

### Full storage assignment on 753b4dd

The initial eight shards ran 470 operators, with 430 detections, 37
confirmed build failures, one miss and two timeouts. Both timeouts
occurred during concurrent test activity. A single-worker diagnostic
run caught the line 452 arithmetic change with the fill-percent and
bucket-statistics assertions. Line 444 still survived.

The final assignment replaced all 59 outcomes of shard 3/8 with its
complete retry at the original 120-second minimum. The other seven
shard receipts were unchanged. All eight operator sets were identical
to the first assignment. No diagnostic result was added to the score.

| Metric | Result |
| --- | ---: |
| Detected by tests | 431 |
| Compiler failure with verified E0277 | 37 |
| Missed | 2 |
| Timeout | 0 |
| Named budget | 93/95 |
| Overall budget | 431/433 |

The ordinary budget passed. SC-032 still rejects the two NodeArena
operators at 444:47 and 600:30. See Phase 124 above for their arguments.
Independent review is outstanding. Neither operator is excluded from
the denominator or converted into a passing test.

Review inputs for cargo-mutants 27.1.0 on Rust 1.95.0

- Revision `753b4ddd78e83f7bcf8b33c1445d09b1cbc5b5fd`
- Final shard 3/8 digest `07e82badb08492c2bc3e3bf90290f68ff20007ccba3db4164409a79ed616e606`
- src/node.rs SHA-256 `70cdfd6a0d27bb87f098a73dd54fa76307f0b20554626c67c550c9edb9070c27`
- src/common/types.rs SHA-256 `ba77e493107004d74d1da6234f596f47a1d68e7c7a7f4e26f0de0acc602407e8`

Local raw output is retained under `target/qualification-753b4dd/`.
The prior attempt is under `shards-initial/` and the retry set is under
`shards/`. The local checker was updated separately from the storage
snapshot. These receipts cannot qualify a different commit.

## Phase 126 independent decision procedure

Before dispatch, inspect the exact PR head and the two Phase 124 arguments.
Check the minimum-key constant and evaluate both expressions for every
entry count. For the root case check leaf and branch roots with zero, one
and multiple entries. Verify that the additional calls cannot mutate
the arena, read the source, notify the sink or change the result before
the second guard returns. Reject the pair if either argument fails.

An independent project collaborator who accepts both arguments can submit
an **Approve** review on that commit with this single line as the body
(substitute the full 40-character commit SHA).

    SC-032 approve NodeArena split and rebalance equivalence at <SHA>

This covers only the two named replacements. The production workflow
reads the approval directly from GitHub. It never treats this procedure
or local test fixtures as approval. Keep the PR open during qualification.

## Phase 128 node and cursor controls

The Phase 126 approval is specific to the historical source. It does
not apply to the revised tree. Keep the two prior misses unresolved in
the old report. The split guard and clamp now share the same right-side
reservation. Root eligibility is checked once by collapse_root. Exercise
the new comparisons, both sides of the split boundary, single-child
lookup failures and leaf and branch no-ops before running the full
assignment. Recheck all compiler failures against the new source pins.

The dispatch on b2c67ab timed out on forward branch traversal in shard
7. The log showed a failed test followed by a scan that kept waiting for
EOF. Bound both measurement loops to the exact fixture size and require
EOF on the next call. Independently compare every forward step on a
multi-leaf tree with 4 KiB pages, regardless of host page size.

## Local B+tree campaign on 2026-12-30

All eight cargo-mutants 27.1.0 shards ran at `c95b82cb4cde04935862a3235da9139df9f7a514`.
The independent inventory and the outcome logs agreed on all 465 operators
in node, cursor and freelist. All 428 viable mutations were caught,
including 90 in the named functions. There were zero misses, timeouts
or equivalence exceptions. The 37 unviable edits matched the reviewed
compiler diagnostics and source pins. They contribute no detections.

| Shard | Assigned | Caught | Compiler rejected | Receipt digest |
|---|---:|---:|---:|---|
| 0/8 | 59 | 57 | 2 | `4452468efd7a77ac0207ed5a6aead27e6f3871aab82199162158625b26b4f3e9` |
| 1/8 | 59 | 58 | 1 | `df85a29ca2fe64e37b10e38d2de5222e887f39fc95e041d5979518ac5bbdfb81` |
| 2/8 | 59 | 55 | 4 | `b31ef1119183d24a8b300d933df832c6dccf796c77811289d1a844c016b857b0` |
| 3/8 | 59 | 53 | 6 | `58c79f1b7e1b38ed9798ee3b16f094a54c1a78cf37773f38b4ba879112f305f5` |
| 4/8 | 59 | 57 | 2 | `76b2bcb7b5db961c0df816ae55480aaf1ebdf31157b8b76d997711b6a3a531bc` |
| 5/8 | 59 | 56 | 3 | `e04af5a70488ed641cd3fe3d8e5b6d048a717f794229f48ea6c9b680bcfdd868` |
| 6/8 | 59 | 45 | 14 | `4bffbefc4b22b60aef4df1f43866f8cb93b8347a42e8970ab39ffedc3ed8bc70` |
| 7/8 | 52 | 47 | 5 | `07b101cdd4e29be3de021ddd3fec2369d7904818822d6206c230201b5ddb170f` |

The two earlier misses are retained in the historical record above.
The redundant minimum-key multiplication and the duplicate root
eligibility check were removed. The remaining `&&` in rebalance compares
size and entry count. Changing it to `||` at src/node.rs:594 was caught.
The timing change affects only the commit-cost binary, which the production
mutation command already excludes. The storage code, mutation scripts
and other tests are identical. The receipts remain bound to their
original commit. A hosted dispatch on the final pre-bump commit is
still required.

Local shard logs and receipts are under `target/ci524/shards133/`.
Recheck them at their recorded revision with
`python3 scripts/qualification.py --mutations <absolute-shard-directory>`.
