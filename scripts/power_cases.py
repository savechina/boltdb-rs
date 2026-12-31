"""Linux permission probes and separate FR-068d functional observations."""
import json
import os
import platform
import subprocess
import sys
import tempfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
PACKAGES = {"dmflakey": "bbolt-test-230", "robustness": "bbolt-test-242"}
IMAGE = "rust:1.85-bookworm"


def validate_schedule(entry, trace):
    rounds = 6 if entry.startswith("TestRestart") else 1
    drop = entry in ("TestRestartFromPowerFailureExt4", "TestDropWritesExt4")
    expected = [[i % 3 if drop else 0, 5 * (i + 1), 5 * (i + 2)] for i in range(rounds)]
    if entry == "TestBasic":
        expected = 5
    if json.dumps(trace) != json.dumps(expected):
        raise ValueError(f"incomplete recovery or retry for {entry}: {trace}")


def validate_gate(trace, names):
    if not names or trace != [[0, "Skip tests that require root", []],
                              [1, "This test must be run as root.", []],
                              [0, "", names]]:
        raise ValueError(f"incomplete Linux permission or dispatch trace: {trace}")


def run(args, **kwargs):
    return subprocess.run(args, text=True, capture_output=True, check=True,
                          timeout=180, **kwargs).stdout


def linux_gates(ledger, bbolt, directory):
    """Opt in to a local container runtime. No pull, host device or privileged mode."""
    if os.getenv("BOLTDB_LINUX_GATES") != "1" and os.getenv("BOLTDB_NATIVE_VM") != "1":
        return {}
    arch = {"arm64": "arm64", "aarch64": "arm64", "x86_64": "amd64"}[platform.machine()]
    tests = run(["cargo", "test", "--test", "powerfailure", "--", "--list"], cwd=ROOT)
    docker = ["docker", "run", "--rm", "--pull=never", "--network=none",
              "--cap-drop=ALL", "--security-opt=no-new-privileges", "--read-only"]
    directory = directory.resolve()
    src = ROOT / "tests/reference/linux_gate.rs"
    # Stream the executable out so the container never has writable host mounts.
    binary = directory / "linux-gate"
    with binary.open("wb") as out:
        subprocess.run([*docker, "--tmpfs", "/tmp:exec", "-v", f"{src}:/gate.rs:ro",
                        IMAGE, "sh", "-ec", "rustc --edition 2024 /gate.rs -o /tmp/g && cat /tmp/g"],
                       stdout=out, check=True, timeout=120)
    binary.chmod(0o755)
    pairs = {}
    for package, row_id in PACKAGES.items():
        rows = [r for r in ledger["rows"]
                if r["reference"]["path"].startswith(f"tests/{package}/")]
        main, = [r for r in rows if r["reference"]["entry"] == "TestMain"]
        if main["id"] != row_id:
            raise ValueError(f"wrong TestMain mapping for {package}")
        names = {r["rust_targets"][0].split(":")[-1]: r["reference"]["entry"]
                 for r in rows if r != main}
        if len(names) != len(rows) - 1 or any(f"{name}: test" not in tests.splitlines() for name in names):
            raise ValueError(f"missing Rust test for {package}")
        go = directory / package
        run(["go", "test", "-c", "-o", go, f"./tests/{package}"], cwd=bbolt,
            env={**os.environ, "GOOS": "linux", "GOARCH": arch, "CGO_ENABLED": "0"})
        dataset = json.loads((ROOT / main["inputs"]["dataset"]).read_text())
        pairs[row_id] = {}
        for engine, exe, args in [("go", go, []), ("rust", binary, [package])]:
            trace = []
            for uid, flags in [(0, []), (65534, ["-test.root"]), (0, ["-test.root"])]:
                result = subprocess.run([*docker, "--user", str(uid), "-v", f"{exe}:/probe:ro",
                                         IMAGE, "/probe", *args, "-test.list", "^Test", *flags],
                                        capture_output=True, text=True, timeout=30)
                listed = result.stdout.splitlines()
                if engine == "rust":
                    listed = [names[name] for name in listed]
                trace.append([result.returncode, result.stderr.strip(), listed])
            validate_gate(trace, list(names.values()))
            pairs[row_id][engine] = {
                "id": row_id, "dataset_sha256": dataset["sha256"], "mode": "semantic-event",
                "output": [{"sequence": 0, "op": "TestMain", "status": "OK",
                            "observable": {"package": package, "trace": trace}}]}
    return pairs


def adaptations(ledger, bbolt, directory):
    """Do not submit adapted operations with the original dataset digests."""
    with tempfile.TemporaryDirectory(dir=directory) as tmp:
        work = Path(tmp).resolve()
        overlay = work / "power-overlay.json"
        overlay.write_text(json.dumps({"Replace": {
            str(bbolt / "bolt_power_test.go"): str(ROOT / "tests/reference/power_test.go")}}))
        rows = {r["reference"]["entry"]: r["id"] for r in ledger["rows"]
                if r["reference"]["path"].startswith(("tests/dmflakey/", "tests/robustness/"))
                and r["reference"]["entry"] != "TestMain"}
        observations = {}
        for engine, cwd, cmd in [
            ("go", bbolt, ["go", "test", "-count=1", "-overlay", overlay,
                           "-run", "^TestPowerObservations$", "."]),
            ("rust", ROOT, ["cargo", "test", "--test", "powerfailure", "power::paired", "--", "--exact"]),
        ]:
            path = work / f"{engine}.json"
            subprocess.run(cmd, cwd=cwd, timeout=180, check=True,
                           env={**os.environ, "BOLTDB_POWER_OUTPUT": str(path)})
            traces = json.loads(path.read_text())
            if set(traces) != set(rows) or len(rows) != 5:
                raise ValueError("incomplete portable power observations")
            for entry, trace in traces.items():
                validate_schedule(entry, trace)
                observations.setdefault(rows[entry], {"source": "FR-068d", "entry": entry})[engine] = trace
        return observations


EXT4 = "TestRestartFromPowerFailureExt4"
XFS = "TestRestartFromPowerFailureXFS"
RESTARTS = {
    EXT4: [f"{kind}_ext4_commit{seconds}s" for kind in ("fp", "kill") for seconds in (5, 1, 1000)],
    XFS: ["xfs_no_opts", "lazy-log", "odd-allocsize", "nolargeio", "odd-alignment", "openshift-sno-options"],
}
FILE_CASES = {
    "TestBasic": {"ext4": "hello, world", "xfs": "hello, world"},
    "TestDropWritesExt4": {"durable": "hello, world from f1", "lost": 2},
    "TestErrorWritesExt4": {"failure": 5, "retry": "hello, world"},
}


def native_traces(log, engine=None):
    """Reject missing probes even if Go's package process exits successfully."""
    lines = log.splitlines()
    if (not any(line.split()[:1] == ["flakey"] for line in lines)
            or lines.count("END 0") != 1 or lines.count("PASS") != 2
            or any("--- FAIL:" in line or "--- SKIP:" in line for line in lines)):
        raise ValueError("incomplete dm-flakey guest run")
    if engine and lines.count("START " + engine) != 1:
        raise ValueError("native engine mismatch")
    required = set(FILE_CASES) | set(RESTARTS)
    for name in ("TestBasic", EXT4, XFS):
        cases = FILE_CASES[name] if name == "TestBasic" else RESTARTS[name]
        required.update(f"{name}/{case}" for case in cases)
    passed = [line.split()[2] for line in lines if line.strip().startswith("--- PASS: ")]
    if len(passed) != len(required) or set(passed) != required:
        raise ValueError("incomplete native subtests")
    if engine is None:
        return {}
    records = {}
    for line in lines:
        if line.startswith("OBS "):
            _, key, value = line.split()
            if key in records:
                raise ValueError(f"duplicate native sample {key}")
            records[key] = value
    traces = {}
    for entry, cases in FILE_CASES.items():
        traces[entry] = {}
        for case, expected in cases.items():
            key = f"{entry}/{case}"
            value = records.pop(key, None)
            wanted = f":{expected}" if isinstance(expected, int) else expected.encode().hex() + ":0"
            if value != wanted:
                raise ValueError(f"missing or wrong file observation {key}: {value}")
            traces[entry][case] = value
    for entry, cases in RESTARTS.items():
        traces[entry] = {}
        for case in cases:
            key = f"{entry}/{case}"
            stage = "kill" if case.startswith("kill_") else ("beforeSyncDataPages", "beforeSyncMetaPage")[len(key) % 2]
            value = records.pop(key, None)
            if value != f"{stage}:OK":
                raise ValueError(f"missing fault or failed check for {key}")
            traces[entry][case] = value
    if records:
        raise ValueError(f"unexpected native records: {list(records)}")
    return traces


def native_pairs(ledger, control, go, rust):
    native_traces(control)
    pairs = {}
    for engine, log in (("go", go), ("rust", rust)):
        traces = native_traces(log, engine)
        for row in ledger["rows"]:
            entry = row["reference"]["entry"]
            if entry not in traces:
                continue
            row_id = row["id"]
            dataset = json.loads((ROOT / row["inputs"]["dataset"]).read_text())
            event = {"sequence": 0, "op": entry}
            if entry == "TestErrorWritesExt4":
                event.update(status="ERROR", error_kind="Io", trace=traces[entry])
                output = event
            else:
                event.update(status="OK", observable={"trace": traces[entry]})
                output = [event]
            pairs.setdefault(row_id, {})[engine] = {
                "id": row_id, "dataset_sha256": dataset["sha256"],
                "mode": row["comparator"]["mode"], "output": output}
    if len(pairs) != 5:
        raise ValueError("unexpected native ledger mapping")
    return pairs


def capture_native(ledger, bbolt, directory, output):
    """Run fresh guests. Never accept a previously saved log as release input."""
    if os.getenv("BOLTDB_NATIVE_VM") != "1":
        return {}
    guest = directory / "native"
    try:
        subprocess.run(["bash", ROOT / "tests/reference/native/run.sh", bbolt, guest],
                       cwd=ROOT, check=True, timeout=1800)
    except (subprocess.CalledProcessError, subprocess.TimeoutExpired):
        # The guests console into a temporary directory that vanishes with
        # this frame; copy and print what exists so a failed release input
        # stays diagnosable instead of leaving only a bare traceback.
        for kind in ("control", "go", "rust"):
            log = guest / f"{kind}.log"
            if not log.is_file():
                continue
            text = log.read_text()
            (output / f"native-{kind}.log").write_text(text)
            print(f"native {kind} guest log tail:", file=sys.stderr)
            print("\n".join(text.splitlines()[-60:]), file=sys.stderr)
        raise
    logs = []
    for kind in ("control", "go", "rust"):
        log = (guest / f"{kind}.log").read_text()
        (output / f"native-{kind}.log").write_text(log)
        logs.append(log)
    return native_pairs(ledger, *logs)
