import copy, os, sys, unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from cluster_firmware_matrix import evaluate_firmware_matrix, example_matrix


class T(unittest.TestCase):
    def setUp(self):
        self.m = example_matrix()

    def test_complete_with_highlighted_outlier(self):
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertTrue(ok)
        self.assertEqual(f, [])
        self.assertEqual(len(o), 1)

    def test_missing_bmc_version_incomplete(self):
        del self.m["machines"][0]["bmc_version"]
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertFalse(ok)
        self.assertTrue(any("bmc_version" in x for x in f))

    def test_missing_settings_capture_incomplete(self):
        self.m["machines"][1]["settings"] = {}
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertFalse(ok)

    def test_placeholder_version_refused(self):
        self.m["machines"][0]["bios_version"] = "latest"
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertFalse(ok)

    def test_unhighlighted_outliers_refused(self):
        self.m["outliers_highlighted"] = False
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertFalse(ok)
        self.assertTrue(any("not highlighted" in x for x in f))

    def test_duplicate_machine_refused(self):
        self.m["machines"].append(copy.deepcopy(self.m["machines"][0]))
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertFalse(ok)

    def test_uniform_group_no_outliers(self):
        self.m["machines"][3]["bios_version"] = "1.20"
        ok, f, o = evaluate_firmware_matrix(self.m)
        self.assertTrue(ok)
        self.assertEqual(o, [])


if __name__ == "__main__":
    unittest.main()
