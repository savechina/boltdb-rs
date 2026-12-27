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
