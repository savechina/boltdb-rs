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

    def test_refresh_order(self):
        runner = (guard.ROOT / "scripts/run-integrated-verification.sh").read_text()
        refresh = runner.index("python3 scripts/refresh-verification-evidence.py")
        self.assertLess(runner.index("python3 scripts/write-kani-evidence.py"), refresh)
        self.assertLess(refresh, runner.index("python3 scripts/validate-verification.py"))

if __name__ == "__main__":
    unittest.main()
