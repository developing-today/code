import sys, unittest

sys.path.insert(0, "scripts")
from downtime_window_error_record_guard import validate, _good


class T(unittest.TestCase):
    def test_good(self):
        self.assertEqual(validate(_good()), [])

    def test_missing_predicted(self):
        r = _good()
        r["predicted_window"] = None
        self.assertTrue(any("predicted" in f for f in validate(r)))

    def test_missing_realized(self):
        r = _good()
        r["realized_window"] = [5.0, 5.0]
        self.assertTrue(any("realized" in f for f in validate(r)))

    def test_lookahead(self):
        r = _good()
        r["as_of"] = 12.0
        self.assertTrue(any("lookahead" in f for f in validate(r)))

    def test_error_mismatch(self):
        r = _good()
        r["errors"]["overlap"] = 3.0
        self.assertTrue(any("does not match" in f for f in validate(r)))

    def test_error_missing(self):
        r = _good()
        del r["errors"]["start"]
        self.assertTrue(any("missing" in f for f in validate(r)))

    def test_hit_zero_overlap(self):
        r = _good()
        r["predicted_window"] = [30.0, 40.0]
        r["errors"] = {"start": 18.0, "end": 18.0, "overlap": 0.0}
        self.assertTrue(any("zero overlap" in f for f in validate(r)))

    def test_links(self):
        r = _good()
        r["accuracy_ledger_link"] = None
        r["predictor_version"] = None
        r["episode"] = None
        f = validate(r)
        self.assertEqual(len(f), 3)
