import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from conformance_record_completeness_guard import check_record

GOOD = {
    "package": "cards",
    "witness": "cards-consumer",
    "compiler_version": "0.1",
    "result": "pass",
    "recorded_at": "2026-12-24",
}


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_record([GOOD], ["cards"]), [])

    def test_missing_field(self):
        self.assertIn(
            "missing-compiler_version:cards",
            check_record([dict(GOOD, compiler_version="")], ["cards"]),
        )

    def test_duplicate(self):
        self.assertIn("duplicate-row:cards", check_record([GOOD, GOOD], ["cards"]))

    def test_unknown_package(self):
        self.assertIn("unknown-package:cards", check_record([GOOD], ["dice"]))

    def test_unrecorded(self):
        self.assertIn(
            "unrecorded-package:dice", check_record([GOOD], ["cards", "dice"])
        )

    def test_unknown_result(self):
        self.assertIn(
            "unknown-result:cards:maybe",
            check_record([dict(GOOD, result="maybe")], ["cards"]),
        )

    def test_pass_without_witness(self):
        self.assertIn(
            "pass-without-witness:cards",
            check_record([dict(GOOD, witness="")], ["cards"]),
        )

    def test_gap_reason(self):
        self.assertIn(
            "gap-without-reason:cards",
            check_record([dict(GOOD, result="gap")], ["cards"]),
        )
        self.assertEqual(
            check_record(
                [dict(GOOD, result="gap", gap_reason="no consumer")], ["cards"]
            ),
            [],
        )


if __name__ == "__main__":
    unittest.main()
