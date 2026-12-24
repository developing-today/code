"""RFC 1982 property tests (#27486). Oracle: RFC 1982 sections 3.1-3.2."""

import importlib.util
import unittest
from pathlib import Path

SCRIPT = Path(__file__).resolve().parents[1] / "rfc1982_serial.py"
spec = importlib.util.spec_from_file_location("rfc1982_serial", SCRIPT)
mod = importlib.util.module_from_spec(spec)
spec.loader.exec_module(mod)


class SerialTest(unittest.TestCase):
    def test_wrap_around(self):
        self.assertEqual(mod.add(2**32 - 1, 1), 0)
        self.assertEqual(mod.compare(0, 2**32 - 1), 1)  # 0 is newer
        self.assertEqual(mod.compare(2**32 - 1, 0), -1)

    def test_addition_bound(self):
        bound = 2**31 - 1
        self.assertEqual(mod.add(0, bound), bound)
        with self.assertRaises(ValueError):
            mod.add(0, bound + 1)
        with self.assertRaises(ValueError):
            mod.add(0, -1)

    def test_antipodal_undefined(self):
        for bits in (8, 16, 32):
            half = 1 << (bits - 1)
            self.assertIsNone(mod.compare(0, half, bits))
            self.assertIsNone(mod.compare(half, 0, bits))
            with self.assertRaises(mod.UndefinedSerialComparison):
                mod.less_than(0, half, bits)

    def test_non_transitivity(self):
        # 8-bit: 0 < 100 < 200 yet 200 < 0 under serial ordering.
        self.assertTrue(mod.less_than(0, 100, 8))
        self.assertTrue(mod.less_than(100, 200, 8))
        self.assertTrue(mod.less_than(200, 0, 8))

    def test_property_small_space(self):
        bits, modulus, half = 8, 256, 128
        for a in range(modulus):
            for b in range(modulus):
                result = mod.compare(a, b, bits)
                if (a - b) % modulus == half:
                    self.assertIsNone(result)
                elif a == b:
                    self.assertEqual(result, 0)
                else:
                    self.assertEqual(result, -mod.compare(b, a, bits))


if __name__ == "__main__":
    unittest.main()
