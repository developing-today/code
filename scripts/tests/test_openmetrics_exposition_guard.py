import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from openmetrics_exposition_guard import validate, _good


class OpenMetricsGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_wrong_content_type_flagged(self):
        self.assertTrue(validate(dict(_good(), content_type="text/plain")))

    def test_crlf_flagged(self):
        self.assertTrue(validate(dict(_good(), line_endings="CRLF")))

    def test_missing_eof_flagged(self):
        self.assertTrue(validate(dict(_good(), ends_with_eof=False)))

    def test_duplicate_family_flagged(self):
        rec = dict(_good(), metric_families=["queue_depth", "queue_depth"])
        self.assertTrue(validate(rec))

    def test_total_suffix_collision_flagged(self):
        rec = dict(_good(),
                   metric_families=["http_requests", "http_requests_total"])
        self.assertTrue(validate(rec))

    def test_oversized_exemplar_flagged(self):
        self.assertTrue(validate(dict(_good(), max_exemplar_codepoints=200)))

    def test_family_without_type_flagged(self):
        self.assertTrue(validate(dict(_good(), families_without_type=1)))


if __name__ == "__main__":
    unittest.main()
