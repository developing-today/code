import copy, sys, unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from hosted_projection_parity_guard import GOOD, validate


class T(unittest.TestCase):
    def bad(self, mut):
        r = copy.deepcopy(GOOD)
        mut(r)
        self.assertTrue(validate(r), r)

    def test_good(self):
        self.assertEqual(validate(GOOD), [])

    def test_version_drift(self):
        self.bad(lambda r: r.update(hosted_schema_version=4))

    def test_field_drift(self):
        self.bad(lambda r: r.update(hosted_read_fields=["id", "state"]))

    def test_action_drift(self):
        self.bad(lambda r: r.update(hosted_actions=["claim", "release"]))

    def test_error_drift(self):
        self.bad(lambda r: r.update(hosted_error_codes=["ineligible"]))

    def test_not_additive(self):
        self.bad(lambda r: r.update(additive_only=False))

    def test_no_conformance(self):
        self.bad(lambda r: r.update(conformance_run_both_editions=False))

    def test_drift_waived(self):
        self.bad(lambda r: r.update(semantic_drift_waived_without_record=True))

    def test_empty_surface(self):
        self.bad(lambda r: r.update(local_read_fields=[], hosted_read_fields=[]))

    def test_extra_hosted_field(self):
        self.bad(
            lambda r: r.update(hosted_read_fields=["id", "state", "fence", "extra"])
        )


if __name__ == "__main__":
    unittest.main()
