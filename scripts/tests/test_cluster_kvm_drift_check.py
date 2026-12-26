import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_kvm_drift_check import (
    deliberate_change_caught,
    evaluate_kvm_check,
    example,
)


class T(unittest.TestCase):
    def setUp(self):
        self.r, self.b, self.o = example()

    def test_drift_named_and_reapply_only_drifted(self):
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertTrue(ok)
        self.assertEqual(re, {"core-2": {"boot_order": "nvme"}})

    def test_not_due_needs_no_observation(self):
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertNotIn("core-3", d)
        self.assertEqual(f, [])

    def test_unreachable_is_not_a_pass(self):
        self.o["core-1"]["reachable"] = False
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertFalse(ok)
        self.assertTrue(any("unreachable" in x for x in f))

    def test_missing_screenshot_refused(self):
        self.o["core-1"]["screenshot_ref"] = ""
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertFalse(ok)

    def test_missing_kvm_address_refused(self):
        self.r[0]["kvm_address"] = ""
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertFalse(ok)

    def test_deliberate_change_caught(self):
        self.assertTrue(
            deliberate_change_caught(self.r, self.b, self.o, "core-2", "boot_order")
        )
        self.assertFalse(
            deliberate_change_caught(self.r, self.b, self.o, "core-1", "boot_order")
        )

    def test_unknown_observed_setting_flagged(self):
        self.o["core-1"]["settings"]["surprise"] = "x"
        ok, f, d, re = evaluate_kvm_check(self.r, self.b, self.o, 0)
        self.assertFalse(ok)


if __name__ == "__main__":
    unittest.main()
