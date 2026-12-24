import pathlib
import sys
import unittest

sys.path.insert(0, str(pathlib.Path(__file__).resolve().parents[1]))
from rust_v0_symbol_audit import (  # noqa: E402
    audit_config, classify, snapshot_diff, v0_crate)


def codes(result):
    return {f["code"] for f in result["findings"]}


class V0AuditTest(unittest.TestCase):
    def test_classify(self):
        self.assertEqual(classify("_RNvCs1234_3foo3bar"), "v0")
        self.assertEqual(classify("__RNvCs1234_3foo3bar"), "v0")
        self.assertEqual(
            classify("_ZN3foo3bar17h0123456789abcdefE"), "legacy")
        self.assertEqual(classify("main"), "other")

    def test_v0_crate_disambiguator(self):
        self.assertEqual(v0_crate("_RNvCs1234_3foo3bar"),
                         ("s1234", "foo"))
        self.assertIsNone(v0_crate("_ZN3foo3bar17h0123E"))
        self.assertIsNone(v0_crate("main"))

    def test_same_name_crates_stay_distinct(self):
        a = v0_crate("_RNvCs1111_3foo3bar")
        b = v0_crate("_RNvCs2222_3foo3bar")
        self.assertNotEqual(a, b)
        self.assertEqual(a[1], b[1])

    def test_legacy_only_pattern_flagged(self):
        result = audit_config("grep '^_ZN' frames.txt | sort")
        self.assertIn("legacy-only-pattern", codes(result))

    def test_v0_aware_config_clean(self):
        result = audit_config(
            "grep -E '^(_ZN|_R)' frames.txt | rustfilt")
        self.assertTrue(result["valid"])

    def test_demangler_without_v0_flagged(self):
        result = audit_config("nm --demangle app | c++filt")
        self.assertIn("demangler-without-v0", codes(result))
        ok = audit_config("nm app | rustfilt  # v0 _R symbols")
        self.assertTrue(ok["valid"])

    def test_snapshot_diff_and_strip_flag(self):
        diff = snapshot_diff(
            ["_ZN3foo3bar17h0123E"],
            ["_RNvCs1234_3foo3bar", "_ZN3baz3qux17h4567E"])
        self.assertEqual(diff["before"]["legacy"], 1)
        self.assertEqual(diff["after"]["v0"], 1)
        self.assertEqual(len(diff["legacy_remaining"]), 1)
        result = audit_config("strip disambiguator from _R symbols")
        self.assertIn("disambiguator-stripped", codes(result))


if __name__ == "__main__":
    unittest.main()
