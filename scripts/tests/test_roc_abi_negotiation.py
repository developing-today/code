import sys, unittest
from pathlib import Path
sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from roc_abi_negotiation import (AbiError, PIN_PROBES, negotiate,
                                 pin_bump_gate, tick_encoding)

class T(unittest.TestCase):
    def test_highest_common_abi_wins(self):
        self.assertEqual(negotiate([1, 2], [1, 2]),
                         (2, "binary-postcard"))
    def test_missing_export_reads_as_abi1(self):
        self.assertEqual(negotiate([1, 2], None), (1, "json"))
    def test_below_app_minimum_refused(self):
        with self.assertRaises(AbiError):
            negotiate([1], [1, 2], app_minimum=2)
    def test_unknown_version_refused(self):
        with self.assertRaises(AbiError):
            negotiate([1, 9], [1])
    def test_binary_only_for_high_frequency(self):
        self.assertEqual(tick_encoding(2, 60), "binary-postcard")
        self.assertEqual(tick_encoding(2, 5), "json")
        self.assertEqual(tick_encoding(1, 600), "json")
    def test_pin_gate_requires_all_probes(self):
        ok = {p: True for p in PIN_PROBES}
        self.assertTrue(pin_bump_gate("nightly", "0.1.0", ok)["allowed"])
        del ok[PIN_PROBES[0]]
        gate = pin_bump_gate("nightly", "0.1.0", ok)
        self.assertFalse(gate["allowed"])
        self.assertEqual(gate["failed"], [PIN_PROBES[0]])
    def test_same_pin_is_not_a_bump(self):
        ok = {p: True for p in PIN_PROBES}
        self.assertFalse(pin_bump_gate("0.1.0", "0.1.0", ok)["allowed"])

if __name__ == "__main__":
    unittest.main()
