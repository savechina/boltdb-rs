"""Lossless archive and failure-path controls for release evidence."""
import gzip
import io
from pathlib import Path
import tempfile
import unittest

import verification_report as report


class ReportTests(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.path = Path(temp.name) / "report.json.gz"
        self.raw = '{"rows": [ "原始数据" ]}\n'.encode()

    def test_lossless_and_deterministic(self):
        report.publish(self.path, io.BytesIO(self.raw))
        archive = self.path.read_bytes()
        self.assertEqual(gzip.decompress(archive), self.raw)
        self.assertEqual(report.load(self.path), {"rows": ["原始数据"]})
        other = self.path.with_name("another.json.gz")
        report.publish(other, io.BytesIO(self.raw))
        self.assertEqual(archive, other.read_bytes())

    def test_no_stale_fallback(self):
        self.path.with_suffix("").write_bytes(self.raw)
        for bad in (b"", b"bad", gzip.compress(self.raw)[:-4], gzip.compress(b"invalid")):
            self.path.write_bytes(bad)
            with self.assertRaises(ValueError):
                report.load(self.path)
        self.path.unlink()
        with self.assertRaises(FileNotFoundError):
            report.load(self.path)

    def test_interrupted_publish_preserves_previous_archive(self):
        class Broken:
            def read(self, size):
                raise OSError("interrupted")
        report.publish(self.path, io.BytesIO(self.raw))
        with self.assertRaises(OSError):
            report.publish(self.path, Broken())
        self.assertEqual(list(self.path.parent.iterdir()), [self.path])
        self.assertEqual(gzip.decompress(self.path.read_bytes()), self.raw)


if __name__ == "__main__":
    unittest.main()
