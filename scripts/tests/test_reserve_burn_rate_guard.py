import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from reserve_burn_rate_guard import evaluate

OK = {"burn_pp_per_hour": 1.5, "unattributed_share": 0.1,
      "reserve_remaining_pp": 40, "consumer_named": True,
      "reading_age_minutes": 5, "presented_as_fresh": True}

class T(unittest.TestCase):
    def test_ok(self): self.assertEqual(evaluate(OK), [])
    def test_rate_unknown(self):
        self.assertIn("burn-rate-unknown",
                      evaluate(dict(OK, burn_pp_per_hour=None)))
    def test_rate_over_bound(self):
        self.assertIn("burn-rate-over-bound",
                      evaluate(dict(OK, burn_pp_per_hour=16)))
    def test_unattributed_share(self):
        self.assertIn("unattributed-share-over-bound",
                      evaluate(dict(OK, unattributed_share=0.9)))
    def test_reserve_low_no_alert(self):
        self.assertIn("reserve-low-no-alert",
                      evaluate(dict(OK, reserve_remaining_pp=5)))
        self.assertEqual(evaluate(dict(OK, reserve_remaining_pp=5,
                                       alert_fired=True)), [])
    def test_material_burn_no_consumer(self):
        self.assertIn("material-burn-no-consumer",
                      evaluate(dict(OK, consumer_named=False)))
    def test_stale_reading_as_fresh(self):
        self.assertIn("stale-reading-as-fresh",
                      evaluate(dict(OK, reading_age_minutes=120)))
    def test_custom_bound(self):
        self.assertEqual(evaluate(dict(OK, burn_pp_per_hour=6,
                                       max_burn_pp_per_hour=8)), [])

if __name__ == "__main__":
    unittest.main()
