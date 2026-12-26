import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from typed_work_link_guard import evaluate, OK


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_1(self):
        self.assertIn(
            "endpoint-untyped", evaluate(dict(OK, **{"typed_source_and_target": False}))
        )

    def test_2(self):
        self.assertIn(
            "link-kind-undeclared", evaluate(dict(OK, **{"link_kind_declared": False}))
        )

    def test_3(self):
        self.assertIn(
            "duplicate-link-not-idempotent",
            evaluate(dict(OK, **{"duplicate_link_idempotent": False})),
        )

    def test_4(self):
        self.assertIn(
            "unlink-implicit", evaluate(dict(OK, **{"unlink_explicit": False}))
        )

    def test_5(self):
        self.assertIn(
            "provenance-missing", evaluate(dict(OK, **{"provenance_recorded": False}))
        )

    def test_6(self):
        self.assertIn(
            "dangling-target-accepted",
            evaluate(dict(OK, **{"dangling_target_refused": False})),
        )

    def test_7(self):
        self.assertIn("alias-invented", evaluate(dict(OK, **{"alias_invented": True})))


if __name__ == "__main__":
    unittest.main()
