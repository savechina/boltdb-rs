"""Check site-supplied measurements separately from crate publication."""
import argparse
import hashlib
import json
import math
from pathlib import Path
import subprocess
import sys
import time

from qualification import candidate

DAY = 86400
METRICS = {"latency_ms", "rss_bytes", "file_bytes", "reopen_ms"}
CHECKS = {
    "integrity", "restore", "rollback", "sanitizer", "snapshot", "go_round_trip",
    "long_reader", "remap", "concurrent_writers", "repeated_restart", "reclamation",
}


def positive(n):
    return type(n) in (float, int) and math.isfinite(n) and n > 0


def validate(policy, report, path, revision, now):
    """Require predeclared budgets and continuous, ordered measurement windows."""
    if report["revision"] != revision or policy["revision"] != revision:
        raise ValueError("candidate revision mismatch")
    if not isinstance(policy["site"], str) or not policy["site"].strip() or report["site"] != policy["site"]:
        raise ValueError("deployment site mismatch")
    limits = policy["limits"]
    if set(limits) != METRICS or not all(map(positive, limits.values())):
        raise ValueError("invalid resource budget")
    if not positive(policy["max_age_seconds"]) or not positive(policy["declared_at"]):
        raise ValueError("invalid measurement window")
    if not positive(policy["representative_bytes"]):
        raise ValueError("representative dataset size missing")
    end = policy["declared_at"]
    failures = []
    for phase in ("soak", "canary"):
        trace = path / (phase + ".jsonl")
        digest = hashlib.sha256()
        start = None
        count = 0
        checked = set()
        with trace.open("rb") as stream:
            for line in stream:
                digest.update(line)
                event = json.loads(line)
                if event["revision"] != revision or event["site"] != policy["site"] or event["phase"] != phase:
                    raise ValueError("mixed provenance")
                timestamp = event["timestamp"]
                if not positive(timestamp) or timestamp <= end or timestamp > now:
                    raise ValueError("invalid observation time")
                if start is None:
                    start = timestamp
                elif timestamp - end > 300:
                    raise ValueError("telemetry gap exceeds five minutes")
                end = timestamp
                if not all(type(event[k]) is int and event[k] > 0 for k in ("reads", "writes")):
                    raise ValueError("missing mixed workload")
                metrics = event["maxima"]
                if set(metrics) != METRICS or not all(map(positive, metrics.values())):
                    raise ValueError("invalid measurement")
                if metrics["file_bytes"] < policy["representative_bytes"]:
                    raise ValueError("undersized workload")
                if any(metrics[k] > limits[k] for k in METRICS):
                    failures.append(f"{phase} resource budget exceeded")
                for check, result in event["checks"].items():
                    if check not in CHECKS or type(result) is not bool:
                        raise ValueError("unknown or malformed check")
                    if not result:
                        failures.append(f"{phase} {check} failed")
                    checked.add(check)
                count += 1
        if digest.hexdigest() != report["sha256"][phase]:
            raise ValueError(f"changed {phase} trace")
        # A verified violation already denies promotion, even if the
        # observation period was cut short or no canary was attempted.
        if failures:
            return sorted(set(failures))
        if not count or end - start < DAY or checked != CHECKS:
            raise ValueError(f"incomplete {phase} evidence")
        if phase == "canary" and end - start > 3 * DAY:
            raise ValueError("canary exceeds 72-hour observation window")
    if now - end > policy["max_age_seconds"]:
        raise ValueError("stale deployment evidence")
    return []


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("policy", type=Path)
    parser.add_argument("directory", type=Path)
    args = parser.parse_args()
    try:
        revision = subprocess.check_output(["git", "rev-parse", "HEAD"], text=True).strip()
        if subprocess.check_output(["git", "status", "--porcelain"]):
            raise ValueError("dirty candidate")
        policy = json.loads(args.policy.read_text())
        report = json.loads((args.directory / "report.json").read_text())
        failures = validate(policy, report, args.directory, revision, time.time())
        if failures:
            print("FAIL", failures, file=sys.stderr)
            return 1
        candidate(revision)
    except SystemExit as error:
        return 1 if error.code == 1 else 2
    except (ValueError, KeyError, TypeError, AttributeError, OSError, OverflowError,
            subprocess.CalledProcessError) as error:
        print("BLOCKED", error, file=sys.stderr)
        return 2
    print("PASS", revision, policy["site"])
    return 0


if __name__ == "__main__":
    sys.exit(main())
