import os
import sys
import unittest

sys.path.insert(0, os.path.join(os.path.dirname(__file__), ".."))
from petname_skeleton import check_registration, skeleton, validate


class TestSkeleton(unittest.TestCase):
    def test_cyrillic_lookalike(self):
        self.assertEqual(skeleton("Alice"), skeleton("\u0410lice"))

    def test_greek_lookalike(self):
        self.assertEqual(skeleton("scope"), skeleton("sc\u03bfpe"))

    def test_rn_m_sequence(self):
        self.assertEqual(skeleton("rnodern"), skeleton("modern"))

    def test_diacritics_and_case(self):
        self.assertEqual(skeleton("Caf\u00e9"), "cafe")

    def test_format_chars_stripped(self):
        self.assertEqual(skeleton("a\u200bb"), "ab")

    def test_collision_other_subject_refused(self):
        ok, reasons = check_registration("\u0410lice", "s2", [("Alice", "s1")])
        self.assertFalse(ok)
        self.assertTrue(reasons)

    def test_own_name_allowed(self):
        ok, _ = check_registration("Alice", "s1", [("Alice", "s1")])
        self.assertTrue(ok)

    def test_invalid_forms(self):
        self.assertTrue(validate(""))
        self.assertTrue(validate("x" * 65))
        self.assertTrue(validate("a\x01b"))
        self.assertEqual(validate("fine name"), [])


if __name__ == "__main__":
    unittest.main()
