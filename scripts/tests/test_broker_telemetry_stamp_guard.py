import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from broker_telemetry_stamp_guard import evaluate

OK = {"stamps": {"provider": "p", "model": "m", "variant": "v", "session": "s"}}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_all_missing(self):
        f = evaluate({})
        for field in ("provider", "model", "variant", "session"):
            self.assertIn(f"stamp-missing-{field}", f)

    def test_one_missing(self):
        s = dict(OK["stamps"])
        del s["variant"]
        self.assertEqual(evaluate({"stamps": s}), ["stamp-missing-variant"])

    def test_empty_string(self):
        s = dict(OK["stamps"], session="  ")
        self.assertIn("stamp-empty-session", evaluate({"stamps": s}))

    def test_null_value(self):
        s = dict(OK["stamps"], model=None)
        self.assertIn("stamp-missing-model", evaluate({"stamps": s}))

    def test_unstamped_denominator(self):
        f = evaluate({"stamps": {}, "denominator_includes_unstamped": True})
        self.assertIn("unstamped-in-denominator", f)

    def test_adoption_claimed(self):
        f = evaluate({"stamps": {}, "adoption_claimed": True})
        self.assertIn("adoption-claimed-without-stamps", f)

    def test_complete_stamps_claim_ok(self):
        f = evaluate(
            dict(OK, adoption_claimed=True, denominator_includes_unstamped=True)
        )
        self.assertEqual(f, [])


if __name__ == "__main__":
    unittest.main()
