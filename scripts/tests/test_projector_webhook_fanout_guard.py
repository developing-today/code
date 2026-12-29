import sys, unittest

sys.path.insert(0, "scripts")
from projector_webhook_fanout_guard import evaluate


class T(unittest.TestCase):
    OK = {
        "intake_authenticated": True,
        "operation_typed": True,
        "field_scoped": True,
        "fanned_out": True,
        "dedup_key": "d",
        "intake_bounded": True,
    }

    def test_ok(self):
        self.assertEqual(evaluate(dict(self.OK)), [])

    def test_1(self):
        s = dict(self.OK)
        del s["intake_authenticated"]
        self.assertIn("intake-unauthenticated", evaluate(s))

    def test_2(self):
        s = dict(self.OK)
        del s["operation_typed"]
        self.assertIn("operation-untyped", evaluate(s))

    def test_3(self):
        s = dict(self.OK)
        del s["field_scoped"]
        self.assertIn("operation-not-field-scoped", evaluate(s))

    def test_4(self):
        s = dict(self.OK)
        del s["intake_bounded"]
        self.assertIn("intake-unbounded", evaluate(s))

    def test_5(self):
        self.assertIn(
            "duplicate-fanned-out", evaluate(dict(self.OK, duplicate_delivery=True))
        )

    def test_6(self):
        self.assertIn(
            "projector-authority-granted",
            evaluate(dict(self.OK, projector_has_authority=True)),
        )

    def test_7(self):
        self.assertEqual(evaluate(dict(self.OK)), [])


if __name__ == "__main__":
    unittest.main()
