"""Negative controls for publication checks."""
import json
import os
from pathlib import Path
import runpy
import subprocess
import sys
import tempfile
import textwrap
import unittest
from unittest.mock import patch

from release_notes import render
from qualification import (
    candidate, strict_mutations, check_links, campaign, shard_digest, check_shard, release_candidate,
)


class PublicationChecks(unittest.TestCase):
    def test_github_notes_match_preview_without_changelog_dates(self):
        pending = "## [Unreleased]\n\n### Fixed\n\n- Preserve snapshots.\n"
        history = "\n## [0.0.1] - 2026-12-19\n\n- Initial release.\n"
        rolled = pending.replace("[Unreleased]", "[Unreleased]\n\n## [0.0.2] - 2026-12-27")
        notes = render(rolled + history, "0.0.2")
        self.assertEqual(notes, render(pending + history, "0.0.2", unreleased=True))
        self.assertIn('boltdb-rs = "0.0.2"', notes)
        self.assertIn("## Changes\n\n### Fixed\n\n- Preserve snapshots.", notes)
        self.assertIn("## Links", notes)
        self.assertIn("https://docs.rs/boltdb-rs/0.0.2", notes)
        for unwanted in ("2026-12-", "Initial release", "## [", "Unreleased"):
            self.assertNotIn(unwanted, notes)
        for invalid in (history, rolled + rolled, "## [0.0.2] - 2026-12-27\n" + history):
            with self.assertRaises(ValueError):
                render(invalid, "0.0.2")

    def test_required_lint_audits_both_lockfiles(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        lint = workflow.split("\n  lint:\n")[1].split("\n  msrv:\n")[0]
        for lockfile in ("Cargo.lock", "fuzz/Cargo.lock"):
            self.assertIn(f"cargo audit --deny unsound --file {lockfile}\n", lint)
        self.assertIn("needs: [format, lint, msrv, test, doc, examples]", workflow)

    def test_packaged_consumer_audits_its_own_lock(self):
        root = Path(__file__).resolve().parents[1]
        workflow = (root / ".github/workflows/ci.yml").read_text()
        lint = workflow.split("\n  lint:\n")[1].split("\n  msrv:\n")[0]
        self.assertLess(lint.index("tool: cargo-audit@"), lint.index("scripts/check-crate.sh"))
        consumer = (root / "scripts/check-crate.sh").read_text()
        self.assertIn('exclude = ["packaged"]', consumer)
        audit = consumer.index("cargo audit --deny unsound --file Cargo.lock")
        self.assertLess(consumer.index("cargo generate-lockfile"), audit)
        self.assertLess(audit, consumer.index("cargo run --quiet --locked"))

    def test_packaged_consumer_build_is_isolated(self):
        script = (Path(__file__).resolve().parent / "check-crate.sh").read_text()
        target = script.index('export CARGO_TARGET_DIR="$tmp/target"')
        self.assertLess(script.index("tmp=$(mktemp -d)"), target)
        self.assertLess(target, script.index("cargo package --locked"))
        self.assertEqual(script.count("tmp=$(mktemp -d)"), 1)

    def test_integrated_dst_runs_both_scenarios_and_library_pin(self):
        script = (Path(__file__).resolve().parent / "run-integrated-verification.sh").read_text()
        self.assertIn("cargo test --locked --test deterministic_simulation\n", script)
        self.assertIn("cargo test --locked --lib pending_release_waits_for_an_in_flight_reader_begin", script)

    def test_weekly_workload_route_and_failure_retention(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        weekly = workflow.split("\n  weekly-workload:\n", 1)[1].split("\n  nightly-recovery:", 1)[0]
        self.assertIn("if: github.event.schedule == '17 4 * * 1'\n", weekly)
        self.assertIn("if: always()", weekly)
        self.assertIn("if-no-files-found: error", weekly)
        command = "cargo test --locked --release --test foundation_workload --test concurrency"
        self.assertIn(command, weekly)
        script = textwrap.dedent(weekly.split("run: |\n", 1)[1].split("      - uses:", 1)[0])
        with tempfile.TemporaryDirectory() as tmp:
            probe = "cargo() { echo failed-run; return 9; }\n" + script
            result = subprocess.run(["bash", "-e", "-c", probe], cwd=tmp, capture_output=True)
            self.assertEqual(result.returncode, 9)
            self.assertIn("failed-run", (Path(tmp) / "weekly-workload.log").read_text())

    def test_dispatch_dependencies(self):
        workflow = (Path(__file__).resolve().parents[1] / ".github/workflows/ci.yml").read_text()
        native = workflow.split("\n  native-release:\n")[1].split("\n  candidate-qualification:")[0]
        self.assertIn('BOLTDB_NATIVE_VM: "1"', native)
        self.assertIn('scripts/run-verification.sh --bbolt-dir', native)
        self.assertIn('python3 scripts/check-invariants.py', native)
        self.assertIn("needs: release-gate", native)
        decision = workflow.split("\n  candidate-qualification:\n")[1]
        self.assertIn("if: always() && github.event_name == 'workflow_dispatch'", decision)
        required = ["release-gate", "native-release", "mutation-budget", "fuzz", "miri", "sanitizers"]
        self.assertIn(f"needs: [{', '.join(required)}]", decision)
        self.assertIn("RESULTS: ${{ toJSON(needs) }}", decision)
        program = textwrap.dedent(decision.split("python3 - <<'PY'\n")[1].split("\n          PY")[0])
        good = {job: {"result": "success"} for job in required}

        def evaluate(results):
            return subprocess.run([sys.executable, "-c", program], capture_output=True,
                                  env={**os.environ, "RESULTS": json.dumps(results)}).returncode

        self.assertEqual(evaluate(good), 0)
        for job in required:
            route = workflow.split(f"\n  {job}:\n")[1].split("runs-on:", 1)[0]
            self.assertIn("github.event_name == 'workflow_dispatch'", route)
            missing = {k: v for k, v in good.items() if k != job}
            self.assertEqual(evaluate(missing), 2)
            missing[next(iter(missing))] = {"result": "failure"}
            self.assertEqual(evaluate(missing), 1)
            for result in ("skipped", "failure", "cancelled"):
                self.assertEqual(evaluate({**good, job: {"result": result}}),
                                 1 if result == "failure" else 2)

    def test_api_review_rejects_other_breaks(self):
        validate = runpy.run_path(str(Path(__file__).with_name("check-api.py")))["validate"]
        output = """--- failure enum_variant_added:
  variant Error:TxManaged in crate/src/errors.rs:3
--- failure method_requires_different_generic_type_params:
  boltdb::DefaultLogger::with_writer takes 1 generic types instead of 0, in crate/src/logger.rs:2
2 major and 0 minor checks failed"""
        validate(100, output)
        for code, text in [(1, output), (100, output.replace("TxManaged", "Another")),
                           (100, output.replace("2 major", "3 major")), (0, "")]:
            with self.assertRaises(ValueError):
                validate(code, text)

    def test_resume_rejects_unapproved_source_or_dependency(self):
        before = ["tag", "tagged", "tagged", "chore: refresh verification evidence",
                  "chore(release): v0.0.2", "approved"]
        for changes, digests in [("Cargo.toml\nsrc/db.rs", []),
                                 ("Cargo.toml\nCargo.lock", ["A", "B"])]:
            with patch("qualification.subprocess.check_output", side_effect=before + [changes]), \
                    patch("evidence_guard.tree_digest", side_effect=digests), \
                    self.assertRaisesRegex(ValueError, "differs from approved"):
                release_candidate("v0.0.2")
        with patch("qualification.subprocess.check_output", side_effect=before + [
                "Cargo.toml\nCargo.lock", 'version = "0.0.2"']), \
                patch("evidence_guard.tree_digest", return_value="A"):
            self.assertEqual(release_candidate("v0.0.2"), "approved")

    def test_dispatch_identity_and_completion(self):
        run = {"databaseId": 1, "headSha": "current", "conclusion": "success"}
        decision = {"name": "candidate-qualification", "conclusion": "success"}
        view = {"headSha": "current", "jobs": [decision]}
        with patch("qualification.subprocess.check_output",
                   side_effect=[json.dumps([run]), json.dumps(view)]):
            candidate("current")
        for result, jobs in [
            ([], view), ([dict(run, headSha="stale")], view),
            ([dict(run, conclusion="cancelled")], view),
            ([run], dict(view, headSha="wrong")), ([run], dict(view, jobs=[])),
            ([run], dict(view, jobs=[decision, decision])),
            ([run], dict(view, jobs=[dict(decision, conclusion="skipped")]))
        ]:
            with self.subTest(result=result, jobs=jobs), self.assertRaises(SystemExit), patch(
                "qualification.subprocess.check_output",
                side_effect=[json.dumps(result), json.dumps(jobs)]
            ):
                candidate("current")

    def test_candidate_failure_precedes_missing_decision(self):
        run = {"databaseId": 42, "headSha": "current", "conclusion": "failure"}
        failed = {"name": "miri", "conclusion": "failure"}
        for sha, jobs, code in [
            ("current", [failed], 1),
            ("stale", [failed], 2),
            ("current", [], 2),
            ("current", [{"name": "candidate-qualification", "conclusion": "failure"}], 2),
            ("current", [{"name": "miri", "conclusion": "cancelled"}], 2),
        ]:
            with self.subTest(sha=sha, jobs=jobs), patch(
                "qualification.subprocess.check_output",
                side_effect=[json.dumps([run]), json.dumps({"headSha": sha, "jobs": jobs})],
            ), self.assertRaises(SystemExit) as exit_status:
                candidate("current")
            self.assertEqual(exit_status.exception.code, code)

    def test_missing_links(self):
        reference = {"entry": "TestCase", "path": "case_test.go"}
        row = {"id": "a", "reference": reference, "contracts": ["FR-004"],
               "kind": "test", "rust_targets": ["tests/transaction.rs:rollback_discards_changes"]}
        upstream = {("case_test.go", "TestCase")}
        results = [{"id": "a", "status": "PASS"}]
        check_links([row], results, upstream)
        for key, value in [("rust_targets", []), ("contracts", []),
                           ("id", "orphan"), ("rust_targets", ["tests/transaction.rs:absent_fn"]),
                           ("reference", dict(reference, entry="Other"))]:
            with self.subTest(key=key), self.assertRaises(ValueError):
                check_links([{**row, key: value}], results, upstream)

        for ref in (reference, dict(reference, entry="Unrelated")):
            with self.assertRaises(ValueError):
                check_links([row, dict(row, id="b", reference=ref)],
                            results + [{"id": "b", "status": "PASS"}], upstream)

    def test_nextest_exit_is_required_for_a_kill(self):
        with tempfile.TemporaryDirectory() as root:
            inventory = [{"name": f"site-{i}"} for i in range(8)]
            for i, mutant in enumerate(inventory):
                shard = Path(root) / f"mutation-shard-{i}"
                (shard / "log").mkdir(parents=True)
                records = []
                for baseline in (True, False):
                    name = "log/baseline.log" if baseline else "log/mutant.log"
                    (shard / name).write_text("synthetic")
                    records.append(dict(
                        scenario="Baseline" if baseline else {"Mutant": mutant},
                        summary="Success" if baseline else "CaughtMutant", log_path=name,
                        phase_results=[dict(phase="Build", process_status="Success"),
                                       dict(phase="Test", process_status="Success" if baseline else {"Failure": 100})]))
                (shard / "mutants.json").write_text(json.dumps([mutant]))
                data = dict(cargo_mutants_version="27.1.0", outcomes=records)
                (shard / "outcomes.json").write_text(json.dumps(data))
                record = dict(revision="revision", shard=f"{i}/8", digest=shard_digest(shard))
                (shard / "candidate.json").write_text(json.dumps(record))
            with patch("qualification.subprocess.check_output", side_effect=[
                "revision", json.dumps(inventory), "revision"
            ]):
                self.assertEqual(campaign(Path(root)), (8, 8))
                records[-1]["phase_results"][-1]["process_status"] = {"Failure": 1}
                (shard / "outcomes.json").write_text(json.dumps(data))
                record["digest"] = shard_digest(shard)
                (shard / "candidate.json").write_text(json.dumps(record))
                with self.assertRaisesRegex(ValueError, "nextest"):
                    campaign(Path(root))

    def test_shard_provenance(self):
        with tempfile.TemporaryDirectory() as root:
            folder = Path(root)
            for name in ["outcomes.json", "mutants.json", "log/baseline.log"]:
                path = folder / name
                path.parent.mkdir(exist_ok=True)
                path.write_text("raw")
            record = dict(revision="candidate", shard="2/8", digest=shard_digest(folder))
            check_shard(folder, record, "candidate", "2/8")
            for field in record:
                with self.assertRaises(ValueError):
                    check_shard(folder, {**record, field: "wrong"}, "candidate", "2/8")
            (folder / "log/baseline.log").write_text("modified")
            with self.assertRaises(ValueError):
                check_shard(folder, record, "candidate", "2/8")

    def test_incomplete_shards(self):
        with tempfile.TemporaryDirectory() as root, self.assertRaises(ValueError):
            campaign(Path(root))

    def test_raw_mutations(self):
        names = {"a", "b"}
        good = [{"name": n, "kind": "caught"} for n in sorted(names)]
        self.assertEqual(strict_mutations(good, names, {"a"}, set()), (2, 2))
        for kind in ("timeout", "unknown", "unviable", "missed"):
            with self.subTest(kind=kind), self.assertRaises(ValueError):
                strict_mutations([good[0], dict(good[1], kind=kind)], names, {"a"}, set())
        for rows in ([], good[:1], good + good, [good[0], good[0]]):
            with self.assertRaises(ValueError):
                strict_mutations(rows, names, {"a"}, set())
        with self.assertRaises(ValueError):
            strict_mutations(good, names, {"a"}, {"b"})
        with self.assertRaises(ValueError):
            strict_mutations(good, names, set(), set())

    def test_critical_miss_blocks_even_at_ninety_percent(self):
        rows = [{"name": str(i), "kind": "caught"} for i in range(10)]
        rows[0]["kind"] = "missed"
        names = {r["name"] for r in rows}
        self.assertEqual(strict_mutations(rows, names, {"1"}, set()), (9, 10))
        with self.assertRaises(ValueError):
            strict_mutations(rows, names, {"0"}, set())


if __name__ == "__main__":
    unittest.main()
