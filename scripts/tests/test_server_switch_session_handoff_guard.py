import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from server_switch_session_handoff_guard import validate, _good


class SessionHandoffGuardTest(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(validate(_good()), [])

    def test_token_to_old_origin_flagged(self):
        rec = _good()
        rec["requests_after_switch"].append(
            {"origin": "https://a.example", "carries_session_token": True}
        )
        self.assertTrue(validate(rec))

    def test_unallowlisted_destination_flagged(self):
        rec = _good()
        rec["new_origin"] = "https://evil.example"
        self.assertTrue(validate(rec))

    def test_same_origin_switch_flagged(self):
        rec = _good()
        rec["new_origin"] = rec["old_origin"]
        self.assertTrue(validate(rec))

    def test_silently_dropped_inflight_flagged(self):
        rec = _good()
        rec["inflight_drained"] = 0
        rec["inflight_aborted_named"] = 0
        self.assertTrue(validate(rec))

    def test_offline_switch_not_queued_flagged(self):
        rec = _good()
        rec["offline_at_switch"] = True
        rec["offline_disposition"] = "dropped"
        self.assertTrue(validate(rec))

    def test_offline_switch_queued_passes(self):
        rec = _good()
        rec["offline_at_switch"] = True
        rec["offline_disposition"] = "queued"
        self.assertEqual(validate(rec), [])

    def test_token_not_rotated_flagged(self):
        rec = _good()
        rec["token_rotated_on_switch"] = False
        self.assertTrue(validate(rec))


if __name__ == "__main__":
    unittest.main()
