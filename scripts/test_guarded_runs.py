"""Evidence producers must not certify untested inputs."""
import json
import os
import shutil
import subprocess
import tempfile
import unittest
from pathlib import Path

import _schema_validate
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

    def test_automated_marker_cannot_claim_human_review(self):
        folder = guard.ROOT / "verify/evidence/schemas"
        schema = json.loads((folder / "provenance.schema.json").read_text())
        record = {"origin": "automated", "evidence": ["scripts/run-fuzz.sh"]}
        _schema_validate.validate(record, schema, "run", folder)
        for invalid in (dict(record, reviewer="owner"), dict(record, review_date="2026-12-29"),
                        dict(record, evidence=[]), dict(record, origin="llm-assisted")):
            with self.assertRaises(_schema_validate.ValidationError):
                _schema_validate.validate(invalid, schema, "run", folder)

    def test_hosted_fuzz_cannot_fall_back(self):
        mock = self.root / "cargo"
        mock.write_text("#!/bin/sh\nexit 1\n")
        mock.chmod(0o755)
        env = dict(os.environ, PATH=f"{self.root}:{os.environ['PATH']}", FUZZ_REQUIRE_ASAN="1")
        run = subprocess.run(["bash", "scripts/run-fuzz.sh", "kv_model"], cwd=self.root,
                             env=env, capture_output=True, text=True)
        self.assertNotEqual(run.returncode, 0)
        self.assertIn("ASan requires cargo-fuzz and nightly", run.stderr)
        workflow = (guard.ROOT / ".github/workflows/ci.yml").read_text()
        for job in ("fuzz", "sanitizers"):
            block = workflow.split(f"\n  {job}:\n")[1].split("run: scripts/run-fuzz.sh", 1)[0]
            self.assertIn('FUZZ_REQUIRE_ASAN: "1"', block)
            self.assertIn("cargo install cargo-fuzz --locked", block)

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
        self.assertEqual(document["provenance"]["origin"], "automated")
        self.assertNotIn("reviewer", document["provenance"])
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
echo "$CARGO_PROFILE_TEST_DEBUG" > debug-profile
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
                for key in ("CARGO_MUTANTS_JOBS", "CI", "CARGO_PROFILE_TEST_DEBUG"):
                    env.pop(key, None)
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
                    self.assertIn("--jobs 1" if args else "--jobs 3", campaign.read_text())
                    self.assertEqual((self.root / "debug-profile").read_text().strip(), "0")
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

    def test_gamma_survivor_requires_matching_operator_and_assumptions(self):
        import runpy
        check = runpy.run_path(str(guard.ROOT / "scripts/check-gamma-focus.py"))["check"]
        for path in ("db.rs", "common/types.rs", "common/meta.rs"):
            dest = self.root / "src" / path
            dest.parent.mkdir(exist_ok=True)
            shutil.copy(guard.ROOT / "src" / path, dest)
        source = self.root / "src/db.rs"
        row = {"id": "ab6b16cc18f0", "status": "Survived",
               "location": {"start": {"line": 603, "column": 16}},
               "mutatorName": "relational.lt_to_le",
               "replacement": "(page_size) <= (crate::common::meta::META_PREFIX)"}
        rows = [row] + [{"id": str(i), "status": "Killed"} for i in range(5)]
        entry = {"source": source.read_text(), "mutants": rows}
        report = {"files": {"src/db.rs": entry}}
        for field, value in (("replacement", "true"), ("mutatorName", "cond.always_true"),
                             ("location", {"start": {"line": 604, "column": 16}})):
            original = row[field]
            row[field] = value
            with self.assertRaises(ValueError):
                check("db", report)
            row[field] = original
        result = check("db", report, self.root)
        self.assertEqual(result["killed"], 5)
        self.assertEqual(result["equivalent"], [row["id"]])
        entry["source"] += "// stale"
        with self.assertRaises(ValueError):
            check("db", report, self.root)
        entry["source"] = source.read_text().replace("!page_size.is_power_of_two()", "false")
        source.write_text(entry["source"])
        with self.assertRaises(ValueError):
            check("db", report, self.root)

    def test_storage_gamma_requires_exact_sites_and_named_killers(self):
        import runpy
        module = runpy.run_path(str(guard.ROOT / "scripts/mutation-modules.py"))
        self.assertEqual(set(module["SITES"]), set(module["TESTS"]))
        self.assertEqual(set(module["SITES"]), set(module["MUTANTS"]))
        check = module["check_gamma"]
        for name, sites in module["SITES"].items():
            path = module["source"](name)
            rows = [{"id": str(line), "location": {"start": {"line": line}},
                     "mutatorName": op, "status": "Killed", "killedBy": module["TESTS"][name]}
                    for line, op in sites.items()]
            files = {path: {"source": (guard.ROOT / path).read_text(), "mutants": rows}}
            check([name], files)
            for changes in ({"status": "Timeout"}, {"status": "Survived"},
                            {"killedBy": ["other"]}, {"mutatorName": "unexpected"},
                            {"id": rows[1]["id"]}):
                original = rows[0]
                rows[0] = {**original, **changes}
                with self.assertRaises(ValueError):
                    check([name], files)
                rows[0] = original
            rows.pop()
            with self.assertRaises(ValueError):
                check([name], files)

    def test_mutant_list_disables_forced_ci_colors(self):
        import runpy
        from unittest.mock import patch

        module = runpy.run_path(str(guard.ROOT / "scripts/mutation-modules.py"))
        def list_sites(args, **kwargs):
            self.assertIn("--list", args)
            self.assertIn("--colors", args)
            self.assertEqual(args[args.index("--colors") + 1], "never")
            return ""  # Empty selections must still fail closed.

        with patch.dict(os.environ, CARGO_TERM_COLOR="always"), \
                patch.object(subprocess, "check_output", list_sites):
            with self.assertRaisesRegex(ValueError, "selection drifted"):
                module["run_mutants"](["cursor"], [], [], self.root)

    def test_module_mutants_require_baseline_and_complete_detections(self):
        import runpy
        check = runpy.run_path(str(guard.ROOT / "scripts/mutation-modules.py"))["check_mutants"]
        baseline = {"scenario": "Baseline", "summary": "Success"}
        caught = {"scenario": {"Mutant": {"name": "one"}}, "summary": "CaughtMutant"}
        check(["one"], [baseline, caught])
        for outcomes in ([caught], [baseline], [baseline, caught, caught],
                         [dict(baseline, summary="Failure"), caught],
                         [baseline, dict(caught, summary="Timeout")],
                         [baseline, dict(caught, summary="MissedMutant")]):
            with self.assertRaises(ValueError):
                check(["one"], outcomes)

    def test_constructor_controls_require_named_backend_failure(self):
        import runpy
        check = runpy.run_path(str(guard.ROOT / "scripts/mutation-modules.py"))["check_constructor"]
        rows = [{"scenario": "Baseline", "summary": "Success"},
                {"scenario": {"Mutant": {"name": "one"}}, "summary": "CaughtMutant"}]
        check("one", rows, "wrong backend from new_array", "array")
        for log in ["wrong backend from new_hashmap", "build failed"]:
            with self.assertRaises(ValueError):
                check("one", rows, log, "array")
        rows[1]["summary"] = "Unviable"
        with self.assertRaises(ValueError):
            check("one", rows, "wrong backend from new_array", "array")

    def test_live_mutation_status_never_scores_a_partial_run(self):
        script = guard.ROOT / "scripts/mutation-budget.py"
        assigned = [{"name": key} for key in ("a", "b", "c", "d", "e")]
        (self.root / "mutants.json").write_text(json.dumps(assigned))
        rows = [{"scenario": "Baseline", "summary": "Success"}]
        for item, summary in zip(assigned, ("CaughtMutant", "Unviable", "Timeout", "MissedMutant")):
            rows.append({"scenario": {"Mutant": item}, "summary": summary})
        path = self.root / "outcomes.json"
        path.write_text(json.dumps({"outcomes": rows}))
        marker = self.root / "marker.json"
        marker.write_text("unchanged")
        cmd = ["python3", str(script), str(self.root), "--evidence", str(marker)]
        result = subprocess.run([*cmd, "--status"], capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("4/5 processed, 1 pending", result.stdout)
        self.assertIn("1 caught, 1 missed, 1 timeout, 1 unviable", result.stdout)
        self.assertIn("unviable: b", result.stdout)
        self.assertNotIn("caught: a", result.stdout)
        self.assertNotIn("%", result.stdout)
        self.assertNotEqual(subprocess.run([*cmd, "--check-only"], capture_output=True).returncode, 0)
        for bad in (rows + [rows[1]], [dict(rows[0], summary="Failure"), *rows[1:]]):
            path.write_text(json.dumps(bad))
            self.assertNotEqual(subprocess.run([*cmd, "--status"], capture_output=True).returncode, 0)
        self.assertEqual(marker.read_text(), "unchanged")

    def test_timeout_is_not_a_detection_even_above_budget(self):
        script = guard.ROOT / "scripts/mutation-budget.py"
        assigned = [{"name": str(i), "file": "src/node.rs",
                     "function": {"function_name": "split"}} for i in range(20)]
        rows = [{"scenario": "Baseline", "summary": "Success"}]
        rows.extend({"scenario": {"Mutant": m}, "summary": "CaughtMutant"} for m in assigned)
        rows[-1]["summary"] = "Timeout"
        (self.root / "mutants.json").write_text(json.dumps(assigned))
        (self.root / "outcomes.json").write_text(json.dumps({"outcomes": rows}))
        marker = self.root / "score.json"
        result = subprocess.run(["python3", str(script), str(self.root), "--evidence", str(marker)],
                                text=True, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        score = json.loads(marker.read_text())
        for section in ("named", "overall"):
            self.assertEqual(score[section]["caught"], 19)
            self.assertEqual(score[section]["ratio"], 0.95)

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

    def test_perf_record_requires_complete_same_host_baseline(self):
        command = [str(guard.ROOT / "scripts/check-performance-budget.sh"), "--check-baseline"]
        root = self.root / "criterion"
        root.mkdir()
        def run():
            return subprocess.run(command, env={**os.environ, "CARGO_TARGET_DIR": str(self.root)},
                                  capture_output=True, text=True).returncode

        self.assertEqual(run(), 1)
        host = root / "host-zero-copy-v1.txt"
        host.write_text(subprocess.check_output(["uname", "-a"], text=True))
        self.assertEqual(run(), 1)
        for case in ("point_get", "ordered_range_scan", "update_commit",
                     "remap_churn", "reader_writer_churn"):
            folder = root / case / "zero-copy-v1"
            folder.mkdir(parents=True)
            (folder / "estimates.json").write_text('{"mean":{"point_estimate":10}}')
        self.assertEqual(run(), 0)
        host.write_text("different host")
        self.assertEqual(run(), 1)

    def test_refresh_order(self):
        runner = (guard.ROOT / "scripts/run-integrated-verification.sh").read_text()
        refresh = runner.index("python3 scripts/refresh-verification-evidence.py")
        self.assertLess(runner.index("python3 scripts/write-kani-evidence.py"), refresh)
        self.assertLess(refresh, runner.index("python3 scripts/validate-verification.py"))

if __name__ == "__main__":
    unittest.main()
