import sys
import unittest
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from rust_wrapping_arithmetic_audit import audit_source


class WrappingArithmeticAuditTest(unittest.TestCase):
    def test_wrapping_methods_ok(self):
        src = "hash = hash.wrapping_mul(31).wrapping_add(b as u64);\n"
        self.assertEqual(audit_source(src), [])

    def test_wrapping_type_ok(self):
        self.assertEqual(audit_source("state += Wrapping(1);\n"), [])

    def test_bare_hash_add_flagged(self):
        self.assertEqual(len(audit_source("hash += b as u64;\n")), 1)

    def test_bare_checksum_mul_flagged(self):
        self.assertEqual(len(audit_source("checksum *= 16777619;\n")), 1)

    def test_bare_ring_counter_flagged(self):
        self.assertEqual(len(audit_source("head_counter += 1;\n")), 1)

    def test_assign_form_flagged(self):
        self.assertEqual(len(audit_source("seed = seed * 31 + b;\n")), 1)

    def test_non_wrap_names_ignored(self):
        self.assertEqual(audit_source("total += price;\ncount += 1;\n"), [])

    def test_allow_overflow_flagged(self):
        src = "#[allow(overflow)]\nfn f() {}\n"
        self.assertEqual(len(audit_source(src)), 1)


if __name__ == "__main__":
    unittest.main()
