import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from stream_metadata_bound_guard import Plan, evaluate

OK = Plan(10560 * 1024**2, 8 * 1024**2, 1024**3, 42240, 500, True)


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_part(self):
        self.assertIn(
            "part-exceeds-single-upload-limit",
            evaluate(Plan(10**10, 3 * 1024**3, 0, 1, 10, True)),
        )

    def test_pending(self):
        self.assertIn(
            "pending-exceeds-limit",
            evaluate(Plan(10**9, 8 * 1024**2, 5 * 1024**3, 1, 10, True)),
        )

    def test_hashparts(self):
        self.assertIn(
            "hash-parts-exceed-without-hosted-verification",
            evaluate(Plan(10**10, 8 * 1024**2, 0, 1, 10, False)),
        )

    def test_page(self):
        self.assertIn(
            "metadata-page-unbounded", evaluate(Plan(10**6, 1024, 0, 1, 5000, True))
        )

    def test_large(self):
        self.assertIn(
            "large-graph-not-bridged-to-hosted",
            evaluate(Plan(3 * 1024**3, 1024**3, 0, 1, 10, False)),
        )

    def test_nonpos(self):
        self.assertIn("nonpositive-size", evaluate(Plan(0, 1, 0, 0, 10, True)))

    def test_hosted_ok(self):
        self.assertEqual(evaluate(Plan(3 * 1024**3, 1024**2, 0, 1, 10, True)), [])


if __name__ == "__main__":
    unittest.main()
