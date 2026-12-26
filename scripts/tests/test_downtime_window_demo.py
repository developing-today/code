import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from downtime_window_demo import aggregate, publish_record, score_episode

EP = {
    "name": "wall",
    "complete_downtime": True,
    "as_of": "2026-12-20T00:00:00Z",
    "realized_start": "2026-12-20T06:00:00Z",
    "realized_end": "2026-12-20T22:00:00Z",
    "predicted_start": "2026-12-20T06:00:00Z",
    "predicted_end": "2026-12-20T22:00:00Z",
}


class T(unittest.TestCase):
    def test_exact(self):
        r = score_episode(EP)
        self.assertEqual(r["start_error_min"], 0)
        self.assertEqual(r["iou"], 1.0)

    def test_lookahead_refused(self):
        self.assertRaises(
            ValueError, score_episode, {**EP, "as_of": "2026-12-20T07:00:00Z"}
        )

    def test_missing_field(self):
        self.assertRaises(
            ValueError, score_episode, {k: v for k, v in EP.items() if k != "name"}
        )

    def test_partial_overlap(self):
        r = score_episode({**EP, "predicted_start": "2026-12-20T14:00:00Z"})
        self.assertEqual(r["overlap_min"], 480)

    def test_publish_needs_link(self):
        self.assertRaises(ValueError, publish_record, EP, "")

    def test_publish_needs_complete(self):
        self.assertRaises(
            ValueError, publish_record, {**EP, "complete_downtime": False}, "#9572"
        )

    def test_aggregate(self):
        a = aggregate(
            [
                score_episode(EP),
                score_episode({**EP, "predicted_end": "2026-12-20T21:00:00Z"}),
            ]
        )
        self.assertEqual(a["count"], 2)
        self.assertEqual(a["median_end_error_min"], 30)


if __name__ == "__main__":
    unittest.main()
