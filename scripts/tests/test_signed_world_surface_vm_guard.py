import sys, unittest

sys.path.insert(0, "scripts")
from signed_world_surface_vm_guard import Coverage, validate


class T(unittest.TestCase):
    def test_ok(self):
        self.assertEqual(validate([Coverage("x")]), [])

    def test_bad_0_cases(self):
        self.assertTrue(validate([Coverage("x", cases=("screen-grid",))]))

    def test_bad_1_browsers(self):
        self.assertTrue(validate([Coverage("x", browsers=("firefox",))]))

    def test_bad_2_instances(self):
        self.assertTrue(validate([Coverage("x", instances=("file",))]))

    def test_bad_3_signed_provenance(self):
        self.assertTrue(validate([Coverage("x", signed_provenance=False)]))

    def test_bad_4_verified_before_consent(self):
        self.assertTrue(validate([Coverage("x", verified_before_consent=False)]))

    def test_bad_5_unsigned_bypass(self):
        self.assertTrue(validate([Coverage("x", unsigned_bypass=True)]))

    def test_bad_6_in_nix_sandbox(self):
        self.assertTrue(validate([Coverage("x", in_nix_sandbox=True)]))


if __name__ == "__main__":
    unittest.main()
