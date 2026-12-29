import sys, unittest

sys.path.insert(0, "scripts")
from github_effect_readback_guard import evaluate


class T(unittest.TestCase):
    OK = {
        "route": "fleet-gh",
        "expected_sha": "a",
        "observed_sha": "a",
        "proceeded": True,
        "effect_applied": True,
        "readback_done": True,
        "readback_matches": True,
        "reported_success": True,
        "issue_closed": True,
    }

    def test_ok(self):
        self.assertEqual(evaluate(dict(self.OK)), [])

    def test_1(self):
        s = dict(self.OK)
        del s["route"]
        self.assertIn("route-not-fleet-gh", evaluate(s))

    def test_2(self):
        s = dict(self.OK)
        del s["expected_sha"]
        self.assertIn("sha-precondition-missing", evaluate(s))

    def test_3(self):
        self.assertIn(
            "precondition-mismatch-proceeded", evaluate(dict(self.OK, observed_sha="b"))
        )

    def test_4(self):
        self.assertIn(
            "readback-mismatch-success", evaluate(dict(self.OK, readback_matches=False))
        )

    def test_5(self):
        self.assertIn(
            "retry-without-idempotency", evaluate(dict(self.OK, retried=True))
        )

    def test_6(self):
        self.assertEqual(evaluate(dict(self.OK)), [])

    def test_7(self):
        self.assertEqual(evaluate(dict(self.OK)), [])


if __name__ == "__main__":
    unittest.main()
