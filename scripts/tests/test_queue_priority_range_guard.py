import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_priority_range_guard import evaluate

OK = {
    "accepted_min": 0,
    "accepted_max": 10,
    "priority": 5,
    "producer_min": 0,
    "producer_max": 10,
    "on_out_of_range": "reject",
}


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(evaluate(OK), [])

    def test_range_unknown(self):
        self.assertIn("accepted-range-unknown", evaluate(dict(OK, accepted_max=None)))

    def test_out_of_range_high(self):
        self.assertIn("priority-out-of-range", evaluate(dict(OK, priority=15)))

    def test_out_of_range_low(self):
        self.assertIn("priority-out-of-range", evaluate(dict(OK, priority=-1)))

    def test_producer_skew_high(self):
        self.assertIn("producer-consumer-skew", evaluate(dict(OK, producer_max=15)))

    def test_producer_skew_low(self):
        self.assertIn("producer-consumer-skew", evaluate(dict(OK, producer_min=-5)))

    def test_silent_clamp(self):
        self.assertIn("silent-clamp", evaluate(dict(OK, on_out_of_range="clamp")))

    def test_rejection_unnamed(self):
        f = evaluate(dict(OK, rejected=True))
        self.assertIn("rejection-unnamed-range", f)
        self.assertEqual(
            evaluate(dict(OK, rejected=True, rejection_names_range=True)), []
        )


if __name__ == "__main__":
    unittest.main()
