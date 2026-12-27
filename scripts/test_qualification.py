"""Negative controls for publication checks."""
import unittest
from qualification import strict_mutations, check_links, campaign


class PublicationChecks(unittest.TestCase):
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

    def test_incomplete_shards(self):
        import tempfile
        from pathlib import Path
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
