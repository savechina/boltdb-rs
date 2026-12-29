"""Negative controls for publication checks."""
import hashlib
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
    check_compiler_failure, candidate, strict_mutations, check_links, campaign, shard_digest, check_shard, release_candidate,
)


class PublicationChecks(unittest.TestCase):
    def test_independent_decision(self):
        from qualification import independent_review
        sha = "a" * 40
        pr = dict(number=3, state="open", head=dict(sha=sha), user=dict(id=1))
        review = dict(user=dict(id=2, type="User"), author_association="COLLABORATOR",
                      state="APPROVED", commit_id=sha, html_url="review-url",
                      body=f"SC-032 approve NodeArena split and rebalance equivalence at {sha}")

        def check(pull, reviews):
            with patch("qualification.github", side_effect=[[pull], reviews]):
                return independent_review(sha)

        self.assertEqual(check(pr, [review]), "review-url")
        for pull in [dict(pr, state="closed"), dict(pr, head=dict(sha="old"))]:
            self.assertIsNone(check(pull, [review]))
        for change in [dict(body="LGTM"), dict(commit_id="old"), dict(state="DISMISSED"),
                       dict(user=dict(id=1, type="User")), dict(user=dict(id=2, type="Bot")),
                       dict(author_association="NONE")]:
            self.assertIsNone(check(pr, [dict(review, **change)]))
        self.assertIsNone(check(pr, [review, dict(review, state="CHANGES_REQUESTED")]))
        self.assertIsNone(check(pr, []))

    def test_equivalence_only_removes_approved_misses(self):
        from qualification import NODE_EDITS, approved_misses
        rows = [dict(name=n, kind="missed") for n in NODE_EDITS]
        rows.append(dict(name="control", kind="caught"))
        names = set(NODE_EDITS) | {"control"}
        # Phase 126 applies only to its old sources. A current candidate
        # cannot inherit an exclusion, even with an approved historical edit.
        with patch("qualification.independent_review", return_value="review-url"):
            with self.assertRaisesRegex(ValueError, "stale NodeArena"):
                approved_misses(rows, "sha")
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            (root / "node.rs").write_bytes(b"original")
            pins = {"node.rs": hashlib.sha256(b"original").hexdigest()}
            with patch("qualification.ROOT", root), patch("qualification.NODE_INPUTS", pins):
                with patch("qualification.independent_review", return_value=None):
                    self.assertEqual(approved_misses(rows, "sha"), set())
                with patch("qualification.independent_review", return_value="review-url"):
                    approved = approved_misses(rows, "sha")
                    self.assertEqual(approved, NODE_EDITS)
                    self.assertEqual(strict_mutations(rows, names, names, set(), approved), (1, 1))
                    with self.assertRaises(ValueError):
                        strict_mutations(rows[:-1], NODE_EDITS, NODE_EDITS, set(), approved)
                    for kind in ("timeout", "caught", "unviable"):
                        changed = [dict(rows[0], kind=kind), *rows[1:]]
                        with self.assertRaises(ValueError):
                            strict_mutations(changed, names, names, set(), approved)
                (root / "node.rs").write_bytes(b"changed")
                with self.assertRaisesRegex(ValueError, "stale NodeArena"):
                    approved_misses(rows, "sha")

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

    def test_linux_native_requires_hardware_and_private_guests(self):
        root = Path(__file__).resolve().parents[1]
        native = root / "tests/reference/native"
        workflow = (root / ".github/workflows/ci.yml").read_text().split(
            "\n  native-release:\n")[1].split("\n  candidate-qualification:")[0]
        self.assertIn("vars.BOLTDB_NATIVE_RUNNER || 'ubuntu-24.04'", workflow)
        self.assertIn("test -c /dev/kvm", workflow)
        self.assertIn("kern.hv_support", workflow)
        self.assertIn("docker image inspect rust:1.85-bookworm", workflow)
        self.assertNotIn("continue-on-error", workflow)
        launcher = (native / "run.sh").read_text()
        self.assertIn('bash "$n/kvm.sh"', launcher)
        self.assertIn('for engine in control go rust; do run_guest "$engine"; done', launcher)
        self.assertIn('GOARCH="$arch" python3 "$n/overlay.py"', launcher)
        with tempfile.TemporaryDirectory() as tmp:
            work = Path(tmp)
            executable = work / "timeout"
            executable.write_text('#!/bin/sh\nprintf "%s\\n" "$@"\nexit 124\n')
            executable.chmod(0o755)
            result = subprocess.run(["bash", native / "kvm.sh"], cwd=work, capture_output=True,
                                    text=True, env={**os.environ, "PATH": tmp + ":" + os.environ["PATH"]})
            self.assertEqual(result.returncode, 124, result.stderr)
            args = result.stdout.splitlines()
            self.assertEqual(args[:2], ["550", "qemu-system-x86_64"])
            for flag, value in {"-accel": "kvm", "-smp": "3", "-m": "5120", "-nic": "none",
                                "-kernel": "kernel", "-initrd": "initrd", "-monitor": "none",
                                "-serial": "stdio"}.items():
                self.assertEqual(args[args.index(flag) + 1], value)
            for flag in ["-nodefaults", "-no-user-config", "-no-reboot"]:
                self.assertIn(flag, args)
            self.assertEqual([args[i + 1] for i, arg in enumerate(args) if arg == "-device"],
                             ["virtio-rng-pci"])
            self.assertFalse({"-net", "-netdev", "-drive", "-fsdev", "-virtfs", "-blockdev"} & set(args))
        for system in ["Linux aarch64", "Darwin x86_64", "Windows x86_64"]:
            with self.subTest(system=system):
                result = subprocess.run(["bash", "-c", 'uname() { echo "$FAKE_SYSTEM"; }; source "$2"',
                                         "_", system, native / "run.sh"], capture_output=True,
                                        env={**os.environ, "FAKE_SYSTEM": system})
                self.assertEqual(result.returncode, 2)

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

    def test_compiler_exclusion_requires_exact_replacement_and_error(self):
        review = json.loads(Path(__file__).with_name("mutation-compiler-review.json").read_text())
        name = "src/freelist.rs:193:9: replace Freelist::new_array -> Self with Default::default()"
        phases = [("Build", {"Failure": 101})]
        log = """error[E0277]: the trait bound `freelist::Freelist: Default` is not satisfied
   --> src/freelist.rs:193:9
    |
193 |         Default::default() /* ~ changed by cargo-mutants ~ */
"""
        check_compiler_failure(name, phases, log, review)
        styled = log.replace("error[E0277]", "\033[1m\033[91merror[E0277]\033[0m")
        styled += "error: command `/bin/cargo '--color=always' test --no-run --lib` exited with code 101\n"
        check_compiler_failure(name, phases, styled, review)
        for bad in (log + "\033[91merror[E0308]\033[0m: unrelated",
                    styled.replace("E0277", "E0308"), styled.replace("--color=always", "--bogus"),
                    log.replace("193:9", "194:9"), log.replace("E0277", "E0308"),
                    log.replace("freelist::", "unrelated::"), log.replace("default()", "new()"),
                    log + "error[E0010]: unrelated failure", log + "error: broken build", ""):
            with self.assertRaises(ValueError):
                check_compiler_failure(name, phases, bad, review)
        for bad in ([], [("Test", {"Failure": 101})], [("Build", "Success")]):
            with self.assertRaises(ValueError):
                check_compiler_failure(name, bad, log, review)
        with self.assertRaises(ValueError):
            check_compiler_failure(name.replace("new_array", "new_hashmap"), phases, log, review)
        review["src/freelist.rs"]["sha256"] = "0" * 64
        with self.assertRaises(ValueError):
            check_compiler_failure(name, phases, log, review)

    def test_compiler_replay_rejects_wrong_version_and_duplicate_outcomes(self):
        check = runpy.run_path(str(Path(__file__).with_name("mutation-modules.py")))["check_compiler_replay"]
        reviews = {"src/node.rs": {"replacements": {"a": "NodeId", "b": "NodeSlot"}}}
        first = {"scenario": "Baseline", "summary": "Success"}
        row = {"scenario": {"Mutant": {"name": "a"}}, "log_path": "log", "phase_results": [],
               "summary": "Unviable"}
        other = dict(row, scenario={"Mutant": {"name": "b"}})
        data = {"cargo_mutants_version": "27.1.0", "outcomes": [first, row, other]}
        with tempfile.TemporaryDirectory() as temp, patch("qualification.check_compiler_failure"):
            folder = Path(temp)
            (folder / "log").write_text("diagnostic")
            check(folder, data, ["a", "b"], reviews)
            for invalid in (dict(data, outcomes=[first, row, row]),
                            dict(data, cargo_mutants_version="old"),
                            dict(data, outcomes=[first, row]),
                            dict(data, outcomes=[first, dict(row, summary="CaughtMutant"), other]),
                            dict(data, outcomes=[first, dict(row, log_path="../outside"), other])):
                with self.assertRaises(ValueError):
                    check(folder, invalid, ["a", "b"], reviews)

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
