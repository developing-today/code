import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_provenance_revocation_guard import check_receipts

GOOD = {
    "module": "cards",
    "compiler_version": "0.0.1",
    "compiler_digest": "a" * 64,
    "recorded_day": 100,
}


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(check_receipts([GOOD], [], 110), [])

    def test_revoked_named(self):
        self.assertIn(
            "revoked-compiler:cards",
            check_receipts([GOOD], ["sha256:" + "a" * 64], 110),
        )

    def test_expired_named(self):
        self.assertIn("expired-receipt:cards:200d", check_receipts([GOOD], [], 300))

    def test_future_named(self):
        self.assertIn("future-receipt:cards", check_receipts([GOOD], [], 50))

    def test_unpinned_named(self):
        row = dict(GOOD, compiler_version="latest")
        self.assertIn("unpinned-version:cards:latest", check_receipts([row], [], 110))

    def test_missing_and_malformed_digest(self):
        self.assertIn(
            "missing-digest:cards",
            check_receipts([dict(GOOD, compiler_digest="")], [], 110),
        )
        self.assertIn(
            "malformed-digest:cards",
            check_receipts([dict(GOOD, compiler_digest="xyz")], [], 110),
        )

    def test_digest_mismatch(self):
        row = dict(GOOD, expected_digest="b" * 64)
        self.assertIn("digest-mismatch:cards", check_receipts([row], [], 110))

    def test_duplicate_and_missing_day(self):
        f = check_receipts([GOOD, dict(GOOD, recorded_day=None)], [], 110)
        self.assertIn("duplicate-module:cards", f)
        self.assertIn("missing-recorded-day:cards", f)


if __name__ == "__main__":
    unittest.main()
