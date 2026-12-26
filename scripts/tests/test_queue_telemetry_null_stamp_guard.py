import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_telemetry_null_stamp_guard import validate


class T(unittest.TestCase):
    def test_0_ok(self):
        got = validate(
            {
                "claimed": True,
                "completed": True,
                "provider": "p",
                "model": "m",
                "variant": "v",
                "session_id": "s",
                "stamp_source": "broker",
                "adoption_measurable": True,
            }
        )
        exp = []
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_1_provider(self):
        got = validate(
            {
                "claimed": True,
                "model": "m",
                "variant": "v",
                "session_id": "s",
                "stamp_source": "broker",
            }
        )
        exp = ["provider"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_2_model(self):
        got = validate(
            {
                "completed": True,
                "provider": "p",
                "variant": "v",
                "session_id": "s",
                "stamp_source": "broker",
            }
        )
        exp = ["model"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_3_variant(self):
        got = validate(
            {
                "claimed": True,
                "provider": "p",
                "model": "m",
                "session_id": "s",
                "stamp_source": "broker",
            }
        )
        exp = ["variant"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_4_session(self):
        got = validate(
            {
                "completed": True,
                "provider": "p",
                "model": "m",
                "variant": "v",
                "stamp_source": "broker",
            }
        )
        exp = ["session_id"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_5_source(self):
        got = validate(
            {
                "claimed": True,
                "provider": "p",
                "model": "m",
                "variant": "v",
                "session_id": "s",
            }
        )
        exp = ["stamp source"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_6_inferred(self):
        got = validate(
            {
                "claimed": True,
                "provider": "p",
                "model": "m",
                "variant": "v",
                "session_id": "s",
                "stamp_source": "inferred",
            }
        )
        exp = ["inferred stamp"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)

    def test_7_measurable(self):
        got = validate({"provider": "p", "adoption_measurable": True})
        exp = ["measurable"]
        self.assertEqual(bool(got), bool(exp), got)
        for e in exp:
            self.assertTrue(any(e in g for g in got), got)


if __name__ == "__main__":
    unittest.main()
