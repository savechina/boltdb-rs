#!/usr/bin/env bash
set -euo pipefail

root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$root"

python3 - <<'PY'
import pathlib
import re
import sys

root = pathlib.Path.cwd()
marker = "PANIC-ALLOW"
assert_re = re.compile(r"(?<!debug_)\b(assert(?:_eq|_ne)?!)")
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
        if not assert_re.search(line):
            continue
        checked += 1
        if not any(
            marker in rows[prev][1]
            for prev in range(max(0, pos - 2), pos)
        ):
            violations.append(f"{path}:{line_no}: missing {marker} on production assert: {line.strip()}")
    for pos in marker_positions:
        if not any(assert_re.search(rows[next_pos][1]) for next_pos in range(pos + 1, min(len(rows), pos + 3))):
            line_no = rows[pos][0]
            violations.append(f"{path}:{line_no}: stale {marker} marker (no adjacent assert)")

if violations:
    print("Panic allowlist violations:", file=sys.stderr)
    print("\n".join(violations), file=sys.stderr)
    sys.exit(1)

print(f"panic allowlist ok: {checked} audited production assert(s)")
PY
