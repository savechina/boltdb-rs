#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Audit the production panic/assert allowlist: every production `assert!`/
`assert_eq!`/`assert_ne!`/`panic!` must carry a PANIC-ALLOW marker, markers
must not go stale, and exactly one audited production panic! (the
DefaultLogger::panic hook) is permitted. The audit also inventories the rest
of the FR-015 panic-source surface: `.unwrap()`/`.expect(...)`/
`unreachable!`/`todo!`/`unimplemented!` are hard violations in production
code, and unchecked index/slice expressions (`expr[...]`) are allowed only
next to an INVARIANT(indexing) marker (mirroring the deny-by-lint gate for
clippy::indexing_slicing).

usage: scripts/check-panic-allowlist.sh

options:
  -h, --help      show this help and exit

notes:
  takes no arguments; any argument is rejected

exit codes:
  0  allowlist holds
  1  violation found
  2  usage error
USAGE
}

for arg in "$@"; do
  case "$arg" in
    -h|--help) usage; exit 0 ;;
    *) echo "error: unknown argument: $arg" >&2; echo "run with --help for usage" >&2; exit 2 ;;
  esac
done

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

python3 - <<'PY'
import pathlib
import re
import sys

root = pathlib.Path.cwd()
marker = "PANIC-ALLOW"
index_marker = "INVARIANT(indexing)"
assert_re = re.compile(r"(?<!debug_)\b(assert(?:_eq|_ne)?!)")
panic_re = re.compile(r"\bpanic!\s*\(")
unwrap_re = re.compile(r"\.unwrap\s*\(\s*\)")
expect_re = re.compile(r"\.expect\s*\(")
bail_macros_re = re.compile(r"\b(?:unreachable|todo|unimplemented)!\s*\(")
index_re = re.compile(r"[\w\)\]]\[")
string_re = re.compile(r'"(?:[^"\\]|\\.)*"|b?\'(?:[^\'\\]|\\.)\'')
cfg_test_re = re.compile(r"^\s*#\[cfg\([^]]*\btest\b[^]]*\)\]\s*$")


def production_lines(path):
    lines = path.read_text().splitlines()
    result = []
    index = 0
    while index < len(lines):
        line = lines[index]
        if cfg_test_re.match(line):
            lookahead = index + 1
            while lookahead < len(lines) and (
                not lines[lookahead].strip() or lines[lookahead].lstrip().startswith("#[")
            ):
                lookahead += 1
            if lookahead < len(lines) and re.match(r"^\s*(?:pub\s+)?mod\s+\w+", lines[lookahead]):
                depth = 0
                started = False
                cursor = lookahead
                while cursor < len(lines):
                    depth += lines[cursor].count("{")
                    if "{" in lines[cursor]:
                        started = True
                    depth -= lines[cursor].count("}")
                    cursor += 1
                    if started and depth == 0:
                        break
                index = cursor
                continue
        result.append((index + 1, line))
        index += 1
    return result


violations = []
checked = 0
audited_panics = 0
indexed_sites = 0
for path in sorted((root / "src").rglob("*.rs")):
    if path.name in {"formal_pin.rs", "testing.rs"}:
        continue
    rows = production_lines(path)
    positions = {line_no: pos for pos, (line_no, _) in enumerate(rows)}
    marker_positions = set()
    for pos, (line_no, line) in enumerate(rows):
        if marker in line:
            marker_positions.add(pos)
        stripped = line.lstrip()
        if stripped.startswith("//") or re.match(r"\s*const _: \(\) = (::core::)?assert!", line):
            continue
        is_assert = assert_re.search(line)
        is_panic = panic_re.search(line)
        if not is_assert and not is_panic:
            continue
        checked += 1
        audited = any(
            marker in rows[prev][1]
            for prev in range(max(0, pos - 2), pos)
        )
        if not audited:
            violations.append(f"{path}:{line_no}: missing {marker} on production assert/panic: {line.strip()}")
        if is_panic and any(
            marker in rows[prev][1] and "DefaultLogger::panic" in rows[prev][1]
            for prev in range(max(0, pos - 2), pos)
        ):
            audited_panics += 1
    for pos in marker_positions:
        if not any(
            assert_re.search(rows[next_pos][1]) or panic_re.search(rows[next_pos][1])
            for next_pos in range(pos + 1, min(len(rows), pos + 3))
        ):
            line_no = rows[pos][0]
            violations.append(f"{path}:{line_no}: stale {marker} marker (no adjacent assert/panic)")

    # FR-015 panic-source inventory: unwrap/expect/bail macros are hard
    # violations in production code (lib.rs denies them by lint as well).
    for pos, (line_no, line) in enumerate(rows):
        stripped = line.lstrip()
        if stripped.startswith("//") or stripped.startswith("///") or stripped.startswith("//!"):
            continue
        code = string_re.sub('""', line)
        for pattern, label, allowance in (
            (unwrap_re, ".unwrap()", "clippy::unwrap_used"),
            (expect_re, ".expect(", "clippy::expect_used"),
            (
                bail_macros_re,
                "unreachable!/todo!/unimplemented!",
                None,
            ),
        ):
            if not pattern.search(code):
                continue
            # FR-015 allows a call-site only through a documented invariant plus
            # an explicit lint allowance (fn-header style: both within reach).
            if allowance is not None and any(
                allowance in rows[prev][1]
                for prev in range(max(0, pos - 60), pos)
            ) and any(
                "INVARIANT" in rows[prev][1]
                for prev in range(max(0, pos - 60), pos)
            ):
                continue
            violations.append(
                f"{path}:{line_no}: production {label} is a panic source (FR-015)"
            )

    # FR-015 unchecked indexing inventory: every index/slice expression must
    # carry a documented invariant allowance (mirrors deny(clippy::indexing_slicing)).
    for pos, (line_no, line) in enumerate(rows):
        stripped = line.lstrip()
        if stripped.startswith("//"):
            continue
        code = string_re.sub('""', line)
        if "indexing_slicing" in line:
            continue
        if index_re.search(code):
            indexed_sites += 1
            audited_index = any(
                index_marker in rows[prev][1]
                or "allow(clippy::indexing_slicing)" in rows[prev][1]
                for prev in range(max(0, pos - 45), pos)
            )
            if not audited_index:
                violations.append(
                    f"{path}:{line_no}: unchecked index/slice without {index_marker}: {line.strip()}"
                )

if audited_panics != 1:
    violations.append(
        f"expected exactly 1 audited production panic! (DefaultLogger::panic), found {audited_panics}; "
        "re-audit, then update the pinned expectation in scripts/check-panic-allowlist.sh"
    )

if violations:
    print("Panic allowlist violations:", file=sys.stderr)
    print("\n".join(violations), file=sys.stderr)
    sys.exit(1)

print(
    f"panic allowlist ok: {checked} audited production assert(s)/panic(s), {audited_panics} panic(s), "
    f"{indexed_sites} documented index/slice site(s), 0 unwrap/expect/bail-macro sites"
)
PY
