import os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from pool_expiry_reserve_guard import evaluate


class T(unittest.TestCase):
    def test_ordered(self):
        self.assertEqual(
            evaluate([{"name": "a", "expires_at": 1}, {"name": "b", "expires_at": 2}])[
                "findings"
            ],
            [],
        )

    def test_inversion(self):
        self.assertTrue(
            evaluate([{"name": "a", "expires_at": 9}, {"name": "b", "expires_at": 2}])[
                "findings"
            ]
        )

    def test_reserve_override_note(self):
        r = evaluate(
            [
                {"name": "a", "expires_at": 9},
                {"name": "sol", "expires_at": 2, "reserve": True},
            ]
        )
        self.assertEqual(r["findings"], [])
        self.assertTrue(r["notes"])

    def test_reserve_not_last(self):
        self.assertTrue(
            evaluate(
                [
                    {"name": "sol", "expires_at": 1, "reserve": True},
                    {"name": "b", "expires_at": 2},
                ]
            )["findings"]
        )

    def test_unknown_note(self):
        self.assertTrue(evaluate([{"name": "a", "expires_at": None}])["notes"])

    def test_stale_no_finding(self):
        self.assertEqual(
            evaluate(
                [
                    {"name": "a", "expires_at": 9, "stale": True},
                    {"name": "b", "expires_at": 2},
                ]
            )["findings"],
            [],
        )

    def test_duplicate(self):
        self.assertTrue(
            evaluate([{"name": "a", "expires_at": 1}, {"name": "a", "expires_at": 2}])[
                "findings"
            ]
        )

    def test_empty(self):
        self.assertEqual(evaluate([])["findings"], [])


if __name__ == "__main__":
    unittest.main()
