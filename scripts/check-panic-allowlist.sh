#!/usr/bin/env bash
set -euo pipefail

usage() {
  cat <<'USAGE'
Audit the production panic/assert allowlist: every production `assert!`/
`assert_eq!`/`assert_ne!`/`panic!` must carry a PANIC-ALLOW marker, markers
must not go stale, and exactly one audited production panic! (the
DefaultLogger::panic hook) is permitted.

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
assert_re = re.compile(r"(?<!debug_)\b(assert(?:_eq|_ne)?!)")
panic_re = re.compile(r"\bpanic!\s*\(")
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

if audited_panics != 1:
    violations.append(
        f"expected exactly 1 audited production panic! (DefaultLogger::panic), found {audited_panics}; "
        "re-audit, then update the pinned expectation in scripts/check-panic-allowlist.sh"
    )

if violations:
    print("Panic allowlist violations:", file=sys.stderr)
    print("\n".join(violations), file=sys.stderr)
    sys.exit(1)

print(f"panic allowlist ok: {checked} audited production assert(s)/panic(s), {audited_panics} panic(s)")
PY
