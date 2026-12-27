"""Synthetic negative controls. Never used as deployment evidence."""
import hashlib
import json
from pathlib import Path
import tempfile
import unittest

from unittest.mock import patch

from production_gate import CHECKS, DAY, METRICS, main, validate


class ProductionGate(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.path = Path(tmp.name)
        self.report = dict(revision="candidate", site="fixture", sha256={})
        self.policy = dict(revision="candidate", site="fixture", declared_at=1,
                           representative_bytes=1, max_age_seconds=600,
                           limits=dict.fromkeys(METRICS, 10))
        self.now = DAY * 3
        for phase in ("soak", "canary"):
            start = 2 if phase == "soak" else self.now - DAY
            self.save(phase, [
                dict(revision="candidate", site="fixture", phase=phase, timestamp=t,
                     reads=1, writes=1, maxima=dict.fromkeys(METRICS, 3),
                     checks=dict.fromkeys(CHECKS, True))
                for t in range(start, start + DAY + 1, 300)
            ])

    def save(self, phase, rows):
        data = "".join(json.dumps(row) + "\n" for row in rows).encode()
        (self.path / (phase + ".jsonl")).write_bytes(data)
        self.report["sha256"][phase] = hashlib.sha256(data).hexdigest()

    def check(self):
        return validate(self.policy, self.report, self.path, "candidate", self.now)

    def test_candidate_exit_status_survives_site_validation(self):
        policy = self.path / "policy.json"
        policy.write_text(json.dumps(self.policy))
        (self.path / "report.json").write_text(json.dumps(self.report))
        for code in (1, 2):
            with patch("sys.argv", ["production_gate", str(policy), str(self.path)]), \
                    patch("production_gate.time.time", return_value=self.now), \
                    patch("production_gate.subprocess.check_output", side_effect=["candidate", b""]), \
                    patch("production_gate.candidate", side_effect=SystemExit(code)) as dispatch:
                self.assertEqual(main(), code)
                dispatch.assert_called_once_with("candidate")

    def test_incomplete_or_untrusted(self):
        self.assertEqual(self.check(), [])
        self.now += 601
        with self.assertRaises(ValueError):
            self.check()
        self.now -= 601
        self.report["sha256"]["soak"] = "stale"
        with self.assertRaises(ValueError):
            self.check()
        self.report["revision"] = "previous"
        with self.assertRaises(ValueError):
            self.check()

    def test_verified_failure_precedes_missing_canary(self):
        row = json.loads((self.path / "soak.jsonl").read_text().splitlines()[0])
        row["checks"]["integrity"] = False
        self.save("soak", [row])
        (self.path / "canary.jsonl").unlink()
        self.assertEqual(self.check(), ["soak integrity failed"])

    def test_operational_coverage(self):
        rows = [json.loads(line) for line in (self.path / "canary.jsonl").read_text().splitlines()]
        for row in rows:
            del row["checks"]["reclamation"]
        self.save("canary", rows)
        with self.assertRaisesRegex(ValueError, "incomplete canary"):
            self.check()

    def test_gap_and_failure(self):
        rows = [json.loads(line) for line in (self.path / "soak.jsonl").read_text().splitlines()]
        self.save("soak", rows[:1] + rows[2:])
        with self.assertRaises(ValueError):
            self.check()
        rows[1]["maxima"]["latency_ms"] = float("nan")
        self.save("soak", rows)
        with self.assertRaises(ValueError):
            self.check()
        rows[1]["maxima"]["latency_ms"] = 11
        rows[2]["checks"]["restore"] = False
        self.save("soak", rows)
        self.assertEqual(len(self.check()), 2)


if __name__ == "__main__":
    unittest.main()
