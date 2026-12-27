"""Smoke test with generated data or a trusted offline snapshot copied into private storage."""
import argparse
import filecmp
import json
from pathlib import Path
import shutil
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]


def verify(work, source):
    def run(*args, **kw):
        subprocess.run(args, cwd=work, check=True, **kw)

    oracle = work / "oracle"
    subprocess.run(["go", "build", "-mod=readonly", "-o", oracle, "./interop"],
                   check=True, cwd=ROOT / "tests/go")
    original = work / "original.db"
    if source is None:
        run(oracle, "write_nested", original)
    else:
        if not source.is_file():
            raise ValueError("expected a regular offline database snapshot")
        shutil.copyfile(source, original)
    run(oracle, "check", original)
    with (work / "expected.json").open("wb") as out:
        run(oracle, "dump", original, stdout=out)
    shutil.copyfile(original, work / "working.db")
    shutil.copyfile(ROOT / "tests/common/replay.rs", work / "replay.rs")
    shutil.copyfile(ROOT / "scripts/migration-probe.rs", work / "main.rs")
    (work / "Cargo.toml").write_text(f"""
[workspace]
[package]
name = "migration-probe"
version = "0.0.0"
edition = "2024"
[[bin]]
name = "migration-probe"
path = "main.rs"
[dependencies]
boltdb-rs = {{path = {json.dumps(str(ROOT))}}}
serde_json = "1"
""")
    run("cargo", "run", "--quiet")
    for name in ("backup.db", "working.db"):
        if name == "working.db":
            shutil.copyfile(original, work / name)
        run(oracle, "check", name)
        path = work / (name + ".json")
        with path.open("wb") as out:
            run(oracle, "dump", name, stdout=out)
        if not filecmp.cmp(work / "expected.json", path, shallow=False):
            raise ValueError(f"logical state differs after restore of {name}")
    print("Go → Rust → Go snapshot, backup and rollback checks passed")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("snapshot", nargs="?", type=Path)
    args = parser.parse_args()
    with tempfile.TemporaryDirectory() as temp:
        verify(Path(temp), args.snapshot)
