"""Replay TLC's two unauthorized transaction finishes against the real crate."""
import hashlib
import json
import os
from pathlib import Path
import re
import subprocess
import tempfile

ROOT = Path(__file__).resolve().parents[1]
SPECS = ROOT / "verify/specs"


def action(trace):
    errors = re.findall(r"^Error: Invariant (\w+) is violated", trace, re.M)
    states = re.split(r"^State \d+:.*$", trace, flags=re.M)[1:]
    actors = [dict(re.findall(r'(phase|actor) = "(\w+)"', state)) for state in states]
    if (errors != ["ManagerOnly"] or len(actors) != 2
            or actors[0] != {"phase": "callback", "actor": "none"}
            or actors[1].get("actor") != "clone"):
        raise ValueError("unexpected TLC manager counterexample")
    return {"committed": "commit", "aborted": "rollback"}[actors[1]["phase"]]


def main():
    pin = json.loads((SPECS / "tla2tools.json").read_text())
    jar = Path(os.getenv("TLA2TOOLS_JAR", ROOT / f"target/verification/tla2tools-{pin['version']}.jar"))
    if hashlib.sha256(jar.read_bytes()).hexdigest() != pin["sha256"]:
        raise ValueError("incorrect TLC jar")
    with tempfile.TemporaryDirectory() as directory:
        work = Path(directory)
        config = work / "BoltRecovery.cfg"
        operations = []
        for defect in ("CloneCommit", "CloneRollback"):
            text = (SPECS / "BoltRecovery.cfg").read_text()
            config.write_text(text.replace("Defects = {}", 'Defects = {"' + defect + '"}'))
            result = subprocess.run(["java", "-cp", str(jar.resolve()), "tlc2.TLC", "-nowarning",
                                     "-metadir", str(work / defect), "-config", str(config),
                                     "verify/specs/BoltRecovery.tla"], cwd=ROOT, text=True,
                                    stdout=subprocess.PIPE, stderr=subprocess.STDOUT, timeout=60)
            if result.returncode != 12:
                raise ValueError(result.stdout)
            operations.append(action(result.stdout))
        if operations != ["commit", "rollback"]:
            raise ValueError("TLC clone transitions changed")
        (work / "Cargo.toml").write_text(f"""
[workspace]
[package]
name = "recovery-replay"
version = "0.0.0"
edition = "2024"
[[bin]]
name = "recovery-replay"
path = {json.dumps(str(ROOT / "scripts/recovery-replay.rs"))}
[dependencies]
boltdb-rs = {{path = {json.dumps(str(ROOT))}}}
""")
        subprocess.run(["cargo", "run", "--quiet", "--", *operations], cwd=work, check=True)


if __name__ == "__main__":
    main()
