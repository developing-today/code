import sys, unittest

sys.path.insert(0, "scripts")
from lifecycle_projection_guard import evaluate


class T(unittest.TestCase):
    OK = {"column": "Ready", "eligible": True, "provenance": "p"}

    def test_ok(self):
        self.assertEqual(evaluate(dict(self.OK)), [])

    def test_1(self):
        s = dict(self.OK)
        del s["eligible"]
        self.assertIn("ineligible-shown-ready", evaluate(s))

    def test_2(self):
        s = dict(self.OK)
        del s["provenance"]
        self.assertIn("provenance-missing", evaluate(s))

    def test_3(self):
        self.assertIn("blocked-shown-ready", evaluate(dict(self.OK, blocked=True)))

    def test_4(self):
        self.assertIn("parked-shown-ready", evaluate(dict(self.OK, parked=True)))

    def test_5(self):
        self.assertIn("eligible-in-backlog", evaluate(dict(self.OK, column="Backlog")))

    def test_6(self):
        self.assertIn(
            "stale-shown-fresh",
            evaluate(dict(self.OK, projection_stale=True, shown_fresh=True)),
        )

    def test_7(self):
        self.assertEqual(evaluate(dict(self.OK)), [])


if __name__ == "__main__":
    unittest.main()
