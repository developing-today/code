import sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from queue_priority_scale_guard import validate_priority, audit_validator, RETIRED_SCALE


class T(unittest.TestCase):
    def test_expedite_15_accepted(self):
        self.assertTrue(validate_priority(15)[0])

    def test_bounds(self):
        self.assertTrue(validate_priority(1)[0])
        self.assertTrue(validate_priority(999)[0])

    def test_out_of_range(self):
        self.assertFalse(validate_priority(0)[0])
        self.assertFalse(validate_priority(1000)[0])

    def test_bool_rejected(self):
        self.assertFalse(validate_priority(True)[0])

    def test_string_rejected(self):
        self.assertFalse(validate_priority("15")[0])

    def test_fraction_rejected(self):
        self.assertFalse(validate_priority(15.5)[0])

    def test_retired_allowlist_flagged(self):
        f = audit_validator(lambda p: p in RETIRED_SCALE)
        self.assertTrue(any("15" in x for x in f))

    def test_current_scale_clean(self):
        self.assertEqual(audit_validator(lambda p: validate_priority(p)[0]), [])


if __name__ == "__main__":
    unittest.main()
