import sys, unittest

sys.path.insert(0, "scripts")
from work_complete_cli_guard import evaluate


class T(unittest.TestCase):
    OK = {
        "explicit_refs": True,
        "completed": True,
        "verified": True,
        "human_outcome": "done",
        "json_outcome": "done",
        "reported_success": True,
        "evidence": "e",
    }

    def test_ok(self):
        self.assertEqual(evaluate(dict(self.OK)), [])

    def test_1(self):
        s = dict(self.OK)
        del s["explicit_refs"]
        self.assertIn("refs-implicit", evaluate(s))

    def test_2(self):
        s = dict(self.OK)
        del s["verified"]
        self.assertIn("verify-skipped", evaluate(s))

    def test_3(self):
        s = dict(self.OK)
        del s["evidence"]
        self.assertIn("success-without-evidence", evaluate(s))

    def test_4(self):
        self.assertIn(
            "outcome-divergence", evaluate(dict(self.OK, json_outcome="pending"))
        )

    def test_5(self):
        self.assertIn("recovery-hint-missing", evaluate(dict(self.OK, failed=True)))

    def test_6(self):
        self.assertIn("wait-unbounded", evaluate(dict(self.OK, wait=True)))

    def test_7(self):
        self.assertEqual(evaluate(dict(self.OK)), [])


if __name__ == "__main__":
    unittest.main()
