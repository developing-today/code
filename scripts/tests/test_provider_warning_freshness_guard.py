import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from provider_warning_freshness_guard import evaluate

W = {
    "provider_id": "t3",
    "kind": "models-empty",
    "first_seen": "2026-12-24T00:00:00Z",
    "last_seen": "2026-12-24T01:00:00Z",
}


class T(unittest.TestCase):
    def test_clean(self):
        self.assertEqual(evaluate([{"id": "t3", "model_count": 0}], [dict(W)]), [])

    def test_silent_gap(self):
        self.assertTrue(
            any(
                "no warning" in f
                for f in evaluate([{"id": "t3", "model_count": 0}], [])
            )
        )

    def test_unattributed(self):
        self.assertTrue(any("attribution" in f for f in evaluate([], [{"kind": "x"}])))

    def test_duplicate(self):
        f = evaluate([{"id": "t3", "model_count": 0}], [dict(W), dict(W)])
        self.assertTrue(any("duplicate" in x for x in f))

    def test_stale_after_recovery(self):
        f = evaluate([{"id": "t3", "model_count": 5}], [dict(W)])
        self.assertTrue(any("stale" in x for x in f))

    def test_missing_stamps(self):
        w = dict(W)
        del w["last_seen"]
        self.assertTrue(
            any("stamps" in x for x in evaluate([{"id": "t3", "model_count": 0}], [w]))
        )

    def test_unknown_provider(self):
        self.assertTrue(any("unknown provider" in x for x in evaluate([], [dict(W)])))

    def test_healthy_no_warning(self):
        self.assertEqual(evaluate([{"id": "t3", "model_count": 3}], []), [])


if __name__ == "__main__":
    unittest.main()
