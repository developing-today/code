import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
import divergence_severity_tag_guard as guard


class TestGuard(unittest.TestCase):
    def test_good_record_passes(self):
        self.assertEqual(guard.validate(copy.deepcopy(guard.GOOD)), [])

    def test_empty_record_fails(self):
        self.assertTrue(guard.validate({}))

    def test_each_field_required(self):
        for key in guard.GOOD:
            broken = copy.deepcopy(guard.GOOD)
            broken[key] = None
            self.assertTrue(guard.validate(broken), key)

    def test_findings_are_named_strings(self):
        for finding in guard.validate({}):
            self.assertIsInstance(finding, str)
            self.assertTrue(finding)

    def test_no_duplicate_findings_on_good(self):
        self.assertEqual(len(guard.validate(copy.deepcopy(guard.GOOD))), 0)

    def test_mutating_copy_does_not_poison_good(self):
        broken = copy.deepcopy(guard.GOOD)
        for key in broken:
            broken[key] = None
        self.assertEqual(guard.validate(copy.deepcopy(guard.GOOD)), [])

    def test_self_check_runs(self):
        guard._self_check()

    def test_extra_fields_tolerated(self):
        record = copy.deepcopy(guard.GOOD)
        record["extra"] = "ignored"
        self.assertEqual(guard.validate(record), [])


if __name__ == "__main__":
    unittest.main()
