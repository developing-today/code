import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_telemetry_stamp_guard import event_findings, adoption_share, audit

GOOD = {
    "kind": "completed",
    "provider": "p",
    "model": "m",
    "variant": "v",
    "session_id": "s",
}
BAD = {
    "kind": "completed",
    "provider": None,
    "model": None,
    "variant": None,
    "session_id": None,
}


class T(unittest.TestCase):
    def test_good_clean(self):
        self.assertEqual(event_findings(GOOD), [])

    def test_null_stamps_flagged(self):
        self.assertEqual(len(event_findings(BAD)), 4)

    def test_blank_stamp_flagged(self):
        e = dict(GOOD, model="  ")
        self.assertEqual(len(event_findings(e)), 1)

    def test_claimed_also_stamped(self):
        e = dict(BAD, kind="claimed")
        self.assertEqual(len(event_findings(e)), 4)

    def test_other_kinds_ignored(self):
        self.assertEqual(event_findings({"kind": "queued"}), [])

    def test_share_half(self):
        self.assertEqual(adoption_share([GOOD, BAD]), (1, 2, 0.5))

    def test_empty_unmeasurable(self):
        self.assertEqual(adoption_share([]), (0, 0, None))

    def test_audit_prefixes(self):
        self.assertTrue(all(x.startswith("event[") for x in audit([BAD])))


if __name__ == "__main__":
    unittest.main()
