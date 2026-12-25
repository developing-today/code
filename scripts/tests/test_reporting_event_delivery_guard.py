import copy, sys, unittest

sys.path.insert(0, "scripts")
from reporting_event_delivery_guard import check_delivery, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(check_delivery(_good()), [])

    def test_dup(self):
        r = copy.deepcopy(_good())
        r["events"].append(
            {"id": "e3", "dedupe_key": "k1", "delivered": True, "receipt": "r3"}
        )
        self.assertTrue(check_delivery(r))

    def test_noreceipt(self):
        r = copy.deepcopy(_good())
        r["events"][0]["receipt"] = None
        self.assertTrue(check_delivery(r))

    def test_aged(self):
        r = copy.deepcopy(_good())
        r["events"][1]["age_hours"] = 5
        self.assertTrue(check_delivery(r))

    def test_nokey(self):
        r = copy.deepcopy(_good())
        r["events"][0]["dedupe_key"] = None
        self.assertTrue(check_delivery(r))

    def test_staleforecast(self):
        r = copy.deepcopy(_good())
        r["forecast_age_hours"] = 99
        self.assertTrue(check_delivery(r))

    def test_nopagereceipt(self):
        r = copy.deepcopy(_good())
        r["page_update_receipt"] = None
        self.assertTrue(check_delivery(r))

    def test_dropped(self):
        r = copy.deepcopy(_good())
        r.update(dropped_events=2)
        self.assertTrue(check_delivery(r))


if __name__ == "__main__":
    unittest.main()
