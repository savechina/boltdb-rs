"""Evidence producers must not certify untested inputs."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import evidence_guard as guard


class GuardedRunTests(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.root = Path(tmp.name)
        (self.root / "scripts").mkdir()
        for script in ("run-fuzz.sh", "evidence_guard.py", "write-kani-evidence.py"):
            shutil.copy(guard.ROOT / "scripts" / script, self.root / "scripts")
        (self.root / "src").mkdir()
        self.source = self.root / "src/lib.rs"
        self.source.write_text("// A")
        (self.root / "fuzz").mkdir()
        self.lock = self.root / "fuzz/Cargo.lock"
        self.lock.write_text('[[package]]\nname = "boltdb-rs"\nversion = "0.0.1"\n'
                             '[[package]]\nname = "other"\nversion = "1.0.0"\n')
        self.git("init", "-q")
        self.commit()

    def git(self, *args):
        return subprocess.check_output(["git", *args], cwd=self.root, text=True).strip()

    def commit(self):
        self.git("add", "src", "scripts", "fuzz")
        self.git("-c", "user.name=Test", "-c", "user.email=test@example.invalid",
                 "commit", "--no-gpg-sign", "-qm", "fixture")

    def test_kani_status_cannot_be_reused(self):
        status = self.root / "target/verification/kani.status"
        status.parent.mkdir(parents=True)
        digest = guard.tree_digest(self.root, "HEAD", guard.KANI_GUARD_PATHS)
        old = self.git("rev-parse", "HEAD")
        self.source.write_text("// B")
        self.commit()
        for record in ["0", f"0 {old} {digest}", f"0 {self.git('rev-parse', 'HEAD')} {digest}"]:
            status.write_text(record)
            result = subprocess.run(["python3", "scripts/write-kani-evidence.py"],
                                    cwd=self.root, capture_output=True, text=True)
            self.assertNotEqual(result.returncode, 0)
            self.assertIn("matching Kani", result.stderr)

    def test_weekly_v1_bound_the_raw_fuzz_lock(self):
        def old():
            return guard.tree_digest(self.root, "HEAD", guard.FUZZ_GUARD_PATHS,
                                     normalize_fuzz_lock=False)
        before = old()
        self.lock.write_text(self.lock.read_text().replace("0.0.1", "0.0.2"))
        self.commit()
        self.assertNotEqual(before, old())

    def test_lock_normalization(self):
        def digest():
            return guard.tree_digest(self.root, "HEAD", guard.FUZZ_GUARD_PATHS)
        before = digest()
        self.lock.write_text(self.lock.read_text().replace("0.0.1", "0.0.2"))
        self.commit()
        self.assertEqual(before, digest())
        self.lock.write_text(self.lock.read_text().replace("1.0.0", "1.0.1"))
        self.commit()
        self.assertNotEqual(before, digest())

    def test_fuzz_rejects_dirty_inputs_before_and_after_execution(self):
        mock = self.root / "cargo"
        mock.write_text("""#!/bin/sh
case "$1" in
  fuzz) exit 1 ;;
  run) echo ran > invoked; echo changed >> src/lib.rs ;;
esac
""")
        mock.chmod(0o755)
        marker = self.root / "result.json"
        environment = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}",
                           FUZZ_EVIDENCE_PATH=str(marker))
        for dirty in (True, False):
            self.source.write_text("// changed" if dirty else "// A")
            run = subprocess.run(["bash", "scripts/run-fuzz.sh", "kv_model"],
                                 cwd=self.root, env=environment, capture_output=True, text=True)
            self.assertNotEqual(run.returncode, 0)
            self.assertIn("src/lib.rs", run.stderr)
            self.assertEqual((self.root / "invoked").exists(), not dirty)
            self.assertFalse(marker.exists())

    def test_new_weekly_marker_uses_v2(self):
        # Only test serialization in the disposable repository.
        mock = self.root / "cargo"
        mock.write_text("#!/bin/sh\n[ \"$1\" = run ]\n")
        mock.chmod(0o755)
        marker = self.root / "weekly-last-run.json"
        environment = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}",
                           FUZZ_EVIDENCE_PATH=str(marker), FUZZ_RUNS="200000",
                           FUZZ_RUN_KIND="weekly_extended")
        subprocess.run(["bash", "scripts/run-fuzz.sh", "kv_model"],
                       cwd=self.root, env=environment, check=True, capture_output=True)
        document = json.loads(marker.read_text())
        self.assertEqual(document["run_kind"], "weekly_extended")
        self.assertEqual(document["digest_version"], 2)
        self.assertEqual(document["implementation_tree_digest"],
                         guard.tree_digest(self.root, "HEAD", guard.FUZZ_GUARD_PATHS))

    def test_mutation_requires_checkout_probe_and_passing_baseline(self):
        shutil.copy(guard.ROOT / "scripts/run-mutation-budget.sh", self.root / "scripts")
        mock = self.root / "cargo"
        mock.write_text("""#!/bin/sh
case "$2" in
    --version) exit 0 ;;
    run) echo "$*" > probe; exit "$PROBE_STATUS" ;;
esac
echo "$*" > campaign
mkdir -p target/mutants/mutants.out
echo '{"outcomes":[{"scenario":"Baseline","summary":"Failure"}],"total_mutants":0}' > target/mutants/mutants.out/outcomes.json
exit 4
""")
        mock.chmod(0o755)
        test = "validator_rejects_weekly_fuzz_digest_that_does_not_match_recorded_revision"
        for args in ([], ["--shard", "0/8", "--no-budget"]):
            for status in (100, 0):
                campaign = self.root / "campaign"
                campaign.unlink(missing_ok=True)
                env = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}", PROBE_STATUS=str(status))
                run = subprocess.run(["bash", "scripts/run-mutation-budget.sh", *args],
                                     cwd=self.root, env=env, capture_output=True, text=True)
                self.assertEqual(run.returncode, status or 4, run.stderr)
                probe = (self.root / "probe").read_text()
                self.assertIn(f"test(={test})", probe)
                self.assertIn("--no-tests fail", probe)
                self.assertEqual(campaign.exists(), status == 0)
                if status == 0:
                    self.assertIn(f"not test(={test})", campaign.read_text())
                    self.assertIn("--gitignore true", campaign.read_text())
                    self.assertIn("--minimum-test-timeout 120 --timeout-multiplier 2",
                                  campaign.read_text())

    def test_gamma_runs_source_contracts_before_instrumentation(self):
        shutil.copy(guard.ROOT / "scripts/run-gamma.sh", self.root / "scripts")
        mock = self.root / "cargo"
        mock.write_text("""#!/bin/sh
echo "$*" >> calls
if [ "$1" = nextest ]; then exit "$PROBE_STATUS"; fi
exit 3
""")
        mock.chmod(0o755)
        for status in (100, 0):
            calls = self.root / "calls"
            calls.unlink(missing_ok=True)
            env = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}", PROBE_STATUS=str(status))
            run = subprocess.run(["bash", "scripts/run-gamma.sh", "--file", "src/cursor.rs"],
                                 cwd=self.root, env=env, capture_output=True, text=True)
            self.assertEqual(run.returncode, status or 3, run.stderr)
            probe, *gamma = calls.read_text().splitlines()
            self.assertIn("nextest run --no-tests fail", probe)
            for target in ("verification_contract", "release_contract", "api_contract",
                           "documentation_contract"):
                self.assertIn(f"--test {target}", probe)
            if status:
                self.assertFalse(gamma)
            else:
                self.assertEqual(len(gamma), 1)
                self.assertTrue(gamma[0].startswith("gamma run "))
                self.assertIn("--file src/cursor.rs", gamma[0])
                self.assertNotIn("--no-baseline", gamma[0])
                moved = [arg.split("--skip=")[1] for arg in gamma[0].split() if "--skip=" in arg]
                self.assertEqual(len(set(moved)), 6)
                for test in moved:
                    target = "release_contract" if test.startswith("release_") else "verification_contract"
                    source = (guard.ROOT / "tests" / f"{target}.rs").read_text()
                    self.assertIn(f"fn {test}()", source)

    def test_gamma_focus_checks_results_before_merging_hints(self):
        for script in ("run-gamma.sh", "gamma-focus.sh", "check-gamma-focus.py"):
            shutil.copy(guard.ROOT / "scripts" / script, self.root / "scripts")
        mock = self.root / "cargo"
        mock.write_text("""#!/bin/sh
echo "$*" >> calls
if [ "$2" = hints ]; then exit 0; fi
while [ "$1" != --artifact-dir ]; do shift || exit 1; done
cp report "$2/gamma-report.json"
exit "$RUN_STATUS"
""")
        mock.chmod(0o755)
        calls = self.root / "calls"
        rows = [{"id": str(i), "status": "Killed"} for i in range(6)]

        def run(jobs="3", status=0):
            calls.write_text("")
            report = {"files": {"src/cursor.rs": {"mutants": rows}}}
            (self.root / "report").write_text(json.dumps(report))
            env = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}",
                       GAMMA_JOBS=jobs, RUN_STATUS=str(status))
            return subprocess.run(["bash", "scripts/run-gamma.sh", "--module", "cursor"],
                                  cwd=self.root, env=env, capture_output=True).returncode

        self.assertEqual(run("5"), 2)
        self.assertEqual(calls.read_text(), "")
        self.assertEqual(run("4"), 0)
        command, promotion = calls.read_text().splitlines()
        self.assertIn("gamma run -j 4 --test-lib --file src/cursor.rs", command)
        self.assertTrue(command.endswith("-- mutation_guard_cursor"))
        self.assertEqual(promotion, "gamma hints")
        self.assertEqual(run(status=130), 130)
        self.assertNotIn("gamma hints", calls.read_text())
        for outcome in ("Survived", "Timeout", "NoCoverage"):
            rows[0]["status"] = outcome
            self.assertNotEqual(run(), 0)
            self.assertNotIn("gamma hints", calls.read_text())
        rows[0] = rows[1]
        self.assertNotEqual(run(), 0)
        rows.pop(0)
        self.assertNotEqual(run(), 0)

    def test_budget_requires_one_result_per_assigned_mutant(self):
        script = guard.ROOT / "scripts/mutation-budget.py"
        a, b = ({"name": name, "file": "src/node.rs", "function": {"function_name": "split"}}
                for name in ("a", "b"))
        baseline = {"scenario": "Baseline", "summary": "Success"}
        caught = {"scenario": {"Mutant": a}, "summary": "CaughtMutant"}
        other = {"scenario": {"Mutant": b}, "summary": "CaughtMutant"}
        marker = self.root / "evidence.json"
        cases = [
            ([a, b], [baseline, caught]),
            ([a, b], [baseline, caught, caught]),
            ([a], [baseline, other]),
            ([a, a], [baseline, caught]),
            ([a], [caught]),
            ([a], [dict(baseline, summary="Failure"), caught]),
            ([a], [dict(baseline, summary="Timeout"), caught]),
            ([a], [baseline, dict(caught, summary="Unknown")]),
            ([a], [baseline, dict(caught, summary="NotCaught")]),
        ]
        for assigned, results in cases:
            with self.subTest(assigned=assigned, results=results):
                (self.root / "mutants.json").write_text(json.dumps(assigned))
                (self.root / "outcomes.json").write_text(json.dumps({"outcomes": results}))
                run = subprocess.run(["python3", str(script), str(self.root), "--evidence", str(marker)],
                                     cwd=guard.ROOT, text=True, capture_output=True)
                self.assertNotEqual(run.returncode, 0, run.stdout)
                self.assertFalse(marker.exists())

        assigned = [a, b]
        (self.root / "mutants.json").write_text(json.dumps(assigned))
        (self.root / "outcomes.json").write_text(json.dumps({"outcomes": [baseline, other, caught]}))
        check = ["python3", str(script), "--check-only", str(self.root)]
        subprocess.run(check, cwd=guard.ROOT, check=True, capture_output=True)
        (self.root / "caught.txt").write_text("a\n")
        run = subprocess.run(check, cwd=guard.ROOT, capture_output=True, text=True)
        self.assertIn("disagrees", run.stderr)
        self.assertNotEqual(run.returncode, 0)

    def test_refresh_order(self):
        runner = (guard.ROOT / "scripts/run-integrated-verification.sh").read_text()
        refresh = runner.index("python3 scripts/refresh-verification-evidence.py")
        self.assertLess(runner.index("python3 scripts/write-kani-evidence.py"), refresh)
        self.assertLess(refresh, runner.index("python3 scripts/validate-verification.py"))

if __name__ == "__main__":
    unittest.main()
