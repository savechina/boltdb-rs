"""Render the GitHub release body from one changelog section."""
import argparse
from pathlib import Path
import re

CHANGELOG = Path(__file__).resolve().parents[1] / "CHANGELOG.md"


def render(text, version, *, unreleased=False):
    if not re.fullmatch(r"[0-9]+\.[0-9]+\.[0-9]+", version):
        raise ValueError("expected a numeric X.Y.Z version")
    label = "Unreleased" if unreleased else version
    heading = rf"^## \[{re.escape(label)}\](?: - \d{{4}}-\d{{2}}-\d{{2}})?[ \t]*$"
    matches = list(re.finditer(heading, text, re.M))
    if len(matches) != 1:
        raise ValueError(f"expected exactly one ## [{label}] section in CHANGELOG.md")
    changes = re.split(r"^## \[", text[matches[0].end():], maxsplit=1, flags=re.M)[0].strip()
    if not changes:
        raise ValueError(f"empty ## [{label}] section in CHANGELOG.md")
    return f"""## Installation

```toml
[dependencies]
boltdb-rs = "{version}"
```

The package name is `boltdb-rs`. Import it as `boltdb` in Rust.

## Changes

{changes}

## Links

- [crates.io](https://crates.io/crates/boltdb-rs/{version})
- [API documentation](https://docs.rs/boltdb-rs/{version}/boltdb/)
- [Repository](https://github.com/savechina/boltdb-rs)
"""


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("version")
    parser.add_argument("--unreleased", action="store_true", help="preview the pending changes")
    args = parser.parse_args()
    try:
        print(render(CHANGELOG.read_text(encoding="utf-8"), args.version,
                     unreleased=args.unreleased), end="")
    except ValueError as error:
        raise SystemExit(f"error: {error}") from error
